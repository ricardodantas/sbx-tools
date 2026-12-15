//! The user's MCP servers as each agent keeps them on the host, read into
//! one shape, and the rules for which of them a sandbox may get. Staging
//! (`stage.rs`) takes secrets out and writes the kept ones to
//! `.sbx-tools/mcp/<agent>.json`. Design: docs/agent-agnostic-plan.md
//! ("5. MCP servers").
//!
//! The staged shape is Claude Code's, which most agents share:
//! `{"mcpServers": {NAME: SERVER}}`, where a local server is
//! `{"command", "args", "env", "cwd"}` and a remote one
//! `{"type": "http" | "sse", "url", "headers"}`. Other keys of the agent's
//! own entry (`enabled`, `tools`, `bearer_token_env_var`, its own `type` or
//! `transport`, ...) are kept as they are: an agent only ever gets its own
//! servers back. `merge` writes them into the agent's MCP file in the
//! sandbox, in that file's own format.

use crate::agents::Format;
use anyhow::{Context, Result};
use serde_json::{Map, Value};
use std::path::Path;
use toml_edit::{DocumentMut, InlineTable, Item, Table};

/// The entry sbx writes for its own MCP gateway in every MCP file it
/// manages. It belongs to the sandbox, never to the host.
pub const GATEWAY: &str = "mcp-gateway";

/// Programs the sandbox has (the mise kit's shims), so a local server that
/// runs one by name can start there. `docker` is left out on purpose.
const SANDBOX_PROGRAMS: [&str; 7] = ["npx", "uvx", "bunx", "node", "python3", "uv", "bun"];

/// How a server is reached.
#[derive(Clone, Debug, PartialEq)]
pub enum Transport {
    /// A local process.
    Stdio {
        command: String,
        args: Vec<String>,
        env: Map<String, Value>,
        cwd: Option<String>,
    },
    /// A URL; `sse` for the older server-sent events transport.
    Remote {
        url: String,
        sse: bool,
        headers: Map<String, Value>,
    },
}

/// One MCP server of one agent.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub name: String,
    pub transport: Transport,
    /// The entry's other keys, kept as they are.
    pub extra: Map<String, Value>,
}

/// Parse the host MCP file `bytes`, in `format`, into its servers. Entries
/// that are neither a local nor a remote server are skipped.
pub fn parse(format: Format, bytes: &[u8]) -> Result<Vec<Server>> {
    let entries = match format {
        Format::McpServersJson | Format::ClaudeJson => {
            let json: Value = serde_json::from_slice(bytes).context("not JSON")?;
            json.get("mcpServers")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default()
        }
        Format::OpencodeJson => {
            let json: Value = serde_json::from_slice(bytes).context("not JSON")?;
            opencode_entries(json.get("mcp"))
        }
        Format::CodexToml => {
            let doc = parse_toml(bytes)?;
            match doc.get("mcp_servers").map(item_to_json) {
                Some(Value::Object(map)) => map,
                _ => Map::new(),
            }
        }
    };
    Ok(entries
        .into_iter()
        .filter_map(|(name, entry)| server(format, name, entry))
        .collect())
}

/// Codex's `config.toml` as a document that keeps its comments and layout,
/// so a merge can write it back as sbx left it (plan step 5).
pub fn parse_toml(bytes: &[u8]) -> Result<DocumentMut> {
    std::str::from_utf8(bytes)
        .context("not UTF-8")?
        .parse::<DocumentMut>()
        .context("not TOML")
}

