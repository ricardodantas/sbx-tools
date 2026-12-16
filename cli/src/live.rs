//! Per-agent live paths, opt-in with `sbx-tools run --live`
//! (docs/delegation-plan.md, DL22, probes P15 to P17): a question reaches
//! an open chat through the agent's own mechanism instead of the relay
//! typing it. Each runs one fixed command in the sandbox with `sbx exec`;
//! the message is a single argument, sanitised as the relay's text is. A
//! failed delivery falls back to the relay.

use crate::chat::{self, Chat};
use crate::run::sbx_bin;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The live path of `sbx-tools run TEMPLATE --live`: the agent's row name
/// and the path's name (the registry's `path`).
pub fn path_for(template: &str) -> Option<(&'static str, &'static str)> {
    match template {
        "claude" | "claude-acp" => Some(("claude", "claude")),
        "codex" | "codex-acp" => Some(("codex", "codex")),
        "opencode" => Some(("opencode", "opencode")),
        _ => None,
    }
}

/// The first prompt of the background session `--live` starts for claude
/// (P17: a session starts with a prompt).
pub const CLAUDE_FIRST_PROMPT: &str =
    "This chat was opened with sbx-tools run --live. Reply with the single word ready.";

fn sbx(args: &[&str]) -> Command {
    let mut c = Command::new(sbx_bin());
    c.args(args).stdin(Stdio::null());
    c
}

fn output(args: &[&str], what: &str) -> Result<String> {
    let out = sbx(args)
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("cannot run sbx for {what}"))?;
    if !out.status.success() {
        bail!(
            "{what} failed: {}",
            String::from_utf8_lossy(&out.stderr)
                .trim()
                .lines()
                .last()
                .unwrap_or("no message")
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The short id in `claude --bg` output: `backgrounded · 3d7019fa`.
pub fn backgrounded_id(out: &str) -> Option<String> {
    let line = out
        .lines()
        .find(|l| l.trim_start().starts_with("backgrounded"))?;
    let id = line.rsplit(|c: char| c.is_whitespace()).next()?.trim();
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit())).then(|| id.to_string())
}

/// What `claude agents --json --all` says about the session with short id
/// or session id `id`: (sessionId, waiting on the user).
pub fn claude_agent(json: &str, id: &str) -> Option<(String, bool)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let a = v
        .as_array()?
        .iter()
        .find(|a| a["id"].as_str() == Some(id) || a["sessionId"].as_str() == Some(id))?;
    let status = format!(
        "{} {}",
        a["status"].as_str().unwrap_or_default(),
        a["state"].as_str().unwrap_or_default()
    )
    .to_ascii_lowercase();
    let waiting = ["wait", "input", "permission", "question", "blocked"]
        .iter()
        .any(|w| status.contains(w));
    Some((a["sessionId"].as_str()?.to_string(), waiting))
}

/// `--live` for claude: start a background session in the sandbox and
/// return (the short id to attach to, its session id).
pub fn claude_start(sandbox: &str, workspace: &str) -> Result<(String, String)> {
    let out = output(
        &[
            "exec",
            "-w",
            workspace,
            sandbox,
            "claude",
            "--bg",
            CLAUDE_FIRST_PROMPT,
        ],
        "claude --bg",
    )?;
    let short = backgrounded_id(&out).context("claude --bg printed no session id")?;
    let agents = output(
        &["exec", sandbox, "claude", "agents", "--json", "--all"],
        "claude agents",
    )?;
    let (session, _) =
        claude_agent(&agents, &short).context("claude agents doesn't list the new session")?;
    Ok((short, session))
}

/// The newest opencode session (`opencode session list` lists the newest
/// first).
pub fn opencode_session(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    let id = v.as_array()?.first()?["id"].as_str()?;
    valid_id(id).then(|| id.to_string())
}

/// Whether `opencode run --session` failed before the message reached the
/// session (it couldn't find or open it), from its error output.
pub fn opencode_refused(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("session") || e.trim().is_empty()
}

