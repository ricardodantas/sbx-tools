//! `sbx-tools mcp refresh`, which `setup` also runs: after an upgrade, point
//! sbx's registrations of `sbx-tools mcp` at this binary when they still run
//! an old one. A registration of `sbx-tools op-mcp`, removed in 1.17.0, is
//! never registered again or removed: the output names it and says how to
//! remove it (`sbx mcp rm NAME`), since removing it is the user's call.
//!
//! What sbx (0.56) does with `sbx mcp add NAME --command CMD`: it stores CMD
//! as given and runs it each time it starts the server. A bare name is looked
//! up on sbx's daemon PATH at that moment; a path runs as is, symlinks
//! followed then. (The "Resolved" path `sbx mcp inspect` shows is the lookup
//! `add` made, for display.) So a registration of the bare name, of a stable
//! path (Homebrew's bin link, ~/.local/bin, mise's `latest` folder) or of a
//! launcher such as a mise shim picks up an upgrade by itself. Only one of a
//! versioned path, such as mise's installs/<tool>/<version>/sbx-tools, keeps
//! running the old release (or fails once that release is removed): those
//! are the ones this registers again.
//!
//! Registering again changes the registration, and a sandbox that had the
//! server loaded refuses its tools until it's loaded again (restarting the
//! sandbox isn't enough). So only stale registrations are touched, each with
//! its arguments unchanged, and the output says which to load again. The
//! arguments are never printed: they're the user's own server flags.

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Options {
    /// Only these servers (default: every registered one).
    pub names: Vec<String>,
    pub dry_run: bool,
}

/// What a registration's command is, as far as refresh cares.
#[derive(Debug, PartialEq)]
enum Status {
    /// Not an sbx-tools server: never touched.
    Other,
    /// `sbx-tools` by name (or a relative path): sbx finds it when it starts
    /// the server.
    ByName,
    /// A script or a link to another program (a mise or asdf shim, a
    /// wrapper) that picks the sbx-tools to run itself.
    Launcher,
    /// This binary already.
    Current,
    /// Another sbx-tools binary, or a path that no longer exists.
    Stale { gone: bool },
    /// `sbx-tools op-mcp`, removed in 1.17.0: left alone, with a note.
    Removed,
}

/// What a path on disk is: `None` when it doesn't exist.
#[derive(Debug, Clone, PartialEq)]
struct Target {
    /// The path with every symlink resolved.
    real: PathBuf,
    /// Starts with `#!`.
    script: bool,
}

fn probe(path: &Path) -> Option<Target> {
    let real = path.canonicalize().ok()?;
    let mut head = [0u8; 2];
    let script = std::fs::File::open(&real)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"#!";
    Some(Target { real, script })
}

/// The binary a registration runs is sbx-tools serving MCP: its file name
/// and its first argument say so.
fn is_sbx_tools(command: &[String]) -> bool {
    let named = Path::new(command.first().map_or("", String::as_str))
        .file_name()
        .is_some_and(|n| n == "sbx-tools");
    named && matches!(command.get(1).map(String::as_str), Some("mcp" | "op-mcp"))
}

fn classify(command: &[String], me: &Path, probe: impl Fn(&Path) -> Option<Target>) -> Status {
    if !is_sbx_tools(command) {
        return Status::Other;
    }
    if command[1] == "op-mcp" {
        return Status::Removed;
    }
    let path = Path::new(&command[0]);
    if !path.is_absolute() {
        return Status::ByName;
    }
    match probe(path) {
        None => Status::Stale { gone: true },
        Some(t) if t.real == me => Status::Current,
        Some(t) if t.script || t.real.file_name().is_none_or(|n| n != "sbx-tools") => {
            Status::Launcher
        }
        Some(_) => Status::Stale { gone: false },
    }
}