/// opencode's servers: `mcp.NAME`, or `mcp.servers.NAME` (both are read).
fn opencode_entries(mcp: Option<&Value>) -> Map<String, Value> {
    let Some(Value::Object(mcp)) = mcp else {
        return Map::new();
    };
    let mut out = Map::new();
    for (name, entry) in mcp {
        match entry {
            // `servers` is the container unless it is itself a server.
            Value::Object(inner) if name == "servers" && !inner.contains_key("type") => {
                out.extend(inner.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
            _ => {
                out.insert(name.clone(), entry.clone());
            }
        }
    }
    out
}

/// One entry in the agent's own keys as a `Server`.
fn server(format: Format, name: String, entry: Value) -> Option<Server> {
    let Value::Object(mut entry) = entry else {
        return None;
    };
    let (env_key, headers_key) = match format {
        Format::OpencodeJson => ("environment", "headers"),
        Format::CodexToml => ("env", "http_headers"),
        _ => ("env", "headers"),
    };
    // Kept in `extra` as the agent wrote them (`type: local`, `transport`),
    // so its own form goes back into its sandbox.
    let kind = ["type", "transport"]
        .into_iter()
        .find_map(|k| entry.get(k)?.as_str().map(str::to_ascii_lowercase));
    let url = ["url", "serverUrl", "httpUrl"]
        .into_iter()
        .filter_map(|k| entry.remove(k))
        .find_map(|v| v.as_str().map(str::to_string));
    let object = |v: Option<Value>| match v {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let strings = |v: Option<Value>| -> Vec<String> {
        match v {
            Some(Value::Array(items)) => items
                .iter()
                .map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_string))
                .collect(),
            _ => Vec::new(),
        }
    };
    let transport = if let Some(url) = url {
        entry.remove("command");
        entry.remove("args");
        Transport::Remote {
            url,
            sse: kind.as_deref() == Some("sse"),
            headers: object(entry.remove(headers_key)),
        }
    } else {
        let (command, args) = match entry.remove("command")? {
            Value::String(c) => (c, strings(entry.remove("args"))),
            // opencode: the whole command line is one array.
            line @ Value::Array(_) if format == Format::OpencodeJson => {
                let mut line = strings(Some(line));
                if line.is_empty() {
                    return None;
                }
                let command = line.remove(0);
                (command, line)
            }
            _ => return None,
        };
        Transport::Stdio {
            command,
            args,
            env: object(entry.remove(env_key)),
            cwd: entry
                .remove("cwd")
                .and_then(|c| c.as_str().map(str::to_string)),
        }
    };
    Some(Server {
        name,
        transport,
        extra: entry,
    })
}

/// A TOML item as JSON (datetimes as strings).
fn item_to_json(item: &Item) -> Value {
    match item {
        Item::None => Value::Null,
        Item::Value(v) => value_to_json(v),
        Item::Table(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), item_to_json(v)))
                .collect(),
        ),
        Item::ArrayOfTables(a) => Value::Array(
            a.iter()
                .map(|t| item_to_json(&Item::Table(t.clone())))
                .collect(),
        ),
    }
}

fn value_to_json(v: &toml_edit::Value) -> Value {
    use toml_edit::Value as V;
    match v {
        V::String(s) => Value::String(s.value().clone()),
        V::Integer(i) => Value::from(*i.value()),
        V::Float(f) => serde_json::Number::from_f64(*f.value()).map_or(Value::Null, Value::Number),
        V::Boolean(b) => Value::Bool(*b.value()),
        V::Datetime(d) => Value::String(d.value().to_string()),
        V::Array(a) => Value::Array(a.iter().map(value_to_json).collect()),
        V::InlineTable(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), value_to_json(v)))
                .collect(),
        ),
    }
}

impl Server {
    /// The staged entry (see the module docs).
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        match &self.transport {
            Transport::Stdio {
                command,
                args,
                env,
                cwd,
            } => {
                out.insert("command".into(), command.clone().into());
                out.insert("args".into(), args.clone().into());
                if !env.is_empty() {
                    out.insert("env".into(), env.clone().into());
                }
                if let Some(cwd) = cwd {
                    out.insert("cwd".into(), cwd.clone().into());
                }
            }
            Transport::Remote { url, sse, headers } => {
                if !self.extra.contains_key("type") && !self.extra.contains_key("transport") {
                    out.insert("type".into(), if *sse { "sse" } else { "http" }.into());
                }
                out.insert("url".into(), url.clone().into());
                if !headers.is_empty() {
                    out.insert("headers".into(), headers.clone().into());
                }
            }
        }
        for (k, v) in &self.extra {
            out.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(out)
    }

    /// The URL of a remote server.
    pub fn url(&self) -> Option<&str> {
        match &self.transport {
            Transport::Remote { url, .. } => Some(url),
            Transport::Stdio { .. } => None,
        }
    }
}

/// Why a server stays on the host. `Display` is the log line's reason.
#[derive(Debug, PartialEq, Eq)]
pub enum LeftOut {
    /// sbx's own gateway entry.
    Gateway,
    /// It runs sbx-tools: the delegation server must not be reachable from
    /// a sandbox this way (plan D11).
    RunsSbxTools,
    /// It runs a program the sandbox doesn't have.
    HostProgram { name: String, command: String },
}

impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LeftOut::Gateway => write!(f, "that name is sbx's own MCP gateway in the sandbox"),
            LeftOut::RunsSbxTools => write!(
                f,
                "it runs sbx-tools, which a sandbox must not reach this way"
            ),
            // Never the arguments: they may hold a key.
            LeftOut::HostProgram { name, command } => write!(
                f,
                "it runs {command}, which the sandbox doesn't have. To run it on the host and \
                 reach it through sbx's MCP gateway: sbx mcp add {name} --command {command} \
                 --args ... (it then runs with your full permissions on the host)"
            ),
        }
    }
}

/// Whether `server` may go into a sandbox. `home` is the host home and
/// `staged` the paths (relative to it) the same stage copies: a local
/// server whose program is in one of them is kept.
pub fn check(server: &Server, home: &Path, staged: &[&str]) -> Result<(), LeftOut> {
    if server.name == GATEWAY {
        return Err(LeftOut::Gateway);
    }
    let Transport::Stdio { command, args, .. } = &server.transport else {
        return Ok(());
    };
    let names_sbx_tools = |word: &str| {
        word.split_whitespace().any(|w| {
            Path::new(w.trim_matches(['"', '\''])).file_name() == Some("sbx-tools".as_ref())
        })
    };
    if names_sbx_tools(command) || args.iter().any(|a| names_sbx_tools(a)) {
        return Err(LeftOut::RunsSbxTools);
    }
    if SANDBOX_PROGRAMS.contains(&command.as_str()) {
        return Ok(());
    }
    let in_stage = Path::new(command)
        .strip_prefix(home)
        .is_ok_and(|rel| staged.iter().any(|s| rel.starts_with(s)));
    if in_stage {
        return Ok(());
    }
    Err(LeftOut::HostProgram {
        name: server.name.clone(),
        command: command.clone(),
    })
}

/// An agent's MCP file in the sandbox after `merge`.
#[derive(Debug, PartialEq)]
pub struct Merged {
    /// The new file.
    pub text: String,
    /// Whether it differs from the file that was there.
    pub changed: bool,
    /// The servers sbx-tools manages there now, for the next merge.
    pub names: Vec<String>,
    /// Staged servers left out: the file has its own server of that name.
    pub clashes: Vec<String>,
}

/// Merge `staged` (`.sbx-tools/mcp/<agent>.json`'s `mcpServers`) into the
/// sandbox's MCP file `current` (None: there is none), in `format`. The
/// servers `previous` names (what the last merge added) are removed first;
/// every other entry, sbx's `mcp-gateway` included, stays. A staged server
/// whose name the file still has is left out (`clashes`). `current` comes
/// from the sandbox: it is only parsed.
pub fn merge(
    format: Format,
    current: Option<&str>,
    staged: &Map<String, Value>,
    previous: &[String],
) -> Result<Merged> {
    let current = current.filter(|t| !t.trim().is_empty());
    let mut names = Vec::new();
    let mut clashes = Vec::new();
    let mut add = |name: &str, taken: bool| {
        if taken || name == GATEWAY {
            clashes.push(name.to_string());
            false
        } else {
            names.push(name.to_string());
            true
        }
    };
    let (text, changed) = if format == Format::CodexToml {
        let mut doc = parse_toml(current.unwrap_or_default().as_bytes())?;
        if !doc.contains_key("mcp_servers") {
            let mut t = Table::new();
            t.set_implicit(true);
            doc.insert("mcp_servers", Item::Table(t));
        }
        let table = doc["mcp_servers"]
            .as_table_mut()
            .context("mcp_servers is not a table")?;
        for name in previous.iter().filter(|n| *n != GATEWAY) {
            table.remove(name);
        }
        for (name, entry) in staged {
            if add(name, table.contains_key(name)) {
                table.insert(name, Item::Table(codex_table(entry)));
            }
        }
        let text = doc.to_string();
        let changed = current != Some(text.as_str());
        (text, changed)
    } else {
        let before: Value = match current {
            Some(t) => serde_json::from_str(t).context("not JSON")?,
            None => Value::Object(Map::new()),
        };
        let mut doc = before.clone();
        let root = doc.as_object_mut().context("not a JSON object")?;
        let (key, servers) = if format == Format::OpencodeJson {
            let mcp = root
                .entry("mcp")
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()
                .context("mcp is not an object")?;
            // The form the file uses: `mcp.servers.NAME`, or `mcp.NAME`.
            let nested = mcp
                .get("servers")
                .is_some_and(|s| s.is_object() && s.get("type").is_none());
            if nested {
                ("servers", mcp["servers"].as_object_mut())
            } else {
                ("", Some(mcp))
            }
        } else {
            let servers = root
                .entry("mcpServers")
                .or_insert_with(|| Value::Object(Map::new()));
            ("mcpServers", servers.as_object_mut())
        };
        let servers = servers.with_context(|| format!("{key} is not an object"))?;
        for name in previous.iter().filter(|n| *n != GATEWAY) {
            servers.remove(name);
        }
        for (name, entry) in staged {
            // In opencode's `mcp.NAME` form, `servers` is the other form.
            let taken = servers.contains_key(name) || (key.is_empty() && name == "servers");
            if add(name, taken) {
                let entry = match format {
                    Format::OpencodeJson => opencode_entry(entry),
                    _ => entry.clone(),
                };
                servers.insert(name.clone(), entry);
            }
        }
        let changed = doc != before;
        (serde_json::to_string_pretty(&doc)? + "\n", changed)
    };
    Ok(Merged {
        text,
        changed,
        names,
        clashes,
    })
}

