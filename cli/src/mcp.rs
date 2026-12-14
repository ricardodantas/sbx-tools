//! `sbx-tools mcp`: a stdio MCP server that runs on the host, registered
//! with sbx's MCP gateway (`sbx mcp add sbx-tools --command sbx-tools --args mcp`).
//! An agent in one sandbox uses it to hand a task to another coding agent
//! (omp, agy or one of sbx's built-in agents) in another sandbox and read the
//! answer. Design: docs/plan.md, D11 and Phase 10.
//!
//! The tools are narrow on purpose: the caller picks the agent, the task, and
//! optionally a workspace under a root allowed when the server was
//! registered. It never names a host command, a sandbox it did not start, or
//! a path outside those roots, and host sign-ins are never handed over.

use crate::mcp_common::{self, Handler, text};
use crate::run::{self, RunArgs, sandbox_exists, sanitize_name, sbx_bin};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT_MIN: u64 = 20;
const MAX_TIMEOUT_MIN: u64 = 120;
/// Longest answer returned to the caller; the full output stays in the log.
const MAX_OUTPUT: usize = 100_000;
/// How long one `delegation_result` call waits. sbx's MCP gateway drops a
/// tool call that runs for about 50 seconds, so a delegation runs in the
/// background and the caller polls.
const DEFAULT_WAIT_SECS: u64 = 25;
const MAX_WAIT_SECS: u64 = 40;

pub struct Options {
    /// Host folders a delegated sandbox may use as its workspace.
    pub allow_roots: Vec<PathBuf>,
    /// Show each delegated run in a Rex pane on the host.
    pub rex: bool,
}

struct Server {
    roots: Vec<PathBuf>,
    rex: bool,
    state_file: PathBuf,
    state: Mutex<()>,
    runs: Mutex<HashMap<String, Run>>,
    done: Condvar,
}

/// A delegation this server process started: `result` is None while the
/// agent runs.
struct Run {
    started: Instant,
    result: Option<Value>,
}

pub fn serve(opts: Options) -> Result<()> {
    let mut roots = Vec::new();
    for r in opts.allow_roots {
        roots.push(
            r.canonicalize()
                .with_context(|| format!("no such folder: {}", r.display()))?,
        );
    }
    let dir = state_dir()?;
    std::fs::create_dir_all(&dir)?;
    let server = Arc::new(Server {
        roots,
        rex: opts.rex,
        state_file: dir.join("delegations.json"),
        state: Mutex::new(()),
        runs: Mutex::new(HashMap::new()),
        done: Condvar::new(),
    });
    mcp_common::serve(server)
}

/// How a delegated sandbox is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Create {
    /// The way `sbx-tools run` makes it (`run::prepare`): host config staged,
    /// the mise kit added. omp and agy (templates) and claude.
    SbxTools,
    /// Plain `sbx create AGENT`: sbx's built-in agent as sbx ships it.
    Builtin,
}

/// Where the task goes on the agent's command line.
#[derive(Clone, Copy, Debug)]
enum Task {
    /// These arguments, then the task as the next argument. `--` ends the
    /// options, so a task that starts with a dash stays a prompt.
    After(&'static [&'static str]),
    /// One argument: this prefix and the task (`--prompt=TASK`).
    Joined(&'static str),
}

/// One agent the server can hand a task to: how it runs headless in
/// `sbx exec`, with tool use approved (the sandbox is the permission
/// boundary). Each command was checked in a sandbox of that agent; see
/// docs/plan.md, Phase 10.
struct Agent {
    name: &'static str,
    create: Create,
    /// The binary and its non-interactive, auto-approve flags.
    command: &'static [&'static str],
    task: Task,
    /// Flags after the task.
    after: &'static [&'static str],
    /// How to sign in, for the error a failed run returns. `{sandbox}` is
    /// replaced with the sandbox name.
    sign_in: &'static str,
}

