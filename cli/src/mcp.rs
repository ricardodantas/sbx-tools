//! `sbx-tools mcp`: a stdio MCP server that runs on the host, registered
//! with sbx's MCP gateway (`sbx mcp add sbx-tools --command sbx-tools --args mcp`).
//! An agent in one sandbox uses it to hand a task to another coding agent
//! (omp, agy or one of sbx's built-in agents) in another sandbox and read the
//! answer. Design: docs/plan.md, D11 and Phase 10.
//!
//! The tools are narrow on purpose: the caller picks the agent, the task, and
//! optionally a workspace under a root allowed when the server was
//! registered. It never names a host command, a sandbox it did not start
//! (other than one the user allowed with `--allow-sandbox`), or a path
//! outside those roots, and host sign-ins are never handed over.

use crate::acp;
use crate::asks;
use crate::chat;
use crate::mcp_common::{self, Handler, Reply, text};
use crate::run::{self, RunArgs, sandbox_exists, sanitize_name, sbx_bin};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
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
/// How long `delegate` waits for the answer before it returns the run's
/// name (DL5): a short question comes back in one call.
const DEFAULT_DELEGATE_WAIT_SECS: u64 = 30;
/// Most delegated tasks running at once on this host, across every server
/// process (each sandbox has its own: plan DL4).
const MAX_RUNNING: usize = 4;
/// Most delegated sandboxes on this host; `remove_delegation` frees one.
const MAX_SANDBOXES: usize = 12;

/// An exclusive `flock` on the delegation state's lock file, held while a
/// server reads and writes the shared state files; released when dropped.
/// Every server process of this user takes it, so limits hold host-wide.
struct HostLock {
    _file: std::fs::File,
}

impl HostLock {
    fn take(state_file: &Path) -> Result<HostLock> {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::io::AsRawFd;
        let path = state_file.with_file_name("state.lock");
        let f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        // SAFETY: flock on a file descriptor this function owns.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } != 0 {
            bail!(
                "cannot lock {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            );
        }
        Ok(HostLock { _file: f })
    }
}

/// Whether process `pid` still runs (a server that died leaves its entries
/// in `running.json`; they don't count).
fn alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists.
    let found = unsafe { libc::kill(pid, 0) } == 0;
    found || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// `running.json` beside the state file: the delegated tasks running on
/// this host, as sandbox name and the pid of the server running it. Read
/// and written under `HostLock`; entries of dead servers are dropped.
fn load_running(state_file: &Path) -> BTreeMap<String, u32> {
    let path = state_file.with_file_name("running.json");
    let Ok(t) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&t) else {
        return BTreeMap::new();
    };
    map.into_iter()
        .filter_map(|(k, v)| Some((k, u32::try_from(v["pid"].as_u64()?).ok()?)))
        .filter(|(_, pid)| alive(*pid))
        .collect()
}

fn save_running(state_file: &Path, running: &BTreeMap<String, u32>) -> Result<()> {
    let v: serde_json::Map<String, Value> = running
        .iter()
        .map(|(k, pid)| (k.clone(), json!({"pid": pid})))
        .collect();
    std::fs::write(
        state_file.with_file_name("running.json"),
        serde_json::to_string_pretty(&Value::Object(v))?,
    )?;
    Ok(())
}

pub struct Options {
    /// Host folders a delegated sandbox may use as its workspace.
    pub allow_roots: Vec<PathBuf>,
    /// Sandboxes the user made that `delegate` may run a task in.
    pub allow_sandboxes: Vec<String>,
    /// Show each delegated run in a Rex pane, a tab in the `sbx-tools` Rex
    /// session: in Rex for Mac, or on a host that only runs the Rex server
    /// (Linux), in a Rex app connected to it. Best effort: when no pane
    /// opens, the run's log gets a `rex:` line that says why.
    pub rex: bool,
    /// The sandbox this server serves (`--caller`, written by `sbx-tools
    /// run` into that sandbox's own registration). Its read-write
    /// workspaces become allowed roots and its primary workspace the
    /// default for `delegate`.
    pub caller: Option<String>,
}

/// What `--caller` adds, read from `sbx ls --json` once: the caller's
/// read-write workspaces as roots, and the first of them.
#[derive(Debug, Default)]
struct CallerRoots {
    roots: Vec<PathBuf>,
    spellings: Vec<PathBuf>,
    primary: Option<PathBuf>,
}

/// How long the server waits for `sbx ls` to list its caller. sbx starts
/// the server as it creates the sandbox, so the first look may be early.
const CALLER_WAIT: Duration = Duration::from_secs(10);

struct Server {
    /// The allowed roots, canonical.
    roots: Vec<PathBuf>,
    /// The roots as registered and as resolved, for the lexical check a
    /// requested workspace passes before anything on the host is looked at.
    spellings: Vec<PathBuf>,
    /// The user's own sandboxes allowed with `--allow-sandbox`. They never
    /// enter the state file: this server didn't make them and never removes
    /// them.
    sandboxes: Vec<String>,
    rex: bool,
    /// The `instructions` of the initialize reply, for this server's flags.
    instructions: String,
    /// `--caller`: the sandbox this server serves, and its workspaces once
    /// read.
    caller: Option<String>,
    caller_roots: OnceLock<CallerRoots>,
    caller_gone: AtomicBool,
    state_file: PathBuf,
    state: Mutex<()>,
    runs: Mutex<HashMap<String, Run>>,
    done: Condvar,
    /// The `sbx exec` of each running task, killed when the server exits.
    children: Mutex<HashMap<String, Arc<Mutex<Child>>>>,
    /// ACP sessions kept open after a turn, for a follow-up (DL17).
    sessions: Mutex<HashMap<String, Kept>>,
    /// What a follow-up of each finished ACP run needs.
    follows: Mutex<HashMap<String, Follow>>,
    kept_gen: std::sync::atomic::AtomicU64,
}

/// How long an ACP session stays open after a turn (DL17).
const KEEP_SESSION: Duration = Duration::from_secs(600);

/// An ACP connection kept after a turn, and its `sbx exec`.
struct Kept {
    conn: acp::Conn,
    child: Arc<Mutex<Child>>,
    generation: u64,
}

/// A finished ACP run that a `delegate` with `follow_up` can continue.
#[derive(Clone)]
struct Follow {
    agent: &'static str,
    target: Target,
    session: String,
    /// The agent can `session/load` the session once its process ended.
    load: bool,
    user_agent: Option<&'static str>,
}

/// A delegation this server process started: `result` is None while the
/// agent runs.
struct Run {
    started: Instant,
    result: Option<Value>,
    /// For a run in one of the user's own sandboxes: the agent it runs.
    user_agent: Option<&'static str>,
    /// A line added to the end of the answer (DL10: how to follow the next
    /// question in a chat).
    hint: Option<String>,
}

/// The chat a question goes to: open already, or to open for the user in a
/// Rex tab (DL11).
enum ChatTarget {
    Open(chat::Chat),
    Opening {
        /// The sandbox `sbx-tools run AGENT WORKSPACE` makes or attaches to.
        name: String,
        agent: &'static str,
        workspace: PathBuf,
    },
}

/// `delegate`'s `mode` (DL10).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// An open chat the caller may ask, else a sandbox of the agent's own.
    Auto,
    /// Only an open chat; refused when there is none.
    Chat,
    /// Never a chat.
    Headless,
}

fn mode_of(args: &Value) -> Result<Mode> {
    match args["mode"].as_str().unwrap_or_default() {
        "" | "auto" => Ok(Mode::Auto),
        "chat" => Ok(Mode::Chat),
        "headless" => Ok(Mode::Headless),
        m => bail!("mode must be auto, chat or headless, not {m:?}"),
    }
}

/// Whether the caller may ask the open chat `c` (DL8): a chat with its own
/// delegation server (so it can answer), other than the caller, on the
/// caller's own project or allowed with `--ask` / `--allow-sandbox`.
fn may_ask(
    c: &chat::Chat,
    caller: Option<&str>,
    primary: Option<&Path>,
    allowed: &[String],
) -> bool {
    let same_project = || {
        let (Some(ws), Some(p)) = (c.workspace.as_deref(), primary) else {
            return false;
        };
        let ws = Path::new(ws);
        ws.canonicalize().unwrap_or_else(|_| ws.to_path_buf()) == p
    };
    c.answers
        && caller != Some(c.sandbox.as_str())
        && (allowed.contains(&c.sandbox) || same_project())
}

/// The open chat a `delegate` goes to: of `sandbox` when one is named,
/// else the first of `agent`'s that the caller may ask.
fn pick_chat<'a>(
    chats: &'a [chat::Chat],
    agent: Option<&str>,
    sandbox: Option<&str>,
    caller: Option<&str>,
    primary: Option<&Path>,
    allowed: &[String],
) -> Option<&'a chat::Chat> {
    chats.iter().find(|c| {
        sandbox.is_none_or(|s| c.sandbox == s)
            && agent.is_none_or(|a| c.agent == a)
            && may_ask(c, caller, primary, allowed)
    })
}

/// The message the relay types into a chat (DL14), worded as P8 found
/// agents follow it.
fn framed(from: &str, id: &str, task: &str) -> String {
    format!(
        "[sbx-tools] {from} asks (id {id}):\n{task}\n\nWhen you have the answer, call the answer_delegation tool \
         with id \"{id}\" and your full answer as answer. The asking agent only sees what you send with that tool."
    )
}

/// `text` cut to `MAX_OUTPUT` characters, keeping the start (an answer
/// someone wrote reads from the top).
fn cap_answer(text: &str) -> String {
    match text.char_indices().nth(MAX_OUTPUT) {
        None => text.to_string(),
        Some((i, _)) => format!("{}\n[cut at {MAX_OUTPUT} characters]", &text[..i]),
    }
}

/// `note` added as a last paragraph of a tool result's text.
fn append_note(result: &mut Value, note: &str) {
    if let Some(t) = result["content"][0]["text"].as_str() {
        result["content"][0]["text"] = Value::String(format!("{t}\n\n{note}"));
    }
}

pub fn serve(opts: Options) -> Result<()> {
    let dir = state_dir()?;
    std::fs::create_dir_all(&dir)?;
    let mut server = Server::new(&opts.allow_roots)?;
    server.sandboxes = allowed_sandbox_names(&opts.allow_sandboxes)?;
    server.rex = opts.rex;
    server.state_file = dir.join("delegations.json");
    if let Some(caller) = opts.caller {
        server.caller = Some(caller_name(&caller)?);
    }
    server.instructions = instructions(server.caller.as_deref());
    let server = Arc::new(server);
    if server.caller.is_some() {
        // Read the caller's workspaces now, beside the protocol, so the
        // first tool call doesn't wait for sbx.
        let warm = server.clone();
        std::thread::spawn(move || drop(warm.caller_roots()));
    }
    let served = mcp_common::serve(server.clone());
    server.kill_children();
    served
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
    /// Its ACP command (docs/delegation-plan.md, DL17): what runs after
    /// `sbx exec -i -w WS NAME`, speaking JSON-RPC on stdin and stdout.
    acp: &'static [&'static str],
    /// The ACP command was checked end to end with a signed-in agent (P10,
    /// Phase 4.6): runs use it. Until then the headless command runs.
    acp_checked: bool,
    /// A chat of this agent opened with `sbx-tools run` runs the terminal
    /// relay, and takes questions from other agents (DL6, P6, P8): checked
    /// with a signed-in agent. The others start as before.
    chat: bool,
    /// The template whose sandboxes carry the ACP command, when sbx's own
    /// image of this agent doesn't (claude and codex, DL19).
    template: Option<&'static str>,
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
        acp: &["sbx-launch", "omp", "acp"],
        acp_checked: true,
        chat: true,
        template: None,
        command: &["sbx-launch", "omp"],
        task: Task::After(&["-p"]),
        after: &[],
        sign_in: "approve the `anthropic` binding once with `sbx run omp`; sandboxes of that template share the sign-in",
    },
    Agent {
        name: "agy",
        acp: &["sbx-launch", "agy", "acp"],
        acp_checked: true,
        chat: true,
        template: None,
        command: &["sbx-launch", "agy"],
        task: Task::After(&["-p"]),
        after: &["--dangerously-skip-permissions"],
        sign_in: "sign in to Google once with `sbx run agy`; sandboxes of that template share the sign-in",
    },
    Agent {
        name: "claude",
        acp: &["claude-agent-acp"],
        acp_checked: true,
        chat: true,
        template: Some("claude-acp"),
        command: &["claude", "-p", "--dangerously-skip-permissions"],
        task: Task::After(&["--"]),
        after: &[],
        sign_in: "sign in once with /login in `sbx run claude`, or store an API key with `sbx secret set anthropic`",
    },
    Agent {
        name: "codex",
        acp: &["codex-acp"],
        acp_checked: true,
        chat: true,
        template: Some("codex-acp"),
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
        acp: &["copilot", "--acp", "--stdio"],
        acp_checked: true,
        chat: true,
        template: None,
        command: &["copilot", "--yolo", "--no-ask-user", "-s"],
        task: Task::Joined("--prompt="),
        after: &[],
        sign_in: "store a GitHub token with Copilot access: `sbx secret set github --command 'gh auth token'`",
    },
    Agent {
        name: "cursor",
        acp: &["cursor-agent", "acp"],
        acp_checked: false,
        chat: false,
        template: None,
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
        acp: &["devin", "acp"],
        acp_checked: false,
        chat: false,
        template: None,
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
        acp: &["docker-agent", "serve", "acp"],
        acp_checked: false,
        chat: false,
        template: None,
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
        acp: &["droid", "exec", "--output-format", "acp"],
        acp_checked: false,
        chat: false,
        template: None,
        command: &["droid", "exec", "--skip-permissions-unsafe"],
        task: Task::After(&["--"]),
        after: &[],
        sign_in: "store a Factory API key with `sbx secret set droid`, or sign in once with `sbx run droid` (sbx keeps it on the host)",
    },
    Agent {
        name: "kiro",
        acp: &["kiro-cli", "acp", "--trust-all-tools"],
        acp_checked: false,
        chat: false,
        template: None,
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
        acp: &["opencode", "acp"],
        acp_checked: false,
        chat: false,
        template: None,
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

    /// The template (or sbx agent) a sandbox the server makes for this
    /// agent starts from.
    fn template(&self) -> &'static str {
        self.template.unwrap_or(self.name)
    }

    /// Whether a sandbox whose `sbx ls` agent column is `column` has this
    /// agent's ACP command: any sandbox of the agent, except that claude
    /// and codex need their template (sbx's own images have no adapter).
    fn carries_acp(&self, column: &str) -> bool {
        let Some(t) = self.template else {
            return true;
        };
        let image = column.rsplit('/').next().unwrap_or_default();
        column == t || image.split(['@', ':']).next() == Some(t)
    }
}

