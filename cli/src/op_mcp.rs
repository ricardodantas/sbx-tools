//! `sbx-tools op-mcp`: a stdio MCP server that runs on the host, signed in
//! to 1Password as a **service account** only, registered with sbx's MCP
//! gateway (`sbx mcp add 1password --command sbx-tools --args op-mcp,...`).
//! Agents in sandboxes find secrets (names and `op://` references) and store
//! new ones through it, wherever the service account may write (D-OP13),
//! and **never get a secret value back**: no tool
//! returns one, and `op` errors are scrubbed of every value the call
//! handled. Agents put `op://` references in config, and the user or CI
//! resolves them outside the sandbox (`op run`, `op inject`). The service
//! account token stays in this process. Design:
//! docs/1password-mcp-plan.md (D-OP11).
//!
//! Every `op` child runs with a cleaned environment (only the service
//! account token, a private config dir as `OP_CONFIG_DIR` and `HOME`), so
//! your own sessions and the desktop app integration can't be used. Secret
//! values never go on an `op` command line and never into the audit log.

use crate::mcp_common::{self, Handler, text};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// One `op` call; sbx's gateway drops a tool call after about 50 seconds.
const OP_TIMEOUT: Duration = Duration::from_secs(30);
/// Resolving `--token-ref` may wait for the user to unlock 1Password.
const TOKEN_REF_TIMEOUT: Duration = Duration::from_secs(120);
/// How long `mise which op` may take at start-up.
const MISE_WHICH_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_FIELDS: usize = 50;
const MAX_NAME: usize = 200;
const MAX_VALUE: usize = 10 * 1024;
const GENERATED_LEN: usize = 32;
/// The longest error text an agent gets back.
const MAX_ERROR: usize = 500;
/// A token prefix this long left at the end of a cut error is hidden too.
const MIN_SECRET_PREFIX: usize = 8;
/// The `op` request budget per server process (sbx starts one per
/// sandbox): a burst of this many, refilled at this many a minute. Each
/// `op` run spends the service account's shared request quota.
const OP_BURST: f64 = 30.0;
const OP_PER_MINUTE: f64 = 30.0;
/// How long `op environment list` is reused.
const ENV_LIST_TTL: Duration = Duration::from_secs(30);

pub struct Options {
    pub token_ref: Option<String>,
    pub token_file: Option<PathBuf>,
    pub vaults: Vec<String>,
    pub environments: Vec<String>,
    pub op_bin: Option<PathBuf>,
    pub name: Option<String>,
}

/// The write flags before 1.13.0 (D-OP13). Registrations made then still
/// pass them, so they are accepted and ignored, with one line on stderr.
pub const IGNORED_WRITE_FLAGS: [&str; 4] = [
    "--allow-write",
    "--write-vault",
    "--write-environment",
    "--allow-create-environment",
];

/// The one stderr line for the old write flags that were given, if any.
pub fn ignored_flags_note(given: &[&str]) -> Option<String> {
    let list = match given {
        [] => return None,
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    Some(format!(
        "ignoring {list}: writes follow the service account's permissions in 1Password since 1.13.0; for a read-only server, give the service account read-only access"
    ))
}

/// A vault or Environment: what `op ... list --format json` gives.
#[derive(Clone, Debug, PartialEq)]
struct Named {
    id: String,
    name: String,
}

impl Named {
    fn matches(&self, s: &str) -> bool {
        self.id == s || self.name.eq_ignore_ascii_case(s)
    }
}

/// A refusal by this server's rules (logged as `denied`), as opposed to an
/// `op` failure (logged as `error`).
#[derive(Debug)]
struct Denied(String);

impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Denied {}

fn denied(msg: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Denied(msg.into()))
}

/// A token bucket: `capacity` runs at once, refilled at `per_sec`.
struct Budget {
    capacity: f64,
    per_sec: f64,
    state: Mutex<(f64, Instant)>,
}

impl Budget {
    fn new(capacity: f64, per_minute: f64) -> Budget {
        Budget {
            capacity,
            per_sec: per_minute / 60.0,
            state: Mutex::new((capacity, Instant::now())),
        }
    }

    fn take(&self) -> Result<()> {
        self.take_at(Instant::now())
    }

    /// Spend one run at `now`, or say how long until one is free.
    fn take_at(&self, now: Instant) -> Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (left, last) = *state;
        let left = (left + now.saturating_duration_since(last).as_secs_f64() * self.per_sec)
            .min(self.capacity);
        if left >= 1.0 {
            *state = (left - 1.0, now);
            return Ok(());
        }
        *state = (left, now);
        let wait = ((1.0 - left) / self.per_sec).ceil().max(1.0);
        Err(denied(format!(
            "rate limited: this server makes at most {} 1Password requests a minute, to spare the service account's quota; retry in {wait}s",
            self.per_sec * 60.0
        )))
    }
}

/// Runs `op` as the service account and nothing else.
struct Op {
    bin: PathBuf,
    token: String,
    config_dir: PathBuf,
    path: Option<OsString>,
    tmpdir: Option<OsString>,
    budget: Budget,
}

impl Op {
    fn command(&self) -> Command {
        let mut c = Command::new(&self.bin);
        c.env_clear()
            .env("HOME", &self.config_dir)
            .env("OP_CONFIG_DIR", &self.config_dir)
            .env("OP_SERVICE_ACCOUNT_TOKEN", &self.token)
            .env("OP_BIOMETRIC_UNLOCK_ENABLED", "false");
        if let Some(p) = &self.path {
            c.env("PATH", p);
        }
        if let Some(t) = &self.tmpdir {
            c.env("TMPDIR", t);
        }
        c
    }

    /// Run `op ARGS`, feeding `input` on stdin; its stdout, or an error
    /// carrying its cleaned-up stderr.
    fn run(&self, args: &[&str], input: Option<&[u8]>) -> Result<String> {
        self.budget.take()?;
        let mut c = self.command();
        c.args(args);
        run_with_timeout(c, input, OP_TIMEOUT)
    }

    fn json(&self, args: &[&str], input: Option<&[u8]>) -> Result<Value> {
        let out = self.run(args, input)?;
        serde_json::from_str(&out).context("op returned something that isn't JSON")
    }
}

/// Run `cmd` with `input` on stdin, kill it after `timeout`.
fn run_with_timeout(mut cmd: Command, input: Option<&[u8]>, timeout: Duration) -> Result<String> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("cannot run {}", cmd.get_program().to_string_lossy()))?;
    if let Some(data) = input {
        let mut stdin = child.stdin.take().unwrap();
        let data = data.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
    }
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let out = out_reader.join().unwrap_or_default();
    let err = clean_stderr(&err_reader.join().unwrap_or_default());
    match status {
        None => bail!("op took longer than {} seconds", timeout.as_secs()),
        Some(s) if s.success() => Ok(out),
        Some(_) if err.is_empty() => bail!("op failed"),
        Some(_) => bail!("op: {err}"),
    }
}

