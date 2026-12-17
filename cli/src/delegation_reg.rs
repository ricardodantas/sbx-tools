//! Delegation on by default (docs/delegation-plan.md, DL1 to DL3): every
//! sandbox `sbx-tools run` makes gets its own registration of the
//! delegation server, `sbx-tools-<sandbox>`, running
//! `sbx-tools mcp --caller <sandbox>`, in its static MCP set. The caller's
//! name is written here, on the host, so a sandbox can't claim to be
//! another; the server then defaults to that sandbox's own workspace.
//!
//! A static set matters: a sandbox made without `--static-mcp` is in sbx's
//! dynamic mode, where the agent can find and load any registered server
//! itself (plan, probe P1). Registering again replaces a registration and
//! makes sandboxes that loaded it refuse its tools (F4), so a registration
//! that already runs these arguments is left as it is.

use crate::run::{RunArgs, sbx_bin};
use anyhow::{Context, Result};
use serde_json::Value;
use std::process::{Command, Stdio};

/// `SBX_TOOLS_DELEGATE=0` turns delegation off for every run.
pub const ENV: &str = "SBX_TOOLS_DELEGATE";

/// The old single registration from the manual setup. A sandbox that loads
/// it and its own would see one `delegate` tool of the two (P2).
const SHARED: &str = "sbx-tools";

/// The registration of sandbox `sandbox`: `sbx-tools-<sandbox>`. Sandbox
/// names are at most 63 characters of `[A-Za-z0-9._-]`, which sbx takes
/// for a registration name as they are (P2).
pub fn name_for(sandbox: &str) -> String {
    format!("{SHARED}-{sandbox}")
}

/// The server's flags after `--caller` from `sbx-tools run`: each sandbox
/// given with `--ask NAME` (DL8) as an allowed one, and `--rex` (panes, and
/// a chat opened for the user in a Rex tab, DL11).
pub fn extra_args(asks: &[String], rex: bool) -> Vec<String> {
    let mut extra = Vec::new();
    for a in asks {
        extra.extend(["--allow-sandbox".to_string(), a.clone()]);
    }
    if rex {
        extra.push("--rex".into());
    }
    extra
}

/// The server's arguments in that registration: the caller, then `extra`
/// (`extra_args`).
pub fn args_for(sandbox: &str, extra: &[String]) -> Vec<String> {
    let mut args: Vec<String> = vec!["mcp".into(), "--caller".into(), sandbox.into()];
    args.extend(extra.iter().cloned());
    args
}

/// The values given to `--static-mcp` in `sbx create` flags, split on
/// commas (sbx accepts a list, repeated flags, or both).
fn static_mcp_values(create_flags: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = create_flags.iter();
    while let Some(f) = it.next() {
        let value = match f.strip_prefix("--static-mcp") {
            Some("") => it.next().cloned(),
            Some(v) if v.starts_with('=') => Some(v[1..].to_string()),
            _ => None,
        };
        if let Some(v) = value {
            out.extend(v.split(',').map(|s| s.trim().to_string()));
        }
    }
    out
}

/// Why this run gets no registration, or None when it gets one.
pub fn skipped(template: &str, r: &RunArgs) -> Option<String> {
    if template == "shell" {
        return Some("shell has no agent to delegate".into());
    }
    if r.no_delegate {
        return Some("--no-delegate".into());
    }
    if std::env::var(ENV).is_ok_and(|v| v.trim() == "0") {
        return Some(format!("{ENV}=0"));
    }
    let wanted = static_mcp_values(&r.create_flags);
    if wanted.iter().any(|v| v == "none") {
        return Some("--static-mcp none".into());
    }
    if wanted.iter().any(|v| v == SHARED) {
        return Some(format!(
            "--static-mcp {SHARED} already loads the delegation server (two would hide each other's tools)"
        ));
    }
    None
}

/// The `sbx create` flags that load the sandbox's registration, after the
/// user's own `--static-mcp` list.
pub fn create_flags(sandbox: &str) -> [String; 2] {
    ["--static-mcp".into(), name_for(sandbox)]
}

