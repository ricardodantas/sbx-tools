//! `sbx-tools setup`: the one-time steps after installing the binary, shared
//! by install.sh, mise's postinstall and the Homebrew caveats. Running it
//! again changes nothing (the skill step re-installs the same skill).
//!
//! 1. Add `eval "$(sbx-tools shell-init)"` to the rc file of the user's shell
//!    (from $SHELL), plus a PATH line when --path-dir isn't on PATH.
//! 2. Add the sbx-tools images to sbx's `kit.allowedSources`, keeping the
//!    entries already there.
//! 3. Install the sbx-tools agent skill with the skills CLI (skills.sh),
//!    for every coding agent it detects. Needs `npx`; skipped without it.

use crate::run::sbx_bin;
use anyhow::{Context, Result, bail};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const KITS: &str = "ghcr.io/ricardodantas/sbx-tools/";
/// sbx's defaults, kept when the list is empty.
const DEFAULT_SOURCES: [&str; 2] = ["docker.io/", "dhi.io/"];
const MARKER: &str = "sbx-tools shell-init";

pub struct Options {
    pub modify_rc: bool,
    pub sbx_settings: bool,
    pub skill: bool,
    /// Override $SHELL (zsh or bash).
    pub shell: Option<String>,
    /// Folder holding the binary; added to PATH in the rc file if missing.
    pub path_dir: Option<PathBuf>,
}

pub fn setup(o: Options) -> Result<()> {
    if o.modify_rc {
        shell_rc(&o)?;
    } else {
        say("shell: left alone (--no-modify-rc)");
    }
    if o.sbx_settings {
        sbx_sources()?;
    }
    if o.skill {
        install_skill();
    }
    println!();
    println!("Done. Open a new terminal, then from any project folder:");
    println!("  sbx run omp");
    Ok(())
}

fn say(msg: &str) {
    println!("  {msg}");
}

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")
}

/// The rc file for SHELL, or None for a shell shell-init doesn't support.
fn rc_file(shell: &str, home: &Path) -> Option<PathBuf> {
    match Path::new(shell).file_name()?.to_str()? {
        "zsh" => Some(
            std::env::var_os("ZDOTDIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.to_path_buf())
                .join(".zshrc"),
        ),
        // macOS terminals open login shells, which read ~/.bash_profile.
        "bash" if cfg!(target_os = "macos") => Some(home.join(".bash_profile")),
        "bash" => Some(home.join(".bashrc")),
        _ => None,
    }
}

fn shell_rc(o: &Options) -> Result<()> {
    let home = home()?;
    let shell = o
        .shell
        .clone()
        .or_else(|| std::env::var("SHELL").ok())
        .unwrap_or_default();
    let Some(rc) = rc_file(&shell, &home) else {
        say(&format!(
            "shell: {} isn't supported by shell-init (bash and zsh are); sbx-tools run omp works without it",
            if shell.is_empty() { "unknown" } else { &shell }
        ));
        return Ok(());
    };
    let current = std::fs::read_to_string(&rc).unwrap_or_default();
    if current.contains(MARKER) {
        say(&format!("shell: {} already loads sbx-tools", rc.display()));
        return Ok(());
    }

    let mut block = String::from("\n# sbx-tools: `sbx run omp` and `sbx run agy`\n");
    if let Some(dir) = &o.path_dir {
        let on_path =
            std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d == *dir));
        if !on_path {
            // Keep $HOME symbolic so the rc file doesn't hold a home path.
            let shown = match dir.strip_prefix(&home) {
                Ok(rest) => format!("$HOME/{}", rest.display()),
                Err(_) => dir.display().to_string(),
            };
            block.push_str(&format!("export PATH=\"{shown}:$PATH\"\n"));
        }
    }
    block.push_str("eval \"$(sbx-tools shell-init)\"\n");

    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&rc)
        .and_then(|mut f| f.write_all(block.as_bytes()))
        .with_context(|| format!("writing {}", rc.display()))?;
    say(&format!("shell: added sbx-tools to {}", rc.display()));
    Ok(())
}