/// op's stderr without the notice a custom config dir prints, and without
/// the `[ERROR] 2026/01/02 15:04:05 ` prefix.
fn clean_stderr(err: &str) -> String {
    err.lines()
        .filter(|l| !l.contains("non-standard location"))
        .map(|l| {
            let l = l.trim();
            match l.strip_prefix("[ERROR] ") {
                Some(rest) => rest.splitn(3, ' ').nth(2).unwrap_or(rest),
                None => l,
            }
        })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A parsed `op://vault/item[/section]/field[?attribute=otp]` reference.
#[derive(Debug, PartialEq)]
struct Reference {
    vault: String,
    item: String,
    section: Option<String>,
    field: String,
    query: Option<String>,
}

impl Reference {
    fn parse(s: &str) -> Result<Reference> {
        let bad = |why: &str| denied(format!("{s}: {why}"));
        let rest = s
            .strip_prefix("op://")
            .ok_or_else(|| bad("a reference starts with op://"))?;
        if s.len() > 4 * MAX_NAME || s.chars().any(char::is_control) {
            return Err(bad("not a valid reference"));
        }
        let (path, query) = match rest.split_once('?') {
            Some((p, q)) => {
                if !matches!(q, "attribute=otp" | "attribute=totp") {
                    return Err(bad("the only query allowed is ?attribute=otp"));
                }
                (p, Some(q.to_string()))
            }
            None => (rest, None),
        };
        let parts: Vec<&str> = path.split('/').collect();
        if !(3..=4).contains(&parts.len()) || parts.iter().any(|p| p.trim().is_empty()) {
            return Err(bad(
                "expected op://vault/item/field or op://vault/item/section/field",
            ));
        }
        Ok(Reference {
            vault: parts[0].to_string(),
            item: parts[1].to_string(),
            section: (parts.len() == 4).then(|| parts[2].to_string()),
            field: parts[parts.len() - 1].to_string(),
            query,
        })
    }
}

struct Server {
    op: Op,
    label: String,
    vaults: Vec<Named>,
    /// IDs of the vaults the service account may write items in, from
    /// `op vault list --permission write_items` at start; `None` if that
    /// failed. Only for showing: 1Password decides each write (D-OP13).
    writable_vaults: Option<HashSet<String>>,
    /// `--environment`, resolved at start; empty means every one the
    /// service account sees.
    environments: Vec<Named>,
    /// Environments this server process created, allowed beside
    /// `--environment`.
    created_environments: Mutex<Vec<Named>>,
    /// Vaults this server process created with `op_create_vault`, by the ID
    /// `op` returned: allowed beside `--vault`, and writable (the service
    /// account gets access to a vault it makes).
    created_vaults: Mutex<Vec<Named>>,
    /// The last `op environment list`, and when it ran.
    env_cache: Mutex<Option<(Instant, Vec<Named>)>>,
    audit: PathBuf,
    audit_lock: Mutex<()>,
}

pub fn serve(opts: Options) -> Result<()> {
    let (server, config_dir) = open(opts)?;
    let result = mcp_common::serve(server);
    let _ = std::fs::remove_dir_all(&config_dir);
    result
}

/// Check the flags, read the token, sign in as the service account and
/// resolve the vaults: everything `serve` does before it reads requests.
/// Returns the server and its private config folder, which the caller
/// removes when done.
fn open(opts: Options) -> Result<(Arc<Server>, PathBuf)> {
    let bin = resolve_shim(opts.op_bin.clone().unwrap_or_else(|| PathBuf::from("op")));
    let token = load_token(&opts, &bin)?;
    let dir = mcp_common::cache_dir()?.join("op-mcp");
    std::fs::create_dir_all(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    remove_stale_run_dirs(&dir);
    let config_dir = dir.join(format!("run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&config_dir);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&config_dir)
        .with_context(|| format!("cannot create {}", config_dir.display()))?;
    let op = Op {
        bin,
        token,
        config_dir: config_dir.clone(),
        path: std::env::var_os("PATH"),
        tmpdir: std::env::var_os("TMPDIR"),
        budget: Budget::new(OP_BURST, OP_PER_MINUTE),
    };
    match start(opts, op, dir.join("audit.log")) {
        Ok(server) => Ok((server, config_dir)),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&config_dir);
            Err(e)
        }
    }
}

/// Remove the `run-<pid>` folders of servers that are gone. A server ended
/// by a signal never removes its own; this runs at the next start, without
/// a signal handler.
fn remove_stale_run_dirs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|n| n.strip_prefix("run-"))
            .filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        else {
            continue;
        };
        if pid == std::process::id().to_string() {
            continue;
        }
        let alive = Command::new("kill")
            .args(["-0", pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !alive {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

pub struct AddOptions {
    pub server: Options,
    pub replace: bool,
    pub check: bool,
    pub dry_run: bool,
}

const NO_TOKEN: &str = "no service account token: pass --token-ref op://... or --token-file PATH, or set OP_SERVICE_ACCOUNT_TOKEN";

/// Shown when `add` registers without a token flag (D-OP1, probe 0.1).
const DAEMON_NOTE: &str = "Note: the server reads OP_SERVICE_ACCOUNT_TOKEN from sbx's daemon environment when a sandbox starts it, not from this shell, so sbx's daemon must have been started with the variable set. If it wasn't, use --token-ref or --token-file instead.";

/// `sbx-tools op-mcp add`: check the setup, then `sbx mcp add` the server
/// with the right `--args`, so nobody writes that comma list by hand.
pub fn add(mut a: AddOptions) -> Result<()> {
    let o = &mut a.server;
    let name = o.name.clone().unwrap_or_else(|| "1password".into());
    if let Some(r) = &o.token_ref {
        Reference::parse(r).map_err(|e| anyhow!("--token-ref: {e}"))?;
    }
    // With no token flag the server falls back to OP_SERVICE_ACCOUNT_TOKEN.
    // The check below reads it like any token; it never goes into --args.
    let from_env = o.token_ref.is_none() && o.token_file.is_none();
    if from_env && std::env::var("OP_SERVICE_ACCOUNT_TOKEN").map_or(true, |t| t.trim().is_empty()) {
        bail!("{NO_TOKEN}");
    }
    // sbx starts the server from its daemon, in another folder.
    for p in [&mut o.token_file, &mut o.op_bin].into_iter().flatten() {
        if p.components().count() > 1 || p.is_absolute() {
            *p = std::path::absolute(&*p)?;
        }
    }
    let args = server_args(o, &name);
    let sbx = crate::run::sbx_bin();
    let command = self_path()?;
    let add_cmd = [
        sbx.clone(),
        "mcp".into(),
        "add".into(),
        name.clone(),
        "--command".into(),
        command.to_string_lossy().into_owned(),
        "--args".into(),
        csv_join(&args),
    ];
    if a.dry_run {
        if a.replace {
            println!("+ {}", shell_words(&[&sbx, "mcp", "rm", "--force", &name]));
        }
        let words: Vec<&str> = add_cmd.iter().map(String::as_str).collect();
        println!("+ {}", shell_words(&words));
        if from_env {
            eprintln!("{DAEMON_NOTE}");
        }
        return Ok(());
    }
    let exists = registered(&sbx)?.contains(&name);
    if exists && !a.replace {
        bail!(
            "sbx already has an MCP server called {name}. Add --replace to register it again, or --name to pick another name"
        );
    }
    if a.check {
        eprintln!("Checking the service account and vaults...");
        let (server, config_dir) = open(clone_options(o))?;
        let _ = std::fs::remove_dir_all(&config_dir);
        eprintln!("{}", server.summary());
    }
    if exists {
        run_sbx(&[&sbx, "mcp", "rm", "--force", &name])?;
    }
    let words: Vec<&str> = add_cmd.iter().map(String::as_str).collect();
    run_sbx(&words)?;
    println!(
        "Registered {name}. Use it in a new sandbox:\n  sbx run claude --static-mcp {name}\nor in one that runs:\n  sbx mcp load {name} --sandbox NAME"
    );
    if exists {
        println!(
            "Sandboxes that had {name} loaded lose it until you load it again: sbx mcp unload {name} --sandbox NAME, then sbx mcp load {name} --sandbox NAME"
        );
    }
    println!(
        "A sandbox created without --static-mcp can add any registered server itself, this one included."
    );
    if from_env {
        eprintln!("{DAEMON_NOTE}");
    }
    Ok(())
}

fn clone_options(o: &Options) -> Options {
    Options {
        token_ref: o.token_ref.clone(),
        token_file: o.token_file.clone(),
        vaults: o.vaults.clone(),
        environments: o.environments.clone(),
        op_bin: o.op_bin.clone(),
        name: o.name.clone(),
    }
}

/// The server's own flags, as `sbx mcp add --args` takes them.
fn server_args(o: &Options, name: &str) -> Vec<String> {
    let mut v = vec!["op-mcp".to_string()];
    let mut push = |flag: &str, value: String| {
        v.push(flag.into());
        v.push(value);
    };
    if let Some(r) = &o.token_ref {
        push("--token-ref", r.clone());
    }
    if let Some(f) = &o.token_file {
        push("--token-file", f.to_string_lossy().into_owned());
    }
    for x in &o.vaults {
        push("--vault", x.clone());
    }
    for x in &o.environments {
        push("--environment", x.clone());
    }
    if let Some(b) = &o.op_bin {
        push("--op-bin", b.to_string_lossy().into_owned());
    }
    if name != "1password" {
        push("--name", name.to_string());
    }
    v
}

/// sbx reads `--args` as one CSV record: quote a value with a comma or a
/// quote in it.
pub(crate) fn csv_join(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.contains([',', '"', '\n']) {
                format!("\"{}\"", a.replace('"', "\"\""))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn shell_words(words: &[&str]) -> String {
    words
        .iter()
        .map(|w| {
            if !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+".contains(c))
            {
                w.to_string()
            } else {
                format!("'{}'", w.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// This program as sbx should start it: a stable path to this binary on
/// PATH (such as Homebrew's link), else the path it runs from.
fn self_path() -> Result<PathBuf> {
    crate::mcp_refresh::command_path()
}

/// Names of the MCP servers sbx has registered.
fn registered(sbx: &str) -> Result<Vec<String>> {
    let out = Command::new(sbx)
        .args(["mcp", "ls", "--json"])
        .output()
        .with_context(|| format!("cannot run {sbx}"))?;
    if !out.status.success() {
        bail!(
            "sbx mcp ls failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    Ok(v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s["name"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default())
}

fn run_sbx(words: &[&str]) -> Result<()> {
    let status = Command::new(words[0])
        .args(&words[1..])
        .status()
        .with_context(|| format!("cannot run {}", words[0]))?;
    if !status.success() {
        bail!("{} failed", shell_words(words));
    }
    Ok(())
}

/// Check the account, resolve the vault lists, build the server.
fn start(opts: Options, op: Op, audit: PathBuf) -> Result<Arc<Server>> {
    let me = op
        .json(&["whoami", "--format", "json"], None)
        .context("cannot sign in to 1Password with the service account token")?;
    let kind = me["user_type"].as_str().unwrap_or("unknown");
    if kind != "SERVICE_ACCOUNT" {
        bail!(
            "the token is not a 1Password service account (whoami says {kind}); op-mcp only runs as a service account"
        );
    }
    let all = named_list(&op.json(&["vault", "list", "--format", "json"], None)?);
    let vaults = if opts.vaults.is_empty() {
        all.clone()
    } else {
        let mut v = Vec::new();
        for want in &opts.vaults {
            match all.iter().find(|n| n.matches(want)) {
                Some(n) => v.push(n.clone()),
                None => bail!(
                    "--vault {want}: the service account can't see a vault by that name or ID"
                ),
            }
        }
        v
    };
    // What the service account may write, for op_list_vaults and the
    // summary only: 1Password checks each write itself.
    let writable_vaults = op
        .json(
            &[
                "vault",
                "list",
                "--permission",
                "write_items",
                "--format",
                "json",
            ],
            None,
        )
        .ok()
        .map(|v| named_list(&v).into_iter().map(|n| n.id).collect());
    // Environments by ID from here on, as vaults are, so a name can't
    // later match another Environment.
    let mut env_cache = None;
    let mut environments = Vec::new();
    if !opts.environments.is_empty() {
        let all = environment_list(&op)?;
        for want in &opts.environments {
            match all.iter().find(|n| n.matches(want)) {
                Some(n) => environments.push(n.clone()),
                None => bail!(
                    "--environment {want}: the service account can't see an Environment by that name or ID"
                ),
            }
        }
        env_cache = Some((Instant::now(), all));
    }
    Ok(Arc::new(Server {
        op,
        label: opts.name.unwrap_or_else(|| "1password".into()),
        vaults,
        writable_vaults,
        environments,
        created_environments: Mutex::new(Vec::new()),
        created_vaults: Mutex::new(Vec::new()),
        env_cache: Mutex::new(env_cache),
        audit,
        audit_lock: Mutex::new(()),
    }))
}

/// `op` runs with a private HOME, so a mise shim for it fails: mise no
/// longer sees the user's config as their global one and refuses it as
/// untrusted. Ask mise, with the user's own environment, for the binary the
/// shim stands for, and run that. Anything that isn't a mise shim is kept.
fn resolve_shim(bin: PathBuf) -> PathBuf {
    let Some((mise, found)) = mise_shim(&bin, std::env::var_os("PATH")) else {
        return bin;
    };
    match mise_which(&mise, &found) {
        Some(real) => real,
        None => {
            eprintln!(
                "sbx-tools op-mcp: {} is a mise shim and `mise which` found no binary for it; pass --op-bin with the real path if op fails",
                found.display()
            );
            bin
        }
    }
}

/// The mise binary and the shim's path, when BIN (looked up on PATH_VAR
/// if it is a bare name) is a mise shim: a link to the mise binary under
/// another name.
fn mise_shim(bin: &Path, path_var: Option<OsString>) -> Option<(PathBuf, PathBuf)> {
    let found = if bin.components().count() > 1 {
        bin.to_path_buf()
    } else {
        std::env::split_paths(&path_var?)
            .map(|d| d.join(bin))
            .find(|p| p.is_absolute() && is_executable(p))?
    };
    let target = found.canonicalize().ok()?;
    let is_shim = target.file_name()? == "mise" && found.file_name()? != "mise";
    is_shim.then_some((target, found))
}

fn is_executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// `mise which NAME` for the shim FOUND: the real binary, if mise names
/// one that isn't itself mise.
fn mise_which(mise: &Path, found: &Path) -> Option<PathBuf> {
    let mut c = Command::new(mise);
    c.arg("which").arg(found.file_name()?);
    let out = run_with_timeout(c, None, MISE_WHICH_TIMEOUT).ok()?;
    let real = PathBuf::from(out.trim());
    let is_real = real.is_absolute() && real.canonicalize().ok()?.file_name()? != "mise";
    is_real.then_some(real)
}

/// The service account token, from the first source given (D-OP1).
fn load_token(opts: &Options, bin: &Path) -> Result<String> {
    let token = if let Some(r) = &opts.token_ref {
        Reference::parse(r).map_err(|e| anyhow!("--token-ref: {e}"))?;
        // Your own op, so the service account in the environment (if any)
        // must not answer for you.
        let mut c = Command::new(bin);
        c.args(["read", "--no-newline", r])
            .env_remove("OP_SERVICE_ACCOUNT_TOKEN")
            .env_remove("OP_CONNECT_HOST")
            .env_remove("OP_CONNECT_TOKEN");
        run_with_timeout(c, None, TOKEN_REF_TIMEOUT)
            .with_context(|| format!("cannot read --token-ref {r}"))?
    } else if let Some(f) = &opts.token_file {
        let meta = std::fs::metadata(f)
            .with_context(|| format!("cannot read --token-file {}", f.display()))?;
        if meta.permissions().mode() & 0o077 != 0 {
            bail!(
                "--token-file {} can be read by others; run chmod 600 on it",
                f.display()
            );
        }
        std::fs::read_to_string(f)?
    } else {
        std::env::var("OP_SERVICE_ACCOUNT_TOKEN").map_err(|_| anyhow!(NO_TOKEN))?
    };
    let token = token.trim().to_string();
    if token.is_empty() {
        bail!("the service account token is empty");
    }
    Ok(token)
}

const NEEDS_BETA: &str = "1Password Environments need the 1Password CLI beta (`op environment`); register this server with --op-bin pointing at it";

/// `op environment list`, with the beta hint when `op` lacks it.
fn environment_list(op: &Op) -> Result<Vec<Named>> {
    match op.json(&["environment", "list", "--format", "json"], None) {
        Ok(v) => Ok(named_list(&v)),
        Err(e) if format!("{e:#}").contains("unknown command") => bail!(NEEDS_BETA),
        Err(e) => Err(e),
    }
}

fn named_list(v: &Value) -> Vec<Named> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Named {
                        id: x["id"].as_str()?.to_string(),
                        name: x["name"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

const INSTRUCTIONS: &str = "1Password, through a service account, in the vaults and Environments the user allowed. No tool returns a secret value, and none can: you work with names and op:// references. Find secrets with op_list_vaults, op_list_items and op_describe_item, and Environments with op_list_environments and op_describe_environment. To use a secret, put its op:// reference in config (for example an .env file of NAME=\"op://...\" lines) for the user or CI to resolve outside this sandbox with op run or op inject. Only reference the vaults op_list_vaults shows. Never ask for, guess or try to recover a value. You can create and update items in any vault the service account can write to (op_list_vaults marks them [write]), create vaults if it may (op_create_vault), and create Environments and set their variables where 1Password lets it; elsewhere 1Password refuses the write. generate: true stores a random value without returning it. Nothing can be deleted.";

fn gen_or_value() -> Value {
    json!({
        "value": {"type": "string", "description": "The value to store"},
        "generate": {"type": "boolean", "description": "Store a random 32-character value instead; it is not returned to you"}
    })
}

impl Handler for Server {
    fn instructions(&self) -> &str {
        INSTRUCTIONS
    }

    fn tools(&self) -> Value {
        let mut tools = vec![
            json!({
                "name": "op_list_vaults",
                "description": "List the 1Password vaults this server may use, with their IDs. [write] marks the ones the service account can create and update items in.",
                "inputSchema": {"type": "object", "properties": {}}
            }),
            json!({
                "name": "op_list_items",
                "description": "List the items in a vault: title, ID, category and tags. No values.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "vault": {"type": "string", "description": "Vault name or ID"},
                        "tag": {"type": "string", "description": "Only items with this tag"},
                        "category": {"type": "string", "description": "Only items of this category, e.g. \"API Credential\", \"Login\", \"Password\", \"Database\""}
                    },
                    "required": ["vault"]
                }
            }),
            json!({
                "name": "op_describe_item",
                "description": "Show an item's fields: label, type, section and op:// reference. No values. Put the references in config for op run / op inject.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "vault": {"type": "string", "description": "Vault name or ID"},
                        "item": {"type": "string", "description": "Item title or ID"}
                    },
                    "required": ["vault", "item"]
                }
            }),
            json!({
                "name": "op_list_environments",
                "description": "List the 1Password Environments this server may use, with their IDs.",
                "inputSchema": {"type": "object", "properties": {}}
            }),
            json!({
                "name": "op_describe_environment",
                "description": "List the variable names in a 1Password Environment. No values.",
                "inputSchema": {
                    "type": "object",
                    "properties": {"environment": {"type": "string", "description": "Environment name or ID"}},
                    "required": ["environment"]
                }
            }),
        ];
        tools.push(json!({
            "name": "op_create_vault",
            "description": "Create a new 1Password vault. It works only if the service account may create vaults. You may then create and update items in it. A name that is already a vault is refused. Returns the vault's name and ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "A name no vault has yet"},
                    "description": {"type": "string"},
                    "icon": {"type": "string", "enum": VAULT_ICONS.as_slice()}
                },
                "required": ["name"]
            }
        }));
        // The write tools are always listed: 1Password's permissions on the
        // service account decide each write (D-OP13).
        {
            let mut field = gen_or_value();
            field["label"] = json!({"type": "string", "description": "Field label, e.g. credential, password, username, hostname"});
            field["concealed"] = json!({"type": "boolean", "description": "Hide the value in 1Password (default true)"});
            tools.push(json!({
                "name": "op_create_item",
                "description": "Create an item in a vault the service account can write to (op_list_vaults marks them [write]; vaults you made with op_create_vault included). 1Password refuses it elsewhere. Each field takes a value, or generate: true for a random value you never see. Returns the item's op:// references, not its values.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "vault": {"type": "string", "description": "Vault name or ID"},
                        "title": {"type": "string"},
                        "category": {"type": "string", "enum": CATEGORIES.iter().map(|c| c.0).collect::<Vec<_>>()},
                        "fields": {
                            "type": "array", "minItems": 1, "maxItems": MAX_FIELDS,
                            "items": {"type": "object", "properties": field, "required": ["label"]}
                        },
                        "tags": {"type": "array", "items": {"type": "string"}}
                    },
                    "required": ["vault", "title", "category", "fields"]
                }
            }));
            let mut props = gen_or_value();
            props["reference"] = json!({"type": "string", "description": "op://vault/item/field or op://vault/item/section/field of an existing field"});
            tools.push(json!({
                "name": "op_update_item",
                "description": "Change one existing field of an item in a vault the service account can write to (op_list_vaults marks them [write]), to a value or a generated random value (generate: true, not returned). 1Password refuses it elsewhere. Nothing can be deleted.",
                "inputSchema": {"type": "object", "properties": props, "required": ["reference"]}
            }));
            tools.push(json!({
                "name": "op_create_environment",
                "description": "Create a 1Password Environment, if 1Password lets the service account. You may then set its variables with op_set_environment_variable.",
                "inputSchema": {
                    "type": "object",
                    "properties": {"name": {"type": "string"}},
                    "required": ["name"]
                }
            }));
            let mut props = gen_or_value();
            props["environment"] =
                json!({"type": "string", "description": "Environment name or ID"});
            props["name"] =
                json!({"type": "string", "description": "Variable name, e.g. DATABASE_URL"});
            props["concealed"] = json!({"type": "boolean", "description": "Hide the value in 1Password (default true)"});
            tools.push(json!({
                "name": "op_set_environment_variable",
                "description": "Create or change a variable in a 1Password Environment the service account can write to (those it was given write access to and those it created). 1Password refuses it elsewhere. Takes a value, or generate: true for a random value you never see.",
                "inputSchema": {"type": "object", "properties": props, "required": ["environment", "name"]}
            }));
        }
        Value::Array(tools)
    }

    fn call_tool(self: &Arc<Self>, params: &Value) -> Value {
        let tool = params["name"].as_str().unwrap_or_default();
        let args = &params["arguments"];
        let result = match tool {
            "op_list_vaults" => Ok(self.list_vaults()),
            "op_list_items" => self.list_items(args),
            "op_describe_item" => self.describe_item(args),
            "op_list_environments" => self.list_environments(),
            "op_describe_environment" => self.describe_environment(args),
            "op_create_item" => self.create_item(args),
            "op_update_item" => self.update_item(args),
            "op_create_environment" => self.create_environment(args),
            "op_create_vault" => self.create_vault(args),
            "op_set_environment_variable" => self.set_environment_variable(args),
            other => Err(denied(format!("unknown tool {other}"))),
        };
        let outcome = match &result {
            Ok(_) => "ok",
            Err(e) if e.downcast_ref::<Denied>().is_some() => "denied",
            Err(_) => "error",
        };
        self.log(tool, args, outcome);
        match result {
            Ok(t) => text(t, false),
            // Defence in depth: the tools scrub what they handled, and the
            // token is scrubbed from everything, whole, before the one cut.
            Err(e) => {
                let token = [self.op.token.as_str()];
                text(clip(&redact(&format!("{e:#}"), &token), &token), true)
            }
        }
    }
}

/// `op_create_item` categories and the `op item template get` names.
const CATEGORIES: [(&str, &str); 5] = [
    ("api_credential", "API Credential"),
    ("password", "Password"),
    ("login", "Login"),
    ("secure_note", "Secure Note"),
    ("database", "Database"),
];

impl Server {
    /// What agents will reach, for `add` to show before registering.
    fn summary(&self) -> String {
        let vaults: Vec<String> = self
            .vaults
            .iter()
            .map(|v| match &self.writable_vaults {
                Some(w) if w.contains(&v.id) => format!("{} (read and write)", v.name),
                Some(_) => format!("{} (read)", v.name),
                None => v.name.clone(),
            })
            .collect();
        let mut out = format!(
            "OK: signed in as a service account. Vaults: {}.",
            if vaults.is_empty() {
                "none".into()
            } else {
                vaults.join(", ")
            }
        );
        if !self.environments.is_empty() {
            out += &format!(" Environments: {}.", names(&self.environments));
        }
        out += " Agents can write wherever the service account can: items in vaults it may write to, new vaults if it may create them, Environments and their variables where 1Password lets it. Nothing can be deleted.";
        out
    }

    /// One audit line: what was asked and how it ended, never a value.
    fn log(&self, tool: &str, args: &Value, outcome: &str) {
        let mut entry = json!({
            "ts": SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
            "server": self.label,
            "tool": tool,
            "result": outcome,
        });
        for key in [
            "vault",
            "item",
            "title",
            "category",
            "tag",
            "reference",
            "references",
            "environment",
            "name",
            "names",
            "description",
            "icon",
            "generate",
        ] {
            if !args[key].is_null() {
                entry[key] = args[key].clone();
            }
        }
        if let Some(fields) = args["fields"].as_array() {
            entry["fields"] = fields.iter().map(|f| f["label"].clone()).collect();
        }
        let _guard = self.audit_lock.lock().unwrap();
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.audit)
        {
            let _ = writeln!(f, "{entry}");
        }
    }

    /// `--vault` (or every vault seen at start), then the vaults this
    /// server created.
    fn allowed_vaults(&self) -> Vec<Named> {
        let mut all = self.vaults.clone();
        for c in self.created_vaults.lock().unwrap().iter() {
            if !all.iter().any(|a| a.id == c.id) {
                all.push(c.clone());
            }
        }
        all
    }

    fn vault(&self, want: &str) -> Result<Named> {
        let allowed = self.allowed_vaults();
        allowed
            .iter()
            .find(|v| v.matches(want))
            .cloned()
            .ok_or_else(|| {
                denied(format!(
                    "vault {want} is not allowed here (allowed: {})",
                    names(&allowed)
                ))
            })
    }

    /// Whether `op_list_vaults` marks the vault `[write]`: one the service
    /// account may write items in, or one this server created.
    fn vault_writable(&self, id: &str) -> bool {
        self.writable_vaults
            .as_ref()
            .is_some_and(|w| w.contains(id))
            || self
                .created_vaults
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.id == id)
    }

    fn list_vaults(&self) -> String {
        self.allowed_vaults()
            .iter()
            .map(|v| {
                let w = if self.vault_writable(&v.id) {
                    " [write]"
                } else {
                    ""
                };
                format!("{} ({}){w}", v.name, v.id)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn list_items(&self, args: &Value) -> Result<String> {
        let vault = self.vault(str_arg(args, "vault")?)?;
        // One argv entry each, flag and value joined, so a value can't be
        // read as another flag.
        let mut filters = Vec::new();
        for (key, flag) in [("tag", "--tags"), ("category", "--categories")] {
            if args[key].as_str().is_some_and(|s| !s.is_empty()) {
                filters.push(format!("{flag}={}", name_arg(args, key)?));
            }
        }
        let mut a = vec!["item", "list", "--vault", &vault.id, "--format", "json"];
        a.extend(filters.iter().map(String::as_str));
        let items = self.op.json(&a, None)?;
        let lines: Vec<String> = items
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| {
                let tags = i["tags"]
                    .as_array()
                    .map(|t| {
                        t.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                let tags = if tags.is_empty() {
                    String::new()
                } else {
                    format!(" tags: {tags}")
                };
                format!(
                    "{} ({}) {}{tags}",
                    i["title"].as_str().unwrap_or_default(),
                    i["id"].as_str().unwrap_or_default(),
                    i["category"].as_str().unwrap_or_default()
                )
            })
            .collect();
        Ok(if lines.is_empty() {
            format!("No items in {}.", vault.name)
        } else {
            lines.join("\n")
        })
    }

    fn describe_item(&self, args: &Value) -> Result<String> {
        let vault = self.vault(str_arg(args, "vault")?)?;
        let item = name_arg(args, "item")?;
        let i = self.op.json(
            &[
                "item", "get", item, "--vault", &vault.id, "--format", "json",
            ],
            None,
        )?;
        in_vault(&i, &vault)?;
        let title = i["title"].as_str().unwrap_or_default();
        let mut out = vec![format!(
            "{title} ({}) {} in {}",
            i["id"].as_str().unwrap_or_default(),
            i["category"].as_str().unwrap_or_default(),
            vault.name
        )];
        for f in i["fields"].as_array().into_iter().flatten() {
            let label = f["label"].as_str().unwrap_or_default();
            let section = f["section"]["label"].as_str().filter(|s| !s.is_empty());
            let reference = f["reference"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| match section {
                    Some(s) => format!("op://{}/{title}/{s}/{label}", vault.name),
                    None => format!("op://{}/{title}/{label}", vault.name),
                });
            let kind = f["type"].as_str().unwrap_or_default();
            let section = section
                .map(|s| format!(", section {s}"))
                .unwrap_or_default();
            out.push(format!("  {label} ({kind}{section}) {reference}"));
        }
        Ok(out.join("\n"))
    }

    fn create_item(&self, args: &Value) -> Result<String> {
        let vault = self.vault(str_arg(args, "vault")?)?;
        let title = name_arg(args, "title")?;
        let category = str_arg(args, "category")?;
        let template_name = CATEGORIES
            .iter()
            .find(|c| c.0 == category)
            .map(|c| c.1)
            .ok_or_else(|| {
                denied(format!(
                    "category must be one of {}",
                    CATEGORIES.map(|c| c.0).join(", ")
                ))
            })?;
        let fields = args["fields"].as_array().cloned().unwrap_or_default();
        if fields.is_empty() || fields.len() > MAX_FIELDS {
            return Err(denied(format!("pass 1 to {MAX_FIELDS} fields")));
        }
        let mut template = self.op.json(
            &["item", "template", "get", template_name, "--format", "json"],
            None,
        )?;
        template["title"] = json!(title);
        if let Some(tags) = args["tags"].as_array() {
            let mut checked = Vec::new();
            for t in tags {
                let t = t.as_str().ok_or_else(|| denied("tags are strings"))?;
                checked.push(check_name(t, "a tag")?.to_string());
            }
            template["tags"] = json!(checked);
        }
        let mut labels = Vec::new();
        let mut values = Vec::new();
        for f in &fields {
            let label = name_arg(f, "label")?;
            let value = value_arg(f)?;
            check_references(&self.allowed_vaults(), &value)?;
            let concealed = f["concealed"].as_bool().unwrap_or(true);
            values.push(value.clone());
            set_field(&mut template, label, value, concealed);
            labels.push(label.to_string());
        }
        let body = serde_json::to_vec(&template)?;
        let created = self
            .op
            .json(
                &[
                    "item", "create", "--vault", &vault.id, "--format", "json", "-",
                ],
                Some(&body),
            )
            .map_err(|e| write_error(e, &values, &format!("write to vault {}", vault.name)))?;
        let mut out = vec![format!(
            "Created {title} ({}) in {}. References:",
            created["id"].as_str().unwrap_or_default(),
            vault.name
        )];
        for f in created["fields"].as_array().into_iter().flatten() {
            let label = f["label"].as_str().unwrap_or_default();
            let id = f["id"].as_str().unwrap_or_default();
            let asked = labels
                .iter()
                .any(|l| l.eq_ignore_ascii_case(label) || l == id);
            if let (true, Some(r)) = (asked, f["reference"].as_str()) {
                out.push(r.to_string());
            }
        }
        Ok(out.join("\n"))
    }

    fn update_item(&self, args: &Value) -> Result<String> {
        let reference = str_arg(args, "reference")?;
        let r = Reference::parse(reference)?;
        if r.query.is_some() {
            return Err(denied("a reference to update can't have a ?query"));
        }
        let vault = self.vault(&r.vault)?;
        if r.item.starts_with('-') {
            return Err(denied(format!("{reference}: an item can't start with -")));
        }
        let value = value_arg(args)?;
        check_references(&self.allowed_vaults(), &value)?;
        let mut item = self.op.json(
            &[
                "item", "get", &r.item, "--vault", &vault.id, "--format", "json",
            ],
            None,
        )?;
        in_vault(&item, &vault)?;
        let id = item["id"].as_str().unwrap_or_default().to_string();
        if id.is_empty() || id.starts_with('-') {
            bail!("op returned an item without a usable ID");
        }
        let version = item["version"].as_i64();
        // Everything op might echo back: the item's values and the new one.
        let mut values = item_values(&item);
        values.push(value.clone());
        let fields = item["fields"]
            .as_array_mut()
            .ok_or_else(|| anyhow!("op returned an item without fields"))?;
        let hits: Vec<usize> = fields
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                let name_ok = f["label"]
                    .as_str()
                    .is_some_and(|l| l.eq_ignore_ascii_case(&r.field))
                    || f["id"].as_str() == Some(&r.field);
                let section_ok = match &r.section {
                    None => true,
                    Some(s) => {
                        f["section"]["label"]
                            .as_str()
                            .is_some_and(|l| l.eq_ignore_ascii_case(s))
                            || f["section"]["id"].as_str() == Some(s)
                    }
                };
                name_ok && section_ok
            })
            .map(|(i, _)| i)
            .collect();
        match hits.as_slice() {
            [i] => fields[*i]["value"] = json!(value),
            [] => return Err(denied(format!("{reference}: no such field in {}", r.item))),
            _ => {
                return Err(denied(format!(
                    "{reference}: several fields match; add the section (op://vault/item/section/field)"
                )));
            }
        }
        let body = serde_json::to_vec(&item)?;
        // The edit sends the whole item back, so it must still be the item
        // just read: check its version right before writing, and refuse if
        // something else changed it meanwhile.
        if let Some(version) = version {
            let now = self.op.json(
                &["item", "get", &id, "--vault", &vault.id, "--format", "json"],
                None,
            )?;
            in_vault(&now, &vault)?;
            values.extend(item_values(&now));
            if now["version"].as_i64() != Some(version) {
                bail!(
                    "{reference}: the item changed in 1Password while it was being updated; nothing was written, so call op_update_item again"
                );
            }
        }
        self.edit_from_pipe(&id, &vault.id, &body)
            .map_err(|e| write_error(e, &values, &format!("write to vault {}", vault.name)))?;
        Ok(format!("Updated {reference}."))
    }

    /// `op item edit` won't take a template and stdin together, and a value
    /// on the command line shows up in `ps`: hand the template over through
    /// a named pipe in the private config dir.
    fn edit_from_pipe(&self, item_id: &str, vault_id: &str, body: &[u8]) -> Result<()> {
        let fifo = self
            .op
            .config_dir
            .join(format!("edit-{}.json", random_string(12)));
        let ok = Command::new("mkfifo")
            .arg("-m")
            .arg("600")
            .arg(&fifo)
            .status()
            .context("cannot run mkfifo")?
            .success();
        if !ok {
            bail!(
                "cannot create a named pipe in {}",
                self.op.config_dir.display()
            );
        }
        let writer = {
            let (fifo, body) = (fifo.clone(), body.to_vec());
            std::thread::spawn(move || {
                // Blocks until op opens the pipe.
                if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&fifo) {
                    let _ = f.write_all(&body);
                }
            })
        };
        let fifo_arg = fifo.to_string_lossy().into_owned();
        let result = self.op.run(
            &[
                "item",
                "edit",
                item_id,
                "--vault",
                vault_id,
                "--template",
                &fifo_arg,
                "--format",
                "json",
            ],
            None,
        );
        if !writer.is_finished() {
            // op never opened the pipe: open it ourselves so the writer ends.
            if let Ok(mut f) = std::fs::File::open(&fifo) {
                let _ = std::io::copy(&mut f, &mut std::io::sink());
            }
        }
        let _ = writer.join();
        let _ = std::fs::remove_file(&fifo);
        result.map(|_| ())
    }

    /// Every Environment the service account sees, from `op` at most once
    /// every `ENV_LIST_TTL`.
    fn visible_environments(&self) -> Result<Vec<Named>> {
        let mut cache = self.env_cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, list)) = cache.as_ref()
            && at.elapsed() < ENV_LIST_TTL
        {
            return Ok(list.clone());
        }
        let list = environment_list(&self.op)?;
        *cache = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    /// The Environments this server may use: `--environment` (resolved at
    /// start, so no `op` call), or all the service account sees, plus any
    /// it created.
    fn environments(&self) -> Result<Vec<Named>> {
        let mut allowed = if self.environments.is_empty() {
            self.visible_environments()?
        } else {
            self.environments.clone()
        };
        for c in self.created_environments.lock().unwrap().iter() {
            if !allowed.iter().any(|a| a.id == c.id) {
                allowed.push(c.clone());
            }
        }
        Ok(allowed)
    }

    fn environment(&self, want: &str) -> Result<Named> {
        let allowed = self.environments()?;
        allowed
            .iter()
            .find(|e| e.matches(want))
            .cloned()
            .ok_or_else(|| {
                denied(format!(
                    "Environment {want} is not allowed here (allowed: {})",
                    names(&allowed)
                ))
            })
    }

    fn list_environments(&self) -> Result<String> {
        let envs = self.environments()?;
        if envs.is_empty() {
            return Ok("No Environments.".into());
        }
        Ok(envs
            .iter()
            .map(|e| format!("{} ({})", e.name, e.id))
            .collect::<Vec<_>>()
            .join("\n"))
    }

    /// Variable names only. `secret list` without `--reveal` still shows
    /// plain (not concealed) values, so nothing but names leaves here.
    fn describe_environment(&self, args: &Value) -> Result<String> {
        let env = self.environment(str_arg(args, "environment")?)?;
        let vars = self.op.json(
            &["environment", "secret", "list", &env.id, "--format", "json"],
            None,
        )?;
        let lines: Vec<String> = vars
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["name"].as_str().map(|n| format!("  {n}")))
            .collect();
        Ok(if lines.is_empty() {
            format!("No variables in {}.", env.name)
        } else {
            format!("{} ({}):\n{}", env.name, env.id, lines.join("\n"))
        })
    }

    fn create_environment(&self, args: &Value) -> Result<String> {
        let name = name_arg(args, "name")?;
        let created = match self
            .op
            .json(&["environment", "create", name, "--format", "json"], None)
        {
            Ok(v) => v,
            Err(e) if format!("{e:#}").contains("unknown command") => bail!(NEEDS_BETA),
            Err(e) => return Err(write_error(e, &[], "create Environments")),
        };
        *self.env_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let env = Named {
            id: created["id"].as_str().unwrap_or_default().to_string(),
            name: created["name"].as_str().unwrap_or(name).to_string(),
        };
        if env.id.is_empty() {
            bail!("op did not return the new Environment's ID");
        }
        let msg = format!("Created Environment {} ({}).", env.name, env.id);
        self.created_environments.lock().unwrap().push(env);
        Ok(msg)
    }

    /// `op vault create`, on by default: the service account's own
    /// `--can-create-vaults` permission decides (D-OP12). Only a name no
    /// vault has yet, so creating can't reach an existing vault; the vault
    /// joins the allowed ones here by the ID `op` returns.
    fn create_vault(&self, args: &Value) -> Result<String> {
        let (name, argv) = vault_create_args(args)?;
        // A fresh list, not the one from start: another server may have
        // made a vault since.
        let mut seen = named_list(&self.op.json(&["vault", "list", "--format", "json"], None)?);
        seen.extend(self.allowed_vaults());
        if seen.iter().any(|v| v.matches(&name)) {
            return Err(denied(format!(
                "a vault called {name} already exists; op_create_vault only makes new vaults, so pick another name"
            )));
        }
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        let created = self
            .op
            .json(&argv, None)
            .map_err(|e| vault_create_error(e, &self.op.token))?;
        let vault = Named {
            id: created["id"].as_str().unwrap_or_default().to_string(),
            name: created["name"].as_str().unwrap_or(&name).to_string(),
        };
        if vault.id.is_empty() || vault.id.starts_with('-') {
            bail!("op did not return the new vault's ID");
        }
        if seen.iter().any(|v| v.id == vault.id) {
            bail!(
                "op returned the ID of a vault that already existed; it was not added to this server's vaults"
            );
        }
        let msg = format!("Created vault {} ({}).", vault.name, vault.id);
        self.created_vaults.lock().unwrap().push(vault);
        Ok(msg)
    }

    fn set_environment_variable(&self, args: &Value) -> Result<String> {
        let env = self.environment(str_arg(args, "environment")?)?;
        let name = str_arg(args, "name")?;
        if !valid_var_name(name) {
            return Err(denied(format!(
                "{name}: a variable name is letters, digits and _, not starting with a digit"
            )));
        }
        let value = value_arg(args)?;
        check_references(&self.allowed_vaults(), &value)?;
        let generated = args["generate"].as_bool() == Some(true);
        let concealed = args["concealed"].as_bool().unwrap_or(true);
        let existing = self.op.json(
            &["environment", "secret", "list", &env.id, "--format", "json"],
            None,
        )?;
        let exists = existing
            .as_array()
            .into_iter()
            .flatten()
            .any(|v| v["name"].as_str() == Some(name));
        let verb = if exists { "edit" } else { "create" };
        let concealed_flag = format!("--concealed={concealed}");
        let body = serde_json::to_vec(&json!({"value": value}))?;
        self.op
            .run(
                &[
                    "environment",
                    "secret",
                    verb,
                    name,
                    "-",
                    "--environment",
                    &env.id,
                    &concealed_flag,
                    "--format",
                    "json",
                ],
                Some(&body),
            )
            .map_err(|e| {
                write_error(
                    e,
                    std::slice::from_ref(&value),
                    &format!("write to Environment {}", env.name),
                )
            })?;
        let how = if generated {
            " to a generated value"
        } else {
            ""
        };
        let done = if exists { "Changed" } else { "Added" };
        Ok(format!("{done} {name} in Environment {}{how}.", env.name))
    }
}

fn names(list: &[Named]) -> String {
    if list.is_empty() {
        return "none".into();
    }
    list.iter()
        .map(|n| n.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    match args[key].as_str() {
        Some(s) if !s.trim().is_empty() => Ok(s),
        _ => Err(denied(format!("{key} is required"))),
    }
}

/// A title, label or Environment name: short, printable, and not a flag.
fn name_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    check_name(str_arg(args, key)?, key)
}

fn check_name<'a>(s: &'a str, key: &str) -> Result<&'a str> {
    if s.trim().is_empty()
        || s.len() > MAX_NAME
        || s.starts_with('-')
        || s.chars().any(char::is_control)
    {
        return Err(denied(format!(
            "{key} must be 1 to {MAX_NAME} printable characters, not starting with -"
        )));
    }
    Ok(s)
}

/// The icons `op vault create --icon` takes (op 2.41).
const VAULT_ICONS: [&str; 44] = [
    "airplane",
    "application",
    "art-supplies",
    "bankers-box",
    "brown-briefcase",
    "brown-gate",
    "buildings",
    "cabin",
    "castle",
    "circle-of-dots",
    "coffee",
    "color-wheel",
    "curtained-window",
    "document",
    "doughnut",
    "fence",
    "galaxy",
    "gears",
    "globe",
    "green-backpack",
    "green-gem",
    "handshake",
    "heart-with-monitor",
    "house",
    "id-card",
    "jet",
    "large-ship",
    "luggage",
    "plant",
    "porthole",
    "puzzle",
    "rainbow",
    "record",
    "round-door",
    "sandals",
    "scales",
    "screwdriver",
    "shop",
    "tall-window",
    "treasure-chest",
    "vault-door",
    "vehicle",
    "wallet",
    "wrench",
];

const CANT_CREATE_VAULTS: &str = "this service account token has no permission to create vaults: it was created without --can-create-vaults. 1Password can't change a service account, so create a new one with op service-account create NAME --can-create-vaults --vault ... and register that";

/// The checked name and the `op vault create` argv. Optional values are
/// one argv entry each (`--icon=x`), the name comes after `--`, and no
/// permission flag (`--allow-admins-to-manage`) is ever passed.
fn vault_create_args(args: &Value) -> Result<(String, Vec<String>)> {
    let name = name_arg(args, "name")?.to_string();
    let mut argv: Vec<String> = ["vault", "create", "--format", "json"]
        .map(String::from)
        .into();
    if args["description"].as_str().is_some_and(|d| !d.is_empty()) {
        argv.push(format!("--description={}", name_arg(args, "description")?));
    }
    if let Some(icon) = args["icon"].as_str().filter(|i| !i.is_empty()) {
        if !VAULT_ICONS.contains(&icon) {
            return Err(denied(format!(
                "icon must be one of {}",
                VAULT_ICONS.join(", ")
            )));
        }
        argv.push(format!("--icon={icon}"));
    }
    argv.push("--".into());
    argv.push(name.clone());
    Ok((name, argv))
}

/// Whether `op`'s error text is 1Password refusing for lack of permission.
fn refused(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "forbidden",
        "(403)",
        "permission",
        "not authorized",
        "aren't authorized",
        "unauthorized",
    ]
    .iter()
    .any(|p| lower.contains(p))
}

/// A write's `op` error with `secrets` scrubbed from its whole text. A
/// refusal by 1Password says plainly that the service account can't do
/// `what` (D-OP13), with `op`'s scrubbed text after it. The token is
/// scrubbed later, in `call_tool`, from every error.
fn write_error(e: anyhow::Error, secrets: &[String], what: &str) -> anyhow::Error {
    let e = hide(e, secrets);
    if refused(&format!("{e:#}")) {
        anyhow!("the service account can't {what}: 1Password refused it ({e:#})")
    } else {
        e
    }
}

/// `op vault create`'s error, token scrubbed; a refusal by 1Password
/// becomes the `--can-create-vaults` hint, anything else stays as `op`
/// said it.
fn vault_create_error(e: anyhow::Error, token: &str) -> anyhow::Error {
    let text = redact(&format!("{e:#}"), &[token]);
    if refused(&text) {
        anyhow!("{CANT_CREATE_VAULTS} ({text})")
    } else {
        anyhow!(text)
    }
}

/// `value`, or a generated one for `generate: true`; exactly one of them.
fn value_arg(args: &Value) -> Result<String> {
    let generate = args["generate"].as_bool() == Some(true);
    match (args["value"].as_str(), generate) {
        (Some(_), true) => Err(denied("pass value or generate, not both")),
        (None, false) => Err(denied("pass value, or generate: true")),
        (None, true) => Ok(random_string(GENERATED_LEN)),
        (Some(v), false) if v.len() > MAX_VALUE => {
            Err(denied(format!("a value is at most {MAX_VALUE} bytes")))
        }
        (Some(v), false) => Ok(v.to_string()),
    }
}

fn valid_var_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 128
        && !n.starts_with(|c: char| c.is_ascii_digit())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Fill the template field whose ID or label is `label`, or add a custom
/// field.
fn set_field(template: &mut Value, label: &str, value: String, concealed: bool) {
    if !template["fields"].is_array() {
        template["fields"] = json!([]);
    }
    let fields = template["fields"].as_array_mut().unwrap();
    if let Some(f) = fields.iter_mut().find(|f| {
        f["id"].as_str() == Some(label)
            || f["label"]
                .as_str()
                .is_some_and(|l| l.eq_ignore_ascii_case(label))
    }) {
        f["value"] = json!(value);
        return;
    }
    fields.push(json!({
        "label": label,
        "type": if concealed { "CONCEALED" } else { "STRING" },
        "value": value,
    }));
}

/// Keys in `op item get` JSON that name or describe things and never hold
/// a value. Every other string, at any depth, may be secret.
const METADATA_KEYS: [&str; 10] = [
    "id",
    "title",
    "category",
    "type",
    "purpose",
    "label",
    "reference",
    "strength",
    "vault",
    "tags",
];

/// Every string in an item that may be a secret: field values and also
/// nested ones (password history, the current TOTP code, SSH key formats),
/// notes and anything op adds later. Only the keys in `METADATA_KEYS` are
/// skipped.
fn item_values(item: &Value) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) if !s.is_empty() => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(o) => {
                for (k, x) in o {
                    if !METADATA_KEYS.contains(&k.as_str()) {
                        walk(x, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(item, &mut out);
    out
}

/// `text` with every non-empty `secrets` entry replaced. Longest first, so
/// a value that contains another is hidden whole. No cut: that happens
/// once, in `clip`, after every secret is out.
fn redact<S: AsRef<str>>(text: &str, secrets: &[S]) -> String {
    let mut secrets: Vec<&str> = secrets
        .iter()
        .map(AsRef::as_ref)
        .filter(|s| !s.is_empty())
        .collect();
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut out = text.to_string();
    for s in secrets {
        out = out.replace(s, "[hidden]");
    }
    out
}

/// `text` cut to `MAX_ERROR` characters. A start of a secret (at least
/// `MIN_SECRET_PREFIX` characters) left at the cut is hidden too.
fn clip<S: AsRef<str>>(text: &str, secrets: &[S]) -> String {
    if text.chars().count() <= MAX_ERROR {
        return text.to_string();
    }
    let mut out: String = text.chars().take(MAX_ERROR).collect();
    for s in secrets.iter().map(AsRef::as_ref) {
        let starts: Vec<usize> = s.char_indices().map(|(i, _)| i).skip(1).collect();
        // The longest proper prefix of `s` that ends `out`.
        if let Some(&end) = starts
            .iter()
            .rev()
            .find(|&&end| s[..end].chars().count() >= MIN_SECRET_PREFIX && out.ends_with(&s[..end]))
        {
            out.truncate(out.len() - end);
            out.push_str("[hidden]");
        }
    }
    out + "…"
}

/// An `op` error with `secrets` scrubbed from its whole text.
fn hide(e: anyhow::Error, secrets: &[String]) -> anyhow::Error {
    anyhow!(redact(&format!("{e:#}"), secrets))
}

/// A value to store may hold `op://` references (an `.env` line, a
/// template), which whoever resolves it later resolves with their own
/// access. Each must point into an allowed vault.
fn check_references(vaults: &[Named], value: &str) -> Result<()> {
    let lower = value.to_ascii_lowercase();
    for (at, _) in lower.match_indices("op://") {
        let rest = &value[at + 5..];
        let vault = rest.split('/').next().unwrap_or_default();
        let ok = rest.contains('/')
            && !vault.trim().is_empty()
            && vault.len() <= MAX_NAME
            && !vault.chars().any(char::is_control)
            && vaults.iter().any(|v| v.matches(vault));
        if !ok {
            let shown: String = vault.chars().take(MAX_NAME).collect();
            return Err(denied(format!(
                "the value holds an op:// reference to vault {shown:?}, which is not allowed here (allowed: {}); a stored reference may only point into the allowed vaults",
                names(vaults)
            )));
        }
    }
    Ok(())
}

/// Refuse an item `op item get` found outside `vault`: a selector (an ID,
/// a link) can name an item in another vault the service account sees.
fn in_vault(item: &Value, vault: &Named) -> Result<()> {
    if item["vault"]["id"].as_str() == Some(vault.id.as_str()) {
        return Ok(());
    }
    Err(denied(format!(
        "that item is not in vault {}; only items in the allowed vaults can be used",
        vault.name
    )))
}

/// Letters and digits from the OS random source.
fn random_string(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut f = std::fs::File::open("/dev/urandom").expect("/dev/urandom");
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 64];
    while out.len() < len {
        f.read_exact(&mut buf).expect("/dev/urandom");
        for b in buf {
            // 248 = 4 * 62: drop the rest so every character is as likely.
            if b < 248 && out.len() < len {
                out.push(CHARS[(b % 62) as usize] as char);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake mise in DIR/mbin whose `which` prints DIR/real/op, a shim
    /// DIR/shims/op linking to it, and a plain DIR/plain/op.
    fn fake_mise(dir: &Path) {
        for d in ["mbin", "shims", "real", "plain"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let script = |p: &Path, body: &str| {
            std::fs::write(p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let real = dir.join("real/op");
        script(
            &dir.join("mbin/mise"),
            &format!("[ \"$1 $2\" = 'which op' ] && echo {}", real.display()),
        );
        script(&real, "echo real");
        script(&dir.join("plain/op"), "echo plain");
        std::os::unix::fs::symlink(dir.join("mbin/mise"), dir.join("shims/op")).unwrap();
    }

    #[test]
    fn mise_shims_resolve_to_the_real_binary() {
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sbxk-mise-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        fake_mise(&dir);
        let path = |d: &str| Some(std::env::join_paths([dir.join(d)]).unwrap());
        let (mise, found) = mise_shim(Path::new("op"), path("shims")).unwrap();
        assert_eq!(mise, dir.join("mbin/mise"));
        assert_eq!(found, dir.join("shims/op"));
        assert_eq!(mise_which(&mise, &found), Some(dir.join("real/op")));
        // A full path to a shim counts too; plain binaries and mise itself
        // don't.
        assert!(mise_shim(&dir.join("shims/op"), None).is_some());
        assert!(mise_shim(Path::new("op"), path("plain")).is_none());
        assert!(mise_shim(&dir.join("mbin/mise"), None).is_none());
        assert!(mise_shim(Path::new("op"), None).is_none());
        // mise naming itself (or nothing) is no answer.
        std::fs::write(dir.join("mbin/mise"), "#!/bin/sh\necho $0\n").unwrap();
        assert_eq!(mise_which(&mise, &found), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_references() {
        let r = Reference::parse("op://Agents/Stripe test/secret key").unwrap();
        assert_eq!(r.vault, "Agents");
        assert_eq!(r.item, "Stripe test");
        assert_eq!(r.section, None);
        assert_eq!(r.field, "secret key");
        let r = Reference::parse("op://A/i/s/f?attribute=otp").unwrap();
        assert_eq!(r.section.as_deref(), Some("s"));
    }

    #[test]
    fn rejects_bad_references() {
        for bad in [
            "Agents/i/f",
            "op://A/i",
            "op://A//f",
            "op://A/i/s/f/x",
            "op://A/i/f?ssh-format=openssh",
            "op://A/i/f\n",
        ] {
            let e = Reference::parse(bad).unwrap_err();
            assert!(e.downcast_ref::<Denied>().is_some(), "{bad}");
        }
    }

    #[test]
    fn values_and_generation() {
        assert_eq!(value_arg(&json!({"value": "x"})).unwrap(), "x");
        let g = value_arg(&json!({"generate": true})).unwrap();
        assert_eq!(g.len(), GENERATED_LEN);
        assert!(g.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(g, value_arg(&json!({"generate": true})).unwrap());
        assert!(value_arg(&json!({})).is_err());
        assert!(value_arg(&json!({"value": "x", "generate": true})).is_err());
        assert!(value_arg(&json!({"value": "x".repeat(MAX_VALUE + 1)})).is_err());
    }

    #[test]
    fn names_and_variables() {
        assert!(name_arg(&json!({"t": "Stripe test"}), "t").is_ok());
        assert!(name_arg(&json!({"t": "--vault"}), "t").is_err());
        assert!(name_arg(&json!({"t": "a\nb"}), "t").is_err());
        assert!(valid_var_name("DATABASE_URL") && valid_var_name("_x1"));
        assert!(!valid_var_name("1X") && !valid_var_name("A-B") && !valid_var_name(""));
    }

    #[test]
    fn fills_template_fields_or_adds_custom_ones() {
        let mut t = json!({"fields": [
            {"id": "password", "type": "CONCEALED", "purpose": "PASSWORD", "label": "password"},
            {"id": "validFrom", "type": "DATE", "label": "valid from"}
        ]});
        set_field(&mut t, "Password", "p".into(), true);
        set_field(&mut t, "region", "eu".into(), false);
        assert_eq!(t["fields"][0]["value"], "p");
        assert_eq!(
            t["fields"][2],
            json!({"label": "region", "type": "STRING", "value": "eu"})
        );
    }

    #[test]
    fn scrubs_secrets_from_errors() {
        let e = "op: invalid field: hunter2hunter2 near hunter2";
        assert_eq!(
            redact(e, &["hunter2", "hunter2hunter2", ""]),
            "op: invalid field: [hidden] near [hidden]"
        );
        assert_eq!(redact(&"x".repeat(900), &[""]).chars().count(), 900);
        assert_eq!(clip(&"x".repeat(900), &[""]).chars().count(), MAX_ERROR + 1);
        assert_eq!(clip("short", &["shorter-secret"]), "short");
    }

    // N16: the token is replaced whole before the one cut, and a start of
    // it left at the cut is hidden too.
    #[test]
    fn token_crossing_the_cut_never_shows() {
        let token = format!("ops_{}", "abcdefghij".repeat(80));
        let e = format!("op: {} rejected (token {token})", "t".repeat(470));
        let out = clip(&redact(&e, &[&token]), &[&token]);
        assert!(!out.contains(&token[..8]), "{out}");
        assert!(out.chars().count() <= MAX_ERROR + 1);
        // op itself printed only the start of the token, ending at the cut.
        let e = format!("{}{}", "t".repeat(MAX_ERROR - 20), &token[..300]);
        let out = clip(&e, &[&token]);
        assert!(!out.contains(&token[..8]), "{out}");
        assert!(out.ends_with("[hidden]…"));
        // A short coincidence (under MIN_SECRET_PREFIX) stays.
        let e = format!("{}ops_abzzzz", "t".repeat(MAX_ERROR - 6));
        assert!(clip(&e, &[&token]).ends_with("ops_ab…"));
    }

    // N17: nested secrets (password history, TOTP code, SSH formats,
    // notes) are scrubbed; names and labels are not.
    #[test]
    fn item_values_include_nested_secrets() {
        let item = json!({
            "id": "i1", "title": "Login", "category": "LOGIN",
            "vault": {"id": "v1", "name": "Agents"}, "version": 3,
            "fields": [
                {"id": "password", "label": "password", "type": "CONCEALED", "value": "pw-now",
                 "password_details": {"strength": "FANTASTIC", "history": ["pw-old-1", "pw-old-2"]},
                 "reference": "op://Agents/Login/password"},
                {"id": "otp", "label": "one-time password", "type": "OTP", "value": "otpauth://x", "totp": "246810",
                 "section": {"id": "s1", "label": "extra"}},
                {"id": "pk", "label": "private key", "type": "SSHKEY", "value": "key-body",
                 "ssh_formats": {"openssh": {"reference": "op://Agents/Login/private key?ssh-format=openssh", "value": "openssh-body"}}},
                {"label": "no value"}
            ],
            "notesPlain": "n"
        });
        let mut got = item_values(&item);
        got.sort();
        assert_eq!(
            got,
            [
                "246810",
                "key-body",
                "n",
                "openssh-body",
                "otpauth://x",
                "pw-now",
                "pw-old-1",
                "pw-old-2"
            ]
        );
    }

    // N6: an item op found in another vault is refused.
    #[test]
    fn items_must_be_in_the_asked_vault() {
        let v1 = Named {
            id: "v1".into(),
            name: "Agents".into(),
        };
        assert!(in_vault(&json!({"vault": {"id": "v1"}}), &v1).is_ok());
        for item in [
            json!({"vault": {"id": "v2", "name": "Other"}}),
            json!({"id": "i9"}),
        ] {
            let e = in_vault(&item, &v1).unwrap_err();
            assert!(e.downcast_ref::<Denied>().is_some());
            assert!(!e.to_string().contains("Other"));
        }
    }

    // N5: a stored value may only hold references into allowed vaults.
    #[test]
    fn stored_references_stay_in_allowed_vaults() {
        let vaults = [Named {
            id: "v1".into(),
            name: "Agents".into(),
        }];
        for ok in [
            "plain",
            "op://Agents/i/f",
            "OP://agents/i/f",
            "x={{ op://v1/i/f }}",
            "https://example.com",
        ] {
            assert!(check_references(&vaults, ok).is_ok(), "{ok}");
        }
        for bad in [
            "op://Private/i/f",
            "A=op://Agents/i/f\nB=op://Other/i/f",
            "op://Agents",
            "op:///i/f",
        ] {
            let e = check_references(&vaults, bad).unwrap_err();
            assert!(e.downcast_ref::<Denied>().is_some(), "{bad}");
        }
    }

    // N20: a burst, then one run per refill interval, with the wait named.
    #[test]
    fn budget_limits_op_runs() {
        let b = Budget::new(2.0, 60.0);
        let t0 = Instant::now();
        assert!(b.take_at(t0).is_ok());
        assert!(b.take_at(t0).is_ok());
        let e = b.take_at(t0).unwrap_err();
        assert!(e.downcast_ref::<Denied>().is_some());
        assert!(e.to_string().contains("retry in 1s"), "{e}");
        assert!(b.take_at(t0 + Duration::from_millis(1100)).is_ok());
        assert!(b.take_at(t0 + Duration::from_millis(1200)).is_err());
        // Refill never goes past the burst.
        let later = t0 + Duration::from_secs(3600);
        assert!(b.take_at(later).is_ok() && b.take_at(later).is_ok());
        assert!(b.take_at(later).is_err());
    }

    #[test]
    fn names_reject_flags_and_control_characters() {
        for bad in ["-x", "--tags=a", "a\nb", " ", ""] {
            assert!(check_name(bad, "tag").is_err(), "{bad:?}");
        }
        assert!(check_name("staging", "tag").is_ok());
    }

    #[test]
    fn vault_create_puts_the_name_after_dashes_and_no_permission_flag() {
        let (name, argv) = vault_create_args(
            &json!({"name": "Agent scratch", "description": "d, e", "icon": "vault-door"}),
        )
        .unwrap();
        assert_eq!(name, "Agent scratch");
        assert_eq!(
            argv,
            [
                "vault",
                "create",
                "--format",
                "json",
                "--description=d, e",
                "--icon=vault-door",
                "--",
                "Agent scratch"
            ]
        );
        let (_, argv) =
            vault_create_args(&json!({"name": "Scratch", "description": "", "icon": ""})).unwrap();
        assert_eq!(
            argv,
            ["vault", "create", "--format", "json", "--", "Scratch"]
        );
    }

    #[test]
    fn vault_create_rejects_flags_and_unknown_icons() {
        for bad in [
            json!({"name": "-x"}),
            json!({"name": "--allow-admins-to-manage=true"}),
            json!({"name": "a\nb"}),
            json!({"name": "X".repeat(MAX_NAME + 1)}),
            json!({"name": "Ok vault", "icon": "--help"}),
            json!({"name": "Ok vault", "description": "-d"}),
            json!({}),
        ] {
            let e = vault_create_args(&bad).unwrap_err();
            assert!(e.downcast_ref::<Denied>().is_some(), "{bad}");
        }
    }

    #[test]
    fn vault_create_permission_errors_get_the_hint() {
        let token = "ops_secret_token";
        for refused in [
            "op: (403) Forbidden: You aren't authorized to perform this action.",
            "op: Permission (101): no access",
        ] {
            let e = vault_create_error(anyhow!("{refused} {token}"), token).to_string();
            assert!(e.starts_with(CANT_CREATE_VAULTS), "{e}");
            assert!(!e.contains(token) && e.contains("[hidden]"), "{e}");
        }
        let e =
            vault_create_error(anyhow!("op: vault name is reserved {token}"), token).to_string();
        assert_eq!(e, "op: vault name is reserved [hidden]");
    }

    // D-OP13: a refusal by 1Password says plainly what the service account
    // can't do, with the values the call handled scrubbed; other errors
    // stay as op said them, scrubbed too.
    #[test]
    fn write_refusals_say_the_service_account_cant_write() {
        let values = ["given-value-123".to_string()];
        for refusal in [
            "op: You do not have permission to perform this action. Permission (101): given-value-123",
            "op: (403) Forbidden: given-value-123",
        ] {
            let e = write_error(anyhow!("{refusal}"), &values, "write to vault Other").to_string();
            assert!(
                e.starts_with(
                    "the service account can't write to vault Other: 1Password refused it ("
                ),
                "{e}"
            );
            assert!(
                !e.contains("given-value-123") && e.contains("[hidden]"),
                "{e}"
            );
        }
        let e = write_error(
            anyhow!("op: invalid JSON given-value-123"),
            &values,
            "write to vault Agents",
        )
        .to_string();
        assert_eq!(e, "op: invalid JSON [hidden]");
    }

    #[test]
    fn ignored_flags_note_names_only_the_flags_given() {
        assert_eq!(ignored_flags_note(&[]), None);
        let one = ignored_flags_note(&["--allow-write"]).unwrap();
        assert!(
            one.starts_with("ignoring --allow-write: writes follow"),
            "{one}"
        );
        let all = ignored_flags_note(&IGNORED_WRITE_FLAGS).unwrap();
        assert!(
            all.starts_with(
                "ignoring --allow-write, --write-vault, --write-environment and --allow-create-environment: "
            ),
            "{all}"
        );
        assert!(!all.contains('\n'));
    }

    #[test]
    fn cleans_op_stderr() {
        let e = "Using configuration at non-standard location \"/x\"\n[ERROR] 2026/12/14 15:31:09 \"probe\" isn't an item\n";
        assert_eq!(clean_stderr(e), "\"probe\" isn't an item");
    }
}
