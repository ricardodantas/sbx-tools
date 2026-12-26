//! `sbx-tools run AGENT`: stage host config for AGENT, create the sandbox
//! once (with the staging folders mounted), allow its remote MCP hosts, then
//! hand the terminal to `sbx run`. The templates (omp, agy) copy the config
//! in themselves (`sbx-launch`); for sbx's own agents `sync_into` copies it
//! and merges their MCP servers with `sbx exec` first.
//!
//! A 1Password service account token in `OP_SERVICE_ACCOUNT_TOKEN` goes into
//! the sandbox it creates, as a bare `-e OP_SERVICE_ACCOUNT_TOKEN`: `sbx`
//! reads the value from the environment it inherits, so the token is never
//! on a command line or in any output.

use crate::agents::{self, Agent, Credentials, Entry, Mcp, Parts};
use crate::delegation_reg;
use crate::host_mcp;
use crate::stage;
use anyhow::{Context, Result, bail};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Major version of the published images this CLI starts by default.
pub const KITS_VERSION: &str = "1";

pub fn sbx_bin() -> String {
    std::env::var("SBX_BIN").unwrap_or_else(|_| "sbx".into())
}

/// The kit reference for NAME: this repo's published image for its kits and
/// templates, else sbx's own agent of that name.
/// `SBX_<NAME>_KIT` (upper case, `-` as `_`) overrides either.
pub fn kit_ref(template: &str) -> String {
    let var = format!("SBX_{}_KIT", template.to_uppercase().replace('-', "_"));
    std::env::var(var).unwrap_or_else(|_| {
        if crate::init::NAMED_KITS.contains(&template) || stage::TEMPLATES.contains(&template) {
            format!("ghcr.io/ricardodantas/sbx-tools/{template}:{KITS_VERSION}")
        } else {
            template.into()
        }
    })
}

/// The agents `sbx-tools run` starts: this repo's templates, then sbx's own.
fn check_agent(template: &str) -> Result<()> {
    if stage::TEMPLATES.contains(&template) || crate::init::BUILTIN_AGENTS.contains(&template) {
        return Ok(());
    }
    bail!(
        "unknown agent '{template}' (expected {} or one of sbx's: {})",
        stage::TEMPLATES.join(", "),
        crate::init::BUILTIN_AGENTS.join(", ")
    )
}

/// Whether `sbx-tools run` stages and mounts host config for TEMPLATE: every
/// agent with a row, except one that has nothing to bring (`shell`). The
/// mounts are made even with `--sync none`, so a later run can sync.
fn syncs_config(template: &str) -> bool {
    agents::row(template).is_some_and(|a| a.none_reason.is_none())
}

/// The default `--sync` list, when `SBX_TOOLS_SYNC` doesn't set one.
pub const SYNC_ENV: &str = "SBX_TOOLS_SYNC";

/// What this run brings from the host: `--sync` / `--no-sync`, else
/// `SBX_TOOLS_SYNC`, else skills, subagents and MCP servers.
fn parts(r: &RunArgs) -> Result<Parts> {
    if let Some(p) = r.sync {
        return Ok(p);
    }
    match std::env::var(SYNC_ENV) {
        Ok(v) if !v.trim().is_empty() => {
            Parts::parse(&v).with_context(|| format!("{SYNC_ENV}={v}"))
        }
        _ => Ok(Parts::DEFAULT),
    }
}

/// Whether `sbx create` flags set `flag` (as `FLAG VALUE` or `FLAG=VALUE`).
fn has_flag(create_flags: &[String], flag: &str) -> bool {
    create_flags
        .iter()
        .any(|f| f == flag || f.strip_prefix(flag).is_some_and(|v| v.starts_with('=')))
}

pub fn mise_kit_ref() -> String {
    kit_ref("mise")
}

/// Lowercase, `[a-z0-9-]` only, no repeated or edge dashes, at most 63 chars.
pub fn sanitize_name(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.to_lowercase().chars() {
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' {
            c
        } else {
            '-'
        };
        if !(c == '-' && out.ends_with('-')) {
            out.push(c);
        }
    }
    out.trim_matches('-').chars().take(63).collect()
}

/// Refuse a `--name` that could leave the cache folder or isn't a sandbox
/// name: letters, digits, `.`, `_` and `-`, not starting with `.` or `-`.
fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 63
        && !name.starts_with(['.', '-'])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !ok {
        bail!(
            "--name {name:?}: use up to 63 letters, digits, '.', '_' and '-', \
             not starting with '.' or '-'"
        );
    }
    Ok(())
}

pub fn cache_dir() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => stage::home()?.join(".cache"),
    };
    Ok(base.join("sbx-tools"))
}

/// Flags of `sbx create` that take a value as the next argument.
fn value_flag(flag: &str) -> bool {
    matches!(
        flag,
        "--name"
            | "-e"
            | "--env"
            | "--env-file"
            | "--kit"
            | "--kit-arg"
            | "--kit-args-file"
            | "--mount"
            | "-m"
            | "--memory"
            | "--cpus"
            | "-p"
            | "--publish"
            | "--pull"
            | "--skills"
            | "--static-mcp"
            | "-t"
            | "--template"
            | "--profile"
            | "--page-size"
            | "--platform"
            | "--ttl"
            | "--on-timeout"
            | "-v"
            | "--volume"
            | "--allow-network"
            | "--deny-network"
            | "--image-ref"
    )
}