/// The path to register for this binary: the first `sbx-tools` on PATH that
/// is this binary (a stable path such as Homebrew's link or mise's `latest`
/// folder, which survives upgrades), else the path it runs from.
pub fn command_path() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("cannot find the sbx-tools binary")?;
    let me = exe.canonicalize().unwrap_or_else(|_| exe.clone());
    Ok(pick_path(std::env::var_os("PATH"), &exe, &me, |p| {
        p.canonicalize().ok()
    }))
}

fn pick_path(
    path_var: Option<OsString>,
    exe: &Path,
    me: &Path,
    real: impl Fn(&Path) -> Option<PathBuf>,
) -> PathBuf {
    for dir in std::env::split_paths(&path_var.unwrap_or_default()) {
        let p = dir.join("sbx-tools");
        if p.is_absolute() && real(&p).as_deref() == Some(me) {
            return p;
        }
    }
    exe.to_path_buf()
}

/// Names of the local (stdio) servers in `sbx mcp ls --json` output.
fn local_servers(json: &str) -> Result<Vec<String>> {
    if json.trim().is_empty() {
        return Ok(Vec::new());
    }
    let v: Value = serde_json::from_str(json).context("can't read sbx mcp ls --json")?;
    let list = v
        .as_array()
        .ok_or_else(|| anyhow!("sbx mcp ls --json didn't print a list"))?;
    Ok(list
        .iter()
        .filter(|s| s["type"].as_str().is_none_or(|t| t == "local"))
        .filter_map(|s| s["name"].as_str().map(String::from))
        .collect())
}

/// The command and arguments in `sbx mcp inspect NAME --json` output.
fn command_of(json: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let words: Vec<String> = v["command"]
        .as_array()?
        .iter()
        .map(|w| w.as_str().map(String::from))
        .collect::<Option<_>>()?;
    (!words.is_empty()).then_some(words)
}

