//! What leaves the host: the allowlisted agent config, copied into a private
//! staging folder that a sandbox mounts read-only. Design: docs/config-sync.md

use anyhow::{Context, Result, bail};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The templates this CLI knows.
/// The templates this CLI ships (images on GHCR, launched by sbx-launch).
pub const TEMPLATES: [&str; 2] = ["omp", "agy"];

/// Paths relative to $HOME, per agent. Folders are copied whole, minus
/// `EXCLUDES`.
fn allow_list(agent: &str) -> &'static [&'static str] {
    match agent {
        "omp" => &[
            ".omp/agent/config.yml",
            ".omp/agent/mcp.json",
            ".omp/agent/models.yml",
            ".omp/agent/agents",
            ".omp/agent/hooks",
            ".omp/agent/skills",
            ".omp/agent/commands",
            ".omp/agent/rules",
            ".omp/agent/AGENTS.md",
            ".omp/agent/SYSTEM.md",
        ],
        "agy" => &[
            ".gemini/GEMINI.md",
            ".gemini/skills",
            ".gemini/config/config.json",
            ".gemini/config/hooks.json",
            ".gemini/config/mcp_config.json",
            ".gemini/config/agents",
            ".gemini/config/skills",
            ".gemini/antigravity/mcp_config.json",
            ".gemini/antigravity-cli/settings.json",
        ],
        _ => &[],
    }
}

/// Never copied, even inside allowlisted folders: secrets and agent state.
const EXCLUDES: [&str; 9] = [
    "*.db",
    "*.db-*",
    "*.sqlite*",
    "*.lock",
    "*credentials*",
    "*oauth*token*",
    ".git",
    "node_modules",
    ".DS_Store",
];

/// Host sign-ins, staged only with --with-credentials.
const CREDENTIAL_FILES: [&str; 4] = [
    ".gemini/antigravity-cli/antigravity-oauth-token",
    // agy 1.5 on Linux uses these names.
    ".gemini/antigravity-cli/antigravity-oauth-token-unified",
    ".gemini/antigravity-cli/antigravity-oauth-token-unified-session",
    ".gemini/antigravity-cli/mcp_oauth_tokens.json",
];

/// The agents whose config a template carries.
pub fn agents_for(template: &str) -> Result<&'static [&'static str]> {
    match template {
        "omp" => Ok(&["omp", "agy"]),
        "agy" => Ok(&["agy"]),
        "claude" => Ok(&["claude"]),
        other => bail!("unknown template '{other}' (expected omp, agy or claude)"),
    }
}

/// $HOME. An empty HOME counts as unset: it would turn every path built on
/// it into one relative to the current folder.
pub fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .context("HOME is not set")
}

/// Shell-style match with `*` as the only wildcard.
fn glob_match(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.as_bytes(), name.as_bytes());
    let (mut pi, mut ni, mut star, mut mark) = (0, 0, None, 0);
    while ni < n.len() {
        if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if pi < p.len() && p[pi] == n[ni] {
            pi += 1;
            ni += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == b'*')
}

fn excluded(name: &str) -> bool {
    EXCLUDES.iter().any(|p| glob_match(p, name))
}

/// Copy `src` into `dst`, following symlinks, skipping excluded names.
fn copy_tree(src: &Path, dst: &Path, depth: usize) -> Result<()> {
    let name = src.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if excluded(name) {
        return Ok(());
    }
    if depth > 32 {
        bail!("{} is nested too deep (symlink loop?)", src.display());
    }
    let meta = fs::metadata(src).with_context(|| format!("cannot read {}", src.display()))?;
    if meta.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let target = dst.join(entry.file_name());
            if let Err(e) = copy_tree(&entry.path(), &target, depth + 1) {
                crate::log(&format!("could not copy {}: {e:#}", entry.path().display()));
            }
        }
    } else if meta.is_file() {
        fs::copy(src, dst).with_context(|| format!("cannot copy {}", src.display()))?;
    }
    Ok(())
}

fn set_mode(path: &Path, mode: u32) -> Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .with_context(|| format!("cannot chmod {}", path.display()))
}

/// Make `dir` an empty folder with mode 0700, keeping the folder itself, so
/// a running sandbox that mounts it keeps its mount.
pub fn empty_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    set_mode(dir, 0o700)?;
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() && !path.is_symlink() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// Make `out` hold exactly the allowlisted host config for `template`.
pub fn stage(template: &str, out: &Path) -> Result<()> {
    let agents = agents_for(template)?;
    let home = home()?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".{}.staging-{}",
        out.file_name().and_then(|n| n.to_str()).unwrap_or("config"),
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp)?;
    set_mode(&tmp, 0o700)?;

    for agent in agents {
        for rel in allow_list(agent) {
            let src = home.join(rel);
            if fs::metadata(&src).is_err() {
                continue;
            }
            let dst = tmp.join(rel);
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p)?;
            }
            if let Err(e) = copy_tree(&src, &dst, 0) {
                crate::log(&format!("could not copy ~/{rel}: {e:#}"));
            }
        }
    }
    if agents.contains(&"claude") {
        stage_claude_mcp(&home, &tmp, false)?;
    }
    fs::write(
        tmp.join(".sbx-meta"),
        format!("host_home={}\n", home.display()),
    )?;

    empty_private_dir(out)?;
    for entry in fs::read_dir(&tmp)? {
        let entry = entry?;
        fs::rename(entry.path(), out.join(entry.file_name()))?;
    }
    fs::remove_dir_all(&tmp)?;
    Ok(())
}

