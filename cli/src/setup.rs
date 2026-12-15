//! `sbx-tools setup`: the one-time steps after installing the binary, shared
//! by install.sh, mise's postinstall and the Homebrew caveats. Running it
//! again changes nothing (the skill step re-installs the same skill).
//!
//! 1. Add `eval "$(sbx-tools shell-init)"` to the rc file of the user's shell
//!    (from $SHELL), plus a PATH line when --path-dir isn't on PATH. The
//!    PATH line is always absolute.
//! 2. Add the sbx-tools images to sbx's `kit.allowedSources`, keeping the
//!    entries already there. An empty list is left alone: sbx prints its
//!    defaults when the setting is unset, so `[]` was set on purpose.
//! 3. Install the sbx-tools agent skill with the skills CLI (skills.sh),
//!    for every coding agent it detects. Needs `npx`; skipped without it.
//!    The skills CLI version is pinned, the skill comes from this release's
//!    tag, and npx runs in the home folder, never the caller's folder.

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
/// The skills CLI (npm package `skills`) that setup runs through npx.
const SKILLS_CLI: &str = "skills@1.11.0";

pub struct Options {
    pub modify_rc: bool,
    pub sbx_settings: bool,
    /// Register sbx-tools MCP servers that run an old binary again.
    pub mcp_refresh: bool,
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
    if o.mcp_refresh {
        crate::mcp_refresh::setup_step(say);
    }
    if o.skill {
        install_skill();
    }
    println!();
    println!("Done. Open a new terminal, then from any project folder:");
    println!("  sbx run claude    (or codex, omp, any sbx agent)");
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
                "shell: {} isn't supported by shell-init (bash and zsh are); sbx-tools run AGENT works without it",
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