/// The new kit.allowedSources list, or None when KITS is already allowed.
fn merged_sources(current: &str) -> Result<Option<Vec<String>>> {
    let current = current.trim();
    let mut list: Vec<String> = if current.is_empty() {
        vec![]
    } else {
        serde_json::from_str(current)
            .with_context(|| format!("kit.allowedSources isn't a JSON list: {current}"))?
    };
    if list.iter().any(|s| s == KITS) {
        return Ok(None);
    }
    if list.is_empty() {
        list = DEFAULT_SOURCES.iter().map(|s| s.to_string()).collect();
    }
    list.push(KITS.to_string());
    Ok(Some(list))
}

fn sbx_sources() -> Result<()> {
    let sbx = sbx_bin();
    let out = match Command::new(&sbx)
        .args(["settings", "get", "kit.allowedSources"])
        .output()
    {
        Ok(out) => out,
        Err(_) => {
            say(
                "sbx: not found. Install Docker Sandboxes (https://docs.docker.com/ai/sandboxes/), then run: sbx-tools setup",
            );
            return Ok(());
        }
    };
    if !out.status.success() {
        bail!(
            "sbx settings get kit.allowedSources failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    // The value is the JSON list; sbx may print other lines around it.
    let text = String::from_utf8_lossy(&out.stdout);
    let value = match text.lines().rev().find(|l| l.trim_start().starts_with('[')) {
        Some(l) => l,
        None if text.trim().is_empty() => "",
        None => bail!("couldn't read kit.allowedSources from sbx; add {KITS} to it yourself"),
    };
    let Some(list) = merged_sources(value)? else {
        say("sbx: kit images already allowed");
        return Ok(());
    };
    let json = serde_json::to_string(&list)?;
    let status = Command::new(&sbx)
        .args(["settings", "set", "kit.allowedSources", &json])
        .status()
        .context("running sbx settings set")?;
    if !status.success() {
        bail!("sbx settings set kit.allowedSources failed");
    }
    say(&format!("sbx: allowed {KITS} in kit.allowedSources"));
    Ok(())
}

/// `npx skills add`: user-level (-g), no prompts (-y), only this skill.
/// A failure only warns: the skill is a convenience, not part of the CLI.
fn install_skill() {
    let npx = std::env::var("SBX_TOOLS_NPX").unwrap_or_else(|_| "npx".into());
    let args = [
        "-y",
        "skills",
        "add",
        "ricardodantas/sbx-tools",
        "--skill",
        "sbx-tools",
        "-g",
        "-y",
    ];
    let manual = "npx skills add ricardodantas/sbx-tools --skill sbx-tools -g";
    match Command::new(&npx)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
    {
        Ok(out) if out.status.success() => {
            say("skill: installed sbx-tools for your coding agents (skills.sh)")
        }
        Ok(_) => say(&format!("skill: the skills CLI failed; to retry: {manual}")),
        Err(_) => say(&format!(
            "skill: npx not found; with Node.js installed, run: {manual}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_allowed_sources() {
        assert_eq!(
            merged_sources(r#"["docker.io/","dhi.io/"]"#).unwrap(),
            Some(vec!["docker.io/".into(), "dhi.io/".into(), KITS.into()])
        );
        assert_eq!(
            merged_sources("").unwrap(),
            Some(vec!["docker.io/".into(), "dhi.io/".into(), KITS.into()])
        );
        assert_eq!(merged_sources(&format!(r#"["{KITS}"]"#)).unwrap(), None);
        assert!(merged_sources("docker.io/").is_err());
    }

    #[test]
    fn picks_rc_file_by_shell() {
        let h = Path::new("/h");
        assert_eq!(rc_file("/bin/fish", h), None);
        assert_eq!(rc_file("", h), None);
        assert!(rc_file("/usr/bin/bash", h).is_some());
    }
}