/// The thread id in a codex rollout path,
/// `.../rollout-2026-12-16T21-00-00-<uuid>.jsonl`.
pub fn codex_thread(path: &str) -> Option<String> {
    let name = path.trim().rsplit('/').next()?;
    let stem = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    if stem.len() < 36 {
        return None;
    }
    let id = &stem[stem.len() - 36..];
    let shaped = id.chars().enumerate().all(|(i, c)| {
        if [8, 13, 18, 23].contains(&i) {
            c == '-'
        } else {
            c.is_ascii_hexdigit()
        }
    });
    shaped.then(|| id.to_string())
}

/// A session id that can't turn into a flag or need quoting.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        && !id.starts_with('-')
}

/// Hand `message` to chat `c` by its live path. Some(child) when the
/// delivery runs on (opencode's turn): the caller ends it once answered.
/// Waits while a claude session is waiting on the user, until `deadline`.
pub fn deliver(c: &Chat, message: &str, deadline: Instant) -> Result<Option<Child>> {
    let ws = c
        .workspace
        .as_deref()
        .context("the chat has no workspace on record")?;
    let message = chat::sanitize(message);
    let name = c.sandbox.as_str();
    match c.path.as_str() {
        "opencode" => {
            let list = output(
                &[
                    "exec", "-w", ws, name, "opencode", "session", "list", "--format", "json",
                ],
                "opencode session list",
            )?;
            let id = opencode_session(&list).context("opencode lists no session")?;
            let mut child = sbx(&[
                "exec",
                "-w",
                ws,
                name,
                "opencode",
                "run",
                "--session",
                &id,
                &message,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("cannot run sbx exec")?;
            // A refusal comes at once; a turn takes longer.
            std::thread::sleep(Duration::from_secs(3));
            if let Some(st) = child.try_wait()?
                && !st.success()
            {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                // An error from the turn (no provider sign-in) comes after
                // the message is in the chat: typing it again would show it
                // twice. Only a session it couldn't use is a failed delivery.
                if opencode_refused(&err) {
                    bail!(
                        "opencode run --session failed: {}",
                        err.trim().lines().last().unwrap_or("no message")
                    );
                }
                return Ok(None);
            }
            Ok(Some(child))
        }
        "codex" => {
            let path = output(
                &[
                    "exec",
                    name,
                    "sh",
                    "-c",
                    "ls -t \"$HOME\"/.codex/sessions/*/*/*/rollout-*.jsonl 2>/dev/null | head -n 1",
                ],
                "finding the codex thread",
            )?;
            let id = codex_thread(&path).context("codex has no open thread in this sandbox")?;
            output(
                &[
                    "exec",
                    "-w",
                    ws,
                    name,
                    "codex",
                    "queue",
                    "--thread",
                    &id,
                    "--message",
                    &message,
                    "--resume",
                ],
                "codex queue",
            )?;
            Ok(None)
        }
        "claude" => {
            let session = c
                .session
                .as_deref()
                .filter(|s| valid_id(s))
                .context("no claude session on record")?;
            loop {
                let agents = output(
                    &["exec", name, "claude", "agents", "--json", "--all"],
                    "claude agents",
                )?;
                let (_, waiting) =
                    claude_agent(&agents, session).context("the claude session is gone")?;
                if !waiting {
                    break;
                }
                if Instant::now() >= deadline {
                    bail!("the claude session waited on the user the whole time");
                }
                std::thread::sleep(Duration::from_secs(5));
            }
            claude_resume(name, ws, session, &message)?;
            Ok(None)
        }
        other => bail!("no live path {other:?}"),
    }
}

/// `sbx exec -t ... claude --resume SESSION MESSAGE` on a pseudo-terminal:
/// it joins the running session and stays a TUI, so it is closed once the
/// message is in (P17): after its output has been quiet for 3 seconds, at
/// most a minute.
fn claude_resume(name: &str, ws: &str, session: &str, message: &str) -> Result<()> {
    let (mut master, mut slave) = (-1, -1);
    let mut size = libc::winsize {
        ws_row: 40,
        ws_col: 120,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    if unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            // `*mut` on macOS, `*const` on Linux.
            &mut size as *mut libc::winsize as _,
        )
    } != 0
    {
        bail!("cannot open a pseudo-terminal");
    }
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    let slave = unsafe { OwnedFd::from_raw_fd(slave) };
    let mut cmd = Command::new(sbx_bin());
    cmd.args([
        "exec", "-t", "-w", ws, name, "claude", "--resume", session, message,
    ])
    .stdin(Stdio::from(slave.try_clone()?))
    .stdout(Stdio::from(slave.try_clone()?))
    .stderr(Stdio::from(slave));
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }
    let mut child = cmd.spawn().context("cannot run sbx exec")?;
    drop(cmd);
    let fd = master.as_raw_fd();
    let start = Instant::now();
    let mut last = start;
    let mut seen = Vec::new();
    let mut buf = [0u8; 8192];
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break Some(st);
        }
        let now = Instant::now();
        if now - start > Duration::from_secs(60)
            || (!seen.is_empty() && now - last > Duration::from_secs(3))
        {
            break None;
        }
        let mut p = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut p, 1, 200) } > 0 {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n > 0 {
                seen.extend_from_slice(&buf[..n as usize]);
                if seen.len() > 65536 {
                    seen.drain(..seen.len() - 65536);
                }
                last = Instant::now();
            }
        }
    };
    match status {
        Some(st) if !st.success() => {
            let text = String::from_utf8_lossy(&seen);
            let tail: String = text
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .collect();
            bail!(
                "claude --resume failed: {}",
                tail.trim().lines().last().unwrap_or("no message")
            );
        }
        Some(_) => Ok(()),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_come_from_each_agents_output() {
        let bg = "backgrounded · 3d7019fa\n  claude agents             list sessions\n";
        assert_eq!(backgrounded_id(bg).as_deref(), Some("3d7019fa"));
        assert_eq!(backgrounded_id("error: no"), None);
        let agents = r#"[{"id":"3d7019fa","sessionId":"3d7019fa-a2cd-4937-8409-c343928b30d1","status":"idle","state":"done"},
                        {"id":"aa","sessionId":"aa-1","status":"waiting","state":"needs_input"}]"#;
        assert_eq!(
            claude_agent(agents, "3d7019fa"),
            Some(("3d7019fa-a2cd-4937-8409-c343928b30d1".into(), false))
        );
        assert_eq!(claude_agent(agents, "aa-1"), Some(("aa-1".into(), true)));
        assert_eq!(claude_agent(agents, "zz"), None);
        assert_eq!(
            opencode_session(r#"[{"id":"ses_abc123"},{"id":"ses_old"}]"#).as_deref(),
            Some("ses_abc123")
        );
        assert_eq!(opencode_session(r#"[{"id":"--evil"}]"#), None);
        assert_eq!(opencode_session("[]"), None);
        assert!(opencode_refused("Error: Session not found: ses_x"));
        assert!(!opencode_refused("Error: Missing Authentication header"));
        assert_eq!(
            codex_thread("/home/a/.codex/sessions/2026/12/16/rollout-2026-12-16T21-00-00-019b2c3d-4e5f-7a8b-9c0d-1e2f3a4b5c6d.jsonl\n")
                .as_deref(),
            Some("019b2c3d-4e5f-7a8b-9c0d-1e2f3a4b5c6d")
        );
        assert_eq!(codex_thread("rollout-x.jsonl"), None);
        assert_eq!(codex_thread(""), None);
    }

    #[test]
    fn templates_map_to_live_paths() {
        assert_eq!(path_for("claude-acp"), Some(("claude", "claude")));
        assert_eq!(path_for("codex"), Some(("codex", "codex")));
        assert_eq!(path_for("opencode"), Some(("opencode", "opencode")));
        assert_eq!(path_for("omp"), None);
    }
}