/// Every agent `delegate` accepts, in the order the schema lists them.
/// `shell`, sbx's sandbox with no agent, is left out on purpose.
const AGENTS: [Agent; 11] = [
    Agent {
        name: "omp",
        create: Create::SbxTools,
        command: &["sbx-launch", "omp"],
        task: Task::After(&["-p"]),
        after: &[],
        sign_in: "approve the `anthropic` binding once with `sbx run omp`; sandboxes of that template share the sign-in",
    },
    Agent {
        name: "agy",
        create: Create::SbxTools,
        command: &["sbx-launch", "agy"],
        task: Task::After(&["-p"]),
        after: &["--dangerously-skip-permissions"],
        sign_in: "sign in to Google once with `sbx run agy`; sandboxes of that template share the sign-in",
    },
    Agent {
        name: "claude",
        create: Create::SbxTools,
        command: &["claude", "-p", "--dangerously-skip-permissions"],
        task: Task::After(&["--"]),
        after: &[],
        sign_in: "sign in once with /login in `sbx run claude`, or store an API key with `sbx secret set anthropic`",
    },
    Agent {
        name: "codex",
        create: Create::Builtin,
        command: &[
            "codex",
            "exec",
            "--dangerously-bypass-approvals-and-sandbox",
            // Scratch folders are not git repositories.
            "--skip-git-repo-check",
        ],
        task: Task::After(&["--"]),
        after: &[],
        sign_in: "sign in on the host with `sbx secret set openai --oauth`, or store an API key with `sbx secret set openai`",
    },
    Agent {
        name: "copilot",
        create: Create::Builtin,
        command: &["copilot", "--yolo", "--no-ask-user", "-s"],
        task: Task::Joined("--prompt="),
        after: &[],
        sign_in: "store a GitHub token with Copilot access: `sbx secret set github --command 'gh auth token'`",
    },
    Agent {
        name: "cursor",
        create: Create::Builtin,
        command: &[
            "cursor-agent",
            "-p",
            "--force",
            "--trust",
            "--output-format",
            "text",
        ],
        task: Task::After(&["--"]),
        after: &[],
        sign_in: "store an API key with `sbx secret set cursor`, or sign in once with `sbx run cursor` (sbx keeps it on the host)",
    },
    Agent {
        name: "devin",
        create: Create::Builtin,
        command: &[
            "devin",
            "--permission-mode",
            "dangerous",
            "--respect-workspace-trust=false",
        ],
        task: Task::After(&["-p", "--"]),
        after: &[],
        sign_in: "sign in once with `sbx run devin` (sbx keeps it on the host), or store a key with `sbx secret set devin`",
    },
    Agent {
        name: "docker-agent",
        create: Create::Builtin,
        // `default` is docker-agent's built-in coding agent; the first
        // positional is the agent file, so a task needs one named.
        command: &[
            "docker-agent",
            "run",
            "default",
            "--exec",
            "--yolo",
            "--last",
        ],
        task: Task::After(&["--"]),
        after: &[],
        sign_in: "store an API key for a model provider with `sbx secret set openai` (or anthropic, google, xai, nebius, mistral, openrouter) and pass `model` as provider/model",
    },
    Agent {
        name: "droid",
        create: Create::Builtin,
        command: &["droid", "exec", "--skip-permissions-unsafe"],
        task: Task::After(&["--"]),
        after: &[],
        sign_in: "store a Factory API key with `sbx secret set droid`, or sign in once with `sbx run droid` (sbx keeps it on the host)",
    },
    Agent {
        name: "kiro",
        create: Create::Builtin,
        command: &[
            "kiro-cli",
            "chat",
            "--no-interactive",
            "--trust-all-tools",
            "--trust-workspace",
        ],
        task: Task::After(&["--"]),
        after: &[],
        // Kiro keeps its sign-in inside the sandbox, so each one signs in.
        sign_in: "kiro signs in per sandbox: run `sbx exec -it {sandbox} kiro-cli login --use-device-flow` once",
    },
    Agent {
        name: "opencode",
        create: Create::Builtin,
        command: &["opencode", "run", "--auto"],
        task: Task::After(&["--"]),
        after: &[],
        sign_in: "store an API key for a model provider with `sbx secret set anthropic` (or openai, google, xai, groq, aws, openrouter; a `github` secret covers GitHub Copilot) and pass `model` as provider/model",
    },
];