/// The names given with `--allow-sandbox`, checked when the server starts:
/// each must look like a sandbox name (so it can't become an `sbx` flag),
/// and none may start with `dlg-`, the names of the sandboxes this server
/// makes itself, so a user sandbox can never be taken for one of those.
pub fn allowed_sandbox_names(names: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        let looks_right = n.len() <= 63
            && n.starts_with(|c: char| c.is_ascii_alphanumeric())
            && n.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        if !looks_right {
            bail!("--allow-sandbox {n:?} is not a sandbox name");
        }
        if n.to_ascii_lowercase().starts_with("dlg-") {
            bail!(
                "--allow-sandbox {n}: names starting with dlg- are the sandboxes this server creates itself"
            );
        }
        if !out.contains(n) {
            out.push(n.clone());
        }
    }
    Ok(out)
}

/// The `--caller` name: a sandbox name, so it can't become an `sbx` flag.
fn caller_name(name: &str) -> Result<String> {
    let looks_right = name.len() <= 63
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !looks_right {
        bail!("--caller {name:?} is not a sandbox name");
    }
    Ok(name.to_string())
}

/// The host folders of a sandbox's read-write workspaces, the primary
/// first. Read-only mounts (`:ro`: the staging folders, a reference
/// checkout) never become roots; a `HOST:TARGET` mount counts as HOST.
fn writable_workspaces(info: &SandboxInfo) -> Vec<String> {
    info.workspaces
        .iter()
        .filter(|w| !w.ends_with(":ro"))
        .filter_map(|w| workspace_mount(w).map(|(host, _)| host.to_string()))
        .collect()
}

/// What `sbx ls --json` says about one sandbox.
#[derive(Debug, PartialEq)]
struct SandboxInfo {
    /// The AGENT column: the agent's name (`omp`, `claude`).
    agent: String,
    /// Its workspaces, the primary first: `HOST` (mounted at the same path)
    /// or `HOST:TARGET`, either one perhaps followed by `:ro`.
    workspaces: Vec<String>,
}

/// The entry for sandbox `name` in `sbx ls --json` output (a list, or an
/// object holding one under `sandboxes`); None when there is none.
fn find_sandbox(listing: &Value, name: &str) -> Option<SandboxInfo> {
    let list = listing
        .as_array()
        .or_else(|| listing["sandboxes"].as_array())?;
    let entry = list.iter().find(|s| s["name"].as_str() == Some(name))?;
    Some(SandboxInfo {
        agent: entry["agent"].as_str().unwrap_or_default().to_string(),
        workspaces: entry["workspaces"]
            .as_array()
            .map(|w| {
                w.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// Ask sbx about sandbox `name`: `sbx ls --json`, which only reads.
fn sandbox_info(name: &str) -> Result<Option<SandboxInfo>> {
    let out = Command::new(sbx_bin())
        .args(["ls", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .context("cannot run sbx ls")?;
    if !out.status.success() {
        bail!("sbx ls failed, so sandbox {name} can't be checked");
    }
    let listing: Value =
        serde_json::from_slice(&out.stdout).context("cannot read the output of sbx ls --json")?;
    Ok(find_sandbox(&listing, name))
}

/// The `AGENTS` row for what sbx shows in a sandbox's agent column. sbx
/// shows a template's agent name (`omp`, `agy`); an image reference such as
/// `ghcr.io/ricardodantas/sbx-tools/omp:1` is read as the template it names.
fn agent_of_sandbox(sandbox: &str, column: &str) -> Result<&'static Agent> {
    if let Some(a) = AGENTS.iter().find(|a| a.name == acp_agent(column)) {
        return Ok(a);
    }
    if column == "shell" {
        bail!("sandbox {sandbox} is sbx's shell sandbox with no agent, so it can't take a task");
    }
    let image = column.rsplit('/').next().unwrap_or_default();
    let base = image.split(['@', ':']).next().unwrap_or_default();
    // The agents whose sandbox can run a kit image of that name: the
    // templates, and claude. Any agent honours `SBX_<NAME>_KIT`, but only
    // these were tested with a kit image here (plan phase 15.6).
    if column.contains('/')
        && ["omp", "agy", "claude", "claude-acp", "codex-acp"].contains(&base)
        && let Some(a) = AGENTS.iter().find(|a| a.name == acp_agent(base))
    {
        return Ok(a);
    }
    bail!(
        "sandbox {sandbox} runs {column:?}, which delegate can't hand a task to; it runs {}",
        agent_names().join(", ")
    )
}

/// The agent whose chat `sbx-tools run TEMPLATE` opens, when that agent's
/// chat takes questions (its row's `chat`).
pub fn chat_agent(template: &str) -> Option<&'static str> {
    AGENTS
        .iter()
        .find(|a| a.name == acp_agent(template) && a.chat)
        .map(|a| a.name)
}

/// The primary read-write workspace of sandbox `name`, from `sbx ls`.
pub fn primary_workspace(name: &str) -> Option<String> {
    let info = sandbox_info(name).ok().flatten()?;
    writable_workspaces(&info).into_iter().next()
}

/// The agent an ACP template carries (`claude-acp` is claude); any other
/// name as it is.
fn acp_agent(name: &str) -> &str {
    match name {
        "claude-acp" => "claude",
        "codex-acp" => "codex",
        other => other,
    }
}

/// One `workspaces` entry as (host path, path in the sandbox). None when it
/// can't be read without guessing (a path holding `:`).
fn workspace_mount(entry: &str) -> Option<(&str, &str)> {
    let entry = entry
        .strip_suffix(":ro")
        .or_else(|| entry.strip_suffix(":rw"))
        .unwrap_or(entry);
    let mut parts = entry.split(':');
    let (host, target) = match (parts.next(), parts.next(), parts.next()) {
        (Some(h), None, None) => (h, h),
        (Some(h), Some(t), None) => (h, t),
        _ => return None,
    };
    (host.starts_with('/') && target.starts_with('/')).then_some((host, target))
}

/// Where in sandbox `info` the host folder `ws` (canonical) is: inside a
/// workspace mounted at the same path as on the host. Config and kit
/// mounts go elsewhere, so they never count.
fn mounted_at(info: &SandboxInfo, ws: &Path) -> Option<String> {
    info.workspaces.iter().find_map(|w| {
        let (host, target) = workspace_mount(w)?;
        if host != target {
            return None;
        }
        // sbx mounts the path as it was given: resolve it to compare, then
        // name the folder the way the sandbox sees it.
        let real = Path::new(host).canonicalize().ok()?;
        let rest = ws.strip_prefix(&real).ok()?;
        Some(Path::new(target).join(rest).display().to_string())
    })
}

/// The phrases that mean "use delegate" (DL5), for the instructions and the
/// tool description.
const TRIGGERS: &str = "\"ask codex to review this\", \"get a second opinion from claude\", \"have copilot check ...\", \"let omp do ...\"";

/// Where a task runs when the caller names no workspace, as the
/// instructions and the `workspace` description put it.
fn default_workspace(caller: Option<&str>) -> String {
    match caller {
        Some(c) => format!(
            "Without `workspace` the agent works in your own project folder (the workspace of sandbox {c}), \
             so it sees the files you see; \"scratch\" gives it an empty folder instead."
        ),
        None => "Without `workspace` the agent works in an empty scratch folder.".to_string(),
    }
}

/// The initialize reply's `instructions`.
fn instructions(caller: Option<&str>) -> String {
    format!(
        "Hand a task to another coding agent (omp, agy, claude, codex, copilot, cursor, devin, docker-agent, \
         droid, kiro or opencode) running in its own Docker sandbox and get its answer. Use it when the user \
         asks for another agent, for example {TRIGGERS}. Call delegate: it waits up to 30 seconds and returns \
         the answer when the agent is done by then; otherwise it returns the run's name, and you call \
         delegation_result until it returns the answer (a run can take minutes; each call waits up to 40 \
         seconds). {} By default each delegated agent gets a new sandbox of its own (dlg-AGENT-FOLDER) with \
         the user's host skills, subagents and MCP servers for that agent, keeps it between calls for the same \
         folder, and only sees that folder. A delegated agent needs a sign-in the user set up on the host; if it \
         has none, the error says how. If the user allowed one of their own sandboxes when registering this \
         server (--allow-sandbox NAME; list_delegations shows them), pass its name as `sandbox` to run the task \
         there instead. Such a task runs with that sandbox's own agent, config, sign-ins and MCP servers, so it \
         can reach any MCP server loaded there, such as 1Password or this server itself (a loop). Name a \
         sandbox only when the user asked for it, and never the sandbox you are running in. When the user has \
         a chat of the agent open on the same project (`sbx run AGENT` in another terminal), the question goes \
         into that chat instead, where the user sees it, and that agent answers with answer_delegation; mode \
         \"headless\" skips open chats, mode \"chat\" refuses when none is open.{}",
        default_workspace(caller),
        if caller.is_some() {
            " When a message in your own chat starts with \"[sbx-tools] NAME asks (id ID):\", another agent is \
             asking you: do what it asks, then send your full answer with answer_delegation (that id and your \
             answer); the asking agent sees nothing else."
        } else {
            ""
        }
    )
}

/// The `sandbox` argument's description: which sandboxes this server allows.
fn sandbox_help(allowed: &[String]) -> String {
    let which = if allowed.is_empty() {
        "This server allows none; the user can allow one by registering it with --allow-sandbox NAME.".to_string()
    } else {
        format!("Allowed: {}.", allowed.join(", "))
    };
    format!(
        "Name of one of the user's own sandboxes to run the task in, instead of a new dlg- sandbox. \
         Only sandboxes allowed with --allow-sandbox. The task runs with that sandbox's agent, config, \
         sign-ins and MCP servers, in its own workspace unless `workspace` names a folder mounted in it. {which}"
    )
}

fn tools(allowed: &[String], caller: Option<&str>) -> Value {
    let workspace = match caller {
        Some(_) => format!(
            "{} Or an absolute host folder without ':', inside your project folder or another folder this server \
             allows (with `sandbox`, also mounted in that sandbox at the same path). With `sandbox`, omit it for \
             that sandbox's own workspace.",
            default_workspace(caller)
        ),
        None => "Absolute host folder to work in, without ':'. Must be inside a folder allowed when this server \
                 was registered (with `sandbox`, also mounted in that sandbox at the same path). Omit (or give \
                 \"scratch\") for an empty scratch folder, or with `sandbox` for that sandbox's own workspace."
            .to_string(),
    };
    let mut tools = json!([
        {
            "name": "delegate",
            "description": format!("Hand a task to another coding agent, for example when the user says {TRIGGERS}. Waits up to `wait_seconds` (default 30) and returns the agent's answer if it is done by then; otherwise returns the run's name: get the answer with delegation_result. By default the agent runs in a new sandbox of its own, dlg-AGENT-FOLDER: each starts with the user's host skills, subagents and MCP servers for that agent, never this server. The same agent and folder reuse one sandbox, so later tasks can build on earlier work; one task runs per sandbox at a time. This host runs at most 4 tasks at once and keeps at most 12 sandboxes (remove_delegation frees one). With `sandbox`, the task runs in one of the user's own sandboxes instead (only those allowed with --allow-sandbox), with that sandbox's own agent, config, sign-ins and MCP servers: it can reach every MCP server loaded there, such as 1Password or this server itself (a loop). Never name the sandbox you are running in."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "agent": {"type": "string", "enum": agent_names(), "description": "Which agent runs the task. Needed unless `sandbox` is given; with `sandbox`, omit it or give that sandbox's agent."},
                    "task": {"type": "string", "description": "The full instructions; the agent sees nothing else from this conversation"},
                    "sandbox": {"type": "string", "description": sandbox_help(allowed)},
                    "workspace": {"type": "string", "description": workspace},
                    "model": {"type": "string", "description": "Model for this task: a name that agent knows (for agy, from `agy models`; for opencode and docker-agent, provider/model such as anthropic/claude-sonnet-5). Over ACP it sets the session's model; headless, the agent's --model. Omit to use the agent's default."},
                    "timeout_minutes": {"type": "integer", "minimum": 1, "maximum": MAX_TIMEOUT_MIN, "description": "Give up after this long (default 20)"},
                    "wait_seconds": {"type": "integer", "minimum": 0, "maximum": MAX_WAIT_SECS, "description": "How long this call waits for the answer before it returns the run's name (default 30)"},
                    "follow_up": {"type": "string", "description": "The name of a finished run (as delegate returned it) to send this task to as the next turn of the same agent session, so the agent keeps what it learned. Agent, sandbox and workspace come from that run; leave them out. The session stays open 10 minutes after a turn (longer for agents that can load a session again)."},
                    "mode": {"type": "string", "enum": ["auto", "chat", "headless"], "description": "auto (default): if the user has a chat of that agent open on this project (or one allowed with --ask), ask it there, where the user sees it; else run the agent in a sandbox of its own. chat: only an open chat. headless: never a chat. An open chat works in its own folder with its own model, so with `model`, or a `workspace` other than \"scratch\" or the chat's own folder, auto skips it."}
                },
                "required": ["task"]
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
            "description": "List the delegated sandboxes for folders this server allows, with their agent and workspace, and the user's own sandboxes it may run tasks in (--allow-sandbox).",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "remove_delegation",
            "description": "Remove a delegated sandbox this server created for a folder it allows. Never removes the user's own sandboxes.",
            "inputSchema": {
                "type": "object",
                "properties": {"name": {"type": "string", "description": "Name from list_delegations"}},
                "required": ["name"]
            }
        }
    ]);
    // A chat's own server: questions typed into the chat come back here.
    if caller.is_some()
        && let Some(list) = tools.as_array_mut()
    {
        list.push(json!({
            "name": "answer_delegation",
            "description": "Send your answer to a question another agent typed into this chat. Such a message starts with \"[sbx-tools] NAME asks (id ID):\". Call it once, when you are done, with that id and your full answer: the asking agent sees only what you send here.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "The id from the question's first line"},
                    "answer": {"type": "string", "description": "Your full answer"}
                },
                "required": ["id", "answer"]
            }
        }));
    }
    tools
}

/// The `workspace` value that asks for the agent's empty scratch folder.
const SCRATCH: &str = "scratch";

/// A run `delegate` started: its name, and the reply that says so.
struct Started {
    name: String,
    message: Value,
}

/// `delegate`'s `wait_seconds`, within the gateway's limit.
fn delegate_wait(args: &Value) -> u64 {
    args["wait_seconds"]
        .as_u64()
        .unwrap_or(DEFAULT_DELEGATE_WAIT_SECS)
        .min(MAX_WAIT_SECS)
}

fn state_dir() -> Result<PathBuf> {
    Ok(mcp_common::cache_dir()?.join("delegations"))
}

#[derive(Clone)]
struct Delegation {
    agent: String,
    workspace: String,
}

/// The scratch folders' parent: each agent gets `scratch/<agent>`.
fn scratch_root() -> Result<PathBuf> {
    let dir = state_dir()?.join("scratch");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.canonicalize()?)
}

/// `path` with `.` and `..` resolved by name only, without looking at the
/// file system; None for a relative path.
fn lexical(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::RootDir | Component::Prefix(_) => out.push(c),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
        }
    }
    Some(out)
}

impl Handler for Server {
    fn instructions(&self) -> &str {
        &self.instructions
    }

    fn tools(&self) -> Value {
        tools(&self.sandboxes, self.caller.as_deref())
    }