/// A staged entry as a Codex `[mcp_servers.NAME]` table: `headers` is
/// `http_headers` there, and Codex has no `type`.
fn codex_table(entry: &Value) -> Table {
    let mut t = Table::new();
    for (k, v) in entry.as_object().into_iter().flatten() {
        let key = match k.as_str() {
            "type" => continue,
            "headers" => "http_headers",
            k => k,
        };
        if let Some(v) = json_to_toml(v) {
            t.insert(key, Item::Value(v));
        }
    }
    t
}

/// JSON as a TOML value; None for null, which TOML has no word for.
fn json_to_toml(v: &Value) -> Option<toml_edit::Value> {
    Some(match v {
        Value::Null => return None,
        Value::Bool(b) => (*b).into(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.into(),
            None => n.as_f64()?.into(),
        },
        Value::String(s) => s.as_str().into(),
        Value::Array(a) => toml_edit::Value::Array(a.iter().filter_map(json_to_toml).collect()),
        Value::Object(o) => {
            let mut t = InlineTable::new();
            for (k, v) in o {
                if let Some(v) = json_to_toml(v) {
                    t.insert(k, v);
                }
            }
            toml_edit::Value::InlineTable(t)
        }
    })
}

/// A staged entry in opencode's form: the command line is one array, `env`
/// is `environment`, and `type` is `local` or `remote`.
fn opencode_entry(entry: &Value) -> Value {
    let mut e = entry.as_object().cloned().unwrap_or_default();
    if let Some(command) = e.remove("command") {
        let mut line = vec![command];
        if let Some(Value::Array(args)) = e.remove("args") {
            line.extend(args);
        }
        e.insert("command".into(), Value::Array(line));
        if let Some(env) = e.remove("env") {
            e.insert("environment".into(), env);
        }
        e.entry("type").or_insert_with(|| "local".into());
    } else if !matches!(e.get("type").and_then(Value::as_str), Some("remote")) {
        e.insert("type".into(), "remote".into());
    }
    Value::Object(e)
}

