//! `sbx-tools mcp`: a stdio MCP server that runs on the host, registered
//! with sbx's MCP gateway (`sbx mcp add sbx-tools --command sbx-tools --args mcp`).
//! An agent in one sandbox uses it to hand a task to omp or agy in another
//! sandbox and read the answer. Design: docs/plan.md, D11.
//!
//! The tools are narrow on purpose: the caller picks the agent, the task, and
//! optionally a workspace under a root allowed when the server was
//! registered. It never names a host command, a sandbox it did not start, or
//! a path outside those roots, and host sign-ins are never handed over.

use crate::run::{self, RunArgs, sanitize_name, sbx_bin};
use crate::stage::{TEMPLATES, home};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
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
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let stdin = std::io::stdin();
    let mut workers = Vec::new();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            send(
                &out,
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}}),
            );
            continue;
        };
        let Some(id) = msg.get("id").cloned() else {
            continue;
        }; // a notification
        let method = msg["method"].as_str().unwrap_or_default().to_string();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        if method == "tools/call" && params["name"] == "delegation_result" {
            // It waits for a run: answer other requests meanwhile. Every
            // other tool returns at once, so it runs in order.
            let (server, out) = (server.clone(), out.clone());
            workers.push(std::thread::spawn(move || {
                let reply = server.call_tool(&params);
                send(&out, json!({"jsonrpc":"2.0","id":id,"result":reply}));
            }));
            continue;
        }
        if method == "tools/call" {
            let reply = server.call_tool(&params);
            send(&out, json!({"jsonrpc":"2.0","id":id,"result":reply}));
            continue;
        }
        let reply = match method.as_str() {
            "initialize" => Ok(initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            _ => Err((-32601, format!("unknown method {method}"))),
        };
        send(
            &out,
            match reply {
                Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                Err((code, message)) => {
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
                }
            },
        );
    }
    for w in workers {
        let _ = w.join();
    }
    Ok(())
}

fn send(out: &Mutex<std::io::Stdout>, msg: Value) {
    let mut o = out.lock().unwrap();
    let _ = writeln!(o, "{msg}");
    let _ = o.flush();
}

fn initialize(params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or_default();
    let version = if PROTOCOL_VERSIONS.contains(&asked) {
        asked
    } else {
        PROTOCOL_VERSIONS[0]
    };
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": "sbx-tools", "version": env!("CARGO_PKG_VERSION")},
        "instructions": "Hand a task to omp or agy running in its own Docker sandbox and get its answer: call delegate, then call delegation_result until it returns the answer (a run takes minutes; each call waits up to 40 seconds). Each delegated agent has its own sandbox, keeps it between calls for the same workspace, and only sees the workspace it was given."
    })
}

fn tools() -> Value {
    json!([
        {
            "name": "delegate",
            "description": "Start a task with another coding agent (omp or agy) in its own sandbox. Returns at once with the run's name; get the answer with delegation_result. The agent starts with the user's host config for that agent. The same agent and workspace reuse one sandbox, so later tasks can build on earlier work; one task runs per sandbox at a time.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agent": {"type": "string", "enum": TEMPLATES, "description": "Which agent runs the task"},
                    "task": {"type": "string", "description": "The full instructions; the agent sees nothing else from this conversation"},
                    "workspace": {"type": "string", "description": "Host folder to work in. Must be inside a folder allowed when this server was registered. Omit for an empty scratch folder."},
                    "model": {"type": "string", "description": "Model for this task, passed to the agent's --model (for agy, its `agy models` names). Omit to use the agent's default."},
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

fn text(t: impl Into<String>, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": t.into()}], "isError": is_error})
}

fn state_dir() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => home()?.join(".cache"),
    };
    Ok(base.join("sbx-tools").join("delegations"))
}

#[derive(Clone)]
struct Delegation {
    agent: String,
    workspace: String,
}

impl Server {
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
        let agent = args["agent"].as_str().unwrap_or_default();
        if !TEMPLATES.contains(&agent) {
            bail!("agent must be one of {TEMPLATES:?}");
        }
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
        let r = RunArgs {
            name: Some(name.to_string()),
            paths: vec![ws.display().to_string()],
            // No MCP servers in a delegated sandbox: it can't attach this
            // server and start more sandboxes.
            create_flags: vec!["--static-mcp".into(), "none".into()],
            output_to_stderr: true,
            ..Default::default()
        };
        run::prepare(agent, &r)?;

        let log = state_dir()?.join(format!("{name}.log"));
        let mut cmd = Command::new(sbx_bin());
        cmd.args(["exec", "-w"])
            .arg(ws)
            .arg(name)
            .args(["sbx-launch", agent]);
        if let Some(m) = model {
            cmd.args(["--model", m]);
        }
        cmd.args(["-p", task]);
        if agent == "agy" {
            // The sandbox is the permission boundary.
            cmd.arg("--dangerously-skip-permissions");
        }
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
                     If it needs a sign-in, the user can sign in once with `sbx run {agent}`; \
                     sandboxes of that template share the sign-in."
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

    #[test]
    fn rejects_unknown_agents_and_empty_tasks() {
        let s = server(vec![]);
        assert!(
            s.delegate(&json!({"agent": "claude", "task": "x"}))
                .is_err()
        );
        assert!(s.delegate(&json!({"agent": "omp", "task": " "})).is_err());
        assert!(
            s.delegate(&json!({"agent": "agy", "task": "x", "model": "--help"}))
                .is_err()
        );
        assert!(valid_model("claude-sonnet-5-5-low") && valid_model("anthropic/claude:1.5"));
        assert!(!valid_model("a b") && !valid_model("-m"));
    }

    #[test]
    fn negotiates_protocol_version() {
        assert_eq!(
            initialize(&json!({"protocolVersion": "2025-03-26"}))["protocolVersion"],
            "2025-03-26"
        );
        assert_eq!(
            initialize(&json!({"protocolVersion": "1999-01-01"}))["protocolVersion"],
            PROTOCOL_VERSIONS[0]
        );
    }
}