    /// delegation_result waits for a run: answer other requests meanwhile.
    fn runs_in_background(&self, tool: &str) -> bool {
        tool == "delegation_result"
    }

    /// delegate starts its run in order with the other requests, then waits
    /// for the answer off the main loop.
    fn call_tool_staged(self: &Arc<Self>, params: &Value) -> Reply {
        if params["name"].as_str() != Some("delegate") {
            return Reply::Now(self.call_tool(params));
        }
        let args = &params["arguments"];
        match self.start_delegate(args) {
            Err(e) => Reply::Now(text(format!("{e:#}"), true)),
            Ok(started) => match delegate_wait(args) {
                0 => Reply::Now(started.message),
                wait => {
                    let server = self.clone();
                    Reply::Later(Box::new(move || server.finish_delegate(started, wait)))
                }
            },
        }
    }

    fn call_tool(self: &Arc<Self>, params: &Value) -> Value {
        let args = &params["arguments"];
        let result = match params["name"].as_str().unwrap_or_default() {
            "delegate" => self.delegate(args),
            "delegation_result" => self.result(args),
            "list_delegations" => self.list(),
            "remove_delegation" => self.remove(args),
            "answer_delegation" if self.caller.is_some() => self.answer(args),
            other => Err(anyhow::anyhow!("unknown tool {other}")),
        };
        result.unwrap_or_else(|e| text(format!("{e:#}"), true))
    }
}