/// Replace the host home `from` with the sandbox home `to` in every string
/// of `v` (a local server's command, arguments, working folder and env).
pub fn rewrite_home(v: &mut Value, from: &str, to: &str) {
    if from.is_empty() || from == to {
        return;
    }
    match v {
        Value::String(s) if s.contains(from) => *s = s.replace(from, to),
        Value::Array(a) => a.iter_mut().for_each(|v| rewrite_home(v, from, to)),
        Value::Object(o) => o.values_mut().for_each(|v| rewrite_home(v, from, to)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(format: Format, text: &str) -> Server {
        let mut s = parse(format, text.as_bytes()).unwrap();
        assert_eq!(s.len(), 1, "{s:?}");
        s.remove(0)
    }

    fn stdio(command: &str, args: &[&str]) -> Server {
        Server {
            name: "s".into(),
            transport: Transport::Stdio {
                command: command.into(),
                args: args.iter().map(|a| a.to_string()).collect(),
                env: Map::new(),
                cwd: None,
            },
            extra: Map::new(),
        }
    }

    const HOME: &str = "/Users/someone";

    fn named<'a>(servers: &'a [Server], name: &str) -> &'a Server {
        servers.iter().find(|s| s.name == name).unwrap()
    }

    #[test]
    fn claude_json_reads_local_and_remote_servers_and_nothing_else() {
        let s = parse(
            Format::ClaudeJson,
            br#"{"oauthAccount": {"x": 1}, "mcpServers": {
                "l": {"type": "stdio", "command": "npx", "args": ["-y", "pkg"], "env": {"MODE": "M"}},
                "r": {"type": "sse", "url": "https://r.example.com/sse", "headers": {"X": "${X}"}},
                "odd": {"type": "stdio"}}}"#,
        )
        .unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(
            s[0].to_json(),
            json!({"type": "stdio", "command": "npx", "args": ["-y", "pkg"], "env": {"MODE": "M"}})
        );
        assert_eq!(
            s[1].to_json(),
            json!({"type": "sse", "url": "https://r.example.com/sse", "headers": {"X": "${X}"}})
        );
    }

    #[test]
    fn mcp_servers_json_keeps_the_agent_s_own_keys() {
        let s = one(
            Format::McpServersJson,
            r#"{"mcpServers": {"gh": {"type": "http", "url": "https://api.example.com/mcp", "tools": ["*"]}}}"#,
        );
        assert_eq!(s.url(), Some("https://api.example.com/mcp"));
        assert_eq!(s.to_json()["tools"], json!(["*"]));
    }

    #[test]
    fn opencode_reads_both_forms_and_splits_the_command() {
        let s = parse(
            Format::OpencodeJson,
            br#"{"mcp": {
                "a": {"type": "local", "command": ["uvx", "pkg", "--x"], "environment": {"K": "K_VAR"}, "enabled": true},
                "servers": {"b": {"type": "remote", "url": "https://b.example.com/mcp"}}}}"#,
        )
        .unwrap();
        let names: Vec<&str> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(
            s[0].to_json(),
            json!({"type": "local", "command": "uvx", "args": ["pkg", "--x"], "env": {"K": "K_VAR"},
                   "enabled": true})
        );
        assert_eq!(s[1].url(), Some("https://b.example.com/mcp"));
    }

    const CODEX: &str = r#"# Written by sbx. Comments stay.
model_provider = "sandboxd" # sbx's

[mcp_servers.docs]
command = "npx"
args = ["-y", "docs-mcp"]
env = { MODE = "MODE_VAR" }
env_vars = ["HOME_TOKEN"]

[mcp_servers.remote]
url = "https://r.example.com/mcp"
bearer_token_env_var = "R_TOKEN"
http_headers = { "X-Team" = "eng" }