/// The note `--no-op-token` prints. sbx-tools passed a 1Password service
/// account token into sandboxes from 1.17.0 to 1.20.0; the flag is still
/// accepted, and ignored, so scripts that pass it keep working.
const NO_OP_TOKEN_NOTE: &str = "--no-op-token is ignored: sbx-tools no longer passes a 1Password \
     token into sandboxes; give agents API keys as sbx custom secrets instead \
     (https://sbxtools.dev/docs/guides/secrets/)";

/// The note `--rex` prints, for `run` and `mcp`. Up to 1.33.0 the delegation
/// server showed runs in Rex panes with it; the flag is still accepted, and
/// ignored, so scripts and sbx's MCP registrations that pass it keep working.
pub const REX_NOTE: &str = "--rex is ignored: sbx-tools no longer runs Rex; to open a sandbox in \
     Rex, create it with the rex kit (https://sbxtools.dev/docs/guides/rex-kit/)";

#[derive(Debug, Default)]
pub struct RunArgs {
    pub with_credentials: bool,
    /// `--sync LIST` or `--no-sync` (none); None: `SBX_TOOLS_SYNC` or the
    /// default.
    pub sync: Option<Parts>,
    pub no_mise: bool,
    /// `--no-delegate`: no `sbx-tools-<sandbox>` registration (DL3).
    pub no_delegate: bool,
    /// `--no-chat`: start `sbx run` as before, without the terminal relay
    /// (DL6).
    pub no_chat: bool,
    /// `--live` (or `SBX_TOOLS_LIVE=1`): start the agent so a question
    /// reaches this chat through the agent's own mechanism (DL22).
    pub live: bool,
    /// `--ask NAME`: another sandbox's open chat (or the sandbox itself)
    /// this sandbox's agent may ask, besides those on its own project (DL8).
    pub ask: Vec<String>,
    pub dry_run: bool,
    pub name: Option<String>,
    pub create_flags: Vec<String>,
    pub paths: Vec<String>,
    pub agent_args: Option<Vec<String>>,
    /// Send `sbx create` output to stderr (the MCP server's stdout is the
    /// protocol channel).
    pub output_to_stderr: bool,
    /// Set by the delegation server: the canonical workspace it checked
    /// against its allowed roots. `prepare` refuses to go on when the first
    /// path no longer resolves to it, also right before `sbx create`.
    pub checked_workspace: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<RunArgs> {
    let mut r = RunArgs::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--with-credentials" => r.with_credentials = true,
            "--no-sync" => r.sync = Some(Parts::NONE),
            "--sync" => {
                i += 1;
                r.sync = Some(Parts::parse(args.get(i).context("--sync needs a value")?)?);
            }
            "--no-mise" => r.no_mise = true,
            "--no-delegate" => r.no_delegate = true,
            "--no-chat" => r.no_chat = true,
            "--live" => r.live = true,
            "--ask" => {
                i += 1;
                r.ask
                    .push(args.get(i).context("--ask needs a sandbox name")?.clone());
            }
            _ if a.starts_with("--ask=") => r.ask.push(a["--ask=".len()..].to_string()),
            "--no-op-token" => crate::log(NO_OP_TOKEN_NOTE),
            "--rex" => crate::log(REX_NOTE),
            "--dry-run" => r.dry_run = true,
            "--name" => {
                i += 1;
                r.name = Some(args.get(i).context("--name needs a value")?.clone());
            }
            "--" => {
                r.agent_args = Some(args[i + 1..].to_vec());
                break;
            }
            _ if a.starts_with("--name=") => r.name = Some(a["--name=".len()..].to_string()),
            _ if a.starts_with("--sync=") => r.sync = Some(Parts::parse(&a["--sync=".len()..])?),
            _ if a.starts_with('-') && a.contains('=') => r.create_flags.push(a.into()),
            _ if a.starts_with('-') => {
                r.create_flags.push(a.into());
                if value_flag(a) {
                    i += 1;
                    r.create_flags.push(
                        args.get(i)
                            .with_context(|| format!("{a} needs a value"))?
                            .clone(),
                    );
                }
            }
            _ => r.paths.push(a.into()),
        }
        i += 1;
    }
    if r.paths.is_empty() {
        r.paths.push(".".into());
    }
    if std::env::var("SBX_TOOLS_LIVE").is_ok_and(|v| v.trim() == "1") {
        r.live = true;
    }
    r.ask = crate::mcp::allowed_sandbox_names(&r.ask)
        .map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace("--allow-sandbox", "--ask")))?;
    Ok(r)
}

/// Run a command, or print it quoted (`+ 'a' 'b'`) in dry-run mode.
fn run_cmd(dry_run: bool, args: &[String], quiet: bool) -> Result<bool> {
    run_cmd_to(dry_run, args, quiet, false)
}