impl Server {
    fn new(allow_roots: &[PathBuf]) -> Result<Server> {
        let cwd = std::env::current_dir()?;
        let (mut roots, mut spellings) = (Vec::new(), Vec::new());
        for r in allow_roots {
            let real = r
                .canonicalize()
                .with_context(|| format!("no such folder: {}", r.display()))?;
            spellings.extend(lexical(&cwd.join(r)));
            spellings.push(real.clone());
            roots.push(real);
        }
        Ok(Server {
            roots,
            spellings,
            sandboxes: Vec::new(),
            rex: false,
            instructions: instructions(None),
            caller: None,
            caller_roots: OnceLock::new(),
            caller_gone: AtomicBool::new(false),
            state_file: PathBuf::from("/nonexistent"),
            state: Mutex::new(()),
            runs: Mutex::new(HashMap::new()),
            done: Condvar::new(),
            children: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
            follows: Mutex::new(HashMap::new()),
            kept_gen: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// The caller's workspaces (`--caller`), read from `sbx ls --json` the
    /// first time they are needed; None without `--caller`. sbx may not
    /// list a sandbox it is still creating, so a missing one is looked up
    /// again for up to `CALLER_WAIT` before it counts as gone.
    fn caller_roots(&self) -> Result<Option<&CallerRoots>> {
        let Some(caller) = &self.caller else {
            return Ok(None);
        };
        if let Some(c) = self.caller_roots.get() {
            return Ok(Some(c));
        }
        // Waited for once already: don't wait again on every call.
        let deadline = if self.caller_gone.load(Ordering::Relaxed) {
            Instant::now()
        } else {
            Instant::now() + CALLER_WAIT
        };
        let info = loop {
            match sandbox_info(caller)? {
                Some(info) => break info,
                None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(500)),
                None => {
                    self.caller_gone.store(true, Ordering::Relaxed);
                    bail!(
                        "sandbox {caller}, which this server serves, is gone; the user can start it again with sbx-tools run"
                    )
                }
            }
        };
        let cwd = std::env::current_dir()?;
        let mut c = CallerRoots::default();
        let primary_writable = info.workspaces.first().is_some_and(|w| !w.ends_with(":ro"));
        for (i, host) in writable_workspaces(&info).iter().enumerate() {
            // A folder gone from the host since the sandbox was made can't
            // be a root; the others still are.
            let Ok(real) = Path::new(host).canonicalize() else {
                continue;
            };
            c.spellings.extend(lexical(&cwd.join(host)));
            c.spellings.push(real.clone());
            if i == 0 && primary_writable {
                c.primary = Some(real.clone());
            }
            c.roots.push(real);
        }
        Ok(Some(self.caller_roots.get_or_init(|| c)))
    }

    /// Every allowed root: `--allow-root` folders and, with `--caller`, the
    /// caller's read-write workspaces (none while sbx can't say).
    fn all_roots(&self) -> Vec<PathBuf> {
        let mut roots = self.roots.clone();
        if let Ok(Some(c)) = self.caller_roots() {
            roots.extend(c.roots.iter().cloned());
        }
        roots
    }

    /// `all_roots` as registered and as resolved, for the lexical check.
    fn all_spellings(&self) -> Vec<PathBuf> {
        let mut spellings = self.spellings.clone();
        if let Ok(Some(c)) = self.caller_roots() {
            spellings.extend(c.spellings.iter().cloned());
        }
        spellings
    }

    /// Whether `ws` (canonical) is a workspace this server hands out: inside
    /// an allowed root, or an agent's scratch folder.
    fn admits(&self, ws: &Path) -> bool {
        self.all_roots().iter().any(|r| ws.starts_with(r))
            || scratch_root().is_ok_and(|s| ws.parent() == Some(s.as_path()))
    }

    /// Delegations this server may list and remove: those whose workspace it
    /// admits. Other registrations of `sbx-tools mcp` share the state file.
    fn owns(&self, d: &Delegation) -> bool {
        !d.workspace.is_empty() && self.admits(Path::new(&d.workspace))
    }

    fn kill_children(&self) {
        for child in self.children.lock().unwrap().values() {
            let _ = child.lock().unwrap().kill();
        }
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
    /// private scratch folder (`scratch`). Without one asked for, the
    /// caller's primary workspace (`--caller`), else the scratch folder.
    fn workspace(&self, agent: &str, asked: Option<&str>) -> Result<PathBuf> {
        let scratch = || -> Result<PathBuf> {
            let dir = scratch_root()?.join(agent);
            std::fs::create_dir_all(&dir)?;
            Ok(dir.canonicalize()?)
        };
        let Some(asked) = asked.filter(|a| !a.is_empty()) else {
            return match self.caller_roots()? {
                None => scratch(),
                Some(c) => c.primary.clone().with_context(|| {
                    format!(
                        "the workspace of sandbox {} is read-only or gone; give `workspace` (an absolute folder) or \"scratch\"",
                        self.caller.as_deref().unwrap_or_default()
                    )
                }),
            };
        };
        if asked == SCRATCH {
            return scratch();
        }
        if self.all_roots().is_empty() {
            bail!(
                "this server allows no workspaces; omit `workspace` to use a scratch folder (the user can register it with --allow-root DIR)"
            );
        }
        // One answer for every refusal, so a caller can't learn what exists
        // on the host outside the allowed folders.
        self.allowed_folder(asked).ok_or_else(|| {
            anyhow!(
                "{asked} is not a folder inside the allowed folders (give an absolute path, without ':')"
            )
        })
    }

    /// `asked` resolved, if it is a folder inside an allowed root. The path
    /// is checked by name first, so nothing outside the roots is looked up
    /// on the host, then resolved and checked again, so a symlink inside a
    /// root can't lead out of it. `:` is refused: sbx reads a workspace as
    /// `PATH:TARGET`, so the folder mounted would not be the one checked.
    fn allowed_folder(&self, asked: &str) -> Option<PathBuf> {
        if asked.contains(':') {
            return None;
        }
        let path = lexical(Path::new(asked))?;
        if !self.all_spellings().iter().any(|r| path.starts_with(r)) {
            return None;
        }
        let real = path.canonicalize().ok()?;
        let fine = real.is_dir()
            && !real.to_string_lossy().contains(':')
            && self.all_roots().iter().any(|r| real.starts_with(r));
        fine.then_some(real)
    }

    /// Right before a sandbox is made for `ws`: it must still be the folder
    /// that was checked (no component swapped for a symlink since) and still
    /// one this server hands out. sbx resolves the path again itself, so a
    /// swap in the moment between this check and `sbx create` stays possible.
    fn still_allowed(&self, ws: &Path) -> bool {
        ws.canonicalize().is_ok_and(|c| c == ws) && ws.is_dir() && self.admits(ws)
    }

    /// `delegate`, start to answer (or to the run's name, after the wait).
    fn delegate(self: &Arc<Self>, args: &Value) -> Result<Value> {
        let started = self.start_delegate(args)?;
        Ok(self.finish_delegate(started, delegate_wait(args)))
    }

    /// The answer, if the run ends within `wait` seconds, else the
    /// started message with the run's name.
    fn finish_delegate(&self, started: Started, wait: u64) -> Value {
        self.answer_within(&started.name, wait)
            .unwrap_or(started.message)
    }

    /// Check a `delegate` call and start its run.
    fn start_delegate(self: &Arc<Self>, args: &Value) -> Result<Started> {
        let asked_sandbox = args["sandbox"].as_str().filter(|s| !s.is_empty());
        let follow_up = args["follow_up"].as_str().filter(|s| !s.is_empty());
        if asked_sandbox.is_none() && follow_up.is_none() {
            agent_spec(args["agent"].as_str().unwrap_or_default())?;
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
        let mode = mode_of(args)?;
        if let Some(run) = follow_up {
            return self.start_follow_up(run, task, minutes);
        }
        if mode != Mode::Headless
            && let Some(started) =
                self.try_chat(args, asked_sandbox, mode, &task, model.as_deref(), minutes)?
        {
            return Ok(started);
        }
        if let Some(sandbox) = asked_sandbox {
            // Never falls back to a new sandbox: a refusal here is final.
            return self.delegate_to_user_sandbox(sandbox, args, task, model, minutes);
        }
        let agent = agent_spec(args["agent"].as_str().unwrap_or_default())?.name;
        let ws = self.workspace(agent, args["workspace"].as_str())?;
        let base = ws.file_name().and_then(|n| n.to_str()).unwrap_or("ws");
        let name = sanitize_name(&format!("dlg-{agent}-{base}"));
        // Folders whose names differ only in case or punctuation get the same
        // sandbox name: never run a task in a sandbox of another folder.
        run::reusable_sandbox(&name, &ws).map_err(|_| other_folder(&name))?;

        {
            // Lock order: state, the host lock, then runs (as in remove).
            let _g = self.state.lock().unwrap();
            let _host = HostLock::take(&self.state_file)?;
            let mut map = self.load();
            if !map.contains_key(&name) && map.len() >= MAX_SANDBOXES {
                bail!(
                    "there are already {MAX_SANDBOXES} delegated sandboxes on this host; remove one with remove_delegation first (or sbx rm one of the dlg- sandboxes)"
                );
            }
            let mut runs = self.runs.lock().unwrap();
            self.claim(&mut runs, &name, None)?;
            if mode == Mode::Auto
                && agent_spec(agent).is_ok_and(|a| a.chat)
                && self.caller.is_some()
                && let Some(r) = runs.get_mut(&name)
            {
                r.hint = Some(format!(
                    "(No {agent} chat is open on this project, so it ran in {name}. To follow the next question \
                     in a chat, the user can open `sbx run {agent}` in {}.)",
                    ws.display()
                ));
            }
            map.insert(
                name.clone(),
                Delegation {
                    agent: agent.into(),
                    workspace: ws.display().to_string(),
                },
            );
            if let Err(e) = self.save(&map) {
                runs.remove(&name);
                self.unclaim(&name);
                return Err(e);
            }
        }
        self.spawn_run(agent, task, model, Target::Own(ws), &name, minutes, false)?;
        let message = text(
            format!(
                "Started {name}. Call delegation_result with name \"{name}\" to get the answer; \
                 creating the sandbox the first time takes about a minute."
            ),
            false,
        );
        Ok(Started { name, message })
    }

    /// `delegate` to an open chat, when there is one the caller may ask
    /// (DL8, DL10): None to go on as a headless run.
    fn try_chat(
        self: &Arc<Self>,
        args: &Value,
        sandbox: Option<&str>,
        mode: Mode,
        task: &str,
        model: Option<&str>,
        minutes: u64,
    ) -> Result<Option<Started>> {
        let agent = args["agent"].as_str().filter(|a| !a.is_empty());
        // An open chat works in its own folder with its own model: a task
        // that needs another folder or model isn't for it. "scratch" (no
        // files needed) and the chat's own folder are fine.
        let workspace = args["workspace"]
            .as_str()
            .filter(|w| !w.is_empty() && *w != SCRATCH);
        if model.is_some() {
            if mode == Mode::Chat {
                bail!(
                    "an open chat works with its own model: leave out `model` with mode \"chat\""
                );
            }
            return Ok(None);
        }
        let asked_ws = workspace.and_then(|w| self.allowed_folder(w));
        if workspace.is_some() && asked_ws.is_none() {
            // Not a folder this server allows: the headless path says why.
            if mode == Mode::Chat {
                bail!(
                    "an open chat works in its own folder: leave out `workspace` with mode \"chat\""
                );
            }
            return Ok(None);
        }
        let in_its_folder = |c: &chat::Chat| {
            asked_ws.as_deref().is_none_or(|w| {
                c.workspace
                    .as_deref()
                    .and_then(|cw| Path::new(cw).canonicalize().ok())
                    .is_some_and(|cw| cw == w)
            })
        };
        let chats: Vec<chat::Chat> = chat::chats()
            .into_iter()
            .filter(|c| in_its_folder(c))
            .collect();
        let primary = self
            .caller_roots()
            .ok()
            .flatten()
            .and_then(|c| c.primary.clone());
        let found = pick_chat(
            &chats,
            agent,
            sandbox,
            self.caller.as_deref(),
            primary.as_deref(),
            &self.sandboxes,
        );
        match found {
            Some(c) => self
                .start_chat_ask(ChatTarget::Open(c.clone()), task, minutes)
                .map(Some),
            // DL11: on a Mac with Rex, open the chat for the user.
            None if mode == Mode::Chat
                && self.rex
                && sandbox.is_none()
                && cfg!(target_os = "macos")
                && let (Some(a), Some(p)) = (agent, primary.as_deref())
                && let Some(spec) = AGENTS.iter().find(|s| s.name == a && s.chat) =>
            {
                let base = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("workspace");
                let target = ChatTarget::Opening {
                    name: run::sanitize_name(&format!("{}-{base}", spec.name)),
                    agent: spec.name,
                    workspace: p.to_path_buf(),
                };
                self.start_chat_ask(target, task, minutes).map(Some)
            }
            None if mode == Mode::Chat => {
                let what = match (sandbox, agent) {
                    (Some(s), _) => format!("{s} has no open chat this agent may ask"),
                    (None, Some(a)) => format!("no chat of {a} that this agent may ask is open"),
                    (None, None) => "no open chat".to_string(),
                };
                let open = match (agent, primary.as_deref()) {
                    (Some(a), Some(p)) => format!(
                        "; the user can open one with `sbx run {a}` in {} (chats on the same project may be asked)",
                        p.display()
                    ),
                    _ => String::new(),
                };
                bail!("{what}{open}, or leave out mode to run it in a sandbox of its own")
            }
            None => Ok(None),
        }
    }

    /// Type the task into a chat and wait for `answer_delegation` there,
    /// on a thread of its own: the run is named after the chat's sandbox.
    /// A chat still `Opening` is opened in a Rex tab first (DL11).
    fn start_chat_ask(
        self: &Arc<Self>,
        target: ChatTarget,
        task: &str,
        minutes: u64,
    ) -> Result<Started> {
        let from = self.caller.clone().unwrap_or_else(|| "sbx-tools".into());
        let id = asks::new_id()?;
        let message = framed(&from, &id, task);
        if message.len() > chat::MAX_TEXT {
            bail!(
                "the task is longer than a chat message can be ({} KiB); pass mode \"headless\" to run it in a sandbox of the agent's own",
                chat::MAX_TEXT / 1024
            );
        }
        let dir = asks::dir(&state_dir()?)?;
        let (name, agent) = match &target {
            ChatTarget::Open(c) => (c.sandbox.clone(), agent_spec(&c.agent).map(|a| a.name).ok()),
            ChatTarget::Opening { name, agent, .. } => (name.clone(), Some(*agent)),
        };
        let opening = matches!(target, ChatTarget::Opening { .. });
        {
            let _host = HostLock::take(&self.state_file)?;
            let at = asks::now();
            let depth = asks::check(&asks::all(&dir), &from, &name, at)?;
            let mut runs = self.runs.lock().unwrap();
            if runs.get(&name).is_some_and(|r| r.result.is_none()) {
                bail!(
                    "{name} is still working on a question from you; wait for it with delegation_result"
                );
            }
            asks::save(
                &dir,
                &asks::Ask {
                    id: id.clone(),
                    from: from.clone(),
                    to: name.clone(),
                    depth,
                    state: asks::State::Open,
                    answer: None,
                    deadline: at + minutes * 60,
                },
            )?;
            runs.insert(
                name.clone(),
                Run {
                    started: Instant::now(),
                    result: None,
                    user_agent: agent,
                    hint: None,
                },
            );
        }
        self.follows.lock().unwrap().remove(&name);
        let (server, run, ask_id) = (self.clone(), name.clone(), id.clone());
        let spawned = std::thread::Builder::new().spawn(move || {
            let result = match server.chat_for(target, minutes) {
                Ok(c) => server.run_chat_ask(&c, &ask_id, &message, minutes),
                Err(e) => {
                    server.close_ask(&ask_id);
                    text(format!("{e:#}"), true)
                }
            };
            if let Some(r) = server.runs.lock().unwrap().get_mut(&run) {
                r.result = Some(result);
            }
            server.done.notify_all();
        });
        if let Err(e) = spawned {
            self.runs.lock().unwrap().remove(&name);
            self.close_ask(&id);
            bail!("cannot start the task: {e}");
        }
        let agent = agent.unwrap_or("its agent");
        let message = if opening {
            format!(
                "Opening a {agent} chat for the user in a Rex tab ({name}, in the sbx-tools session); the question is \
                 typed there once the chat is ready and the user has pressed Enter in it once. Call delegation_result \
                 with name \"{name}\" to get the answer."
            )
        } else {
            format!(
                "Sent the question to the open {agent} chat in {name}, where the user sees it; {agent} answers \
                 there. Call delegation_result with name \"{name}\" to get the answer."
            )
        };
        Ok(Started {
            message: text(message, false),
            name,
        })
    }

    /// The open chat of `target`: as it is, or opened now in a Rex tab and
    /// waited for until its relay is up (at most 3 minutes: a new sandbox
    /// takes a while), within the task's time limit.
    fn chat_for(&self, target: ChatTarget, minutes: u64) -> Result<chat::Chat> {
        let (name, agent, workspace) = match target {
            ChatTarget::Open(c) => return Ok(c),
            ChatTarget::Opening {
                name,
                agent,
                workspace,
            } => (name, agent, workspace),
        };
        let pane = RexPane {
            name: name.clone(),
            what: TabCommand::Chat {
                exe: crate::mcp_refresh::command_path()?,
                agent,
                workspace,
            },
        };
        pane.open().map_err(|f| {
            anyhow!(
                "Rex could not open a {agent} chat for the user: {}",
                f.note()
            )
        })?;
        let deadline = Instant::now() + time_limit(minutes).min(Duration::from_secs(180));
        let primary = self
            .caller_roots()
            .ok()
            .flatten()
            .and_then(|c| c.primary.clone());
        loop {
            if let Some(c) = chat::chats().into_iter().find(|c| {
                c.sandbox == name
                    && may_ask(
                        c,
                        self.caller.as_deref(),
                        primary.as_deref(),
                        &self.sandboxes,
                    )
            }) {
                return Ok(c);
            }
            if Instant::now() >= deadline {
                bail!(
                    "the {agent} chat opened in Rex ({name}) wasn't ready in time; once it is, ask again"
                );
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// Mark ask `id` closed (timed out, or its chat ended), unless it was
    /// answered meanwhile.
    fn close_ask(&self, id: &str) {
        let Ok(dir) = state_dir().and_then(|d| asks::dir(&d)) else {
            return;
        };
        if let Ok(_host) = HostLock::take(&self.state_file)
            && let Some(mut a) = asks::load(&dir, id)
            && a.state == asks::State::Open
        {
            a.state = asks::State::Closed;
            let _ = asks::save(&dir, &a);
        }
    }

    /// Hand the message to the relay and wait for the answer. Keeps the
    /// relay connection open until then: closing it tells the chat to take
    /// its next question.
    fn run_chat_ask(&self, c: &chat::Chat, id: &str, message: &str, minutes: u64) -> Value {
        let name = &c.sandbox;
        let log_path = state_dir().map(|d| d.join(format!("{name}.log")));
        let mut log = log_path.as_ref().ok().and_then(|p| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .ok()
        });
        let mut note = |s: &str| {
            if let Some(f) = log.as_mut() {
                let _ = writeln!(f, "{s}");
            }
        };
        note(&format!(
            "--- question {id} ---\n{}",
            printable_line(message)
        ));
        let answered = || {
            state_dir()
                .and_then(|d| asks::dir(&d))
                .ok()
                .and_then(|d| asks::load(&d, id))
                .filter(|a| a.state == asks::State::Answered)
                .and_then(|a| a.answer)
        };
        let reply = |answer: String| {
            text(
                format!("{} answered in its chat in {name}:\n{answer}", c.agent),
                false,
            )
        };
        let deadline = Instant::now() + time_limit(minutes);
        // --live (DL22): the agent's own path first, the relay if it fails.
        let mut live_child = None;
        let mut live = false;
        if c.path != "relay" {
            match crate::live::deliver(c, message, deadline) {
                Ok(child) => {
                    note(&format!("delivered through {}'s own path (--live)", c.path));
                    live_child = child;
                    live = true;
                }
                Err(e) => note(&format!(
                    "{} path failed ({e:#}); typing it into the chat instead",
                    c.path
                )),
            }
        }
        // Ends a live delivery's own process (opencode's turn) once done.
        let end_live = |child: &mut Option<Child>| {
            if let Some(mut ch) = child.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
        };
        let mut delivery = if live {
            None
        } else {
            match chat::send(c, id, message) {
                Ok(d) => Some(d),
                Err(e) => {
                    self.close_ask(id);
                    note(&format!("failed: {e:#}"));
                    return text(
                        format!(
                            "{e:#}; the chat may have just ended. Ask again, or pass mode \"headless\""
                        ),
                        true,
                    );
                }
            }
        };
        let mut typed = false;
        loop {
            if let Some(a) = answered() {
                note(&format!("answer:\n{a}"));
                end_live(&mut live_child);
                return reply(a);
            }
            if Instant::now() >= deadline {
                self.close_ask(id);
                end_live(&mut live_child);
                note("no answer before the time limit");
                let typed_note = if typed {
                    " It was typed but not sent: the user needs to press Enter in that chat."
                } else {
                    ""
                };
                return text(
                    format!("No answer yet; the question is in {name}'s chat.{typed_note}"),
                    true,
                );
            }
            let Some(delivery) = delivery.as_mut() else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            match delivery.next(Duration::from_secs(1)) {
                None => {}
                Some(chat::Status::Queued) => note("queued: waiting for the chat to be quiet"),
                Some(chat::Status::Delivered) => note("delivered"),
                Some(chat::Status::Typed) => {
                    typed = true;
                    note(
                        "typed, but Enter is left to the user (the chat didn't show the text, or the user was typing)",
                    );
                }
                Some(chat::Status::Busy) => {
                    self.close_ask(id);
                    note("refused: the chat's queue is full");
                    return text(
                        format!(
                            "{name}'s chat already has 3 questions waiting; ask again later, or pass mode \"headless\""
                        ),
                        true,
                    );
                }
                Some(chat::Status::Gone) => {
                    if let Some(a) = answered() {
                        note(&format!("answer:\n{a}"));
                        return reply(a);
                    }
                    self.close_ask(id);
                    note("the chat ended");
                    return text(
                        format!("The chat in {name} ended before {} answered.", c.agent),
                        true,
                    );
                }
            }
        }
    }

    /// `answer_delegation`: an answer from this server's caller to a
    /// question typed into its chat (DL7).
    fn answer(&self, args: &Value) -> Result<Value> {
        let caller = self
            .caller
            .as_deref()
            .context("answer_delegation needs a chat's own server")?;
        let id = args["id"].as_str().unwrap_or_default().trim();
        let answer = args["answer"]
            .as_str()
            .filter(|a| !a.trim().is_empty())
            .context("answer is empty")?;
        let dir = asks::dir(&state_dir()?)?;
        let _host = HostLock::take(&self.state_file)?;
        let a = asks::answer(&dir, id, caller, &cap_answer(answer), asks::now())?;
        Ok(text(format!("Sent your answer to {}.", a.from), false))
    }

    /// The run's result if it ends within `secs` seconds.
    fn answer_within(&self, name: &str, secs: u64) -> Option<Value> {
        let runs = self.runs.lock().unwrap();
        let (runs, _) = self
            .done
            .wait_timeout_while(runs, Duration::from_secs(secs), |m| {
                m.get(name).is_some_and(|r| r.result.is_none())
            })
            .unwrap();
        runs.get(name).and_then(|r| r.result.clone())
    }

    /// `delegate` with `sandbox`: run the task in one of the user's own
    /// sandboxes, which the user allowed with `--allow-sandbox`. The sandbox
    /// is never created, stopped or removed here, and never enters the state
    /// file; `sbx exec` starts it if it is stopped.
    fn delegate_to_user_sandbox(
        self: &Arc<Self>,
        name: &str,
        args: &Value,
        task: String,
        model: Option<String>,
        minutes: u64,
    ) -> Result<Started> {
        if self.sandboxes.is_empty() {
            bail!(
                "this server may not run tasks in existing sandboxes. The user can allow {name} by registering \
                 the server with --allow-sandbox {name} (for example: sbx mcp add sbx-tools --command sbx-tools \
                 --args mcp,--allow-sandbox,{name}). Leave out `sandbox` to start the agent in a new sandbox of its own."
            );
        }
        if !self.sandboxes.iter().any(|s| s == name) {
            bail!(
                "{name} is not a sandbox this server may use (allowed: {}). The user can add it by registering \
                 the server again with --allow-sandbox {name} as well.",
                self.sandboxes.join(", ")
            );
        }
        let info = sandbox_info(name)?.with_context(|| {
            format!("sandbox {name} doesn't exist; the user can create it on the host, or leave out `sandbox`")
        })?;
        let spec = agent_of_sandbox(name, &info.agent)?;
        if let Some(asked) = args["agent"].as_str().filter(|a| !a.is_empty())
            && asked != spec.name
        {
            bail!(
                "sandbox {name} runs {}, not {asked}; omit `agent` to use {}, or leave out `sandbox` to start {asked} in a sandbox of its own",
                spec.name,
                spec.name
            );
        }
        let target = match args["workspace"].as_str().filter(|w| !w.is_empty()) {
            None => {
                let dir = info
                    .workspaces
                    .first()
                    .and_then(|w| workspace_mount(w))
                    .map(|(_, target)| target.to_string())
                    .with_context(|| {
                        format!("sbx doesn't say which workspace sandbox {name} has, so the task did not start")
                    })?;
                Target::User {
                    dir,
                    checked: None,
                    column: info.agent.clone(),
                }
            }
            Some(asked) => {
                if self.all_roots().is_empty() {
                    bail!(
                        "this server allows no workspaces; omit `workspace` to use {name}'s own workspace (the user can register it with --allow-root DIR)"
                    );
                }
                // The same answer as for a new sandbox, for any folder
                // outside the roots.
                let ws = self.allowed_folder(asked).ok_or_else(|| {
                    anyhow!(
                        "{asked} is not a folder inside the allowed folders (give an absolute path, without ':')"
                    )
                })?;
                let dir = mounted_at(&info, &ws).with_context(|| {
                    format!(
                        "{asked} is not mounted in sandbox {name}; omit `workspace` to use that sandbox's own workspace"
                    )
                })?;
                Target::User {
                    dir,
                    checked: Some(ws),
                    column: info.agent.clone(),
                }
            }
        };
        {
            let _host = HostLock::take(&self.state_file)?;
            self.claim(&mut self.runs.lock().unwrap(), name, Some(spec.name))?;
        }
        self.spawn_run(spec.name, task, model, target, name, minutes, false)?;
        let message = text(
            format!(
                "Started a task with {agent} in {name}, the user's own sandbox; it runs with that sandbox's \
                 config, sign-ins and MCP servers. Call delegation_result with name \"{name}\" to get the answer.",
                agent = spec.name
            ),
            false,
        );
        Ok(Started {
            name: name.to_string(),
            message,
        })
    }

    /// `delegate` with `follow_up`: the next turn of a finished ACP run, in
    /// its session (kept open, or loaded again where the agent can).
    fn start_follow_up(self: &Arc<Self>, run: &str, task: String, minutes: u64) -> Result<Started> {
        let follow = self.follows.lock().unwrap().get(run).cloned().with_context(|| {
            if self.runs.lock().unwrap().contains_key(run) {
                format!(
                    "{run} has no ACP session to continue (its last task ran headless or failed); start a new task with delegate"
                )
            } else {
                format!("no task for {run} in this session; start one with delegate")
            }
        })?;
        if !follow.load && !self.sessions.lock().unwrap().contains_key(run) {
            bail!(
                "the session of {run} ended and {} can't load it again; start a new task with delegate",
                follow.agent
            );
        }
        {
            let _host = HostLock::take(&self.state_file)?;
            self.claim(&mut self.runs.lock().unwrap(), run, follow.user_agent)?;
        }
        self.spawn_run(follow.agent, task, None, follow.target, run, minutes, true)?;
        let message = text(
            format!(
                "Sent the follow-up to {run}, in the same {} session. Call delegation_result with name \"{run}\" to get the answer.",
                follow.agent
            ),
            false,
        );
        Ok(Started {
            name: run.to_string(),
            message,
        })
    }

    /// Run `execute` on its own thread; its result lands in `runs`.
    #[allow(clippy::too_many_arguments)]
    fn spawn_run(
        self: &Arc<Self>,
        agent: &'static str,
        task: String,
        model: Option<String>,
        target: Target,
        name: &str,
        minutes: u64,
        follow_up: bool,
    ) -> Result<()> {
        let (server, run) = (self.clone(), name.to_string());
        let started = std::thread::Builder::new().spawn(move || {
            let result = server
                .execute(
                    agent,
                    &task,
                    model.as_deref(),
                    &target,
                    &run,
                    minutes,
                    follow_up,
                )
                .unwrap_or_else(|e| text(format!("{e:#}"), true));
            if let Some(r) = server.runs.lock().unwrap().get_mut(&run) {
                let mut result = result;
                if let Some(h) = r.hint.take() {
                    append_note(&mut result, &h);
                }
                r.result = Some(result);
            }
            server.release(&run);
            server.done.notify_all();
        });
        if let Err(e) = started {
            self.runs.lock().unwrap().remove(name);
            self.release(name);
            bail!("cannot start the task: {e}");
        }
        Ok(())
    }

    /// Mark `name` as running a task, unless it already runs one (in this
    /// server or another) or this host runs as many as it may. The caller
    /// holds `HostLock`.
    fn claim(
        &self,
        runs: &mut HashMap<String, Run>,
        name: &str,
        user_agent: Option<&'static str>,
    ) -> Result<()> {
        let mut running = load_running(&self.state_file);
        if runs.get(name).is_some_and(|r| r.result.is_none()) || running.contains_key(name) {
            bail!("{name} is still working on a task; wait for it with delegation_result");
        }
        if running.len() >= MAX_RUNNING {
            bail!(
                "{MAX_RUNNING} delegated tasks are already running on this host; wait for one with delegation_result"
            );
        }
        running.insert(name.to_string(), std::process::id());
        save_running(&self.state_file, &running)?;
        runs.insert(
            name.to_string(),
            Run {
                started: Instant::now(),
                result: None,
                user_agent,
                hint: None,
            },
        );
        Ok(())
    }

    /// The task in `name` ended: it no longer counts toward the host limit.
    fn release(&self, name: &str) {
        if let Ok(_host) = HostLock::take(&self.state_file) {
            self.unclaim(name);
        }
    }

    /// `release` for a caller that holds `HostLock` already (a second
    /// `flock` from this process would wait for itself).
    fn unclaim(&self, name: &str) {
        let mut running = load_running(&self.state_file);
        if running.get(name) == Some(&std::process::id()) {
            running.remove(name);
            let _ = save_running(&self.state_file, &running);
        }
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

    /// Get the sandbox ready (one of this server's: create or reuse it) and
    /// run the task in it, over ACP when the agent and the sandbox allow it,
    /// else with the headless command. Blocks.
    #[allow(clippy::too_many_arguments)]
    fn execute(
        self: &Arc<Self>,
        agent: &'static str,
        task: &str,
        model: Option<&str>,
        target: &Target,
        name: &str,
        minutes: u64,
        follow_up: bool,
    ) -> Result<Value> {
        let spec = agent_spec(agent)?;
        let (dir, approve, carries): (String, acp::Approve, bool) = match target {
            Target::Own(ws) => {
                if !follow_up {
                    self.prepare_own(spec, name, ws)?;
                }
                // A dlg-claude or dlg-codex sandbox made before the
                // templates existed runs sbx's own image, with no adapter.
                let carries = spec.template.is_none()
                    || sandbox_info(name)
                        .ok()
                        .flatten()
                        .is_none_or(|i| spec.carries_acp(&i.agent));
                (ws.display().to_string(), acp::Approve::Allow, carries)
            }
            Target::User {
                dir,
                checked,
                column,
            } => {
                if let Some(ws) = checked
                    && !self.still_allowed(ws)
                {
                    return Err(changed(ws));
                }
                (dir.clone(), acp::Approve::Deny, spec.carries_acp(column))
            }
        };

        let mut note = None;
        if spec.acp_checked && carries {
            match self.run_acp(
                spec, task, model, &dir, name, minutes, approve, target, follow_up,
            ) {
                Ok(v) => return Ok(v),
                Err(AcpRun::Done(v)) => return Ok(v),
                Err(AcpRun::Fallback(why)) => {
                    note = Some(format!(
                        "ACP: {why}; running {agent}'s headless command instead"
                    ));
                }
            }
        } else if spec.acp_checked && matches!(target, Target::Own(_)) {
            note = Some(format!(
                "{name} runs sbx's own {agent} image, which has no ACP adapter, so the task runs headless; \
                 `sbx rm {name}` to have the next task make it from the {} template",
                spec.template()
            ));
        }
        if follow_up {
            bail!("{name} has no ACP session to continue; start a new task with delegate");
        }
        self.run_headless(spec, task, model, &dir, name, minutes, note.as_deref())
    }

    /// The task with the agent's headless command, its stdout the answer.
    #[allow(clippy::too_many_arguments)]
    fn run_headless(
        &self,
        spec: &'static Agent,
        task: &str,
        model: Option<&str>,
        dir: &str,
        name: &str,
        minutes: u64,
        note: Option<&str>,
    ) -> Result<Value> {
        let agent = spec.name;
        let log = state_dir()?.join(format!("{name}.log"));
        let mut cmd = Command::new(sbx_bin());
        cmd.args(["exec", "-w"])
            .arg(dir)
            .arg(name)
            .args(spec.exec_args(model, task));
        let view = self
            .rex
            .then(|| state_dir().map(|d| d.join(format!("{name}.rex.log"))));
        let out = self.run_with_timeout(
            name,
            cmd,
            time_limit(minutes),
            &log,
            view.transpose()?.as_deref(),
            note,
        )?;
        let mut answer = out.stdout.trim().to_string();
        if out.cut || answer.len() > MAX_OUTPUT {
            let mut start = answer.len().saturating_sub(MAX_OUTPUT);
            while !answer.is_char_boundary(start) {
                start += 1;
            }
            answer = format!(
                "[cut; this is the end of the answer, the full output is on the host in {}]\n{}",
                log.display(),
                &answer[start..]
            );
        }
        if out.code != Some(0) {
            // stderr only went to the log: hand the caller its end, which
            // says why (for example, the agent is not signed in yet).
            answer = log_tail(&log, 4000);
        }
        Ok(match out.code {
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

    /// The task over ACP (DL17): `sbx exec -i` runs the agent's ACP
    /// command, or a follow-up reuses the session kept from the last turn
    /// (or loads it again). The transcript goes to the run's log, the raw
    /// messages to `<name>.acp.jsonl`.
    #[allow(clippy::too_many_arguments)]
    fn run_acp(
        self: &Arc<Self>,
        spec: &'static Agent,
        task: &str,
        model: Option<&str>,
        dir: &str,
        name: &str,
        minutes: u64,
        approve: acp::Approve,
        target: &Target,
        follow_up: bool,
    ) -> Result<Value, AcpRun> {
        let fail = |e: anyhow::Error| AcpRun::Done(text(format!("{e:#}"), true));
        let state = state_dir().map_err(fail)?;
        let log = state.join(format!("{name}.log"));
        let raw_path = state.join(format!("{name}.acp.jsonl"));
        let view = self.rex.then(|| state.join(format!("{name}.rex.log")));
        let sink =
            Arc::new(Sink::open(&log, view.as_deref(), !follow_up).map_err(|e| fail(e.into()))?);
        let pane = self.start_pane(name, view.as_deref(), &sink);
        let deadline = Instant::now() + time_limit(minutes);
        let out_sink = sink.clone();
        let out: Box<dyn FnMut(&str) + Send> = Box::new(move |s: &str| out_sink.text(s));

        let kept = follow_up
            .then(|| self.sessions.lock().unwrap().remove(name))
            .flatten();
        let (mut conn, child, fresh) = match kept {
            Some(k) => {
                let mut conn = k.conn;
                conn.set_out(out);
                conn.note("--- follow-up ---");
                (conn, k.child, false)
            }
            None => {
                let raw = std::fs::OpenOptions::new()
                    .create(true)
                    .append(follow_up)
                    .write(true)
                    .truncate(!follow_up)
                    .open(&raw_path)
                    .ok();
                let mut cmd = Command::new(sbx_bin());
                cmd.args(["exec", "-i", "-w", dir, name]).args(spec.acp);
                let mut child = cmd
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| fail(anyhow!("cannot run sbx exec: {e}")))?;
                let stdin = child.stdin.take().expect("piped stdin");
                let stdout = child.stdout.take().expect("piped stdout");
                let stderr = child.stderr.take().expect("piped stderr");
                let (tx, rx) = std::sync::mpsc::channel();
                acp::spawn_reader(stdout, tx);
                drop(pump(stderr, sink.clone(), false));
                let child = Arc::new(Mutex::new(child));
                let conn = acp::Conn::new(
                    Box::new(stdin),
                    rx,
                    acp::Raw::new(raw),
                    spec.name,
                    approve,
                    out,
                );
                (conn, child, true)
            }
        };
        self.children
            .lock()
            .unwrap()
            .insert(name.to_string(), child.clone());

        let started = (|| -> Result<acp::TurnResult, acp::Error> {
            if fresh {
                conn.initialize(deadline)?;
                let earlier = follow_up
                    .then(|| {
                        self.follows
                            .lock()
                            .unwrap()
                            .get(name)
                            .map(|f| f.session.clone())
                    })
                    .flatten();
                match earlier {
                    Some(id) => conn.load(&id, dir, deadline)?,
                    None => conn.new_session(dir, model, deadline)?,
                }
            }
            conn.prompt(task, deadline)
        })();

        let result = match started {
            Ok(turn) => {
                let session = conn.session.clone().unwrap_or_default();
                self.follows.lock().unwrap().insert(
                    name.to_string(),
                    Follow {
                        agent: spec.name,
                        target: target.clone(),
                        session,
                        load: conn.load_session,
                        user_agent: match target {
                            Target::User { .. } => Some(spec.name),
                            Target::Own(_) => None,
                        },
                    },
                );
                self.keep(name, conn, child);
                let mut answer = turn.answer;
                if answer.len() > MAX_OUTPUT {
                    let mut start = answer.len() - MAX_OUTPUT;
                    while !answer.is_char_boundary(start) {
                        start += 1;
                    }
                    answer = format!(
                        "[cut; this is the end of the answer, the full transcript is on the host in {}]\n{}",
                        log.display(),
                        &answer[start..]
                    );
                }
                if !turn.denied.is_empty() {
                    answer.push_str(&format!(
                        "\n\nDenied permission requests (the sandbox's own settings didn't approve them):\n- {}",
                        turn.denied.join("\n- ")
                    ));
                }
                if turn.stop != "end_turn" {
                    answer.push_str(&format!("\n\n(stop reason: {})", turn.stop));
                }
                Ok(text(answer, false))
            }
            Err(e) => {
                drop(conn);
                close_child(&child);
                self.children.lock().unwrap().remove(name);
                let agent = spec.name;
                match e {
                    acp::Error::Gone { quiet: true }
                        if fresh && !follow_up && exited_nonzero(&child) =>
                    {
                        Err(AcpRun::Fallback(format!(
                            "{} exited before it spoke ACP ({})",
                            spec.acp.join(" "),
                            one_line_tail(&log)
                        )))
                    }
                    acp::Error::Timeout => Ok(text(
                        format!(
                            "{agent} did not finish within {minutes} minutes (sandbox {name}); the turn was cancelled. \
                             The end of the transcript:\n{}",
                            log_tail(&log, 4000)
                        ),
                        true,
                    )),
                    acp::Error::Protocol(why) => Ok(text(
                        format!(
                            "{agent} in sandbox {name} sent {why}, which isn't ACP, so the run ended. The end of the raw log ({}):\n{}\n\
                             If it needs a sign-in, the user can {}.",
                            raw_path.display(),
                            log_tail(&raw_path, 2000),
                            spec.sign_in(name)
                        ),
                        true,
                    )),
                    acp::Error::Refused(why) => Ok(text(why, true)),
                    other => Ok(text(
                        format!(
                            "{agent} failed in sandbox {name}: {}. The end of its transcript:\n{}\n\
                             If it needs a sign-in, the user can {}.",
                            other.to_string().trim_end_matches('.'),
                            log_tail(&log, 4000),
                            spec.sign_in(name)
                        ),
                        true,
                    )),
                }
            }
        };
        self.end_pane(pane, view.as_deref());
        result
    }

    /// Keep an ACP session open for `KEEP_SESSION` after a turn; then close
    /// it, unless a follow-up took it.
    fn keep(self: &Arc<Self>, name: &str, conn: acp::Conn, child: Arc<Mutex<Child>>) {
        let generation = self
            .kept_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.sessions.lock().unwrap().insert(
            name.to_string(),
            Kept {
                conn,
                child,
                generation,
            },
        );
        let server = Arc::downgrade(self);
        let name = name.to_string();
        let _ = std::thread::Builder::new().spawn(move || {
            std::thread::sleep(KEEP_SESSION);
            let Some(server) = server.upgrade() else {
                return;
            };
            let mut sessions = server.sessions.lock().unwrap();
            if sessions
                .get(&name)
                .is_some_and(|k| k.generation == generation)
                && let Some(k) = sessions.remove(&name)
            {
                drop(sessions);
                drop(k.conn);
                close_child(&k.child);
                let mut children = server.children.lock().unwrap();
                if children
                    .get(&name)
                    .is_some_and(|c| Arc::ptr_eq(c, &k.child))
                {
                    children.remove(&name);
                }
            }
        });
    }

    /// Create this server's sandbox `name` for `ws`, or check that the one
    /// there is for `ws` and reuse it.
    fn prepare_own(&self, spec: &Agent, name: &str, ws: &Path) -> Result<()> {
        if !self.still_allowed(ws) {
            return Err(changed(ws));
        }
        // No MCP servers in a delegated sandbox: it can't attach this
        // server and start more sandboxes. Made the way `sbx-tools run`
        // makes it: host config staged and mounted, mise kit; then, for
        // sbx's own agents, the config copied in and the MCP servers merged.
        let r = RunArgs {
            name: Some(name.to_string()),
            paths: vec![ws.display().to_string()],
            create_flags: vec!["--static-mcp".into(), "none".into()],
            no_delegate: true,
            output_to_stderr: true,
            checked_workspace: Some(ws.to_path_buf()),
            ..Default::default()
        };
        run::prepare(spec.template(), &r).map_err(|e| {
            // Don't tell the caller which folder the other sandbox has.
            if e.downcast_ref::<run::OtherWorkspace>().is_some() {
                other_folder(name)
            } else {
                e
            }
        })?;
        run::sync_into(name, spec.template(), &r)
    }

    fn list(&self) -> Result<Value> {
        let map = self.load();
        let mut lines: Vec<String> = map
            .iter()
            .filter(|(_, d)| self.owns(d))
            .map(|(n, d)| format!("{n}  agent={}  workspace={}", d.agent, d.workspace))
            .collect();
        // The user's own sandboxes: listed so the caller can name them, and
        // marked, since remove_delegation never removes them.
        let runs = self.runs.lock().unwrap();
        for n in &self.sandboxes {
            let state = match runs.get(n) {
                Some(Run {
                    user_agent: Some(agent),
                    result,
                    ..
                }) => {
                    let now = if result.is_none() { "working" } else { "done" };
                    format!("  agent={agent}  last task: {now}")
                }
                _ => String::new(),
            };
            lines.push(format!(
                "{n}  user sandbox (allowed with --allow-sandbox; not removable here){state}"
            ));
        }
        drop(runs);
        // Open chats this caller may ask (DL8): delegate goes there first.
        let primary = self
            .caller_roots()
            .ok()
            .flatten()
            .and_then(|c| c.primary.clone());
        for c in chat::chats() {
            if may_ask(
                &c,
                self.caller.as_deref(),
                primary.as_deref(),
                &self.sandboxes,
            ) {
                lines.push(format!(
                    "{}  open chat of {}  (delegate with agent {} asks it there, where the user sees it)",
                    c.sandbox, c.agent, c.agent
                ));
            }
        }
        if lines.is_empty() {
            return Ok(text("No delegations yet.", false));
        }
        Ok(text(lines.join("\n"), false))
    }

    fn remove(&self, args: &Value) -> Result<Value> {
        let name = args["name"].as_str().unwrap_or_default();
        if self.sandboxes.iter().any(|s| s == name) {
            bail!(
                "{name} is the user's own sandbox (allowed with --allow-sandbox); remove_delegation only removes sandboxes this server created"
            );
        }
        let _g = self.state.lock().unwrap();
        let _host = HostLock::take(&self.state_file)?;
        let mut map = self.load();
        if !map.get(name).is_some_and(|d| self.owns(d)) {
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
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        // Gone already (the user ran `sbx rm`): just forget it.
        if !ok && sandbox_exists(name) {
            bail!("sbx rm {name} failed");
        }
        map.remove(name);
        self.save(&map)?;
        Ok(text(format!("Removed {name}."), false))
    }

    /// Run `cmd`, writing its stdout and stderr to `log` (and, made safe for
    /// a terminal, to `view`, which a Rex pane follows), and kill it after
    /// `timeout`. Only the end of its stdout is kept in memory.
    /// Best effort, beside the run so it never waits on rex: a host pane
    /// that follows `view` and stops when the run ends. Why none opened
    /// goes to the log, in one line.
    fn start_pane(
        &self,
        name: &str,
        view: Option<&Path>,
        sink: &Arc<Sink>,
    ) -> Option<(std::sync::mpsc::Receiver<()>, Instant)> {
        let view = view?;
        let done = view.with_extension("done");
        let _ = std::fs::remove_file(&done);
        let pane = RexPane {
            name: name.to_string(),
            what: TabCommand::Log {
                view: view.to_path_buf(),
                done,
            },
        };
        let sink = sink.clone();
        let (finished, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if let Err(failure) = pane.open() {
                let mut log = sink.log.lock().unwrap_or_else(PoisonError::into_inner);
                let _ = writeln!(log, "rex: {}", failure.note());
            }
            drop(finished);
        });
        Some((rx, Instant::now()))
    }

    /// The run is over: tell the pane. A run that ends while rex is still
    /// at work waits for it, but at most REX_WAIT after the pane was asked
    /// for, so a long run never waits: the pane opens before it is told the
    /// run is done, and the log has the `rex:` line by the time the answer
    /// is read.
    fn end_pane(
        &self,
        attempt: Option<(std::sync::mpsc::Receiver<()>, Instant)>,
        view: Option<&Path>,
    ) {
        if let Some((rx, started)) = attempt {
            let _ = rx.recv_timeout(REX_WAIT.saturating_sub(started.elapsed()));
        }
        if let Some(view) = view {
            let _ = std::fs::write(view.with_extension("done"), "");
        }
    }

    fn run_with_timeout(
        &self,
        name: &str,
        mut cmd: Command,
        timeout: Duration,
        log: &Path,
        view: Option<&Path>,
        note: Option<&str>,
    ) -> Result<RunOutput> {
        let sink = Arc::new(Sink {
            log: Mutex::new(std::fs::File::create(log)?),
            view: view.map(std::fs::File::create).transpose()?.map(Mutex::new),
        });
        if let Some(note) = note {
            sink.text(&format!("{}\n", printable_line(note)));
        }
        let pane_attempt = self.start_pane(name, view, &sink);
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("cannot run sbx exec")?;
        let stdout = child.stdout.take().context("no stdout")?;
        let stderr = child.stderr.take().context("no stderr")?;
        let child = Arc::new(Mutex::new(child));
        self.children
            .lock()
            .unwrap()
            .insert(name.to_string(), child.clone());
        let readers = (
            pump(stdout, sink.clone(), true),
            pump(stderr, sink.clone(), false),
        );
        let start = Instant::now();
        let code = loop {
            if let Some(status) = child.lock().unwrap().try_wait()? {
                break status.code().or(Some(1));
            }
            if start.elapsed() > timeout {
                let mut c = child.lock().unwrap();
                let _ = c.kill();
                let _ = c.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        self.children.lock().unwrap().remove(name);
        let tail = readers.0.join().unwrap_or_default();
        let _ = readers.1.join();
        self.end_pane(pane_attempt, view);
        Ok(RunOutput {
            code,
            stdout: String::from_utf8_lossy(&tail.buf).into_owned(),
            cut: tail.cut,
        })
    }
}

/// A task's time limit. A debug build (the one the shell tests run) takes
/// `SBX_TOOLS_TEST_TIMEOUT_SECS` instead, so a test can time a run out in
/// seconds.
fn time_limit(minutes: u64) -> Duration {
    #[cfg(debug_assertions)]
    if let Some(secs) = std::env::var("SBX_TOOLS_TEST_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return Duration::from_secs(secs);
    }
    Duration::from_secs(minutes * 60)
}

/// How an ACP run that didn't answer ended: with this result, or with an
/// ACP command that isn't there (exited before it said anything), which
/// runs the headless command instead (plan, edge cases).
enum AcpRun {
    Done(Value),
    Fallback(String),
}

/// End an agent's `sbx exec`: its stdin is closed already; some agents
/// (omp, cursor) keep running after that, so kill it after a short grace.
fn close_child(child: &Arc<Mutex<Child>>) {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let mut c = child.lock().unwrap();
        if !matches!(c.try_wait(), Ok(None)) {
            return;
        }
        if Instant::now() > until {
            let _ = c.kill();
            let _ = c.wait();
            return;
        }
        drop(c);
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether the agent's `sbx exec` failed (it has exited by now, or soon).
fn exited_nonzero(child: &Arc<Mutex<Child>>) -> bool {
    matches!(child.lock().unwrap().wait(), Ok(s) if !s.success())
}

/// The last line of a log, short.
fn one_line_tail(log: &Path) -> String {
    let tail = log_tail(log, 600);
    let last = tail.lines().last().unwrap_or("no output").trim();
    last.chars().take(200).collect()
}

/// The error for a workspace that changed between the check and the run.
fn changed(ws: &Path) -> anyhow::Error {
    anyhow!(
        "{} changed after it was checked; the task did not start",
        ws.display()
    )
}

/// Where a delegated task runs.
#[derive(Clone)]
enum Target {
    /// A sandbox this server creates or reuses for this host folder.
    Own(PathBuf),
    /// One of the user's own sandboxes (`--allow-sandbox`): `dir` is the
    /// folder in it to run in. `checked` is the host folder the caller
    /// asked for, if any, checked again right before the run.
    User {
        dir: String,
        checked: Option<PathBuf>,
        /// Its `sbx ls` agent column.
        column: String,
    },
}

/// The error for a sandbox name taken by another folder. It names no path:
/// the caller may not be allowed to know that folder.
fn other_folder(name: &str) -> anyhow::Error {
    anyhow!(
        "sandbox {name} already exists for another folder, so it can't take this task; \
         the user can remove it on the host with `sbx rm {name}`"
    )
}

/// The Rex pane: follow the view, and stop once the run is done ($2 exists)
/// or the server that started it ($3) is gone, which then never writes $2.
/// `kill -0` fails for another user's process, so `/proc` stands in where
/// it exists (a Linux server that runs as its own user).
const REX_PANE: &str = r#"tail -n +1 -f "$1" & t=$!
while [ ! -e "$2" ] && { kill -0 "$3" 2>/dev/null || [ -d "/proc/$3" ]; }; do sleep 1; done
sleep 1; kill "$t" 2>/dev/null; wait"#;

/// The Rex session that holds the panes, one tab per run. The first run
/// that finds none makes it; Rex keeps it, empty, once its tabs close.
const REX_SESSION: &str = "sbx-tools";
/// Longest wait for one `rex` call. rex gives up on its own after 10
/// seconds (`--timeout`); this only stops one that hangs.
const REX_WAIT: Duration = Duration::from_secs(15);
/// Held while a run finds or makes the Rex session, so runs that start
/// together in one server make it once.
static REX_SESSION_LOCK: Mutex<()> = Mutex::new(());

/// What a Rex tab runs: a run's log pane, or a chat opened for the user
/// (DL11). Nothing else: `rex_allowed` refuses any other command.
enum TabCommand {
    /// `REX_PANE`, following the log view `view` until `done` exists.
    Log { view: PathBuf, done: PathBuf },
    /// `sbx-tools run AGENT WORKSPACE`: the agent from `AGENTS`, the
    /// workspace from the caller's own registration.
    Chat {
        exe: PathBuf,
        agent: &'static str,
        workspace: PathBuf,
    },
}

/// A Rex tab named `name` in the `sbx-tools` session, opened without
/// taking focus.
struct RexPane {
    name: String,
    what: TabCommand,
}

impl RexPane {
    /// Open the pane in the session, making the session first if Rex has
    /// none. Rex lets two sessions share a label, so two servers that both
    /// made it leave two: then the oldest gets the pane, the one every
    /// server picks.
    fn open(&self) -> Result<(), RexFailure> {
        let _held = REX_SESSION_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let failure = match rex(&self.window_in(REX_SESSION)) {
            Ok(_) => return Ok(()),
            Err(f) => f,
        };
        // Exit 3: the session target matched no session, or several.
        if failure.code != Some(3) {
            return Err(failure);
        }
        if failure.message.contains("ambiguous") {
            let sessions = rex(&["ls".into(), "--json".into()])?;
            let id = oldest_session(&sessions, REX_SESSION).ok_or(failure)?;
            return rex(&self.window_in(&id)).map(drop);
        }
        rex(&self.new_session()).map(drop)
    }

    /// `rex window new`: a tab in SESSION.
    fn window_in(&self, session: &str) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["window", "new", "-s", session]
            .into_iter()
            .chain(["--focus=false", "--shell=none", &self.name])
            .map(OsString::from)
            .collect();
        args.extend(self.command());
        args
    }

    /// `rex new`: the session, with this pane as its first tab.
    fn new_session(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["new", REX_SESSION, "--window", &self.name, "--shell=none"]
            .into_iter()
            .map(OsString::from)
            .collect();
        args.extend(self.command());
        args
    }

    fn command(&self) -> Vec<OsString> {
        match &self.what {
            TabCommand::Log { view, done } => {
                let mut args: Vec<OsString> = ["--", "/bin/sh", "-c", REX_PANE, "sh"]
                    .into_iter()
                    .map(OsString::from)
                    .collect();
                args.push(view.clone().into());
                args.push(done.clone().into());
                args.push(std::process::id().to_string().into());
                args
            }
            TabCommand::Chat {
                exe,
                agent,
                workspace,
            } => vec![
                "--".into(),
                exe.clone().into(),
                "run".into(),
                (*agent).into(),
                workspace.clone().into(),
            ],
        }
    }
}

/// The only `rex` commands this server runs (DL11): `ls --json`, and a new
/// tab (`window new -s SESSION ...`, or `new sbx-tools --window ...` for the
/// session's first) running the log pane or `sbx-tools run AGENT WORKSPACE`.
/// Never `send`, `send-key`, `capture` or anything that reads or types into
/// a pane.
fn rex_allowed(args: &[OsString]) -> bool {
    let Some(w) = args
        .iter()
        .map(|a| a.to_str())
        .collect::<Option<Vec<&str>>>()
    else {
        return false;
    };
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && l.starts_with(|c: char| c.is_ascii_alphanumeric())
            && l.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    let session_ok = |s: &str| {
        s == REX_SESSION
            || s.strip_prefix("session:").is_some_and(|id| {
                !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
            })
    };
    let command_ok = |cmd: &[&str]| match cmd {
        ["/bin/sh", "-c", script, "sh", view, done, pid] => {
            *script == REX_PANE
                && view.starts_with('/')
                && view.ends_with(".log")
                && Path::new(done) == Path::new(view).with_extension("done")
                && *pid == std::process::id().to_string()
        }
        [exe, "run", agent, ws] => {
            crate::mcp_refresh::command_path().is_ok_and(|p| p == Path::new(exe))
                && AGENTS.iter().any(|a| a.name == *agent && a.chat)
                && ws.starts_with('/')
                && !ws.contains(':')
        }
        _ => false,
    };
    match w.as_slice() {
        ["ls", "--json"] => true,
        [
            "window",
            "new",
            "-s",
            s,
            "--focus=false",
            "--shell=none",
            label,
            "--",
            cmd @ ..,
        ] => session_ok(s) && label_ok(label) && command_ok(cmd),
        ["new", s, "--window", label, "--shell=none", "--", cmd @ ..] => {
            *s == REX_SESSION && label_ok(label) && command_ok(cmd)
        }
        _ => false,
    }
}

/// Why a `rex` call failed: its exit code (None when it didn't run or was
/// stopped) and what it said.
#[derive(Debug)]
struct RexFailure {
    code: Option<i32>,
    message: String,
}

impl RexFailure {
    /// The line for the run's log: the first line of the message without
    /// rex's `Error: `, kept short.
    fn note(&self) -> String {
        let line = self
            .message
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or_default();
        let line = line.strip_prefix("Error: ").unwrap_or(line);
        match line.char_indices().nth(NOTE_CHARS) {
            Some((cut, _)) => format!("{}…", &line[..cut]),
            None if line.is_empty() => match self.code {
                Some(code) => format!("exited with code {code}"),
                None => "failed".to_string(),
            },
            None => line.to_string(),
        }
    }
}

/// Longest `rex:` note in a run's log, in characters.
const NOTE_CHARS: usize = 300;

/// Run `rex ARGS`, when `rex_allowed` lets it, and return its stdout,
/// waiting at most `REX_WAIT`.
fn rex(args: &[OsString]) -> Result<String, RexFailure> {
    if !rex_allowed(args) {
        return Err(RexFailure {
            code: None,
            message: "refused: not a rex command this server runs".to_string(),
        });
    }
    // Its output goes to files, not pipes: on macOS a pipe's close-on-exec
    // flag is set after it is made, so a process another thread starts in
    // that moment (a kept ACP session) can hold the write end, and reading
    // the pipe to its end would wait for that process.
    let capture = || -> std::io::Result<(PathBuf, std::fs::File)> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "sbx-tools-rex-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        Ok((path, file))
    };
    let cannot = |e: std::io::Error| RexFailure {
        code: None,
        message: format!("cannot run: {e}"),
    };
    let (out_path, mut out) = capture().map_err(cannot)?;
    let (err_path, mut err) = match capture() {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&out_path);
            return Err(cannot(e));
        }
    };
    let read_back = |f: &mut std::fs::File, path: &Path| {
        let mut buf = Vec::new();
        let _ = f
            .seek(SeekFrom::Start(0))
            .and_then(|_| f.read_to_end(&mut buf));
        let _ = std::fs::remove_file(path);
        String::from_utf8_lossy(&buf).into_owned()
    };
    let spawned = match (out.try_clone(), err.try_clone()) {
        (Ok(o), Ok(e)) => Command::new("rex")
            .args(args)
            .stdin(Stdio::null())
            .stdout(o)
            .stderr(e)
            .spawn(),
        (Err(e), _) | (_, Err(e)) => Err(e),
    };
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            read_back(&mut out, &out_path);
            read_back(&mut err, &err_path);
            return Err(RexFailure {
                code: None,
                message: if e.kind() == std::io::ErrorKind::NotFound {
                    "not found on PATH".to_string()
                } else {
                    format!("cannot run: {e}")
                },
            });
        }
    };
    let deadline = Instant::now() + REX_WAIT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let (stdout, stderr) = (
        read_back(&mut out, &out_path),
        read_back(&mut err, &err_path),
    );
    match status {
        Some(s) if s.success() => Ok(stdout),
        Some(s) => Err(RexFailure {
            code: s.code(),
            message: stderr,
        }),
        None => Err(RexFailure {
            code: None,
            message: format!("no answer in {} seconds", REX_WAIT.as_secs()),
        }),
    }
}

/// The ID of the oldest session labelled LABEL in `rex ls --json`. Rex
/// session IDs are UUIDv7s, so the oldest sorts first.
fn oldest_session(ls_json: &str, label: &str) -> Option<String> {
    let v: Value = serde_json::from_str(ls_json).ok()?;
    v.get("sessions")?
        .as_array()?
        .iter()
        .filter(|s| s.get("label").and_then(Value::as_str) == Some(label))
        .filter_map(|s| s.get("session_id").and_then(Value::as_str))
        .min()
        .map(str::to_string)
}

/// How a delegated run ended: exit code (None on timeout) and the end of
/// its stdout, `cut` when the start was dropped.
struct RunOutput {
    code: Option<i32>,
    stdout: String,
    cut: bool,
}

/// Where a run's output goes: the full log, and a terminal-safe view for Rex.
struct Sink {
    log: Mutex<std::fs::File>,
    view: Option<Mutex<std::fs::File>>,
}

impl Sink {
    /// The log and view of an ACP run, appended to (a follow-up continues
    /// the transcript), emptied first when `fresh`.
    fn open(log: &Path, view: Option<&Path>, fresh: bool) -> std::io::Result<Sink> {
        let open = |p: &Path| -> std::io::Result<std::fs::File> {
            if fresh {
                std::fs::File::create(p)?;
            }
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
        };
        Ok(Sink {
            log: Mutex::new(open(log)?),
            view: view.map(open).transpose()?.map(Mutex::new),
        })
    }

    /// Transcript text, already free of control characters: the same to
    /// the log and the view.
    fn text(&self, s: &str) {
        let _ = self.log.lock().unwrap().write_all(s.as_bytes());
        if let Some(view) = &self.view {
            let _ = view.lock().unwrap().write_all(s.as_bytes());
        }
    }
}

/// Bytes kept of a run's stdout: enough for the answer, plus a margin.
const KEEP: usize = MAX_OUTPUT + 4096;

/// The end of a stream, at most `KEEP` bytes.
#[derive(Default)]
struct Tail {
    buf: Vec<u8>,
    cut: bool,
}

impl Tail {
    fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
        if self.buf.len() > KEEP {
            let extra = self.buf.len() - KEEP;
            self.buf.drain(..extra);
            self.cut = true;
        }
    }
}

/// Copy `src` into the sink on its own thread; keep its tail if `keep`.
fn pump(
    mut src: impl Read + Send + 'static,
    sink: Arc<Sink>,
    keep: bool,
) -> std::thread::JoinHandle<Tail> {
    std::thread::spawn(move || {
        let (mut tail, mut safe) = (Tail::default(), TerminalSafe::default());
        let mut buf = [0u8; 8192];
        while let Ok(n) = src.read(&mut buf) {
            if n == 0 {
                break;
            }
            let _ = sink.log.lock().unwrap().write_all(&buf[..n]);
            if let Some(view) = &sink.view {
                let _ = view
                    .lock()
                    .unwrap()
                    .write_all(safe.push(&buf[..n]).as_bytes());
            }
            if keep {
                tail.push(&buf[..n]);
            }
        }
        if let Some(view) = &sink.view {
            let _ = view.lock().unwrap().write_all(safe.finish().as_bytes());
        }
        tail
    })
}

/// Turns delegated output into text that is safe to show in a host
/// terminal: drops every control character (ESC, and with it CSI and OSC
/// sequences, BEL, the other C0 controls, DEL and C1) except newline and
/// tab, and shows invalid UTF-8 as U+FFFD. A UTF-8 sequence split between
/// two reads is kept for the next one.
#[derive(Default)]
struct TerminalSafe {
    pending: Vec<u8>,
}

impl TerminalSafe {
    fn push(&mut self, chunk: &[u8]) -> String {
        self.pending.extend_from_slice(chunk);
        let mut out = String::new();
        let mut rest: &[u8] = &self.pending;
        loop {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    keep_printable(s, &mut out);
                    rest = &[];
                    break;
                }
                Err(e) => {
                    let (good, bad) = rest.split_at(e.valid_up_to());
                    keep_printable(&String::from_utf8_lossy(good), &mut out);
                    match e.error_len() {
                        Some(n) => {
                            out.push('\u{FFFD}');
                            rest = &bad[n..];
                        }
                        // Cut off at the end: wait for the rest.
                        None => {
                            rest = bad;
                            break;
                        }
                    }
                }
            }
        }
        self.pending = rest.to_vec();
        out
    }

    fn finish(&mut self) -> String {
        if std::mem::take(&mut self.pending).is_empty() {
            String::new()
        } else {
            "\u{FFFD}".into()
        }
    }
}

/// One line of text, with no control characters.
fn printable_line(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

fn keep_printable(s: &str, out: &mut String) {
    out.extend(
        s.chars()
            .filter(|&c| c == '\n' || c == '\t' || !c.is_control()),
    );
}

/// The last `max` bytes of `path`, from a line start. Reads only the end.
fn log_tail(path: &Path, max: usize) -> String {
    let Ok(mut f) = std::fs::File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max as u64);
    let mut buf = Vec::new();
    if f.seek(SeekFrom::Start(start)).is_err() || f.take(max as u64).read_to_end(&mut buf).is_err()
    {
        return String::new();
    }
    let t = String::from_utf8_lossy(&buf);
    let t = if start == 0 {
        &t[..]
    } else {
        t.split_once('\n').map_or(&t[..], |(_, rest)| rest)
    };
    t.trim().to_string()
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
        Arc::new(Server::new(&roots).unwrap())
    }

    fn open_chat(sandbox: &str, agent: &str, ws: &str, answers: bool) -> chat::Chat {
        chat::Chat {
            sandbox: sandbox.into(),
            agent: agent.into(),
            workspace: Some(ws.into()),
            path: "relay".into(),
            session: None,
            answers,
            pid: 1,
            socket: PathBuf::from("/x"),
        }
    }

    #[test]
    fn a_chat_is_picked_on_the_same_project_or_when_allowed() {
        let p = Path::new("/nonexistent/proj");
        let chats = [
            open_chat("claude-proj", "claude", "/nonexistent/proj", true),
            open_chat("codex-other", "codex", "/nonexistent/other", true),
            open_chat("codex-proj", "codex", "/nonexistent/proj", true),
            open_chat("copilot-proj", "copilot", "/nonexistent/proj", false),
        ];
        let pick = |agent, sandbox, allowed: &[String]| {
            pick_chat(
                &chats,
                agent,
                sandbox,
                Some("claude-proj"),
                Some(p),
                allowed,
            )
            .map(|c| c.sandbox.as_str())
        };
        // Same project: the one on another folder is skipped.
        assert_eq!(pick(Some("codex"), None, &[]), Some("codex-proj"));
        // Never the caller's own chat.
        assert_eq!(pick(Some("claude"), None, &[]), None);
        // A chat whose agent has no delegation server can't answer.
        assert_eq!(pick(Some("copilot"), None, &[]), None);
        // Another project's chat only when allowed (--ask).
        assert_eq!(pick(None, Some("codex-other"), &[]), None);
        assert_eq!(
            pick(None, Some("codex-other"), &["codex-other".to_string()]),
            Some("codex-other")
        );
        // No caller and no allowed name: nothing to ask.
        assert!(pick_chat(&chats, Some("codex"), None, None, None, &[]).is_none());
        assert_eq!(mode_of(&json!({})).unwrap(), Mode::Auto);
        assert_eq!(mode_of(&json!({"mode": "chat"})).unwrap(), Mode::Chat);
        assert!(mode_of(&json!({"mode": "live"})).is_err());
    }

    #[test]
    fn the_framed_message_names_the_tool_and_the_id_twice() {
        let m = framed("omp-proj", "ab12", "Review the diff");
        assert!(m.starts_with("[sbx-tools] omp-proj asks (id ab12):\nReview the diff\n\n"));
        assert!(m.contains("call the answer_delegation tool with id \"ab12\""));
        let long = "é".repeat(MAX_OUTPUT + 5);
        let c = cap_answer(&long);
        assert!(c.ends_with("[cut at 100000 characters]"));
        assert_eq!(c.chars().filter(|&x| x == 'é').count(), MAX_OUTPUT);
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
    fn every_refused_workspace_gets_the_same_answer() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sbxk-refuse-{}", std::process::id()));
        let (root, out) = (tmp.join("root"), tmp.join("out"));
        std::fs::create_dir_all(root.join("proj")).unwrap();
        std::fs::create_dir_all(out.join("dir")).unwrap();
        std::fs::write(out.join("file"), "x").unwrap();
        std::os::unix::fs::symlink(out.join("dir"), root.join("escape")).unwrap();
        std::fs::create_dir_all(root.join("a:b")).unwrap();
        let s = server(vec![root.clone()]);
        let p = |x: &Path| x.to_str().unwrap().to_string();
        for asked in [
            p(&out.join("missing")),
            p(&out.join("file")),
            p(&out.join("dir")),
            p(&root.join("escape")),
            p(&root.join("a:b")),
            format!("{}/../out/dir", root.display()),
            "relative".to_string(),
        ] {
            let e = s.workspace("omp", Some(&asked)).unwrap_err().to_string();
            assert_eq!(
                e,
                format!(
                    "{asked} is not a folder inside the allowed folders (give an absolute path, without ':')"
                )
            );
        }
        assert_eq!(
            s.workspace("omp", Some(&format!("{}/./proj", root.display())))
                .unwrap(),
            root.join("proj")
        );
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_root_registered_through_a_symlink_takes_either_spelling() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sbxk-spell-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("real/proj")).unwrap();
        std::os::unix::fs::symlink(tmp.join("real"), tmp.join("link")).unwrap();
        let s = server(vec![tmp.join("link")]);
        let want = tmp.join("real/proj");
        for asked in [tmp.join("link/proj"), tmp.join("real/proj")] {
            assert_eq!(s.workspace("omp", asked.to_str()).unwrap(), want);
        }
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn caller_roots_are_its_read_write_workspaces() {
        // The shape `sbx ls --json` prints for a sandbox `sbx-tools run`
        // made: the project, a read-only reference, the staging mounts and
        // a folder mounted elsewhere in the sandbox.
        let listing = json!([{"name": "claude-proj", "agent": "claude", "workspaces": [
            "/w/proj", "/w/ref:ro", "/c/config:/run/host-config:ro",
            "/c/auth:/run/host-auth:ro", "/w/data:/data", "/w/odd:x:y"
        ]}]);
        let info = find_sandbox(&listing, "claude-proj").unwrap();
        assert_eq!(writable_workspaces(&info), ["/w/proj", "/w/data"]);
        let ro_first = SandboxInfo {
            agent: "claude".into(),
            workspaces: vec!["/w/ref:ro".into(), "/w/proj".into()],
        };
        assert_eq!(writable_workspaces(&ro_first), ["/w/proj"]);
    }

    /// A server for `--caller box` whose workspaces were already read.
    fn caller_server(roots: Vec<PathBuf>, primary: Option<PathBuf>) -> Arc<Server> {
        let mut s = Server::new(&[]).unwrap();
        s.caller = Some("box".into());
        let c = CallerRoots {
            spellings: roots.clone(),
            roots,
            primary,
        };
        s.caller_roots.set(c).unwrap();
        Arc::new(s)
    }

    #[test]
    fn delegate_defaults_to_the_callers_primary_workspace() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sbxk-caller-{}", std::process::id()));
        let (proj, data) = (tmp.join("proj"), tmp.join("data"));
        std::fs::create_dir_all(proj.join("sub")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let s = caller_server(vec![proj.clone(), data.clone()], Some(proj.clone()));
        assert_eq!(s.workspace("codex", None).unwrap(), proj);
        assert_eq!(s.workspace("codex", Some("")).unwrap(), proj);
        // Any of its read-write workspaces, and folders inside them.
        assert_eq!(
            s.workspace("codex", proj.join("sub").to_str()).unwrap(),
            proj.join("sub")
        );
        assert_eq!(s.workspace("codex", data.to_str()).unwrap(), data);
        assert!(s.workspace("codex", tmp.to_str()).is_err());
        // A caller whose primary workspace is read-only names no default.
        let ro = caller_server(vec![data.clone()], None);
        let e = ro.workspace("codex", None).unwrap_err().to_string();
        assert!(
            e.contains("read-only or gone") && e.contains("scratch"),
            "{e}"
        );
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn instructions_and_schema_say_when_and_where_to_delegate() {
        let text = instructions(Some("claude-app"));
        assert!(text.contains("ask codex to review this"), "{text}");
        assert!(text.contains("waits up to 30 seconds"), "{text}");
        assert!(
            text.contains("your own project folder (the workspace of sandbox claude-app)"),
            "{text}"
        );
        assert!(instructions(None).contains("an empty scratch folder"));
        let t = tools(&[], Some("claude-app"));
        let delegate = &t[0];
        assert!(
            delegate["description"]
                .as_str()
                .unwrap()
                .contains("second opinion")
        );
        let props = &delegate["inputSchema"]["properties"];
        assert_eq!(props["wait_seconds"]["maximum"], json!(MAX_WAIT_SECS));
        let ws = props["workspace"]["description"].as_str().unwrap();
        assert!(
            ws.contains("sandbox claude-app") && ws.contains("\"scratch\""),
            "{ws}"
        );
        assert_eq!(delegate_wait(&json!({})), 30);
        assert_eq!(delegate_wait(&json!({"wait_seconds": 90})), MAX_WAIT_SECS);
    }

    #[test]
    fn caller_must_look_like_a_sandbox_name() {
        assert_eq!(caller_name("claude-my.proj_1").unwrap(), "claude-my.proj_1");
        for bad in ["", "-x", "--allow-root", "a/b", "a b", "a:b"] {
            assert!(caller_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn lexical_resolves_dots_by_name() {
        assert_eq!(
            lexical(Path::new("/a/./b/../c")),
            Some(PathBuf::from("/a/c"))
        );
        assert_eq!(lexical(Path::new("/../..")), Some(PathBuf::from("/")));
        assert_eq!(lexical(Path::new("a/b")), None);
    }

    #[test]
    fn terminal_safe_drops_controls_and_keeps_text() {
        let mut t = TerminalSafe::default();
        let raw = "a\x1b]52;c;eA==\x07b\x1b[2Jc\u{9b}d\u{11b}e\tf\r\n\x7f".as_bytes();
        // Fed one byte at a time, so every UTF-8 sequence is split.
        let mut got: String = raw.iter().map(|b| t.push(&[*b])).collect();
        got.push_str(&t.finish());
        assert_eq!(got, "a]52;c;eA==b[2Jcd\u{11b}e\tf\n");
        // Bytes that are not UTF-8 (an 8-bit CSI among them) become U+FFFD.
        let mut t = TerminalSafe::default();
        assert_eq!(t.push(b"x\x9by\xc4"), "x\u{FFFD}y");
        assert_eq!(t.finish(), "\u{FFFD}");
    }

    #[test]
    fn tail_keeps_only_the_end() {
        let mut t = Tail::default();
        for _ in 0..100 {
            t.push(&[b'x'; 8192]);
        }
        t.push(b"END");
        assert!(t.cut);
        assert_eq!(t.buf.len(), KEEP);
        assert!(t.buf.ends_with(b"xEND"));
    }

    fn failure(code: Option<i32>, message: &str) -> RexFailure {
        RexFailure {
            code,
            message: message.to_string(),
        }
    }

    #[test]
    fn rex_note_is_the_first_line_without_the_error_prefix() {
        let f = failure(
            Some(3),
            "\nError: session target \"sbx-tools\" is ambiguous\n  sbx-tools  …93320d\n",
        );
        assert_eq!(f.note(), "session target \"sbx-tools\" is ambiguous");
    }

    #[test]
    fn rex_note_names_the_exit_code_when_rex_said_nothing() {
        assert_eq!(failure(Some(5), " \n").note(), "exited with code 5");
    }

    #[test]
    fn rex_note_is_cut_on_a_char_boundary() {
        let note = failure(Some(1), &"é".repeat(NOTE_CHARS + 10)).note();
        assert_eq!(note.chars().count(), NOTE_CHARS + 1);
        assert!(note.ends_with('…'));
    }

    #[test]
    fn oldest_session_picks_the_lowest_id_with_the_label() {
        let ls = r#"{"sessions":[
            {"session_id":"session:01a2-0002","label":"sbx-tools"},
            {"session_id":"session:01a2-0000","label":"work"},
            {"session_id":"session:01a2-0001","label":"sbx-tools"}]}"#;
        assert_eq!(
            oldest_session(ls, "sbx-tools").as_deref(),
            Some("session:01a2-0001")
        );
    }

    #[test]
    fn oldest_session_is_none_without_a_match_or_json() {
        assert_eq!(oldest_session(r#"{"sessions":[]}"#, "sbx-tools"), None);
        assert_eq!(oldest_session("Error: nope", "sbx-tools"), None);
    }

    /// Every argv the server builds for `rex` passes the allowlist, and
    /// nothing else does (DL11).
    #[test]
    fn only_the_rex_commands_the_server_builds_are_allowed() {
        let exe = crate::mcp_refresh::command_path().unwrap();
        let panes = [
            RexPane {
                name: "dlg-omp-proj".into(),
                what: TabCommand::Log {
                    view: "/c/delegations/dlg-omp-proj.rex.log".into(),
                    done: "/c/delegations/dlg-omp-proj.rex.done".into(),
                },
            },
            RexPane {
                name: "codex-proj".into(),
                what: TabCommand::Chat {
                    exe: exe.clone(),
                    agent: "codex",
                    workspace: "/srv/dev/proj".into(),
                },
            },
        ];
        for p in &panes {
            for args in [
                p.window_in(REX_SESSION),
                p.window_in("session:01a2-0001"),
                p.new_session(),
            ] {
                assert!(rex_allowed(&args), "{args:?}");
            }
        }
        assert!(rex_allowed(&["ls".into(), "--json".into()]));
        let os = |w: &[&str]| -> Vec<OsString> { w.iter().map(OsString::from).collect() };
        let e = exe.to_str().unwrap();
        for bad in [
            os(&["send", "-b", "x", "rm -rf ~"]),
            os(&["send-key", "-b", "x", "enter"]),
            os(&["capture", "-b", "x"]),
            os(&[
                "window",
                "new",
                "-s",
                "sbx-tools",
                "--focus=false",
                "--shell=none",
                "t",
                "--",
                "/bin/sh",
                "-c",
                "id",
            ]),
            os(&[
                "window",
                "new",
                "-s",
                "work",
                "--focus=false",
                "--shell=none",
                "t",
                "--",
                e,
                "run",
                "codex",
                "/w",
            ]),
            os(&[
                "window",
                "new",
                "-s",
                "sbx-tools",
                "--focus=false",
                "--shell=none",
                "t",
                "--",
                e,
                "run",
                "shell",
                "/w",
            ]),
            os(&[
                "window",
                "new",
                "-s",
                "sbx-tools",
                "--focus=false",
                "--shell=none",
                "t",
                "--",
                e,
                "run",
                "codex",
                "w",
            ]),
            os(&[
                "window",
                "new",
                "-s",
                "sbx-tools",
                "--focus=false",
                "--shell=none",
                "t",
                "--",
                e,
                "run",
                "codex",
                "/w:/x",
            ]),
            os(&[
                "window",
                "new",
                "-s",
                "sbx-tools",
                "--focus=false",
                "--shell=none",
                "t",
                "--",
                "/usr/bin/env",
                "run",
                "codex",
                "/w",
            ]),
            os(&[
                "window",
                "new",
                "-s",
                "sbx-tools",
                "--focus=false",
                "--shell=none",
                "--bad",
                "--",
                e,
                "run",
                "codex",
                "/w",
            ]),
            os(&[
                "window",
                "new",
                "-s",
                "sbx-tools",
                "--shell=none",
                "t",
                "--",
                e,
                "run",
                "codex",
                "/w",
            ]),
            os(&[
                "new",
                "other",
                "--window",
                "t",
                "--shell=none",
                "--",
                e,
                "run",
                "codex",
                "/w",
            ]),
        ] {
            assert!(!rex_allowed(&bad), "{bad:?}");
        }
        // rex() refuses before running anything.
        let refused = rex(&os(&["capture", "-b", "x"])).unwrap_err();
        assert_eq!(refused.code, None);
        assert!(refused.message.starts_with("refused"));
    }

    #[test]
    fn rex_pane_args_open_a_named_tab_without_focus() {
        let pane = RexPane {
            name: "dlg-omp-proj".into(),
            what: TabCommand::Log {
                view: "/v.rex.log".into(),
                done: "/v.rex.done".into(),
            },
        };
        let args = pane.window_in("sbx-tools");
        let words: Vec<&str> = args.iter().map(|a| a.to_str().unwrap()).collect();
        let pid = std::process::id().to_string();
        assert_eq!(
            words,
            [
                "window",
                "new",
                "-s",
                "sbx-tools",
                "--focus=false",
                "--shell=none",
                "dlg-omp-proj",
                "--",
                "/bin/sh",
                "-c",
                REX_PANE,
                "sh",
                "/v.rex.log",
                "/v.rex.done",
                &pid,
            ]
        );
    }

    #[test]
    fn log_tail_reads_the_end_from_a_line_start() {
        let f = std::env::temp_dir().join(format!("sbxk-tail-{}.log", std::process::id()));
        std::fs::write(&f, format!("{}\nsecond line\nlast\n", "x".repeat(10_000))).unwrap();
        assert_eq!(log_tail(&f, 20), "second line\nlast");
        assert_eq!(
            log_tail(&f, 100_000).len(),
            10_000 + "\nsecond line\nlast".len()
        );
        std::fs::remove_file(&f).unwrap();
        assert_eq!(log_tail(&f, 20), "");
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
            tools(&[], None)[0]["inputSchema"]["properties"]["agent"]["enum"],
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
            .filter(|a| *a != "shell" && acp_agent(a) == *a)
            .collect();
        let mut names = agent_names();
        want.sort_unstable();
        names.sort_unstable();
        assert_eq!(names, want);
        // Every row has an ACP command (DL17); claude and codex take it
        // from their templates, which are in `stage::TEMPLATES`.
        for a in &AGENTS {
            assert!(!a.acp.is_empty(), "{} has no ACP command", a.name);
            if let Some(t) = a.template {
                assert!(crate::stage::TEMPLATES.contains(&t), "{t}");
                assert_eq!(acp_agent(t), a.name);
            }
        }
    }

    #[test]
    fn claude_and_codex_need_their_template_for_acp() {
        let claude = agent_spec("claude").unwrap();
        assert!(claude.carries_acp("claude-acp"));
        assert!(claude.carries_acp("ghcr.io/ricardodantas/sbx-tools/claude-acp:1"));
        assert!(!claude.carries_acp("claude"));
        assert!(agent_spec("omp").unwrap().carries_acp("omp"));
        assert_eq!(claude.template(), "claude-acp");
        assert_eq!(agent_spec("copilot").unwrap().template(), "copilot");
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

    #[test]
    fn allow_sandbox_takes_sandbox_names_but_not_this_servers_own() {
        let names = |v: &[&str]| {
            allowed_sandbox_names(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(
            names(&["omp-sbx", "My_box.1", "omp-sbx"]).unwrap(),
            ["omp-sbx", "My_box.1"]
        );
        for bad in [
            "",
            "-x",
            "--help",
            ".x",
            "a/b",
            "a b",
            "a:b",
            "dlg-omp-app",
            "DLG-x",
        ] {
            assert!(names(&[bad]).is_err(), "{bad:?}");
        }
        assert!(names(&[&"a".repeat(64)]).is_err());
    }

    #[test]
    fn finds_a_sandbox_in_sbx_ls_json() {
        // The shape `sbx ls --json` prints (sbx 0.56), and an object form.
        let listing = json!([
            {"name": "other-box", "agent": "claude", "workspaces": ["/w/other"]},
            {"name": "omp-sbx", "id": "x", "agent": "omp", "status": "stopped",
             "mounts": ["/w/p:/w/p"], "workspaces": ["/w/p", "/c:/run/host-config:ro"]}
        ]);
        let want = SandboxInfo {
            agent: "omp".into(),
            workspaces: vec!["/w/p".into(), "/c:/run/host-config:ro".into()],
        };
        assert_eq!(find_sandbox(&listing, "omp-sbx"), Some(want));
        assert_eq!(find_sandbox(&listing, "nope"), None);
        let wrapped = json!({"sandboxes": [{"name": "box-b", "agent": "kiro"}]});
        assert_eq!(find_sandbox(&wrapped, "box-b").unwrap().agent, "kiro");
        assert_eq!(find_sandbox(&json!("text"), "box-b"), None);
    }

    #[test]
    fn reads_the_agent_column_as_an_agent_or_a_template_image() {
        let agent = |c: &str| agent_of_sandbox("box", c).map(|a| a.name);
        for name in agent_names() {
            assert_eq!(agent(name).unwrap(), name);
        }
        assert_eq!(
            agent("ghcr.io/ricardodantas/sbx-tools/omp:1").unwrap(),
            "omp"
        );
        assert_eq!(agent("example.com/x/agy@sha256:abc").unwrap(), "agy");
        assert_eq!(agent("claude-acp").unwrap(), "claude");
        assert_eq!(
            agent("ghcr.io/ricardodantas/sbx-tools/codex-acp:1").unwrap(),
            "codex"
        );
        // Only the templates are read from an image reference.
        assert!(agent("example.com/x/copilot:1").is_err());
        let shell = agent("shell").unwrap_err().to_string();
        assert!(shell.contains("no agent"), "{shell}");
        let other = agent("gemini").unwrap_err().to_string();
        assert!(other.contains("omp, agy, claude"), "{other}");
    }

    #[test]
    fn reads_workspace_entries() {
        assert_eq!(workspace_mount("/a/b"), Some(("/a/b", "/a/b")));
        assert_eq!(workspace_mount("/a/b:ro"), Some(("/a/b", "/a/b")));
        assert_eq!(
            workspace_mount("/a:/run/host-config:ro"),
            Some(("/a", "/run/host-config"))
        );
        assert_eq!(workspace_mount("/a:b:/c:/d"), None);
        assert_eq!(workspace_mount("rel"), None);
    }

    #[test]
    fn a_folder_counts_only_inside_a_workspace_mounted_at_the_same_path() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sbxk-mounted-{}", std::process::id()));
        let (proj, conf) = (tmp.join("proj"), tmp.join("conf"));
        std::fs::create_dir_all(proj.join("sub")).unwrap();
        std::fs::create_dir_all(&conf).unwrap();
        let info = SandboxInfo {
            agent: "omp".into(),
            workspaces: vec![
                format!("{}/./proj:ro", tmp.display()),
                format!("{}:/run/host-config:ro", conf.display()),
            ],
        };
        // Named the way the sandbox mounted it.
        assert_eq!(
            mounted_at(&info, &proj.join("sub")),
            Some(format!("{}/./proj/sub", tmp.display()))
        );
        assert_eq!(mounted_at(&info, &conf), None);
        assert_eq!(mounted_at(&info, &tmp), None);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_named_sandbox_needs_allow_sandbox_and_is_never_removed() {
        let mut s = Server::new(&[]).unwrap();
        let none = Arc::new(Server::new(&[]).unwrap())
            .delegate(&json!({"sandbox": "omp-sbx", "task": "x"}))
            .unwrap_err()
            .to_string();
        assert!(none.contains("--allow-sandbox omp-sbx"), "{none}");
        s.sandboxes = vec!["omp-sbx".into()];
        let s = Arc::new(s);
        let other = s
            .delegate(&json!({"sandbox": "mine", "agent": "omp", "task": "x"}))
            .unwrap_err()
            .to_string();
        assert!(other.contains("allowed: omp-sbx"), "{other}");
        let rm = s
            .remove(&json!({"name": "omp-sbx"}))
            .unwrap_err()
            .to_string();
        assert!(rm.contains("user's own sandbox"), "{rm}");
    }

    #[test]
    fn schema_names_the_allowed_sandboxes() {
        let t = tools(&["omp-sbx".into()], None);
        let schema = &t[0]["inputSchema"];
        assert_eq!(schema["required"], json!(["task"]));
        let help = schema["properties"]["sandbox"]["description"]
            .as_str()
            .unwrap();
        assert!(help.contains("Allowed: omp-sbx."), "{help}");
        assert!(help.contains("MCP servers"), "{help}");
        let none = tools(&[], None);
        let help = none[0]["inputSchema"]["properties"]["sandbox"]["description"]
            .as_str()
            .unwrap();
        assert!(help.contains("--allow-sandbox NAME"), "{help}");
    }
}