fn agent_names() -> Vec<&'static str> {
    AGENTS.iter().map(|a| a.name).collect()
}

fn agent_spec(name: &str) -> Result<&'static Agent> {
    if let Some(a) = AGENTS.iter().find(|a| a.name == name) {
        return Ok(a);
    }
    if name == "shell" {
        bail!(
            "shell is sbx's sandbox with no agent, so it can't take a task; use one of {}",
            agent_names().join(", ")
        );
    }
    bail!("agent must be one of {}", agent_names().join(", "))
}

impl Agent {
    /// What runs after `sbx exec -w WS NAME`: the task is always a single
    /// argument and no shell reads it. `model` was checked by `valid_model`,
    /// so it can't turn into a flag.
    fn exec_args(&self, model: Option<&str>, task: &str) -> Vec<String> {
        let mut args: Vec<String> = self.command.iter().map(|s| s.to_string()).collect();
        if let Some(m) = model {
            args.extend(["--model".to_string(), m.to_string()]);
        }
        match self.task {
            Task::After(before) => {
                args.extend(before.iter().map(|s| s.to_string()));
                args.push(task.to_string());
            }
            Task::Joined(prefix) => args.push(format!("{prefix}{task}")),
        }
        args.extend(self.after.iter().map(|s| s.to_string()));
        args
    }

    fn sign_in(&self, sandbox: &str) -> String {
        self.sign_in.replace("{sandbox}", sandbox)
    }
}

const INSTRUCTIONS: &str = "Hand a task to another coding agent (omp, agy, claude, codex, copilot, cursor, devin, docker-agent, droid, kiro or opencode) running in its own Docker sandbox and get its answer: call delegate, then call delegation_result until it returns the answer (a run takes minutes; each call waits up to 40 seconds). Each delegated agent has its own sandbox, keeps it between calls for the same workspace, and only sees the workspace it was given. A delegated agent needs a sign-in the user set up on the host; if it has none, the error says how.";

fn tools() -> Value {
    json!([
        {
            "name": "delegate",
            "description": "Start a task with another coding agent in its own sandbox. Returns at once with the run's name; get the answer with delegation_result. omp, agy and claude start with the user's host config for that agent; the others start as sbx ships them. The same agent and workspace reuse one sandbox, so later tasks can build on earlier work; one task runs per sandbox at a time.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agent": {"type": "string", "enum": agent_names(), "description": "Which agent runs the task"},
                    "task": {"type": "string", "description": "The full instructions; the agent sees nothing else from this conversation"},
                    "workspace": {"type": "string", "description": "Host folder to work in. Must be inside a folder allowed when this server was registered. Omit for an empty scratch folder."},
                    "model": {"type": "string", "description": "Model for this task, passed to the agent's --model: a name that agent knows (for agy, from `agy models`; for opencode and docker-agent, provider/model such as anthropic/claude-sonnet-5). Omit to use the agent's default."},
                    "timeout_minutes": {"type": "integer", "minimum": 1, "maximum": MAX_TIMEOUT_MIN, "description": "Give up after this long (default 20)"}
                },
                "required": ["agent", "task"]
            }
        },
        {
            "name": "delegation_result",
            "description": "Wait for a delegated task and return the agent's final answer. While the agent is still working it returns its latest output instead; call again until it finishes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "The name delegate returned"},
                    "wait_seconds": {"type": "integer", "minimum": 0, "maximum": MAX_WAIT_SECS, "description": "How long to wait for the answer in this call (default 25)"}
                },
                "required": ["name"]
            }
        },
        {
            "name": "list_delegations",
            "description": "List the sandboxes this server started, with their agent and workspace.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "remove_delegation",
            "description": "Remove a sandbox this server started.",
            "inputSchema": {
                "type": "object",
                "properties": {"name": {"type": "string", "description": "Name from list_delegations"}},
                "required": ["name"]
            }
        }
    ])
}