# sbx's gateway
[mcp_servers.mcp-gateway]
url = "http://gw:8811/mcp"
required = true
"#;

    #[test]
    fn codex_toml_reads_tables_and_keeps_codex_keys() {
        let s = parse(Format::CodexToml, CODEX.as_bytes()).unwrap();
        let names: Vec<&str> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["docs", GATEWAY, "remote"]);
        assert_eq!(
            named(&s, "docs").to_json(),
            json!({"command": "npx", "args": ["-y", "docs-mcp"], "env": {"MODE": "MODE_VAR"},
                   "env_vars": ["HOME_TOKEN"]})
        );
        assert_eq!(
            named(&s, "remote").to_json(),
            json!({"type": "http", "url": "https://r.example.com/mcp",
                   "headers": {"X-Team": "eng"}, "bearer_token_env_var": "R_TOKEN"})
        );
    }

    #[test]
    fn codex_toml_round_trip_keeps_comments_and_layout() {
        let doc = parse_toml(CODEX.as_bytes()).unwrap();
        assert_eq!(doc.to_string(), CODEX);
    }

    #[test]
    fn unreadable_files_are_errors_not_panics() {
        assert!(parse(Format::CodexToml, b"[mcp_servers.x\n").is_err());
        assert!(parse(Format::ClaudeJson, b"{").is_err());
        assert!(parse(Format::McpServersJson, b"{}").unwrap().is_empty());
    }

    #[test]
    fn local_servers_the_sandbox_can_run_are_kept() {
        for cmd in SANDBOX_PROGRAMS {
            assert_eq!(
                check(&stdio(cmd, &["pkg"]), Path::new(HOME), &[]),
                Ok(()),
                "{cmd}"
            );
        }
        // A program inside a folder the stage copies comes along with it.
        let own = stdio(&format!("{HOME}/.claude/skills/x/server.sh"), &[]);
        assert_eq!(check(&own, Path::new(HOME), &[".claude/skills"]), Ok(()));
    }

    #[test]
    fn host_programs_are_left_out_with_the_sbx_mcp_add_pointer() {
        for cmd in [
            "/bin/sh",
            "/opt/homebrew/bin/some-mcp",
            "/Applications/Some.app/Contents/MacOS/mcp",
            "docker",
            &format!("{HOME}/bin/x"),
        ] {
            let why =
                check(&stdio(cmd, &["--key", "DUMMY-ARG"]), Path::new(HOME), &[]).unwrap_err();
            assert!(matches!(why, LeftOut::HostProgram { .. }), "{cmd}");
            let line = why.to_string();
            assert!(
                line.contains(&format!("sbx mcp add s --command {cmd} --args ...")),
                "{line}"
            );
            assert!(!line.contains("DUMMY-ARG"), "{line}");
        }
    }

    #[test]
    fn servers_that_run_sbx_tools_are_left_out() {
        for (cmd, args) in [
            ("sbx-tools", &["mcp"][..]),
            ("/opt/homebrew/bin/sbx-tools", &["mcp"]),
            ("npx", &["sbx-tools", "mcp"]),
            ("node", &["-e", "x", "exec \"sbx-tools\" mcp"]),
        ] {
            assert_eq!(
                check(&stdio(cmd, args), Path::new(HOME), &[]),
                Err(LeftOut::RunsSbxTools),
                "{cmd} {args:?}"
            );
        }
    }

    fn staged(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn names(m: &Merged) -> Vec<&str> {
        m.names.iter().map(String::as_str).collect()
    }

    #[test]
    fn json_merge_keeps_foreign_entries_and_replaces_only_last_run_s() {
        let current = r#"{"theme": "dark", "mcpServers": {
            "mcp-gateway": {"type": "http", "url": "http://gw:8811/mcp"},
            "mine": {"command": "node", "args": ["s.js"]},
            "old": {"command": "npx", "args": ["old"]},
            "kept": {"command": "npx", "args": ["was-staged-before"]}}}"#;
        let m = merge(
            Format::ClaudeJson,
            Some(current),
            &staged(json!({"new": {"command": "npx", "args": ["new"]},
                           "kept": {"command": "npx", "args": ["now"]},
                           "mine": {"command": "npx"}})),
            &["old".into(), "kept".into()],
        )
        .unwrap();
        let doc: Value = serde_json::from_str(&m.text).unwrap();
        let keys: Vec<&String> = doc["mcpServers"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["kept", "mcp-gateway", "mine", "new"]);
        assert_eq!(doc["mcpServers"]["kept"]["args"], json!(["now"]));
        assert_eq!(doc["mcpServers"]["mine"]["args"], json!(["s.js"]));
        assert_eq!(doc["theme"], "dark");
        assert_eq!(names(&m), ["kept", "new"]);
        assert_eq!(m.clashes, ["mine"]);
        assert!(m.changed);
    }

    #[test]
    fn merging_the_same_servers_again_changes_nothing() {
        let s = staged(json!({"a": {"type": "http", "url": "https://a.example.com/mcp"}}));
        let first = merge(Format::McpServersJson, None, &s, &[]).unwrap();
        let again = merge(Format::McpServersJson, Some(&first.text), &s, &first.names).unwrap();
        assert!(first.changed && !again.changed);
        assert_eq!(again.text, first.text);
    }

    #[test]
    fn codex_merge_writes_tables_and_keeps_sbx_s_file_as_it_was() {
        let sbx = "# Written by sbx\nmodel_provider = \"sandboxd\" # sbx's\n\n\
                   [mcp_servers.mcp-gateway]\nurl = \"http://gw:8811/mcp\"\nrequired = true\n";
        let m = merge(
            Format::CodexToml,
            Some(sbx),
            &staged(json!({
                "docs": {"command": "npx", "args": ["-y", "docs"], "env": {"MODE": "M"},
                         "env_vars": ["TOKEN"]},
                "r": {"type": "http", "url": "https://r.example.com/mcp",
                      "headers": {"X-Ref": "${REF}"}, "bearer_token_env_var": "R"}})),
            &[],
        )
        .unwrap();
        assert!(m.text.starts_with(sbx), "{}", m.text);
        let back = parse(Format::CodexToml, m.text.as_bytes()).unwrap();
        let r = back.iter().find(|s| s.name == "r").unwrap().to_json();
        assert_eq!(r["headers"], json!({"X-Ref": "${REF}"}));
        assert_eq!(r["bearer_token_env_var"], "R");
        assert!(!m.text.contains("type ="), "{}", m.text);
        let docs = back.iter().find(|s| s.name == "docs").unwrap().to_json();
        assert_eq!(docs["env_vars"], json!(["TOKEN"]));
        assert_eq!(names(&m), ["docs", "r"]);

        // Next run: `r` is gone from the host, `docs` stays.
        let next = merge(
            Format::CodexToml,
            Some(&m.text),
            &staged(json!({"docs": {"command": "npx", "args": ["-y", "docs"]}})),
            &m.names,
        )
        .unwrap();
        assert!(!next.text.contains("[mcp_servers.r]"), "{}", next.text);
        assert!(next.text.contains("[mcp_servers.mcp-gateway]"));
        assert!(next.text.contains("[mcp_servers.docs]"));
    }

    #[test]
    fn opencode_merge_uses_the_form_the_file_has() {
        let local = staged(
            json!({"o": {"type": "local", "command": "uvx", "args": ["pkg"],
                                        "env": {"K": "V"}, "enabled": true},
                                  "r": {"type": "http", "url": "https://r.example.com/mcp"}}),
        );
        let flat = r#"{"mcp": {"mcp-gateway": {"type": "remote", "url": "http://gw/mcp", "enabled": true}}}"#;
        let m = merge(Format::OpencodeJson, Some(flat), &local, &[]).unwrap();
        let doc: Value = serde_json::from_str(&m.text).unwrap();
        assert_eq!(
            doc["mcp"]["o"],
            json!({"type": "local", "command": ["uvx", "pkg"], "environment": {"K": "V"},
                   "enabled": true})
        );
        assert_eq!(doc["mcp"]["r"]["type"], "remote");
        assert_eq!(doc["mcp"]["mcp-gateway"]["url"], "http://gw/mcp");

        let nested =
            r#"{"mcp": {"servers": {"mcp-gateway": {"type": "remote", "url": "http://gw/mcp"}}}}"#;
        let m = merge(Format::OpencodeJson, Some(nested), &local, &[]).unwrap();
        let doc: Value = serde_json::from_str(&m.text).unwrap();
        assert_eq!(doc["mcp"]["servers"]["o"]["command"], json!(["uvx", "pkg"]));
        assert!(doc["mcp"].get("o").is_none());
    }

    #[test]
    fn a_broken_sandbox_file_is_an_error_not_a_rewrite() {
        let s = staged(json!({"a": {"command": "npx"}}));
        assert!(merge(Format::ClaudeJson, Some("{"), &s, &[]).is_err());
        assert!(merge(Format::ClaudeJson, Some("[]"), &s, &[]).is_err());
        assert!(merge(Format::CodexToml, Some("mcp_servers = 1"), &s, &[]).is_err());
    }

    #[test]
    fn host_home_becomes_the_sandbox_home() {
        let mut v = json!({"command": "/Users/someone/.claude/skills/x/run.sh",
                           "args": ["--root", "/Users/someone/dev"], "env": {"A": "/Users/someone"}});
        rewrite_home(&mut v, "/Users/someone", "/home/agent");
        assert_eq!(
            v,
            json!({"command": "/home/agent/.claude/skills/x/run.sh",
                   "args": ["--root", "/home/agent/dev"], "env": {"A": "/home/agent"}})
        );
    }

    #[test]
    fn the_sbx_gateway_entry_is_left_out() {
        let s = parse(Format::CodexToml, CODEX.as_bytes()).unwrap();
        let check_named = |n| check(named(&s, n), Path::new(HOME), &[]);
        assert_eq!(check_named(GATEWAY), Err(LeftOut::Gateway));
        assert_eq!(check_named("remote"), Ok(()));
    }
}