fn sbx_output(sbx: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(sbx)
        .args(args)
        .output()
        .with_context(|| format!("cannot run {sbx}"))?;
    if !out.status.success() {
        bail!(
            "sbx {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// sbx reads `--args` as one CSV record: quote a value with a comma or a
/// quote in it.
fn csv_join(args: &[String]) -> String {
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

/// One registration refresh looked at.
pub struct Outcome {
    name: String,
    status: Status,
    command: PathBuf,
    /// Set for a stale one: what it now runs (or would, with --dry-run).
    new: Option<PathBuf>,
    /// Registering it again failed.
    error: Option<String>,
}

/// Look at sbx's registrations and register stale sbx-tools ones again.
/// Errors only when sbx can't be asked; a failed `sbx mcp add` is in the
/// outcome.
pub fn check(o: &Options) -> Result<Vec<Outcome>> {
    let sbx = crate::run::sbx_bin();
    let all = local_servers(&sbx_output(&sbx, &["mcp", "ls", "--json"])?)?;
    for n in &o.names {
        if !all.contains(n) {
            bail!("sbx has no local MCP server called {n} (see sbx mcp ls)");
        }
    }
    let exe = std::env::current_exe().context("cannot find the sbx-tools binary")?;
    let me = exe.canonicalize().unwrap_or(exe);
    let mut new_path = None;
    let mut outcomes = Vec::new();
    for name in all {
        if !o.names.is_empty() && !o.names.contains(&name) {
            continue;
        }
        let json = sbx_output(&sbx, &["mcp", "inspect", &name, "--json"])?;
        let Some(command) = command_of(&json) else {
            outcomes.push(Outcome {
                name,
                status: Status::Other,
                command: PathBuf::new(),
                new: None,
                error: None,
            });
            continue;
        };
        let status = classify(&command, &me, probe);
        let mut outcome = Outcome {
            name,
            command: PathBuf::from(&command[0]),
            status,
            new: None,
            error: None,
        };
        if matches!(outcome.status, Status::Stale { .. }) {
            let new = match &new_path {
                Some(p) => p,
                None => new_path.insert(command_path()?),
            };
            outcome.new = Some(new.clone());
            if !o.dry_run {
                let csv = csv_join(&command[1..]);
                let cmd = new.to_string_lossy();
                let add = [
                    "mcp",
                    "add",
                    &outcome.name,
                    "--command",
                    &cmd,
                    "--args",
                    &csv,
                ];
                outcome.error = sbx_output(&sbx, &add).err().map(|e| format!("{e:#}"));
            }
        }
        outcomes.push(outcome);
    }
    Ok(outcomes)
}

/// One line per sbx-tools registration (and per named other one).
fn report(outcomes: &[Outcome], named: bool, dry_run: bool) -> Vec<String> {
    let mut lines = Vec::new();
    for o in outcomes {
        let (name, cmd) = (&o.name, o.command.display());
        let line = match (&o.status, &o.new, &o.error) {
            (Status::Other, ..) if named => format!("{name}: not an sbx-tools server; left alone"),
            (Status::Other, ..) => continue,
            (Status::ByName, ..) => format!(
                "{name}: registered by name ({cmd}), so sbx finds the upgraded one on its PATH; nothing to do"
            ),
            (Status::Launcher, ..) => {
                format!("{name}: runs {cmd}, which picks the sbx-tools to start; nothing to do")
            }
            (Status::Current, ..) => format!("{name}: up to date ({cmd})"),
            (Status::Removed, ..) => removed_note(name),
            (Status::Stale { gone }, Some(new), err) => {
                let why = if *gone {
                    format!("{cmd} no longer exists")
                } else {
                    format!("was {cmd}")
                };
                let new = new.display();
                match err {
                    _ if dry_run => format!("{name}: would register it again to run {new} ({why})"),
                    None => format!("{name}: registered again to run {new} ({why})"),
                    Some(e) => format!("{name}: couldn't register it again ({e})"),
                }
            }
            (Status::Stale { .. }, None, _) => continue,
        };
        lines.push(line);
    }
    lines
}

/// What to do about a registration of `sbx-tools op-mcp`.
fn removed_note(name: &str) -> String {
    format!(
        "{name}: runs sbx-tools op-mcp, which was removed in 1.17.0 (agents now run op in the sandbox with OP_SERVICE_ACCOUNT_TOKEN: https://sbxtools.dev/docs/guides/1password/); left as it is. Remove it with: sbx mcp rm {name}"
    )
}

/// Servers registered again: their sandboxes need to load them again.
fn reloaded(outcomes: &[Outcome]) -> Vec<&str> {
    outcomes
        .iter()
        .filter(|o| o.new.is_some() && o.error.is_none())
        .map(|o| o.name.as_str())
        .collect()
}

fn reload_hint(name: &str) -> String {
    format!(
        "Sandboxes that had {name} loaded refuse its tools until you load it again (restarting the sandbox isn't enough): sbx mcp load {name} --sandbox SANDBOX"
    )
}

/// `sbx-tools mcp refresh [NAME...] [--dry-run]`.
pub fn refresh(o: Options) -> Result<()> {
    let outcomes = check(&o)?;
    let lines = report(&outcomes, !o.names.is_empty(), o.dry_run);
    if lines.is_empty() {
        println!("No sbx-tools servers are registered with sbx.");
    }
    for l in lines {
        println!("{l}");
    }
    if !o.dry_run {
        for name in reloaded(&outcomes) {
            println!("{}", reload_hint(name));
        }
    }
    if outcomes.iter().any(|o| o.error.is_some()) {
        bail!("some servers couldn't be registered again");
    }
    Ok(())
}

/// The `setup` step: like `refresh`, but a problem only warns.
pub fn setup_step(say: impl Fn(&str)) {
    let o = Options {
        names: Vec::new(),
        dry_run: false,
    };
    let outcomes = match check(&o) {
        Ok(outcomes) => outcomes,
        Err(e) => {
            say(&format!(
                "mcp: couldn't check sbx's MCP registrations ({e:#}); later, run: sbx-tools mcp refresh"
            ));
            return;
        }
    };
    let lines = report(&outcomes, false, false);
    if lines.is_empty() {
        return;
    }
    for l in lines {
        say(&format!("mcp: {l}"));
    }
    for name in reloaded(&outcomes) {
        say(&format!("mcp: {}", reload_hint(name)));
    }
    say(
        "mcp: a server already running in a sandbox keeps the old version until you load it again: sbx mcp load NAME --sandbox SANDBOX",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &[&str]) -> Vec<String> {
        s.iter().map(|w| w.to_string()).collect()
    }

    const ME: &str = "/opt/homebrew/Cellar/sbx-tools/1.13.0/bin/sbx-tools";

    fn binary(real: &str) -> Option<Target> {
        Some(Target {
            real: real.into(),
            script: false,
        })
    }

    #[test]
    fn only_sbx_tools_servers_are_ours() {
        let me = Path::new(ME);
        let none = |_: &Path| None;
        for c in [
            &["/usr/local/bin/other-server", "mcp"][..],
            &["/x/sbx-tools", "run", "omp"],
            &["/x/sbx-tools"],
            &["npx", "-y", "some-mcp"],
            &["/x/sbx-tools-old", "mcp"],
        ] {
            assert_eq!(classify(&words(c), me, none), Status::Other, "{c:?}");
        }
        assert_eq!(
            classify(
                &words(&["sbx-tools", "mcp", "--allow-root", "/h/dev"]),
                me,
                none
            ),
            Status::ByName
        );
        assert_eq!(
            classify(&words(&["bin/sbx-tools", "mcp"]), me, none),
            Status::ByName
        );
    }

    #[test]
    fn an_op_mcp_registration_is_removed_wherever_it_runs_from() {
        let me = Path::new(ME);
        let old = "/h/.local/share/mise/installs/sbx-tools/1.9.0/sbx-tools";
        for c in [
            &["sbx-tools", "op-mcp", "--vault", "Agents"][..],
            &["/opt/homebrew/bin/sbx-tools", "op-mcp"],
            &[old, "op-mcp", "--token-ref", "op://Private/sbx/credential"],
        ] {
            assert_eq!(
                classify(&words(c), me, |_| binary(ME)),
                Status::Removed,
                "{c:?}"
            );
            assert_eq!(classify(&words(c), me, |_| None), Status::Removed, "{c:?}");
        }
    }

    #[test]
    fn a_path_to_this_binary_is_current() {
        let me = Path::new(ME);
        // Homebrew's link resolves to this binary.
        let c = words(&["/opt/homebrew/bin/sbx-tools", "mcp", "--allow-root", "/h"]);
        assert_eq!(classify(&c, me, |_| binary(ME)), Status::Current);
    }

    #[test]
    fn an_old_or_missing_binary_is_stale() {
        let me = Path::new(ME);
        let old = "/h/.local/share/mise/installs/sbx-tools/1.9.0/sbx-tools";
        let c = words(&[old, "mcp", "--allow-root", "/h/dev"]);
        assert_eq!(
            classify(&c, me, |_| binary(old)),
            Status::Stale { gone: false }
        );
        assert_eq!(classify(&c, me, |_| None), Status::Stale { gone: true });
    }

    #[test]
    fn launchers_are_left_alone() {
        let me = Path::new(ME);
        let c = words(&["/h/.local/share/mise/shims/sbx-tools", "mcp"]);
        // A mise shim is a link to mise itself.
        assert_eq!(
            classify(&c, me, |_| binary("/h/.local/bin/mise")),
            Status::Launcher
        );
        // An asdf shim or a wrapper is a script.
        let script = |p: &Path| {
            Some(Target {
                real: p.into(),
                script: true,
            })
        };
        assert_eq!(classify(&c, me, script), Status::Launcher);
    }

    #[test]
    fn registers_a_stable_path_to_this_binary() {
        let exe = Path::new("/h/.local/share/mise/installs/sbx-tools/1.13.0/sbx-tools");
        let latest = "/h/.local/share/mise/installs/sbx-tools/latest";
        let path = std::env::join_paths(["/h/.local/share/mise/shims", "rel", latest, "/usr/bin"])
            .unwrap();
        let real = |p: &Path| -> Option<PathBuf> {
            match p.to_str()? {
                "/h/.local/share/mise/shims/sbx-tools" => Some("/h/.local/bin/mise".into()),
                s if s.starts_with(latest) => Some(exe.into()),
                _ => None,
            }
        };
        assert_eq!(
            pick_path(Some(path), exe, exe, real),
            Path::new(latest).join("sbx-tools")
        );
        // No sbx-tools on PATH is this one: the path it runs from.
        let other = std::env::join_paths(["/usr/local/bin"]).unwrap();
        let elsewhere = |_: &Path| Some(PathBuf::from("/usr/local/bin/sbx-tools"));
        assert_eq!(pick_path(Some(other), exe, exe, elsewhere), exe);
        assert_eq!(pick_path(None, exe, exe, real), exe);
    }

    #[test]
    fn reads_sbx_mcp_ls() {
        let json = r#"[
          {"name":"op-server","transport":"local stdio","status":"ready","type":"local","gateway":{"local":true}},
          {"name":"remote-box","transport":"remote","type":"remote"},
          {"name":"no-type"}
        ]"#;
        assert_eq!(local_servers(json).unwrap(), ["op-server", "no-type"]);
        assert!(local_servers("").unwrap().is_empty());
        assert!(local_servers("[]").unwrap().is_empty());
        assert!(local_servers("{}").is_err());
        assert!(local_servers("not json").is_err());
    }

    #[test]
    fn reads_sbx_mcp_inspect() {
        let json = r#"{"name":"sbx-tools","type":"local","command":["sbx-tools","mcp","--allow-root","/h/dev"],"requires_oauth":false,"resolved_command":"/x/1.9.0/sbx-tools"}"#;
        assert_eq!(
            command_of(json).unwrap(),
            ["sbx-tools", "mcp", "--allow-root", "/h/dev"]
        );
        assert_eq!(command_of(r#"{"name":"remote-box","type":"remote"}"#), None);
        assert_eq!(command_of(r#"{"command":[]}"#), None);
        assert_eq!(command_of(r#"{"command":["a",1]}"#), None);
        assert_eq!(command_of("nope"), None);
    }

    fn outcome(name: &str, status: Status, new: Option<&str>) -> Outcome {
        Outcome {
            name: name.into(),
            status,
            command: "/old/sbx-tools".into(),
            new: new.map(PathBuf::from),
            error: None,
        }
    }

    #[test]
    fn reports_each_sbx_tools_server() {
        let outcomes = [
            outcome("other-server", Status::Other, None),
            outcome("by-name", Status::ByName, None),
            outcome("current-one", Status::Current, None),
            outcome(
                "old-one",
                Status::Stale { gone: true },
                Some("/new/sbx-tools"),
            ),
            outcome("1password", Status::Removed, None),
        ];
        let lines = report(&outcomes, false, false);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[0].starts_with("by-name: registered by name (/old/sbx-tools), so sbx finds"));
        assert_eq!(lines[1], "current-one: up to date (/old/sbx-tools)");
        assert_eq!(
            lines[2],
            "old-one: registered again to run /new/sbx-tools (/old/sbx-tools no longer exists)"
        );
        assert!(
            lines[3].starts_with("1password: runs sbx-tools op-mcp, which was removed in 1.17.0")
                && lines[3].ends_with("Remove it with: sbx mcp rm 1password"),
            "{}",
            lines[3]
        );
        assert_eq!(reloaded(&outcomes), ["old-one"]);
        let dry = report(&outcomes[3..], false, true);
        assert!(dry[0].starts_with("old-one: would register it again"));
        assert_eq!(
            report(&outcomes[..1], true, false),
            ["other-server: not an sbx-tools server; left alone"]
        );
    }

    #[test]
    fn csv_join_quotes_commas_and_quotes() {
        assert_eq!(
            csv_join(&words(&["mcp", "--allow-root", "/h/a,b", "say \"hi\""])),
            "mcp,--allow-root,\"/h/a,b\",\"say \"\"hi\"\"\""
        );
    }
}