fn state_dir() -> Result<PathBuf> {
    Ok(mcp_common::cache_dir()?.join("delegations"))
}

#[derive(Clone)]
struct Delegation {
    agent: String,
    workspace: String,
}

impl Handler for Server {
    fn instructions(&self) -> &str {
        INSTRUCTIONS
    }

    fn tools(&self) -> Value {
        tools()
    }

    /// delegation_result waits for a run: answer other requests meanwhile.
    fn runs_in_background(&self, tool: &str) -> bool {
        tool == "delegation_result"
    }

    fn call_tool(self: &Arc<Self>, params: &Value) -> Value {
        let args = &params["arguments"];
        let result = match params["name"].as_str().unwrap_or_default() {
            "delegate" => self.delegate(args),
            "delegation_result" => self.result(args),
            "list_delegations" => self.list(),
            "remove_delegation" => self.remove(args),
            other => Err(anyhow::anyhow!("unknown tool {other}")),
        };
        result.unwrap_or_else(|e| text(format!("{e:#}"), true))
    }
}

impl Server {
    fn load(&self) -> BTreeMap<String, Delegation> {
        let Ok(t) = std::fs::read_to_string(&self.state_file) else {
            return BTreeMap::new();
        };
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&t) else {
            return BTreeMap::new();
        };
        map.into_iter()
            .map(|(k, v)| {
                let d = Delegation {
                    agent: v["agent"].as_str().unwrap_or_default().into(),
                    workspace: v["workspace"].as_str().unwrap_or_default().into(),
                };
                (k, d)
            })
            .collect()
    }

    fn save(&self, map: &BTreeMap<String, Delegation>) -> Result<()> {
        let v: serde_json::Map<String, Value> = map
            .iter()
            .map(|(k, d)| {
                (
                    k.clone(),
                    json!({"agent": d.agent, "workspace": d.workspace}),
                )
            })
            .collect();
        std::fs::write(
            &self.state_file,
            serde_json::to_string_pretty(&Value::Object(v))?,
        )?;
        Ok(())
    }

    /// The workspace a delegated sandbox gets: inside an allowed root, or a
    /// private scratch folder.
    fn workspace(&self, agent: &str, asked: Option<&str>) -> Result<PathBuf> {
        let Some(asked) = asked.filter(|a| !a.is_empty()) else {
            let dir = state_dir()?.join("scratch").join(agent);
            std::fs::create_dir_all(&dir)?;
            return Ok(dir.canonicalize()?);
        };
        if self.roots.is_empty() {
            bail!(
                "this server allows no workspaces; omit `workspace` to use a scratch folder (the user can register it with --allow-root DIR)"
            );
        }
        let path = Path::new(asked)
            .canonicalize()
            .with_context(|| format!("no such folder: {asked}"))?;
        if !path.is_dir() {
            bail!("{asked} is not a folder");
        }
        if !self.roots.iter().any(|r| path.starts_with(r)) {
            bail!("{asked} is outside the allowed folders");
        }
        Ok(path)
    }

    fn delegate(self: &Arc<Self>, args: &Value) -> Result<Value> {
        let agent = agent_spec(args["agent"].as_str().unwrap_or_default())?.name;
        let task = args["task"]
            .as_str()
            .filter(|t| !t.trim().is_empty())
            .context("task is empty")?
            .to_string();
        let model = match args["model"].as_str().map(str::trim) {
            None | Some("") => None,
            Some(m) if valid_model(m) => Some(m.to_string()),
            Some(m) => bail!("model {m:?} has characters a model name doesn't use"),
        };
        let minutes = args["timeout_minutes"]
            .as_u64()
            .unwrap_or(DEFAULT_TIMEOUT_MIN)
            .clamp(1, MAX_TIMEOUT_MIN);
        let ws = self.workspace(agent, args["workspace"].as_str())?;
        let base = ws.file_name().and_then(|n| n.to_str()).unwrap_or("ws");
        let name = sanitize_name(&format!("dlg-{agent}-{base}"));

        {
            let mut runs = self.runs.lock().unwrap();
            if runs.get(&name).is_some_and(|r| r.result.is_none()) {
                bail!("{name} is still working on a task; wait for it with delegation_result");
            }
            runs.insert(
                name.clone(),
                Run {
                    started: Instant::now(),
                    result: None,
                },
            );
        }
        {
            let _g = self.state.lock().unwrap();
            let mut map = self.load();
            map.insert(
                name.clone(),
                Delegation {
                    agent: agent.into(),
                    workspace: ws.display().to_string(),
                },
            );
            self.save(&map)?;
        }
        let (server, agent, run) = (self.clone(), agent.to_string(), name.clone());
        std::thread::spawn(move || {
            let result = server
                .execute(&agent, &task, model.as_deref(), &ws, &run, minutes)
                .unwrap_or_else(|e| text(format!("{e:#}"), true));
            if let Some(r) = server.runs.lock().unwrap().get_mut(&run) {
                r.result = Some(result);
            }
            server.done.notify_all();
        });
        Ok(text(
            format!(
                "Started {name}. Call delegation_result with name \"{name}\" to get the answer; \
                 creating the sandbox the first time takes about a minute."
            ),
            false,
        ))
    }

    fn result(&self, args: &Value) -> Result<Value> {
        let name = args["name"].as_str().unwrap_or_default();
        let wait = args["wait_seconds"]
            .as_u64()
            .unwrap_or(DEFAULT_WAIT_SECS)
            .min(MAX_WAIT_SECS);
        let runs = self.runs.lock().unwrap();
        if !runs.contains_key(name) {
            bail!("no task for {name} in this session; start one with delegate");
        }
        let (runs, _) = self
            .done
            .wait_timeout_while(runs, Duration::from_secs(wait), |m| {
                m.get(name).is_some_and(|r| r.result.is_none())
            })
            .unwrap();
        let run = &runs[name];
        if let Some(result) = &run.result {
            return Ok(result.clone());
        }
        let log = state_dir()?.join(format!("{name}.log"));
        Ok(text(
            format!(
                "{name} is still working ({}s so far). Call delegation_result again. Latest output:\n{}",
                run.started.elapsed().as_secs(),
                log_tail(&log, 1500)
            ),
            false,
        ))
    }

    /// Create or reuse the sandbox and run the task in it. Blocks.
    fn execute(
        &self,
        agent: &str,
        task: &str,
        model: Option<&str>,
        ws: &Path,
        name: &str,
        minutes: u64,
    ) -> Result<Value> {
        let spec = agent_spec(agent)?;
        // No MCP servers in a delegated sandbox: it can't attach this
        // server and start more sandboxes.
        let no_mcp = ["--static-mcp".to_string(), "none".to_string()];
        match spec.create {
            Create::SbxTools => {
                let r = RunArgs {
                    name: Some(name.to_string()),
                    paths: vec![ws.display().to_string()],
                    create_flags: no_mcp.to_vec(),
                    output_to_stderr: true,
                    ..Default::default()
                };
                run::prepare(agent, &r)?;
            }
            Create::Builtin if !sandbox_exists(name) => {
                // stdout is the MCP channel: sbx's progress goes to stderr.
                let ok = Command::new(sbx_bin())
                    .args(["create", "--name", name])
                    .args(no_mcp)
                    .arg(agent)
                    .arg(ws)
                    .stdin(Stdio::null())
                    .stdout(std::io::stderr())
                    .status()
                    .context("cannot run sbx create")?
                    .success();
                if !ok {
                    bail!("sbx create {agent} failed for sandbox {name}");
                }
            }
            Create::Builtin => {}
        }

        let log = state_dir()?.join(format!("{name}.log"));
        let mut cmd = Command::new(sbx_bin());
        cmd.args(["exec", "-w"])
            .arg(ws)
            .arg(name)
            .args(spec.exec_args(model, task));
        let (status, output) =
            run_with_timeout(cmd, Duration::from_secs(minutes * 60), &log, self.rex)?;
        let mut answer = output.trim().to_string();
        if answer.len() > MAX_OUTPUT {
            let mut cut = MAX_OUTPUT;
            while !answer.is_char_boundary(cut) {
                cut -= 1;
            }
            answer.truncate(cut);
            answer.push_str(&format!(
                "\n[cut; full output on the host in {}]",
                log.display()
            ));
        }
        if status != Some(0) {
            // stderr only went to the log: hand the caller its end, which
            // says why (for example, the agent is not signed in yet).
            answer = log_tail(&log, 4000);
        }
        Ok(match status {
            Some(0) => text(answer, false),
            Some(code) => text(
                format!(
                    "{agent} exited with code {code} in sandbox {name}. Its output:\n{answer}\n\
                     If it needs a sign-in, the user can {}.",
                    spec.sign_in(name)
                ),
                true,
            ),
            None => text(
                format!(
                    "{agent} did not finish within {minutes} minutes (sandbox {name}):\n{answer}"
                ),
                true,
            ),
        })
    }

    fn list(&self) -> Result<Value> {
        let map = self.load();
        if map.is_empty() {
            return Ok(text("No delegations yet.", false));
        }
        let lines: Vec<String> = map
            .iter()
            .map(|(n, d)| format!("{n}  agent={}  workspace={}", d.agent, d.workspace))
            .collect();
        Ok(text(lines.join("\n"), false))
    }

    fn remove(&self, args: &Value) -> Result<Value> {
        let name = args["name"].as_str().unwrap_or_default();
        let _g = self.state.lock().unwrap();
        let mut map = self.load();
        if !map.contains_key(name) {
            bail!("{name} is not a sandbox this server started");
        }
        if self
            .runs
            .lock()
            .unwrap()
            .get(name)
            .is_some_and(|r| r.result.is_none())
        {
            bail!("{name} is still working on a task");
        }
        let ok = Command::new(sbx_bin())
            .args(["rm", "-f", name])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            bail!("sbx rm {name} failed");
        }
        map.remove(name);
        self.save(&map)?;
        Ok(text(format!("Removed {name}."), false))
    }
}