    let mut block = String::from("\n# sbx-tools: `sbx run AGENT` with your host config\n");
    if let Some(dir) = &o.path_dir {
        let cwd = std::env::current_dir().context("reading the current folder")?;
        let dir = absolute(dir, &cwd);
        let on_path =
            std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d == dir));
        if !on_path {
            let entry = path_entry(&dir, &home)?;
            block.push_str(&format!("export PATH=\"{entry}:$PATH\"\n"));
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

/// DIR made absolute against CWD. A relative PATH entry in an rc file is
/// looked up from whatever folder each new shell starts in, so a project
/// folder holding `bin/sbx-tools` would run at shell start.
fn absolute(dir: &Path, cwd: &Path) -> PathBuf {
    // Collecting the components drops `.` and doubled slashes.
    cwd.join(dir).components().collect()
}

/// The PATH entry setup writes for the absolute DIR, with $HOME kept
/// symbolic so the rc file doesn't hold a home path. Refuses a folder the
/// double-quoted rc line can't hold as one plain PATH entry.
fn path_entry(dir: &Path, home: &Path) -> Result<String> {
    let real_home = home.canonicalize().ok();
    let under_home = std::iter::once(home)
        .chain(real_home.as_deref())
        .find_map(|h| dir.strip_prefix(h).ok());
    let (prefix, rest) = match under_home {
        Some(rest) if rest.as_os_str().is_empty() => ("$HOME", Path::new("")),
        Some(rest) => ("$HOME/", rest),
        None => ("", dir),
    };
    let rest = rest.to_str().filter(|r| {
        !r.chars()
            .any(|c| matches!(c, '"' | '$' | '`' | '\\' | ':') || c.is_control())
    });
    match rest {
        Some(rest) => Ok(format!("{prefix}{rest}")),
        None => bail!(
            "--path-dir {}: the folder name has a character that can't go in a shell rc line (\", $, `, \\, : or a control character); install into a plainer folder, or pass --no-modify-rc and add the folder to PATH yourself",
            dir.display()
        ),
    }
}

/// What setup does with kit.allowedSources.
#[derive(Debug, PartialEq)]
enum Sources {
    /// KITS is already on the list.
    Allowed,
    /// The list is `[]`: no remote kits at all, set on purpose.
    KeptEmpty,
    /// The new list to set.
    Set(Vec<String>),
}

/// What to do with the current kit.allowedSources value.
fn merged_sources(current: &str) -> Result<Sources> {
    let current = current.trim();
    // No value at all (an sbx that prints nothing when unset): its defaults.
    if current.is_empty() {
        let mut list: Vec<String> = DEFAULT_SOURCES.iter().map(|s| s.to_string()).collect();
        list.push(KITS.to_string());
        return Ok(Sources::Set(list));
    }
    let mut list: Vec<String> = serde_json::from_str(current)
        .with_context(|| format!("kit.allowedSources isn't a JSON list: {current}"))?;
    if list.iter().any(|s| s == KITS) {
        return Ok(Sources::Allowed);
    }
    // sbx prints its defaults when the setting is unset, so an empty list
    // is the user's choice; replacing it would allow docker.io/ and more.
    if list.is_empty() {
        return Ok(Sources::KeptEmpty);
    }
    list.push(KITS.to_string());
    Ok(Sources::Set(list))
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
    let list = match merged_sources(value)? {
        Sources::Set(list) => list,
        Sources::Allowed => {
            say("sbx: kit images already allowed");
            return Ok(());
        }
        Sources::KeptEmpty => {
            say(&format!(
                "sbx: left alone: kit.allowedSources is [], which allows no remote kits. To use the sbx-tools kits, run: sbx settings set kit.allowedSources '[\"{KITS}\"]'"
            ));
            return Ok(());
        }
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

/// Where the skill comes from: this release's tag, not the default branch.
fn skill_source() -> String {
    format!("ricardodantas/sbx-tools#cli-v{}", env!("CARGO_PKG_VERSION"))
}

/// `npx skills add`: user-level (-g), no prompts (-y), only this skill.
/// A failure only warns: the skill is a convenience, not part of the CLI.
fn install_skill() {
    let npx = std::env::var("SBX_TOOLS_NPX").unwrap_or_else(|_| "npx".into());
    let source = skill_source();
    let args = [
        "-y",
        SKILLS_CLI,
        "add",
        &source,
        "--skill",
        "sbx-tools",
        "-g",
        "-y",
    ];
    // Quoted: `#` is a glob operator in zsh with EXTENDED_GLOB.
    let manual = format!("npx {SKILLS_CLI} add '{source}' --skill sbx-tools -g");
    // npx runs a `skills` it finds in the working folder or any parent
    // (node_modules/.bin, a matching node_modules/skills, a project .npmrc)
    // before the registry one. The caller's folder may be a project a
    // sandboxed agent can write, so run it from the home folder instead.
    let Ok(home) = home() else {
        say(&format!("skill: HOME is not set; to install it: {manual}"));
        return;
    };
    match Command::new(&npx)
        .args(args)
        .current_dir(&home)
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
            Sources::Set(vec!["docker.io/".into(), "dhi.io/".into(), KITS.into()])
        );
        assert_eq!(
            merged_sources("").unwrap(),
            Sources::Set(vec!["docker.io/".into(), "dhi.io/".into(), KITS.into()])
        );
        assert_eq!(
            merged_sources(&format!(r#"["{KITS}"]"#)).unwrap(),
            Sources::Allowed
        );
        assert!(merged_sources("docker.io/").is_err());
    }

    #[test]
    fn keeps_an_empty_allowed_sources_list() {
        assert_eq!(merged_sources("[]").unwrap(), Sources::KeptEmpty);
    }

    #[test]
    fn relative_path_dir_is_made_absolute() {
        let cwd = Path::new("/work/proj");
        assert_eq!(absolute(Path::new("bin"), cwd), Path::new("/work/proj/bin"));
        assert_eq!(absolute(Path::new("."), cwd), Path::new("/work/proj"));
        assert_eq!(absolute(Path::new("/opt/bin"), cwd), Path::new("/opt/bin"));
    }

    #[test]
    fn path_entry_keeps_home_symbolic() {
        let h = Path::new("/h");
        assert_eq!(
            path_entry(Path::new("/h/.local/bin"), h).unwrap(),
            "$HOME/.local/bin"
        );
        assert_eq!(path_entry(Path::new("/h"), h).unwrap(), "$HOME");
        assert_eq!(path_entry(Path::new("/opt/bin"), h).unwrap(), "/opt/bin");
    }

    #[test]
    fn path_entry_refuses_characters_the_rc_line_cannot_hold() {
        let h = Path::new("/h");
        for dir in [
            "/opt/$(id)",
            "/opt/`id`",
            "/a\"b",
            "/a\\b",
            "/a:bin",
            "/a\nb",
        ] {
            assert!(path_entry(Path::new(dir), h).is_err(), "accepted {dir:?}");
        }
    }

    #[test]
    fn skill_comes_from_this_release_tag() {
        assert_eq!(
            skill_source(),
            format!("ricardodantas/sbx-tools#cli-v{}", env!("CARGO_PKG_VERSION"))
        );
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
