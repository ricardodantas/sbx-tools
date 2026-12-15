//! `sbx-tools run AGENT`: stage host config (omp, agy, claude), create the sandbox
//! once, allow its remote MCP hosts, then hand the terminal to `sbx run`.
//! `claude` is sbx's built-in agent; its MCP servers are merged in with
//! `sbx exec` before the terminal is handed over.
//!
//! A 1Password service account token in `OP_SERVICE_ACCOUNT_TOKEN` goes into
//! the sandbox it creates, as a bare `-e OP_SERVICE_ACCOUNT_TOKEN`: `sbx`
//! reads the value from the environment it inherits, so the token is never
//! on a command line or in any output.

use crate::stage::{self, agents_for};
use anyhow::{Context, Result, bail};
use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Major version of the published images this CLI starts by default.
pub const KITS_VERSION: &str = "1";

pub fn sbx_bin() -> String {
    std::env::var("SBX_BIN").unwrap_or_else(|_| "sbx".into())
}

/// The kit `sbx create` gets for TEMPLATE: this repo's published image for
/// omp, agy and mise, else sbx's own agent of that name. `SBX_<NAME>_KIT`
/// (upper case, `-` as `_`) overrides either.
pub fn kit_ref(template: &str) -> String {
    let var = format!("SBX_{}_KIT", template.to_uppercase().replace('-', "_"));
    std::env::var(var).unwrap_or_else(|_| match template {
        "omp" | "agy" | "mise" => {
            format!("ghcr.io/ricardodantas/sbx-tools/{template}:{KITS_VERSION}")
        }
        builtin => builtin.into(),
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

/// Whether `sbx-tools run` stages host config for TEMPLATE. sbx's other
/// agents start as sbx makes them, with the mise kit and the 1Password
/// token but no staged config.
fn syncs_config(template: &str) -> bool {
    agents_for(template).is_ok()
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

fn cache_dir() -> Result<PathBuf> {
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

/// The variable that holds a 1Password service account token, which `op`
/// in the sandbox signs in with.
pub const OP_TOKEN: &str = "OP_SERVICE_ACCOUNT_TOKEN";

/// Whether `sbx create` gets `-e OP_SERVICE_ACCOUNT_TOKEN`: the token is set
/// and not empty (`token`), --no-op-token wasn't given (`skip`), and
/// `create_flags` don't set the variable already.
fn forwards_op_token(create_flags: &[String], skip: bool, token: Option<&OsStr>) -> bool {
    !skip && token.is_some_and(|t| !t.is_empty()) && !sets_env(create_flags, OP_TOKEN)
}

/// Whether `sbx create` flags set variable `key` with -e/--env, bare or
/// as KEY=VALUE.
fn sets_env(create_flags: &[String], key: &str) -> bool {
    let mut i = 0;
    while i < create_flags.len() {
        let flag = create_flags[i].as_str();
        let value = match flag.split_once('=') {
            Some(("-e" | "--env", v)) => Some(v),
            Some(_) => None,
            None if value_flag(flag) => {
                i += 1;
                create_flags
                    .get(i)
                    .map(String::as_str)
                    .filter(|_| matches!(flag, "-e" | "--env"))
            }
            None => None,
        };
        if value.is_some_and(|v| v.split('=').next() == Some(key)) {
            return true;
        }
        i += 1;
    }
    false
}

/// The `sbx create` flags that pass this environment's 1Password token
/// into a new sandbox, with a note on stderr; none when it isn't passed.
/// The child `sbx` must inherit this environment (it reads the value).
pub fn op_token_flags(create_flags: &[String], skip: bool) -> Vec<String> {
    if !forwards_op_token(create_flags, skip, std::env::var_os(OP_TOKEN).as_deref()) {
        return Vec::new();
    }
    crate::log(&format!(
        "passing {OP_TOKEN} into the sandbox (--no-op-token to skip)"
    ));
    vec!["-e".into(), OP_TOKEN.into()]
}

/// Whether this environment has a 1Password token that `sbx-tools run`
/// would pass to a new sandbox.
fn op_token_set(skip: bool) -> bool {
    !skip && std::env::var_os(OP_TOKEN).is_some_and(|t| !t.is_empty())
}

#[derive(Debug, Default)]
pub struct RunArgs {
    pub with_credentials: bool,
    pub no_sync: bool,
    pub no_mise: bool,
    /// Don't pass OP_SERVICE_ACCOUNT_TOKEN into a new sandbox.
    pub no_op_token: bool,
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
            "--no-sync" => r.no_sync = true,
            "--no-mise" => r.no_mise = true,
            "--no-op-token" => r.no_op_token = true,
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

/// Runs in a claude sandbox before each attach: replaces the MCP servers it
/// merged last time with the staged ones (credentials folder first), and
/// leaves every other entry, sbx's `mcp-gateway` included, alone.
/// Exit 3: the sandbox has no staging mount (made by plain `sbx run claude`).
const CLAUDE_MCP_SYNC: &str = r#"set -e
[ -d /run/host-config ] || exit 3
f=/run/host-auth/__FILE__
[ -f "$f" ] || f=/run/host-config/__FILE__
c="$HOME/.claude.json" o="$HOME/.claude/.sbx-tools-mcp.json"
mkdir -p "$HOME/.claude"
[ -s "$c" ] || echo '{}' > "$c"
[ -s "$o" ] || echo '[]' > "$o"
s=$(mktemp) t=$(mktemp)
if [ -f "$f" ]; then cat "$f" > "$s"; else echo '{"mcpServers":{}}' > "$s"; fi
jq --slurpfile s "$s" --slurpfile o "$o" '.mcpServers = (((.mcpServers // {}) | with_entries(select(.key as $k | ($o[0] | index($k)) == null))) + $s[0].mcpServers)' "$c" > "$t"
cat "$t" > "$c"
jq '.mcpServers | keys' "$s" > "$o"
rm -f "$s" "$t"
"#;

/// Merge the staged Claude MCP servers into sandbox `name`.
fn sync_claude_mcp(name: &str, dry_run: bool) -> Result<()> {
    let script = CLAUDE_MCP_SYNC.replace("__FILE__", stage::CLAUDE_MCP);
    let cmd: Vec<String> = [&sbx_bin(), "exec", name, "sh", "-c", &script]
        .iter()
        .map(|s| s.to_string())
        .collect();
    if dry_run {
        let quoted: Vec<String> = cmd[..5].iter().map(|a| format!("'{a}'")).collect();
        println!(
            "+ {} '<merge MCP servers into ~/.claude.json>'",
            quoted.join(" ")
        );
        return Ok(());
    }
    let status = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .with_context(|| format!("cannot run {}", cmd[0]))?;
    match status.code() {
        Some(0) => {}
        Some(3) => crate::log(&format!(
            "{name} was not made by sbx-tools, so your MCP servers can't reach it; \
             to fix: sbx rm {name}, then sbx run claude"
        )),
        _ => crate::log(&format!("could not add your MCP servers to {name}")),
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
    if r.with_credentials && !syncs {
        bail!("--with-credentials works with omp, agy and claude only, not {template}");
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
        Some(stage_dirs(template, &name, r)?)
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
        cmd.extend(op_token_flags(&r.create_flags, r.no_op_token));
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
    } else if op_token_set(r.no_op_token) {
        crate::log(&format!(
            "{name} exists, so it keeps the {OP_TOKEN} it was created with (if any); \
             to pass the current one: sbx rm {name}, then run again"
        ));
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
fn stage_dirs(template: &str, name: &str, r: &RunArgs) -> Result<(PathBuf, PathBuf)> {
    let cache = cache_dir()?;
    let dir = cache.join(name);
    stage::private_dir(&cache)?;
    stage::private_dir(&dir)?;
    let (config, auth) = (dir.join("config"), dir.join("auth"));
    if r.no_sync {
        stage::empty_private_dir(&config)?;
    } else {
        stage::stage_with(template, &config, r.with_credentials)?;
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
    if template == "claude" && !r.no_sync {
        sync_claude_mcp(&name, r.dry_run)?;
    }
    let sbx = sbx_bin();

    let mut cmd = vec![sbx.clone(), "run".into(), "--name".into(), name];
    if let Some(agent_args) = r.agent_args.filter(|a| !a.is_empty()) {
        cmd.push("--".into());
        cmd.extend(agent_args);
    }
    if r.dry_run {
        run_cmd(true, &cmd, false)?;
        return Ok(());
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
        assert!(syncs_config("claude") && !syncs_config("codex") && !syncs_config("shell"));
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
    fn parses_no_op_token() {
        let r = parse(&strings(&["--no-op-token", "-e", "A=1"])).unwrap();
        assert!(r.no_op_token);
        assert_eq!(r.create_flags, ["-e", "A=1"]);
    }

    #[test]
    fn forwards_op_token_when_set() {
        let token = Some(OsStr::new("dummy"));
        assert!(forwards_op_token(&strings(&["-e", "A=1"]), false, token));
        assert!(forwards_op_token(&[], false, token));
    }

    #[test]
    fn does_not_forward_op_token_when_unset_empty_or_skipped() {
        assert!(!forwards_op_token(&[], false, None));
        assert!(!forwards_op_token(&[], false, Some(OsStr::new(""))));
        assert!(!forwards_op_token(&[], true, Some(OsStr::new("dummy"))));
    }

    #[test]
    fn does_not_forward_op_token_the_user_passes_already() {
        let token = Some(OsStr::new("dummy"));
        for flags in [
            &["-e", "OP_SERVICE_ACCOUNT_TOKEN"][..],
            &["-e", "OP_SERVICE_ACCOUNT_TOKEN=other"],
            &["--env", "OP_SERVICE_ACCOUNT_TOKEN"],
            &["--cpus", "2", "--env=OP_SERVICE_ACCOUNT_TOKEN=other"],
            &["-e=OP_SERVICE_ACCOUNT_TOKEN"],
        ] {
            assert!(
                !forwards_op_token(&strings(flags), false, token),
                "{flags:?}"
            );
        }
        // Another variable, or the name as another flag's value, isn't it.
        for flags in [
            &["-e", "OP_SERVICE_ACCOUNT_TOKEN_OLD=1"][..],
            &["--kit-arg", "OP_SERVICE_ACCOUNT_TOKEN"],
        ] {
            assert!(
                forwards_op_token(&strings(flags), false, token),
                "{flags:?}"
            );
        }
    }
}