/// What `sbx mcp inspect NAME --json` says the registration runs, or None
/// when there is none.
fn registered_command(name: &str) -> Option<Vec<String>> {
    let out = Command::new(sbx_bin())
        .args(["mcp", "inspect", name, "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    v["command"]
        .as_array()?
        .iter()
        .map(|w| w.as_str().map(String::from))
        .collect()
}

/// What to do about an existing registration `found` of sandbox
/// `sandbox`'s name.
#[derive(Debug, PartialEq)]
enum Registration {
    /// None, or one of ours with other arguments: register it.
    Add,
    /// Ours, with these arguments: leave it, it works.
    Keep,
    /// Someone else's server under that name: leave it, and don't load it.
    Foreign,
}

fn judge(found: Option<&[String]>, sandbox: &str, extra: &[String]) -> Registration {
    let Some(cmd) = found else {
        return Registration::Add;
    };
    let ours = cmd.first().is_some_and(|c| {
        std::path::Path::new(c)
            .file_name()
            .is_some_and(|n| n == "sbx-tools")
    }) && cmd.get(1).map(String::as_str) == Some("mcp")
        && cmd.get(2).map(String::as_str) == Some("--caller");
    match () {
        _ if !ours => Registration::Foreign,
        _ if cmd[1..] == args_for(sandbox, extra)[..] => Registration::Keep,
        _ => Registration::Add,
    }
}

/// The `sbx mcp add` command for `sandbox`.
fn add_command(sandbox: &str, extra: &[String]) -> Result<Vec<String>> {
    let path = crate::mcp_refresh::command_path()?;
    Ok(vec![
        sbx_bin(),
        "mcp".into(),
        "add".into(),
        name_for(sandbox),
        "--command".into(),
        path.to_string_lossy().into_owned(),
        "--args".into(),
        args_for(sandbox, extra).join(","),
    ])
}

fn run_quiet(cmd: &[String]) -> bool {
    Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Make sure sbx has sandbox `sandbox`'s registration, before `sbx create`
/// names it. Returns false when it can't be used (someone else's server
/// has the name, or `sbx mcp add` failed): the sandbox is then made
/// without it. A dry run prints the command instead.
pub fn ensure_registered(sandbox: &str, extra: &[String], dry_run: bool) -> Result<bool> {
    let name = name_for(sandbox);
    if dry_run {
        let quoted: Vec<String> = add_command(sandbox, extra)?
            .iter()
            .map(|a| format!("'{a}'"))
            .collect();
        println!("+ {}", quoted.join(" "));
        return Ok(true);
    }
    match judge(registered_command(&name).as_deref(), sandbox, extra) {
        Registration::Keep => Ok(true),
        Registration::Foreign => {
            crate::log(&format!(
                "delegation: sbx already has an MCP server called {name} that isn't sbx-tools; \
                 left alone, so this sandbox gets no delegation"
            ));
            Ok(false)
        }
        Registration::Add => {
            if run_quiet(&add_command(sandbox, extra)?) {
                Ok(true)
            } else {
                crate::log(&format!(
                    "delegation: sbx mcp add {name} failed; this sandbox gets no delegation"
                ));
                Ok(false)
            }
        }
    }
}

/// The MCP servers sbx says sandbox `sandbox` has loaded.
fn loaded_servers(sandbox: &str) -> Option<Vec<String>> {
    let out = Command::new(sbx_bin())
        .args(["inspect", sandbox, "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(
        v["mcp_servers"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// On re-attach: a sandbox made before delegation was on by default (or
/// with it off) gets its registration and loads it, once, with one line
/// saying so. A sandbox that already loads it, or the old shared
/// registration, is left alone, unless `--ask` or `--rex` ask for other
/// flags than its registration has: then it is registered again and loaded
/// again (registering again makes sbx refuse its tools until it is
/// reloaded, F4).
pub fn ensure_loaded(sandbox: &str, extra: &[String]) -> Result<()> {
    let name = name_for(sandbox);
    let loaded = loaded_servers(sandbox).context("sbx inspect failed")?;
    if loaded.iter().any(|s| s == SHARED) {
        return Ok(());
    }
    let has = loaded.contains(&name);
    if has
        && (extra.is_empty()
            || judge(registered_command(&name).as_deref(), sandbox, extra) != Registration::Add)
    {
        return Ok(());
    }
    if !ensure_registered(sandbox, extra, false)? {
        return Ok(());
    }
    if has {
        let reload = [
            sbx_bin(),
            "mcp".into(),
            "load".into(),
            name.clone(),
            "--sandbox".into(),
            sandbox.into(),
        ];
        if run_quiet(&reload) {
            crate::log(&format!(
                "delegation: registered {name} again with {} and loaded it into {sandbox}",
                extra.join(" ")
            ));
        } else {
            crate::log(&format!(
                "delegation: sbx mcp load {name} --sandbox {sandbox} failed; run it by hand"
            ));
        }
        return Ok(());
    }
    let load = [
        sbx_bin(),
        "mcp".into(),
        "load".into(),
        name.clone(),
        "--sandbox".into(),
        sandbox.into(),
    ];
    if run_quiet(&load) {
        crate::log(&format!(
            "delegation: loaded {name} into {sandbox}, so its agent can hand tasks to other agents \
             (ask it to \"ask codex to ...\"); sbx-tools run --no-delegate leaves it out"
        ));
    } else {
        crate::log(&format!(
            "delegation: sbx mcp load {name} --sandbox {sandbox} failed; run it by hand to turn delegation on"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &[&str]) -> Vec<String> {
        s.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn reads_every_form_of_static_mcp() {
        let f = words(&[
            "--cpus",
            "2",
            "--static-mcp",
            "notion,linear",
            "--static-mcp=github",
            "--static-mcp-x",
            "y",
        ]);
        assert_eq!(static_mcp_values(&f), ["notion", "linear", "github"]);
    }

    fn args(flags: &[&str]) -> RunArgs {
        RunArgs {
            create_flags: words(flags),
            ..Default::default()
        }
    }

    #[test]
    fn skips_shell_opt_outs_none_and_the_shared_registration() {
        assert_eq!(skipped("claude", &args(&[])), None);
        assert_eq!(skipped("claude", &args(&["--static-mcp", "notion"])), None);
        assert!(skipped("shell", &args(&[])).is_some());
        let r = RunArgs {
            no_delegate: true,
            ..Default::default()
        };
        assert_eq!(skipped("claude", &r).as_deref(), Some("--no-delegate"));
        assert_eq!(
            skipped("omp", &args(&["--static-mcp=none"])).as_deref(),
            Some("--static-mcp none")
        );
        assert!(
            skipped("omp", &args(&["--static-mcp", "notion,sbx-tools"]))
                .is_some_and(|why| why.contains("hide each other's tools"))
        );
    }

    #[test]
    fn a_working_registration_is_kept_and_a_foreign_one_left_alone() {
        let ours = words(&["/x/sbx-tools", "mcp", "--caller", "claude-app"]);
        assert_eq!(judge(Some(&ours), "claude-app", &[]), Registration::Keep);
        // Ours for another sandbox name (made by hand, or stale): replaced.
        assert_eq!(judge(Some(&ours), "claude-web", &[]), Registration::Add);
        assert_eq!(judge(None, "claude-app", &[]), Registration::Add);
        // Other --ask names: registered again.
        let extra = extra_args(&words(&["codex-web"]), false);
        assert_eq!(judge(Some(&ours), "claude-app", &extra), Registration::Add);
        let with = words(&[
            "/x/sbx-tools",
            "mcp",
            "--caller",
            "claude-app",
            "--allow-sandbox",
            "codex-web",
        ]);
        assert_eq!(judge(Some(&with), "claude-app", &extra), Registration::Keep);
        let manual = words(&["sbx-tools", "mcp", "--allow-root", "/h/dev"]);
        assert_eq!(
            judge(Some(&manual), "claude-app", &[]),
            Registration::Foreign
        );
        let other = words(&["npx", "some-server"]);
        assert_eq!(
            judge(Some(&other), "claude-app", &[]),
            Registration::Foreign
        );
    }

    #[test]
    fn names_and_args_follow_the_sandbox() {
        assert_eq!(name_for("claude-my-app"), "sbx-tools-claude-my-app");
        assert_eq!(
            args_for("claude-my-app", &[]),
            ["mcp", "--caller", "claude-my-app"]
        );
        assert_eq!(
            args_for("claude-my-app", &extra_args(&words(&["a", "b"]), true)),
            [
                "mcp",
                "--caller",
                "claude-my-app",
                "--allow-sandbox",
                "a",
                "--allow-sandbox",
                "b",
                "--rex"
            ]
        );
        assert_eq!(
            create_flags("omp-x"),
            ["--static-mcp".to_string(), "sbx-tools-omp-x".to_string()]
        );
    }
}