fn run_cmd_to(dry_run: bool, args: &[String], quiet: bool, to_stderr: bool) -> Result<bool> {
    if dry_run {
        let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
        println!("+ {}", quoted.join(" "));
        return Ok(true);
    }
    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..]);
    if quiet || to_stderr {
        // Nothing to answer, and the MCP server's stdin is the protocol.
        cmd.stdin(Stdio::null());
    }
    if quiet {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    } else if to_stderr {
        cmd.stdout(std::io::stderr());
    }
    let status = cmd
        .status()
        .with_context(|| format!("cannot run {}", args[0]))?;
    Ok(status.success())
}

/// Allow the remote MCP hosts in `config` for sandbox `name`: those its MCP
/// config files name that your own host config names too.
pub fn allow_mcp_hosts(config: &Path, name: &str, dry_run: bool) -> Result<()> {
    allow_hosts(&[config], name, dry_run)
}

fn allow_hosts(dirs: &[&Path], name: &str, dry_run: bool) -> Result<()> {
    let hosts = stage::mcp_hosts(dirs)?.join(",");
    if hosts.is_empty() {
        return Ok(());
    }
    let cmd: Vec<String> = [
        &sbx_bin(),
        "policy",
        "allow",
        "network",
        &hosts,
        "--sandbox",
        name,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if !run_cmd(dry_run, &cmd, true)? {
        crate::log(&format!(
            "could not allow MCP hosts ({hosts}); add them with: sbx policy allow network HOST --sandbox {name}"
        ));
    }
    Ok(())
}

/// The sync script (`shared/bin/sbx-config-sync`, copied here by
/// `scripts/sync-shared`), run in sbx's own agents' sandboxes.
const SYNC_SCRIPT: &str = include_str!("sbx-config-sync.sh");

/// Reads, in the sandbox: its `$HOME`, the names the last merge added
/// (`~/.sbx-tools/mcp-AGENT.json`, or the old claude list `$3`), and the
/// agent's MCP file `$1` (at most 16 MiB and one byte). Exit 3: no staging
/// mount.
const MCP_READ: &str = r#"[ -d "${SBX_HOST_CONFIG:-/run/host-config}" ] || exit 3
printf '%s\n--sbx-tools--\n' "$HOME"
n="$HOME/.sbx-tools/mcp-$2.json"
if [ -f "$n" ]; then head -c 65536 "$n"
elif [ -n "$3" ] && [ -f "$HOME/$3" ]; then head -c 65536 "$HOME/$3"; fi
printf '\n--sbx-tools--\n'
if [ -f "$HOME/$1" ]; then echo present; head -c 16777217 "$HOME/$1"; else echo missing; fi
"#;

/// Writes, in the sandbox: stdin to the agent's MCP file `$1` (when `$4` is
/// `write`) through a temp file and `mv`, so a link there is replaced, not
/// written through; then the managed names `$3`.
const MCP_WRITE: &str = r#"umask 077
f="$HOME/$1" n="$HOME/.sbx-tools/mcp-$2.json"
mkdir -p "$HOME/.sbx-tools" || exit 1
if [ "$4" = write ]; then
  mkdir -p "$(dirname "$f")" && cat > "$f.sbx-tmp" && mv -f "$f.sbx-tmp" "$f" ||
    { rm -f "$f.sbx-tmp"; exit 1; }
fi
printf '%s\n' "$3" > "$n.sbx-tmp" && mv -f "$n.sbx-tmp" "$n"
"#;

/// The largest MCP file the merge reads from a sandbox (as `read_config`).
const MAX_MCP_FILE: usize = 16 << 20;

/// Where the sync and MCP scripts run: an sbx sandbox (`sbx exec`, the
/// staging folder at /run/host-config), or a macOS VM (`tart exec`, the
/// staging folder mounted at `config`).
#[derive(Clone, Debug)]
pub enum Guest {
    Sandbox,
    Tart { config: String },
}

impl Guest {
    fn bin(&self) -> String {
        match self {
            Guest::Sandbox => sbx_bin(),
            Guest::Tart { .. } => crate::macos::tart_bin(),
        }
    }

    /// `BIN exec [-i] NAME`, ready for the command to run there.
    pub fn exec(&self, name: &str, interactive: bool) -> Command {
        let mut cmd = Command::new(self.bin());
        cmd.arg("exec");
        if interactive {
            cmd.arg("-i");
        }
        cmd.arg(name);
        if let Guest::Tart { config } = self {
            cmd.args(["/usr/bin/env", &format!("SBX_HOST_CONFIG={config}")]);
        }
        cmd
    }
}

/// The one-line note for a sandbox made without the staging mount.
fn not_ours(name: &str, template: &str) -> String {
    format!(
        "{name} was not made by sbx-tools, so your config can't reach it; \
         to fix: sbx rm {name}, then sbx-tools run {template}"
    )
}

/// Copy the staged config into sandbox `name` of sbx's agent `template`,
/// then merge its MCP servers into the agent's MCP file, before `sbx run`
/// attaches: `sbx exec` starts a stopped sandbox first, so this runs after
/// sbx's container start (which rewrites devin's and kiro's MCP files). The
/// templates copy their config themselves (`sbx-launch`). Failures are
/// logged; the agent still starts. Nothing goes to stdout but dry-run
/// lines (the delegation server's stdout is its protocol channel).
pub fn sync_into(name: &str, template: &str, r: &RunArgs) -> Result<()> {
    let Some(agent) =
        agents::row(template).filter(|a| a.entry == Entry::Builtin && a.none_reason.is_none())
    else {
        return Ok(());
    };
    let parts = parts(r)?;
    if parts.is_none() {
        return Ok(());
    }
    let mcp = agent.mcp.first().filter(|_| parts.mcp);
    if r.dry_run {
        let sbx = sbx_bin();
        println!("+ '{sbx}' 'exec' '{name}' 'sh' '-c' '<copy your config into the sandbox>'");
        if let Some(mcp) = mcp {
            println!(
                "+ '{sbx}' 'exec' '-i' '{name}' 'sh' '-c' '<merge your MCP servers into ~/{}>'",
                mcp.file
            );
        }
        return Ok(());
    }
    match copy_config(name, &Guest::Sandbox)? {
        Some(0) => {}
        Some(3) => {
            crate::log(&not_ours(name, template));
            return Ok(());
        }
        _ => crate::log(&format!("could not copy your config into {name}")),
    }
    if let Some(mcp) = mcp
        && let Err(e) = merge_mcp(name, agent, mcp, r.with_credentials, &Guest::Sandbox)
    {
        crate::log(&format!("could not add your MCP servers to {name}: {e:#}"));
    }
    Ok(())
}

/// Run the sync script in `name`; its exit code (0 done, 3 no staging
/// folder).
pub fn copy_config(name: &str, guest: &Guest) -> Result<Option<i32>> {
    let copied = guest
        .exec(name, false)
        .args(["sh", "-c", SYNC_SCRIPT])
        .stdin(Stdio::null())
        .stdout(std::io::stderr())
        .status()
        .with_context(|| format!("cannot run {}", guest.bin()))?;
    Ok(copied.code())
}

/// The staged servers of `agent` for sandbox `name`: the credentials
/// folder's with --with-credentials, else the config folder's. Empty when
/// none were staged.
fn staged_servers(
    name: &str,
    agent: &Agent,
    with_credentials: bool,
) -> Result<serde_json::Map<String, serde_json::Value>> {
    let dir = cache_dir()?.join(name);
    let rel = stage::staged_mcp_file(agent.name);
    let mut folders = vec![dir.join("config")];
    if with_credentials {
        folders.insert(0, dir.join("auth"));
    }
    for folder in folders {
        let Ok(bytes) = std::fs::read(folder.join(&rel)) else {
            continue;
        };
        let json: serde_json::Value = serde_json::from_slice(&bytes)
            .with_context(|| format!("cannot read {}", folder.join(&rel).display()))?;
        return Ok(json["mcpServers"].as_object().cloned().unwrap_or_default());
    }
    Ok(serde_json::Map::new())
}

/// Read the agent's MCP file from sandbox `name`, merge the staged servers
/// in (host_mcp::merge) and write it back, with the names it manages now.
pub fn merge_mcp(
    name: &str,
    agent: &Agent,
    mcp: &Mcp,
    with_credentials: bool,
    guest: &Guest,
) -> Result<()> {
    let mut staged = staged_servers(name, agent, with_credentials)?;
    // The old claude merge kept its names here.
    let legacy = if agent.name == "claude" {
        ".claude/.sbx-tools-mcp.json"
    } else {
        ""
    };
    let out = guest
        .exec(name, false)
        .args(["sh", "-c", MCP_READ, "sh"])
        .args([mcp.file, agent.name, legacy])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .with_context(|| format!("cannot run {}", guest.bin()))?;
    match out.status.code() {
        Some(0) => {}
        Some(3) => bail!("it has no staging folder (sbx rm {name}, then run again)"),
        _ => bail!("cannot read ~/{} there", mcp.file),
    }
    let text = String::from_utf8(out.stdout).context("not UTF-8")?;
    let mut sections = text.splitn(3, "\n--sbx-tools--\n");
    let (Some(sandbox_home), Some(names), Some(file)) =
        (sections.next(), sections.next(), sections.next())
    else {
        bail!("unexpected answer from the sandbox");
    };
    let previous: Vec<String> = serde_json::from_str(names.trim()).unwrap_or_default();
    let current = match file.split_once('\n') {
        Some(("present", body)) if body.len() > MAX_MCP_FILE => {
            bail!("~/{} is larger than 16 MiB", mcp.file)
        }
        Some(("present", body)) => Some(body),
        _ => None,
    };
    if current.is_none() && staged.is_empty() && previous.is_empty() {
        return Ok(());
    }
    let host_home = stage::home()?;
    for entry in staged.values_mut() {
        host_mcp::rewrite_home(entry, &host_home.to_string_lossy(), sandbox_home.trim());
    }
    let merged = host_mcp::merge(mcp.format, current, &staged, &previous)?;
    for clash in &merged.clashes {
        crate::log(&format!(
            "left out MCP server {clash}: {name}'s ~/{} has its own server of that name",
            mcp.file
        ));
    }
    let mut write = guest
        .exec(name, true)
        .args(["sh", "-c", MCP_WRITE, "sh"])
        .args([mcp.file, agent.name])
        .arg(serde_json::to_string(&merged.names)?)
        .arg(if merged.changed { "write" } else { "keep" })
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("cannot run {}", guest.bin()))?;
    if let Some(mut stdin) = write.stdin.take() {
        use std::io::Write;
        if merged.changed {
            stdin.write_all(merged.text.as_bytes())?;
        }
    }
    if !write.wait()?.success() {
        bail!("cannot write ~/{} there", mcp.file);
    }
    let added: Vec<&String> = merged
        .names
        .iter()
        .filter(|n| !previous.contains(n))
        .collect();
    if agent.name == "cursor" && !added.is_empty() {
        crate::log(&format!(
            "cursor-agent loads a new MCP server only once you approve it: in {name}, \
             run cursor-agent mcp enable NAME, or start it with --approve-mcps"
        ));
    }
    Ok(())
}