/// Stage host sign-ins into `out` (emptied first).
pub fn stage_credentials(template: &str, out: &Path) -> Result<()> {
    let home = home()?;
    empty_private_dir(out)?;
    for rel in CREDENTIAL_FILES {
        let src = home.join(rel);
        if !src.is_file() {
            continue;
        }
        let dst = out.join(rel);
        fs::create_dir_all(dst.parent().unwrap())?;
        fs::copy(&src, &dst)?;
        set_mode(&dst, 0o600)?;
    }
    if template == "claude" {
        stage_claude_mcp(&home, out, true)?;
    }
    if template == "omp" {
        let file = out.join("omp-auth.json");
        let exported = Command::new("omp")
            .args(["auth", "export"])
            .stderr(Stdio::null())
            .output();
        match exported {
            Ok(o) if o.status.success() => {
                fs::write(&file, o.stdout)?;
                set_mode(&file, 0o600)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Where Claude Code's user-level MCP servers are staged, under the staging
/// folder (`run` reads it in the sandbox at /run/host-config or
/// /run/host-auth).
pub const CLAUDE_MCP: &str = ".claude/mcp-servers.json";

/// Stage the remote (url) servers of `mcpServers` in ~/.claude.json, the
/// only part of that file that leaves the host: the rest is account and
/// project state. Local (stdio) servers run host commands, which the Linux
/// sandbox doesn't have. `headers` often hold tokens, so they are kept only
/// for the credentials folder (--with-credentials).
fn stage_claude_mcp(home: &Path, out: &Path, keep_headers: bool) -> Result<()> {
    let Ok(text) = fs::read_to_string(home.join(".claude.json")) else {
        return Ok(());
    };
    let json: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            crate::log(&format!("could not read ~/.claude.json: {e}"));
            return Ok(());
        }
    };
    let mut servers = serde_json::Map::new();
    if let Some(map) = json.get("mcpServers").and_then(|v| v.as_object()) {
        for (name, server) in map {
            let Some(mut server) = server.as_object().cloned() else {
                continue;
            };
            // sbx's own gateway entry is the sandbox's, never the host's.
            if name == "mcp-gateway" || !server.get("url").is_some_and(|u| u.is_string()) {
                continue;
            }
            if !keep_headers {
                server.remove("headers");
            }
            servers.insert(name.clone(), server.into());
        }
    }
    if servers.is_empty() {
        return Ok(());
    }
    let file = out.join(CLAUDE_MCP);
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(
        &file,
        serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": servers }))?,
    )?;
    set_mode(&file, 0o600)
}

/// Remote MCP hosts named in the staged config, as `host:port`, sorted.
pub fn mcp_hosts(dir: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_mcp_files(dir, &mut files);
    let mut hosts = BTreeSet::new();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let mut urls = Vec::new();
        collect_urls(&json, &mut urls);
        hosts.extend(urls.iter().filter_map(|u| host_port(u)));
    }
    hosts.into_iter().collect()
}

fn collect_mcp_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_mcp_files(&path, out);
        } else if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && glob_match("mcp*.json", name)
        {
            out.push(path);
        }
    }
}

fn collect_urls(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, v) in map {
                if matches!(key.as_str(), "url" | "serverUrl" | "httpUrl")
                    && let Some(s) = v.as_str()
                {
                    out.push(s.to_string());
                }
                collect_urls(v, out);
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|v| collect_urls(v, out)),
        _ => {}
    }
}

fn host_port(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
            (h, p.to_string())
        }
        _ => (
            authority,
            if scheme == "http" { "80" } else { "443" }.to_string(),
        ),
    };
    if host.is_empty() || host == "localhost" || host == "0.0.0.0" || host.starts_with("127.") {
        return None;
    }
    Some(format!("{host}:{port}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("*.db", "agent.db"));
        assert!(glob_match("*.db-*", "agent.db-wal"));
        assert!(glob_match("*oauth*token*", "antigravity-oauth-token"));
        assert!(glob_match("mcp*.json", "mcp_config.json"));
        assert!(!glob_match("*.db", "agent.dbx"));
        assert!(!glob_match(".git", ".github"));
    }

    #[test]
    fn hosts() {
        assert_eq!(
            host_port("https://a.example.com/mcp").as_deref(),
            Some("a.example.com:443")
        );
        assert_eq!(
            host_port("http://b.example.com:8080/x").as_deref(),
            Some("b.example.com:8080")
        );
        assert_eq!(
            host_port("http://c.example.com?q=1").as_deref(),
            Some("c.example.com:80")
        );
        assert_eq!(host_port("http://localhost:3000"), None);
        assert_eq!(host_port("http://127.0.0.1:3000"), None);
        assert_eq!(host_port("npx foo"), None);
    }
}
