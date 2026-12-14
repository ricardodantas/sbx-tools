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
use crate::stage::home;
use anyhow::{Context, Result, bail};
use std::ffi::OsStr;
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

/// Where setup adds the shell-init line.
#[derive(Debug, PartialEq)]
enum Rc {
    File(PathBuf),
    /// A shell shell-init doesn't support.
    Unsupported,
    /// zsh with a relative ZDOTDIR (its value), which setup leaves alone.
    RelativeZdotdir(PathBuf),
}

/// The rc file for SHELL. `zdotdir` is $ZDOTDIR, passed in so tests don't
/// have to change the process environment.
fn rc_file(shell: &str, home: &Path, zdotdir: Option<&OsStr>) -> Rc {
    let name = Path::new(shell).file_name().and_then(OsStr::to_str);
    match name {
        // zsh reads "$ZDOTDIR/.zshrc" whenever ZDOTDIR is set, so an empty
        // one makes zsh read /.zshrc; it is treated as unset here, as the
        // `${ZDOTDIR:-$HOME}` in the docs says, rather than writing a
        // relative `.zshrc` into the current folder. A relative ZDOTDIR is
        // resolved by zsh against the folder each new shell starts in, so
        // there is no one file to write: setup refuses instead of guessing.
        Some("zsh") => match zdotdir.filter(|d| !d.is_empty()).map(Path::new) {
            None => Rc::File(home.join(".zshrc")),
            Some(dir) if dir.is_absolute() => Rc::File(dir.join(".zshrc")),
            Some(dir) => Rc::RelativeZdotdir(dir.to_path_buf()),
        },
        // macOS terminals open login shells, which read ~/.bash_profile.
        Some("bash") if cfg!(target_os = "macos") => Rc::File(home.join(".bash_profile")),
        Some("bash") => Rc::File(home.join(".bashrc")),
        _ => Rc::Unsupported,
    }
}

fn shell_rc(o: &Options) -> Result<()> {
    let home = home()?;
    let shell = o
        .shell
        .clone()
        .or_else(|| std::env::var("SHELL").ok())
        .unwrap_or_default();
    let rc = match rc_file(&shell, &home, std::env::var_os("ZDOTDIR").as_deref()) {
        Rc::File(rc) => rc,
        Rc::Unsupported => {
            say(&format!(
                "shell: {} isn't supported by shell-init (bash and zsh are); sbx-tools run omp works without it",
                if shell.is_empty() { "unknown" } else { &shell }
            ));
            return Ok(());
        }
        Rc::RelativeZdotdir(dir) => {
            say(&format!(
                "shell: left alone: ZDOTDIR is a relative path ({}), so zsh's rc file depends on the folder each shell starts in. Set ZDOTDIR to an absolute path and run sbx-tools setup again, or add eval \"$(sbx-tools shell-init)\" to your .zshrc",
                dir.display()
            ));
            return Ok(());
        }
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
        assert_eq!(rc_file("/bin/fish", h, None), Rc::Unsupported);
        assert_eq!(rc_file("", h, None), Rc::Unsupported);
        assert!(matches!(rc_file("/usr/bin/bash", h, None), Rc::File(_)));
    }

    #[test]
    fn zsh_rc_file_is_in_home_when_zdotdir_is_unset() {
        let rc = rc_file("/bin/zsh", Path::new("/h"), None);
        assert_eq!(rc, Rc::File(PathBuf::from("/h/.zshrc")));
    }

    #[test]
    fn zsh_rc_file_is_in_home_when_zdotdir_is_empty() {
        let rc = rc_file("/bin/zsh", Path::new("/h"), Some(OsStr::new("")));
        assert_eq!(rc, Rc::File(PathBuf::from("/h/.zshrc")));
    }

    #[test]
    fn zsh_rc_file_is_in_an_absolute_zdotdir() {
        let rc = rc_file("/bin/zsh", Path::new("/h"), Some(OsStr::new("/z")));
        assert_eq!(rc, Rc::File(PathBuf::from("/z/.zshrc")));
    }

    #[test]
    fn zsh_with_a_relative_zdotdir_is_refused() {
        let rc = rc_file("/bin/zsh", Path::new("/h"), Some(OsStr::new("z")));
        assert_eq!(rc, Rc::RelativeZdotdir(PathBuf::from("z")));
    }

    #[test]
    fn bash_ignores_zdotdir() {
        let rc = rc_file("/bin/bash", Path::new("/h"), Some(OsStr::new("/z")));
        assert!(matches!(rc, Rc::File(p) if p.starts_with("/h")));
    }
}