/// Whether sbx has a sandbox called `name`.
pub fn sandbox_exists(name: &str) -> bool {
    Command::new(sbx_bin())
        .args(["inspect", name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// An existing sandbox that can't be reused for a workspace: its primary
/// workspace is another folder, or sbx doesn't say which one it is.
#[derive(Debug)]
pub struct OtherWorkspace {
    pub name: String,
    /// The primary workspace `sbx inspect` reports, if any.
    pub found: Option<String>,
}

impl std::fmt::Display for OtherWorkspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = &self.name;
        match &self.found {
            Some(ws) => write!(f, "sandbox {name} already exists for another folder ({ws})")?,
            None => write!(
                f,
                "sandbox {name} already exists, and sbx doesn't say which folder it is for"
            )?,
        }
        write!(
            f,
            "; pass --name to use another sandbox, or remove it with: sbx rm {name}"
        )
    }
}

impl std::error::Error for OtherWorkspace {}

/// Whether sandbox `name` exists and may be reused for workspace `ws` (a
/// canonical path): `Ok(false)` when there is none, `Ok(true)` when its
/// primary workspace is `ws`, and an error when it is any other folder.
/// Reusing a sandbox made for another project would hand that project's
/// agent this one's staged config, sign-ins and terminal.
pub fn reusable_sandbox(name: &str, ws: &Path) -> Result<bool, OtherWorkspace> {
    let out = Command::new(sbx_bin())
        .args(["inspect", name, "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    // No sandbox (or no sbx): `sbx create` says what is wrong.
    let Some(out) = out.ok().filter(|o| o.status.success()) else {
        return Ok(false);
    };
    let found = serde_json::from_slice::<serde_json::Value>(&out.stdout)
        .ok()
        .and_then(|v| v["workspace"].as_str().map(str::to_string))
        .filter(|w| !w.is_empty());
    match found {
        Some(w) if same_folder(&w, ws) => Ok(true),
        found => Err(OtherWorkspace {
            name: name.to_string(),
            found,
        }),
    }
}

/// How long the kit drift check may take before `run` goes on without it.
const KIT_CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// `sbx ARGS --json`, parsed; `None` on any failure.
fn sbx_json(args: &[&str]) -> Option<serde_json::Value> {
    let out = Command::new(sbx_bin())
        .args(args)
        .arg("--json")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    serde_json::from_slice(&out.stdout).ok()
}

/// sbx copies a kit's network rules into a sandbox when it creates it, so a
/// sandbox made before a mise kit release lacks the hosts the release
/// added. On re-attach, name them and say how to allow them. Best effort:
/// any failure, or a check slower than `KIT_CHECK_TIMEOUT`, says nothing.
fn kit_drift_note(name: &str) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let owned = name.to_string();
    std::thread::spawn(move || {
        let _ = tx.send(missing_kit_hosts(&owned));
    });
    let missing = rx.recv_timeout(KIT_CHECK_TIMEOUT).ok()??;
    if missing.is_empty() {
        return None;
    }
    Some(format!(
        "{name} was created with an older mise kit: the current kit also allows {}. \
         To allow them: sbx policy allow network \"{}\" --sandbox {name} \
         (or recreate the sandbox: sbx rm {name})",
        missing.join(", "),
        missing.join(",")
    ))
}

/// The current mise kit's allowed hosts that no rule for sandbox `name`
/// allows. `None` when the sandbox has no mise kit or sbx can't say.
fn missing_kit_hosts(name: &str) -> Option<Vec<String>> {
    let kit = mise_kit_ref();
    let inspect = sbx_json(&["inspect", name])?;
    let kits = inspect["kits"].as_array()?;
    if !kits.iter().any(|k| k.as_str() == Some(kit.as_str())) {
        return None;
    }
    let current = sbx_json(&["kit", "inspect", &kit])?;
    let policy = sbx_json(&["policy", "ls"])?;
    Some(not_allowed(&current, &policy, name))
}

/// Hosts in the kit's `permissions.network.allow` that no active network
/// allow rule for sandbox `name` (or for every sandbox) lists.
fn not_allowed(kit: &serde_json::Value, policy: &serde_json::Value, name: &str) -> Vec<String> {
    let scope = format!("sandbox:{name}");
    let allowed: std::collections::HashSet<&str> = policy["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            r["resource_type"] == "network"
                && r["decision"] == "allow"
                && r["status"].as_str().is_none_or(|s| s == "active")
                && (r["applies_to"] == scope.as_str() || r["applies_to"] == "all")
        })
        .flat_map(|r| r["resources"].as_array().into_iter().flatten())
        .filter_map(|h| h.as_str())
        .collect();
    kit["permissions"]["network"]["allow"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| h.as_str())
        .filter(|h| !allowed.contains(h))
        .map(str::to_string)
        .collect()
}

/// sbx records the workspace as it was given, made absolute but not
/// resolved, so compare where it leads now.
fn same_folder(recorded: &str, ws: &Path) -> bool {
    let p = Path::new(recorded);
    p == ws || p.canonicalize().is_ok_and(|c| c == ws)
}

/// Stage config, create the sandbox unless it exists, and allow its MCP
/// hosts. Returns the sandbox name and whether it already existed.
pub fn prepare(template: &str, r: &RunArgs) -> Result<(String, bool)> {
    check_agent(template)?;
    let syncs = syncs_config(template);
    let parts = parts(r)?;
    if r.with_credentials
        && agents::row(template).is_none_or(|a| a.credentials == Credentials::Refused)
    {
        bail!(
            "--with-credentials works with {} only, not {template}",
            agents::with_credentials_names()
        );
    }
    let ws = r.paths[0].split(':').next().unwrap_or(".");
    let ws_abs = Path::new(ws)
        .canonicalize()
        .with_context(|| format!("no such workspace: {}", r.paths[0]))?;
    let base = ws_abs
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    if let Some(n) = &r.name {
        check_name(n)?;
    }
    let name = r
        .name
        .clone()
        .unwrap_or_else(|| sanitize_name(&format!("{template}-{base}")));
    if name.is_empty() {
        bail!("empty sandbox name");
    }
    if r.checked_workspace.as_ref().is_some_and(|c| *c != ws_abs) {
        bail!("{ws} changed after it was checked");
    }
    // Before staging anything: never stage config or sign-ins for, or
    // attach to, a sandbox made for another folder.
    let exists = reusable_sandbox(&name, &ws_abs)?;

    let staging = if syncs {
        Some(stage_dirs(template, &name, r, parts)?)
    } else {
        None
    };

    let sbx = sbx_bin();
    if !exists || r.dry_run {
        // Staging takes a while: the workspace must still be the folder
        // that was checked when sbx resolves it.
        let want = r.checked_workspace.as_ref().unwrap_or(&ws_abs);
        if Path::new(ws).canonicalize().ok().as_ref() != Some(want) {
            bail!("{ws} changed while preparing the sandbox; run again");
        }
        let mut cmd = vec![sbx.clone(), "create".into(), "--name".into(), name.clone()];
        cmd.extend(r.create_flags.iter().cloned());
        // The sandbox's own delegation server, after the user's own
        // static MCP set (DL1). Registered first: sbx create checks names.
        if delegation_reg::skipped(template, r).is_none()
            && delegation_reg::ensure_registered(
                &name,
                &delegation_reg::extra_args(&r.ask),
                r.dry_run,
            )?
        {
            cmd.extend(delegation_reg::create_flags(&name));
        }
        // sbx mounts its skills store read-only over these agents' skills
        // folder; off, the folder takes the host's skills (decision 9).
        if parts.skills
            && agents::row(template).is_some_and(|a| a.store_over_skills)
            && !has_flag(&r.create_flags, "--skills")
        {
            cmd.extend(["--skills".into(), "off".into()]);
        }
        if !r.no_mise {
            cmd.extend(["--kit".into(), mise_kit_ref()]);
        }
        cmd.push(kit_ref(template));
        cmd.extend(r.paths.iter().cloned());
        if let Some((config, auth)) = &staging {
            cmd.push(format!("{}:/run/host-config:ro", config.display()));
            cmd.push(format!("{}:/run/host-auth:ro", auth.display()));
        }
        if !run_cmd_to(r.dry_run, &cmd, false, r.output_to_stderr)? {
            bail!("sbx create failed");
        }
    }

    if let Some((config, auth)) = &staging {
        let staged: &[&Path] = if r.with_credentials {
            &[config, auth]
        } else {
            &[config]
        };
        allow_hosts(staged, &name, r.dry_run)?;
    }
    Ok((name, exists))
}

/// Stage config (and, with --with-credentials, sign-ins) into the private
/// cache folders of sandbox `name`; returns them (config, auth). Refuses a
/// cache folder that is a symlink or belongs to another user.
fn stage_dirs(template: &str, name: &str, r: &RunArgs, parts: Parts) -> Result<(PathBuf, PathBuf)> {
    let cache = cache_dir()?;
    let dir = cache.join(name);
    stage::private_dir(&cache)?;
    stage::private_dir(&dir)?;
    let (config, auth) = (dir.join("config"), dir.join("auth"));
    if parts.is_none() {
        stage::empty_private_dir(&config)?;
    } else {
        let totals = stage::stage_with(template, &config, r.with_credentials, parts)?;
        if r.dry_run {
            crate::log(&format!("dry run: {totals}"));
        }
    }
    if r.with_credentials {
        stage::stage_credentials(template, &auth, r.dry_run)?;
    } else {
        stage::empty_private_dir(&auth)?;
    }
    Ok((config, auth))
}

pub fn cmd_run(template: &str, args: &[String]) -> Result<()> {
    let r = parse(args)?;
    let (name, existed) = prepare(template, &r)?;
    if existed && !r.dry_run && (r.no_mise || !r.create_flags.is_empty() || r.paths.len() > 1) {
        crate::log(&format!(
            "{name} exists, so --no-mise, sbx create flags and extra workspaces were ignored; \
             to change them: sbx rm {name}"
        ));
    }
    if existed
        && !r.dry_run
        && let Some(note) = kit_drift_note(&name)
    {
        crate::log(&note);
    }
    // A sandbox made before delegation was on by default gets it now.
    if existed
        && !r.dry_run
        && delegation_reg::skipped(template, &r).is_none()
        && let Err(e) = delegation_reg::ensure_loaded(&name, &delegation_reg::extra_args(&r.ask))
    {
        crate::log(&format!("delegation: could not check {name}: {e:#}"));
    }
    sync_into(&name, template, &r)?;
    // A chat's agent answers questions with its own server's
    // answer_delegation.
    let answers = delegation_reg::skipped(template, &r).is_none();
    let sbx = sbx_bin();

    let live = match (r.live, crate::live::path_for(template)) {
        (false, _) => None,
        (true, None) => {
            crate::log(&format!(
                "--live: {template} has no live path; questions from other agents are typed into its chat"
            ));
            None
        }
        (true, Some(_)) if r.no_chat || !crate::chat::wanted(false) => {
            crate::log("--live needs the chat (a terminal, without --no-chat); starting as usual");
            None
        }
        (true, Some(p)) => Some(p),
    };
    let mut cmd = vec![sbx.clone(), "run".into(), "--name".into(), name.clone()];
    let agent_args = r.agent_args.clone().filter(|a| !a.is_empty());
    let mut session = None;
    let chat_agent = crate::mcp::chat_agent(template).or(live.map(|(a, _)| a));
    let relay = !r.dry_run && chat_agent.is_some() && crate::chat::wanted(r.no_chat);
    let workspace = if relay {
        crate::mcp::primary_workspace(&name)
    } else {
        None
    };
    if let Some((_, "claude")) = live
        && !r.dry_run
    {
        // The chat attaches to a background session, so a message can join
        // it with `claude --resume` (P17).
        match workspace
            .as_deref()
            .context("sbx doesn't say which workspace the sandbox has")
            .and_then(|ws| crate::live::claude_start(&name, ws))
        {
            Ok((short, id)) => {
                if agent_args.is_some() {
                    crate::log(
                        "--live: claude attaches to its background session, so the arguments after -- are left out",
                    );
                }
                cmd.extend(["--".into(), "attach".into(), short]);
                session = Some(id);
            }
            Err(e) => {
                crate::log(&format!(
                    "--live: could not start claude's background session ({e:#}); questions are typed into the chat instead"
                ));
            }
        }
    }
    if session.is_none()
        && let Some(agent_args) = agent_args
    {
        cmd.push("--".into());
        cmd.extend(agent_args);
    }
    if r.dry_run {
        run_cmd(true, &cmd, false)?;
        return Ok(());
    }
    // The terminal relay (DL6): the chat can take questions from other
    // agents; with --live, through the agent's own path first.
    let path = match live {
        Some((_, "claude")) if session.is_none() => "relay",
        Some((_, p)) => p,
        None => "relay",
    };
    if relay && let Some(agent) = chat_agent {
        let info = crate::chat::Info {
            agent,
            workspace: workspace.as_deref(),
            answers,
            path,
            session: session.as_deref(),
        };
        let code = crate::chat::run(&name, &info, &cmd)?;
        std::process::exit(code);
    }
    let err = Command::new(&cmd[0]).args(&cmd[1..]).exec();
    Err(err).with_context(|| format!("cannot run {sbx}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_hosts_a_sandbox_lacks_are_named() {
        let kit = serde_json::json!({"permissions": {"network": {"allow": [
            "mise.jdx.dev:443", "api.hetzner.cloud:443", "api.bunny.net:443", "*.bunny.net:443"
        ]}}});
        let policy = serde_json::json!({"rules": [
            {"applies_to": "sandbox:s", "resource_type": "network", "decision": "allow",
             "status": "active", "resources": ["mise.jdx.dev:443"]},
            {"applies_to": "all", "resource_type": "network", "decision": "allow",
             "resources": ["*.bunny.net:443"]},
            {"applies_to": "sandbox:other", "resource_type": "network", "decision": "allow",
             "resources": ["api.hetzner.cloud:443"]},
            {"applies_to": "sandbox:s", "resource_type": "network", "decision": "deny",
             "resources": ["api.bunny.net:443"]},
            {"applies_to": "sandbox:s", "resource_type": "network", "decision": "allow",
             "status": "inactive", "resources": ["api.hetzner.cloud:443"]}
        ]});
        assert_eq!(
            not_allowed(&kit, &policy, "s"),
            ["api.hetzner.cloud:443", "api.bunny.net:443"]
        );
        let all = serde_json::json!({"rules": [{"applies_to": "sandbox:s",
            "resource_type": "network", "decision": "allow",
            "resources": ["mise.jdx.dev:443", "api.hetzner.cloud:443", "api.bunny.net:443", "*.bunny.net:443"]}]});
        assert!(not_allowed(&kit, &all, "s").is_empty());
        assert!(not_allowed(&serde_json::json!({}), &policy, "s").is_empty());
    }

    #[test]
    fn every_sbx_agent_runs_and_others_do_not() {
        for a in [
            "omp",
            "agy",
            "claude",
            "codex",
            "copilot",
            "shell",
            "docker-agent",
        ] {
            assert!(check_agent(a).is_ok(), "{a}");
        }
        let e = check_agent("nope").unwrap_err().to_string();
        assert!(
            e.contains("unknown agent 'nope'") && e.contains("opencode"),
            "{e}"
        );
        assert!(syncs_config("claude") && syncs_config("codex") && syncs_config("omp"));
        assert!(!syncs_config("shell"));
    }

    #[test]
    fn builtin_agents_use_sbx_s_own_kit() {
        // SAFETY: tests that read SBX_*_KIT set only names no other test reads.
        unsafe { std::env::remove_var("SBX_CODEX_KIT") };
        assert_eq!(kit_ref("codex"), "codex");
        unsafe { std::env::set_var("SBX_DOCKER_AGENT_KIT", "./my-kit") };
        assert_eq!(kit_ref("docker-agent"), "./my-kit");
        unsafe { std::env::remove_var("SBX_DOCKER_AGENT_KIT") };
    }

    #[test]
    fn names() {
        assert_eq!(sanitize_name("omp-My Project"), "omp-my-project");
        assert_eq!(sanitize_name("--A__b--"), "a-b");
        assert_eq!(sanitize_name(&"x".repeat(80)).len(), 63);
    }

    #[test]
    fn same_folder_follows_how_sbx_spelled_the_workspace() {
        let tmp = std::env::temp_dir().join(format!("sbxk-same-{}", std::process::id()));
        let (a, b) = (tmp.join("a"), tmp.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let a_real = a.canonicalize().unwrap();
        let link = tmp.join("link");
        std::os::unix::fs::symlink(&a, &link).unwrap();
        assert!(same_folder(a_real.to_str().unwrap(), &a_real));
        assert!(same_folder(link.to_str().unwrap(), &a_real));
        assert!(!same_folder(b.to_str().unwrap(), &a_real));
        assert!(!same_folder("/no/such/folder", &a_real));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn other_workspace_error_says_what_to_do() {
        let e = OtherWorkspace {
            name: "omp-app".into(),
            found: Some("/home/user/oss/app".into()),
        }
        .to_string();
        assert!(
            e.contains("already exists for another folder (/home/user/oss/app)"),
            "{e}"
        );
        assert!(
            e.contains("pass --name") && e.contains("sbx rm omp-app"),
            "{e}"
        );
    }

    #[test]
    fn parses_flags_paths_and_agent_args() {
        let a: Vec<String> = [
            "--no-mise",
            "--name=n",
            "--cpus",
            "4",
            "-e",
            "A=1",
            "/p",
            "--",
            "-c",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let r = parse(&a).unwrap();
        assert!(r.no_mise);
        assert_eq!(r.name.as_deref(), Some("n"));
        assert_eq!(r.create_flags, ["--cpus", "4", "-e", "A=1"]);
        assert_eq!(r.paths, ["/p"]);
        assert_eq!(r.agent_args.unwrap(), ["-c"]);
    }

    fn strings(s: &[&str]) -> Vec<String> {
        s.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn parses_sync_lists() {
        let r = parse(&strings(&["--sync", "skills,mcp", "."])).unwrap();
        assert_eq!(
            r.sync,
            Some(Parts {
                skills: true,
                mcp: true,
                ..Parts::NONE
            })
        );
        assert!(r.create_flags.is_empty());
        let r = parse(&strings(&["--sync=none"])).unwrap();
        assert_eq!(r.sync, Some(Parts::NONE));
        assert_eq!(
            parse(&strings(&["--no-sync"])).unwrap().sync,
            Some(Parts::NONE)
        );
        assert!(parse(&strings(&["--sync", "settings"])).is_err());
        assert!(parse(&strings(&["--sync"])).is_err());
        assert_eq!(parse(&[]).unwrap().sync, None);
    }

    #[test]
    fn finds_a_create_flag_in_either_form() {
        assert!(has_flag(&strings(&["--skills", "readonly"]), "--skills"));
        assert!(has_flag(&strings(&["--skills=off"]), "--skills"));
        assert!(!has_flag(&strings(&["--skills-x"]), "--skills"));
    }

    #[test]
    fn accepts_and_ignores_no_op_token() {
        let r = parse(&strings(&["--no-op-token", "-e", "A=1"])).unwrap();
        // Not an `sbx create` flag, not a workspace: dropped.
        assert_eq!(r.create_flags, ["-e", "A=1"]);
        assert_eq!(r.paths, ["."]);
    }

    #[test]
    fn accepts_and_ignores_rex() {
        let r = parse(&strings(&["--rex", "-e", "A=1"])).unwrap();
        assert_eq!(r.create_flags, ["-e", "A=1"]);
        assert_eq!(r.paths, ["."]);
        // After `--` it is the agent's own argument.
        let r = parse(&strings(&["--", "--rex"])).unwrap();
        assert_eq!(r.agent_args.unwrap(), ["--rex"]);
    }
}