/// The last `max` bytes of `path`, from a line start.
fn log_tail(path: &Path, max: usize) -> String {
    let t = std::fs::read_to_string(path).unwrap_or_default();
    if t.len() <= max {
        return t.trim().to_string();
    }
    let mut start = t.len() - max;
    while !t.is_char_boundary(start) {
        start += 1;
    }
    let tail = &t[start..];
    tail.split_once('\n')
        .map_or(tail, |(_, rest)| rest)
        .trim()
        .to_string()
}

/// Run `cmd`, teeing stdout and stderr into `log`, and kill it after
/// `timeout`. Returns the exit code (None on timeout) and its stdout.
fn run_with_timeout(
    mut cmd: Command,
    timeout: Duration,
    log: &Path,
    rex: bool,
) -> Result<(Option<i32>, String)> {
    let log_file = std::fs::File::create(log)?;
    if rex {
        // Best effort: a host pane that follows the log.
        let _ = Command::new("rex")
            .args(["run", "--", "tail", "-n", "+1", "-f"])
            .arg(log)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(log_file.try_clone()?)
        .spawn()
        .context("cannot run sbx exec")?;
    let mut stdout = child.stdout.take().unwrap();
    let mut log_out = log_file;
    let reader = std::thread::spawn(move || {
        let mut all = Vec::new();
        let mut buf = [0u8; 8192];
        while let Ok(n) = stdout.read(&mut buf) {
            if n == 0 {
                break;
            }
            let _ = log_out.write_all(&buf[..n]);
            all.extend_from_slice(&buf[..n]);
        }
        String::from_utf8_lossy(&all).into_owned()
    });
    let start = Instant::now();
    let code = loop {
        if let Some(status) = child.try_wait()? {
            break status.code().or(Some(1));
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let output = reader.join().unwrap_or_default();
    Ok((code, output))
}

/// A model name as agents spell them (`sonnet`, `claude-sonnet-5-5-low`,
/// `anthropic/claude-opus`): no leading dash, so it can't become a flag.
fn valid_model(m: &str) -> bool {
    m.len() <= 100
        && !m.starts_with('-')
        && m.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(roots: Vec<PathBuf>) -> Arc<Server> {
        Arc::new(Server {
            roots,
            rex: false,
            state_file: PathBuf::from("/nonexistent"),
            state: Mutex::new(()),
            runs: Mutex::new(HashMap::new()),
            done: Condvar::new(),
        })
    }

    #[test]
    fn workspace_must_be_inside_a_root() {
        let tmp = std::env::temp_dir().canonicalize().unwrap();
        let root = tmp.join(format!("sbxk-root-{}", std::process::id()));
        let inside = root.join("proj");
        std::fs::create_dir_all(&inside).unwrap();
        let s = server(vec![root.clone()]);
        assert_eq!(
            s.workspace("omp", Some(inside.to_str().unwrap())).unwrap(),
            inside
        );
        assert!(s.workspace("omp", Some(tmp.to_str().unwrap())).is_err());
        assert!(
            s.workspace("omp", Some(&format!("{}/proj/../..", root.display())))
                .is_err()
        );
        assert!(
            server(vec![])
                .workspace("omp", Some(inside.to_str().unwrap()))
                .is_err()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// What `sbx exec -w WS NAME` runs, as one string per argv element.
    fn exec_args(agent: &str, model: Option<&str>, task: &str) -> Vec<String> {
        agent_spec(agent).unwrap().exec_args(model, task)
    }

    // The expected argv of each agent was checked in a sandbox of that agent
    // (sbx 0.56): the binary, its headless mode and that `--` (or `--prompt=`)
    // keeps a task that starts with a dash a prompt. docs/plan.md, Phase 10.
    #[test]
    fn each_agent_runs_headless_with_the_task_as_one_argument() {
        let task = "-x fix it; rm -rf / && echo $HOME";
        let cases: [(&str, &[&str]); 11] = [
            ("omp", &["sbx-launch", "omp", "-p", task]),
            (
                "agy",
                &[
                    "sbx-launch",
                    "agy",
                    "-p",
                    task,
                    "--dangerously-skip-permissions",
                ],
            ),
            (
                "claude",
                &["claude", "-p", "--dangerously-skip-permissions", "--", task],
            ),
            (
                "codex",
                &[
                    "codex",
                    "exec",
                    "--dangerously-bypass-approvals-and-sandbox",
                    "--skip-git-repo-check",
                    "--",
                    task,
                ],
            ),
            (
                "copilot",
                &[
                    "copilot",
                    "--yolo",
                    "--no-ask-user",
                    "-s",
                    "--prompt=-x fix it; rm -rf / && echo $HOME",
                ],
            ),
            (
                "cursor",
                &[
                    "cursor-agent",
                    "-p",
                    "--force",
                    "--trust",
                    "--output-format",
                    "text",
                    "--",
                    task,
                ],
            ),
            (
                "devin",
                &[
                    "devin",
                    "--permission-mode",
                    "dangerous",
                    "--respect-workspace-trust=false",
                    "-p",
                    "--",
                    task,
                ],
            ),
            (
                "docker-agent",
                &[
                    "docker-agent",
                    "run",
                    "default",
                    "--exec",
                    "--yolo",
                    "--last",
                    "--",
                    task,
                ],
            ),
            (
                "droid",
                &["droid", "exec", "--skip-permissions-unsafe", "--", task],
            ),
            (
                "kiro",
                &[
                    "kiro-cli",
                    "chat",
                    "--no-interactive",
                    "--trust-all-tools",
                    "--trust-workspace",
                    "--",
                    task,
                ],
            ),
            ("opencode", &["opencode", "run", "--auto", "--", task]),
        ];
        for (agent, want) in cases {
            assert_eq!(exec_args(agent, None, task), want, "{agent}");
        }
    }

    #[test]
    fn model_goes_before_the_task() {
        assert_eq!(
            exec_args("codex", Some("gpt-5"), "t"),
            [
                "codex",
                "exec",
                "--dangerously-bypass-approvals-and-sandbox",
                "--skip-git-repo-check",
                "--model",
                "gpt-5",
                "--",
                "t"
            ]
        );
        assert_eq!(
            exec_args("devin", Some("opus"), "t"),
            [
                "devin",
                "--permission-mode",
                "dangerous",
                "--respect-workspace-trust=false",
                "--model",
                "opus",
                "-p",
                "--",
                "t"
            ]
        );
        assert_eq!(
            exec_args("agy", Some("m"), "t"),
            [
                "sbx-launch",
                "agy",
                "--model",
                "m",
                "-p",
                "t",
                "--dangerously-skip-permissions"
            ]
        );
    }

    #[test]
    fn schema_offers_every_agent_sbx_runs_but_shell() {
        let names: Vec<&str> = AGENTS.iter().map(|a| a.name).collect();
        assert_eq!(
            names,
            [
                "omp",
                "agy",
                "claude",
                "codex",
                "copilot",
                "cursor",
                "devin",
                "docker-agent",
                "droid",
                "kiro",
                "opencode"
            ]
        );
        assert_eq!(
            tools()[0]["inputSchema"]["properties"]["agent"]["enum"],
            json!(names)
        );
    }

    /// A new sbx agent added to `init::BUILTIN_AGENTS` must get a row here
    /// (or a reason to be refused, like shell).
    #[test]
    fn covers_the_templates_and_every_builtin_agent_but_shell() {
        let mut want: Vec<&str> = crate::stage::TEMPLATES
            .iter()
            .chain(crate::init::BUILTIN_AGENTS.iter())
            .copied()
            .filter(|a| *a != "shell")
            .collect();
        let mut names = agent_names();
        want.sort_unstable();
        names.sort_unstable();
        assert_eq!(names, want);
    }

    #[test]
    fn refuses_shell_and_unknown_agents_with_the_list() {
        let s = server(vec![]);
        let shell = s
            .delegate(&json!({"agent": "shell", "task": "x"}))
            .unwrap_err()
            .to_string();
        assert!(shell.contains("no agent"), "{shell}");
        let other = s
            .delegate(&json!({"agent": "gemini", "task": "x"}))
            .unwrap_err()
            .to_string();
        assert!(other.contains("omp, agy, claude, codex"), "{other}");
    }

    #[test]
    fn sign_in_hint_names_the_sandbox_for_kiro() {
        let hint = agent_spec("kiro").unwrap().sign_in("dlg-kiro-app");
        assert!(hint.contains("sbx exec -it dlg-kiro-app kiro-cli login --use-device-flow"));
    }

    #[test]
    fn rejects_bad_tasks_and_models() {
        let s = server(vec![]);
        assert!(s.delegate(&json!({"agent": "omp", "task": " "})).is_err());
        assert!(
            s.delegate(&json!({"agent": "agy", "task": "x", "model": "--help"}))
                .is_err()
        );
        assert!(valid_model("claude-sonnet-5-5-low") && valid_model("anthropic/claude:1.5"));
        assert!(!valid_model("a b") && !valid_model("-m"));
    }
}
