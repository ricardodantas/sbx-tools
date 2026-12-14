//! `sbx-tools run omp|agy|claude`: stage host config, create the sandbox
//! once, allow its remote MCP hosts, then hand the terminal to `sbx run`.
//! `claude` is sbx's built-in agent; its MCP servers are merged in with
//! `sbx exec` before the terminal is handed over.

use crate::stage::{self, agents_for};
use anyhow::{Context, Result, bail};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Major version of the published images this CLI starts by default.
pub const KITS_VERSION: &str = "1";

pub fn sbx_bin() -> String {
    std::env::var("SBX_BIN").unwrap_or_else(|_| "sbx".into())
}

pub fn kit_ref(template: &str) -> String {
    if template == "claude" {
        return std::env::var("SBX_CLAUDE_KIT").unwrap_or_else(|_| "claude".into());
    }
    let (var, image) = match template {
        "omp" => ("SBX_OMP_KIT", "omp"),
        "agy" => ("SBX_AGY_KIT", "agy"),
        _ => ("SBX_MISE_KIT", "mise"),
    };
    std::env::var(var)
        .unwrap_or_else(|_| format!("ghcr.io/ricardodantas/sbx-tools/{image}:{KITS_VERSION}"))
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

#[derive(Debug, Default)]
pub struct RunArgs {
    pub with_credentials: bool,
    pub no_sync: bool,
    pub no_mise: bool,
    pub dry_run: bool,
    pub name: Option<String>,
    pub create_flags: Vec<String>,
    pub paths: Vec<String>,
    pub agent_args: Option<Vec<String>>,
    /// Send `sbx create` output to stderr (the MCP server's stdout is the
    /// protocol channel).
    pub output_to_stderr: bool,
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

/// Allow the remote MCP hosts in `config` for sandbox `name`.
pub fn allow_mcp_hosts(config: &Path, name: &str, dry_run: bool) -> Result<()> {
    let hosts = stage::mcp_hosts(config).join(",");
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
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Stage config, create the sandbox unless it exists, and allow its MCP
/// hosts. Returns the sandbox name and whether it already existed.
pub fn prepare(template: &str, r: &RunArgs) -> Result<(String, bool)> {
    agents_for(template)?;
    let ws = r.paths[0].split(':').next().unwrap_or(".");
    let ws_abs = Path::new(ws)
        .canonicalize()
        .with_context(|| format!("no such workspace: {}", r.paths[0]))?;
    let base = ws_abs
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    let name = r
        .name
        .clone()
        .unwrap_or_else(|| sanitize_name(&format!("{template}-{base}")));
    if name.is_empty() {
        bail!("empty sandbox name");
    }

    let cache = cache_dir()?;
    let dir = cache.join(&name);
    let (config, auth) = (dir.join("config"), dir.join("auth"));
    std::fs::create_dir_all(&dir)?;
    for d in [&cache, &dir] {
        std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    }
    if r.no_sync {
        stage::empty_private_dir(&config)?;
    } else {
        stage::stage(template, &config)?;
    }
    if r.with_credentials {
        stage::stage_credentials(template, &auth)?;
    } else {
        stage::empty_private_dir(&auth)?;
    }

    let sbx = sbx_bin();
    let exists = sandbox_exists(&name);
    if !exists || r.dry_run {
        let mut cmd = vec![sbx.clone(), "create".into(), "--name".into(), name.clone()];
        cmd.extend(r.create_flags.iter().cloned());
        if !r.no_mise {
            cmd.extend(["--kit".into(), mise_kit_ref()]);
        }
        cmd.push(kit_ref(template));
        cmd.extend(r.paths.iter().cloned());
        cmd.push(format!("{}:/run/host-config:ro", config.display()));
        cmd.push(format!("{}:/run/host-auth:ro", auth.display()));
        if !run_cmd_to(r.dry_run, &cmd, false, r.output_to_stderr)? {
            bail!("sbx create failed");
        }
    }

    allow_mcp_hosts(&config, &name, r.dry_run)?;
    Ok((name, exists))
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
    fn names() {
        assert_eq!(sanitize_name("omp-My Project"), "omp-my-project");
        assert_eq!(sanitize_name("--A__b--"), "a-b");
        assert_eq!(sanitize_name(&"x".repeat(80)).len(), 63);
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
}
