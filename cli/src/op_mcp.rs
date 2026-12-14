//! `sbx-tools op-mcp`: a stdio MCP server that runs on the host, signed in
//! to 1Password as a **service account** only, registered with sbx's MCP
//! gateway (`sbx mcp add 1password --command sbx-tools --args op-mcp,...`).
//! Agents in sandboxes read secrets and Environments through it; the
//! service account token stays in this process. Design:
//! docs/1password-mcp-plan.md.
//!
//! Every `op` child runs with a cleaned environment (only the service
//! account token, a private config dir as `OP_CONFIG_DIR` and `HOME`), so
//! your own sessions and the desktop app integration can't be used. Secret
//! values never go on an `op` command line and never into the audit log.

use crate::mcp_common::{self, Handler, text};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// One `op` call; sbx's gateway drops a tool call after about 50 seconds.
const OP_TIMEOUT: Duration = Duration::from_secs(30);
/// Resolving `--token-ref` may wait for the user to unlock 1Password.
const TOKEN_REF_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_REFERENCES: usize = 20;
const MAX_FIELDS: usize = 50;
const MAX_NAME: usize = 200;
const MAX_VALUE: usize = 10 * 1024;
const GENERATED_LEN: usize = 32;

pub struct Options {
    pub token_ref: Option<String>,
    pub token_file: Option<PathBuf>,
    pub vaults: Vec<String>,
    pub environments: Vec<String>,
    pub allow_write: bool,
    pub write_vaults: Vec<String>,
    pub write_environments: Vec<String>,
    pub allow_create_environment: bool,
    pub op_bin: Option<PathBuf>,
    pub name: Option<String>,
}

/// A vault or Environment: what `op ... list --format json` gives.
#[derive(Clone, Debug, PartialEq)]
struct Named {
    id: String,
    name: String,
}

impl Named {
    fn matches(&self, s: &str) -> bool {
        self.id == s || self.name.eq_ignore_ascii_case(s)
    }
}

/// A refusal by this server's rules (logged as `denied`), as opposed to an
/// `op` failure (logged as `error`).
#[derive(Debug)]
struct Denied(String);

impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Denied {}

fn denied(msg: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Denied(msg.into()))
}

/// Runs `op` as the service account and nothing else.
struct Op {
    bin: PathBuf,
    token: String,
    config_dir: PathBuf,
    path: Option<OsString>,
    tmpdir: Option<OsString>,
}

impl Op {
    fn command(&self) -> Command {
        let mut c = Command::new(&self.bin);
        c.env_clear()
            .env("HOME", &self.config_dir)
            .env("OP_CONFIG_DIR", &self.config_dir)
            .env("OP_SERVICE_ACCOUNT_TOKEN", &self.token)
            .env("OP_BIOMETRIC_UNLOCK_ENABLED", "false");
        if let Some(p) = &self.path {
            c.env("PATH", p);
        }
        if let Some(t) = &self.tmpdir {
            c.env("TMPDIR", t);
        }
        c
    }

    /// Run `op ARGS`, feeding `input` on stdin; its stdout, or an error
    /// carrying its cleaned-up stderr.
    fn run(&self, args: &[&str], input: Option<&[u8]>) -> Result<String> {
        let mut c = self.command();
        c.args(args);
        run_with_timeout(c, input, OP_TIMEOUT)
    }

    fn json(&self, args: &[&str], input: Option<&[u8]>) -> Result<Value> {
        let out = self.run(args, input)?;
        serde_json::from_str(&out).context("op returned something that isn't JSON")
    }
}

/// Run `cmd` with `input` on stdin, kill it after `timeout`.
fn run_with_timeout(mut cmd: Command, input: Option<&[u8]>, timeout: Duration) -> Result<String> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("cannot run {}", cmd.get_program().to_string_lossy()))?;
    if let Some(data) = input {
        let mut stdin = child.stdin.take().unwrap();
        let data = data.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
    }
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let out = out_reader.join().unwrap_or_default();
    let err = clean_stderr(&err_reader.join().unwrap_or_default());
    match status {
        None => bail!("op took longer than {} seconds", timeout.as_secs()),
        Some(s) if s.success() => Ok(out),
        Some(_) if err.is_empty() => bail!("op failed"),
        Some(_) => bail!("op: {err}"),
    }
}

/// op's stderr without the notice a custom config dir prints, and without
/// the `[ERROR] 2026/01/02 15:04:05 ` prefix.
fn clean_stderr(err: &str) -> String {
    err.lines()
        .filter(|l| !l.contains("non-standard location"))
        .map(|l| {
            let l = l.trim();
            match l.strip_prefix("[ERROR] ") {
                Some(rest) => rest.splitn(3, ' ').nth(2).unwrap_or(rest),
                None => l,
            }
        })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A parsed `op://vault/item[/section]/field[?attribute=otp]` reference.
#[derive(Debug, PartialEq)]
struct Reference {
    vault: String,
    item: String,
    section: Option<String>,
    field: String,
    query: Option<String>,
}

impl Reference {
    fn parse(s: &str) -> Result<Reference> {
        let bad = |why: &str| denied(format!("{s}: {why}"));
        let rest = s
            .strip_prefix("op://")
            .ok_or_else(|| bad("a reference starts with op://"))?;
        if s.len() > 4 * MAX_NAME || s.chars().any(char::is_control) {
            return Err(bad("not a valid reference"));
        }
        let (path, query) = match rest.split_once('?') {
            Some((p, q)) => {
                if !matches!(q, "attribute=otp" | "attribute=totp") {
                    return Err(bad("the only query allowed is ?attribute=otp"));
                }
                (p, Some(q.to_string()))
            }
            None => (rest, None),
        };
        let parts: Vec<&str> = path.split('/').collect();
        if !(3..=4).contains(&parts.len()) || parts.iter().any(|p| p.trim().is_empty()) {
            return Err(bad(
                "expected op://vault/item/field or op://vault/item/section/field",
            ));
        }
        Ok(Reference {
            vault: parts[0].to_string(),
            item: parts[1].to_string(),
            section: (parts.len() == 4).then(|| parts[2].to_string()),
            field: parts[parts.len() - 1].to_string(),
            query,
        })
    }

    /// The same reference with the vault given by ID, so `op` can't resolve
    /// a vault name to some other vault.
    fn with_vault_id(&self, id: &str) -> String {
        let mut s = format!("op://{id}/{}/", self.item);
        if let Some(sec) = &self.section {
            s.push_str(sec);
            s.push('/');
        }
        s.push_str(&self.field);
        if let Some(q) = &self.query {
            s.push('?');
            s.push_str(q);
        }
        s
    }
}

struct Server {
    op: Op,
    label: String,
    vaults: Vec<Named>,
    write_vaults: HashSet<String>,
    environments: Vec<String>,
    write_environments: Vec<String>,
    allow_write: bool,
    allow_create_environment: bool,
    created_environments: Mutex<Vec<Named>>,
    audit: PathBuf,
    audit_lock: Mutex<()>,
}

pub fn serve(opts: Options) -> Result<()> {
    if !opts.allow_write {
        if !opts.write_vaults.is_empty()
            || !opts.write_environments.is_empty()
            || opts.allow_create_environment
        {
            bail!(
                "--write-vault, --write-environment and --allow-create-environment need --allow-write"
            );
        }
    } else if opts.write_vaults.is_empty()
        && opts.write_environments.is_empty()
        && !opts.allow_create_environment
    {
        bail!(
            "--allow-write needs --write-vault, --write-environment or --allow-create-environment to say where"
        );
    }
    let bin = opts.op_bin.clone().unwrap_or_else(|| PathBuf::from("op"));
    let token = load_token(&opts, &bin)?;
    let dir = mcp_common::cache_dir()?.join("op-mcp");
    std::fs::create_dir_all(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    let config_dir = dir.join(format!("run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&config_dir);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&config_dir)
        .with_context(|| format!("cannot create {}", config_dir.display()))?;
    let op = Op {
        bin,
        token,
        config_dir: config_dir.clone(),
        path: std::env::var_os("PATH"),
        tmpdir: std::env::var_os("TMPDIR"),
    };
    let result = start(opts, op, dir.join("audit.log")).and_then(mcp_common::serve);
    let _ = std::fs::remove_dir_all(&config_dir);
    result
}

/// Check the account, resolve the vault lists, build the server.
fn start(opts: Options, op: Op, audit: PathBuf) -> Result<Arc<Server>> {
    let me = op
        .json(&["whoami", "--format", "json"], None)
        .context("cannot sign in to 1Password with the service account token")?;
    let kind = me["user_type"].as_str().unwrap_or("unknown");
    if kind != "SERVICE_ACCOUNT" {
        bail!(
            "the token is not a 1Password service account (whoami says {kind}); op-mcp only runs as a service account"
        );
    }
    let all = named_list(&op.json(&["vault", "list", "--format", "json"], None)?);
    let vaults = if opts.vaults.is_empty() {
        all.clone()
    } else {
        let mut v = Vec::new();
        for want in &opts.vaults {
            match all.iter().find(|n| n.matches(want)) {
                Some(n) => v.push(n.clone()),
                None => bail!(
                    "--vault {want}: the service account can't see a vault by that name or ID"
                ),
            }
        }
        v
    };
    let mut write_vaults = HashSet::new();
    // The service account's own grants: a write vault it can't write to
    // would only fail later, in the middle of an agent's task.
    let writable = if opts.write_vaults.is_empty() {
        Vec::new()
    } else {
        named_list(&op.json(
            &[
                "vault",
                "list",
                "--permission",
                "write_items",
                "--format",
                "json",
            ],
            None,
        )?)
    };
    for want in &opts.write_vaults {
        match vaults.iter().find(|n| n.matches(want)) {
            Some(n) if writable.iter().any(|w| w.id == n.id) => {
                write_vaults.insert(n.id.clone());
            }
            Some(n) => bail!(
                "--write-vault {want}: the service account can't write items in {} (it needs write_items there; 1Password can't change a service account, so create one with --vault {}:read_items,write_items)",
                n.name,
                n.name
            ),
            None => bail!("--write-vault {want}: not one of the allowed vaults"),
        }
    }
    Ok(Arc::new(Server {
        op,
        label: opts.name.unwrap_or_else(|| "1password".into()),
        vaults,
        write_vaults,
        environments: opts.environments,
        write_environments: opts.write_environments,
        allow_write: opts.allow_write,
        allow_create_environment: opts.allow_create_environment,
        created_environments: Mutex::new(Vec::new()),
        audit,
        audit_lock: Mutex::new(()),
    }))
}

/// The service account token, from the first source given (D-OP1).
fn load_token(opts: &Options, bin: &Path) -> Result<String> {
    let token = if let Some(r) = &opts.token_ref {
        Reference::parse(r).map_err(|e| anyhow!("--token-ref: {e}"))?;
        // Your own op, so the service account in the environment (if any)
        // must not answer for you.
        let mut c = Command::new(bin);
        c.args(["read", "--no-newline", r])
            .env_remove("OP_SERVICE_ACCOUNT_TOKEN")
            .env_remove("OP_CONNECT_HOST")
            .env_remove("OP_CONNECT_TOKEN");
        run_with_timeout(c, None, TOKEN_REF_TIMEOUT)
            .with_context(|| format!("cannot read --token-ref {r}"))?
    } else if let Some(f) = &opts.token_file {
        let meta = std::fs::metadata(f)
            .with_context(|| format!("cannot read --token-file {}", f.display()))?;
        if meta.permissions().mode() & 0o077 != 0 {
            bail!(
                "--token-file {} can be read by others; run chmod 600 on it",
                f.display()
            );
        }
        std::fs::read_to_string(f)?
    } else {
        std::env::var("OP_SERVICE_ACCOUNT_TOKEN").map_err(|_| {
            anyhow!("no service account token: pass --token-ref op://... or --token-file PATH")
        })?
    };
    let token = token.trim().to_string();
    if token.is_empty() {
        bail!("the service account token is empty");
    }
    Ok(token)
}

fn named_list(v: &Value) -> Vec<Named> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Named {
                        id: x["id"].as_str()?.to_string(),
                        name: x["name"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

const INSTRUCTIONS: &str = "1Password, through a service account limited to the vaults and Environments the user allowed. Find secrets with op_list_vaults, op_list_items and op_describe_item (names and references, never values), then read only what the task needs with op_read_secret or op_read_environment. Prefer putting op:// references in config (op run, op inject) over copying values. When write tools are listed, generate: true stores a random value without returning it. Nothing can be deleted.";

fn gen_or_value() -> Value {
    json!({
        "value": {"type": "string", "description": "The value to store"},
        "generate": {"type": "boolean", "description": "Store a random 32-character value instead; it is not returned to you"}
    })
}

impl Handler for Server {
    fn instructions(&self) -> &str {
        INSTRUCTIONS
    }

    fn tools(&self) -> Value {
        let mut tools = vec![
            json!({
                "name": "op_list_vaults",
                "description": "List the 1Password vaults this server may use, with their IDs, and which ones you may write to.",
                "inputSchema": {"type": "object", "properties": {}}
            }),
            json!({
                "name": "op_list_items",
                "description": "List the items in a vault: title, ID, category and tags. No values.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "vault": {"type": "string", "description": "Vault name or ID"},
                        "tag": {"type": "string", "description": "Only items with this tag"},
                        "category": {"type": "string", "description": "Only items of this category, e.g. \"API Credential\", \"Login\", \"Password\", \"Database\""}
                    },
                    "required": ["vault"]
                }
            }),
            json!({
                "name": "op_describe_item",
                "description": "Show an item's fields: label, type, section and op:// reference. No values. Use the references with op_read_secret, or put them in config for op run / op inject.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "vault": {"type": "string", "description": "Vault name or ID"},
                        "item": {"type": "string", "description": "Item title or ID"}
                    },
                    "required": ["vault", "item"]
                }
            }),
            json!({
                "name": "op_read_secret",
                "description": "Read secret values by op:// reference (op://vault/item/field or op://vault/item/section/field; add ?attribute=otp for a one-time password). The values enter this conversation: read only what the task needs.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "references": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": MAX_REFERENCES}
                    },
                    "required": ["references"]
                }
            }),
            json!({
                "name": "op_list_environments",
                "description": "List the 1Password Environments this server may use, with their IDs, and which ones you may write to.",
                "inputSchema": {"type": "object", "properties": {}}
            }),
            json!({
                "name": "op_read_environment",
                "description": "Read the variables of a 1Password Environment as NAME=value lines. The values enter this conversation: pass names to read only some.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "environment": {"type": "string", "description": "Environment name or ID"},
                        "names": {"type": "array", "items": {"type": "string"}, "description": "Only these variables"}
                    },
                    "required": ["environment"]
                }
            }),
        ];
        if self.allow_write && !self.write_vaults.is_empty() {
            let mut field = gen_or_value();
            field["label"] = json!({"type": "string", "description": "Field label, e.g. credential, password, username, hostname"});
            field["concealed"] = json!({"type": "boolean", "description": "Hide the value in 1Password (default true)"});
            tools.push(json!({
                "name": "op_create_item",
                "description": "Create an item in a vault you may write to. Each field takes a value, or generate: true for a random value you never see. Returns the item's op:// references, not its values.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "vault": {"type": "string", "description": "Vault name or ID"},
                        "title": {"type": "string"},
                        "category": {"type": "string", "enum": CATEGORIES.iter().map(|c| c.0).collect::<Vec<_>>()},
                        "fields": {
                            "type": "array", "minItems": 1, "maxItems": MAX_FIELDS,
                            "items": {"type": "object", "properties": field, "required": ["label"]}
                        },
                        "tags": {"type": "array", "items": {"type": "string"}}
                    },
                    "required": ["vault", "title", "category", "fields"]
                }
            }));
            let mut props = gen_or_value();
            props["reference"] = json!({"type": "string", "description": "op://vault/item/field or op://vault/item/section/field of an existing field"});
            tools.push(json!({
                "name": "op_update_item",
                "description": "Change one existing field of an item in a vault you may write to, to a value or a generated random value (generate: true, not returned).",
                "inputSchema": {"type": "object", "properties": props, "required": ["reference"]}
            }));
        }
        if self.allow_write && self.allow_create_environment {
            tools.push(json!({
                "name": "op_create_environment",
                "description": "Create a 1Password Environment. You may then set its variables with op_set_environment_variable.",
                "inputSchema": {
                    "type": "object",
                    "properties": {"name": {"type": "string"}},
                    "required": ["name"]
                }
            }));
        }
        if self.allow_write
            && (self.allow_create_environment || !self.write_environments.is_empty())
        {
            let mut props = gen_or_value();
            props["environment"] =
                json!({"type": "string", "description": "Environment name or ID"});
            props["name"] =
                json!({"type": "string", "description": "Variable name, e.g. DATABASE_URL"});
            props["concealed"] = json!({"type": "boolean", "description": "Hide the value in 1Password (default true)"});
            tools.push(json!({
                "name": "op_set_environment_variable",
                "description": "Create or change a variable in a 1Password Environment you may write to. Takes a value, or generate: true for a random value you never see.",
                "inputSchema": {"type": "object", "properties": props, "required": ["environment", "name"]}
            }));
        }
        Value::Array(tools)
    }

    fn call_tool(self: &Arc<Self>, params: &Value) -> Value {
        let tool = params["name"].as_str().unwrap_or_default();
        let args = &params["arguments"];
        let result = match tool {
            "op_list_vaults" => Ok(self.list_vaults()),
            "op_list_items" => self.list_items(args),
            "op_describe_item" => self.describe_item(args),
            "op_read_secret" => self.read_secret(args),
            "op_list_environments" => self.list_environments(),
            "op_read_environment" => self.read_environment(args),
            "op_create_item" => self.create_item(args),
            "op_update_item" => self.update_item(args),
            "op_create_environment" => self.create_environment(args),
            "op_set_environment_variable" => self.set_environment_variable(args),
            other => Err(denied(format!("unknown tool {other}"))),
        };
        let outcome = match &result {
            Ok(_) => "ok",
            Err(e) if e.downcast_ref::<Denied>().is_some() => "denied",
            Err(_) => "error",
        };
        self.log(tool, args, outcome);
        match result {
            Ok(t) => text(t, false),
            Err(e) => text(format!("{e:#}"), true),
        }
    }
}

/// `op_create_item` categories and the `op item template get` names.
const CATEGORIES: [(&str, &str); 5] = [
    ("api_credential", "API Credential"),
    ("password", "Password"),
    ("login", "Login"),
    ("secure_note", "Secure Note"),
    ("database", "Database"),
];

impl Server {
    /// One audit line: what was asked and how it ended, never a value.
    fn log(&self, tool: &str, args: &Value, outcome: &str) {
        let mut entry = json!({
            "ts": SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
            "server": self.label,
            "tool": tool,
            "result": outcome,
        });
        for key in [
            "vault",
            "item",
            "title",
            "category",
            "tag",
            "reference",
            "references",
            "environment",
            "name",
            "names",
            "generate",
        ] {
            if !args[key].is_null() {
                entry[key] = args[key].clone();
            }
        }
        if let Some(fields) = args["fields"].as_array() {
            entry["fields"] = fields.iter().map(|f| f["label"].clone()).collect();
        }
        let _guard = self.audit_lock.lock().unwrap();
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.audit)
        {
            let _ = writeln!(f, "{entry}");
        }
    }

    fn vault(&self, want: &str) -> Result<&Named> {
        self.vaults.iter().find(|v| v.matches(want)).ok_or_else(|| {
            denied(format!(
                "vault {want} is not allowed here (allowed: {})",
                names(&self.vaults)
            ))
        })
    }

    fn writable_vault(&self, want: &str) -> Result<&Named> {
        let v = self.vault(want)?;
        if !self.allow_write || !self.write_vaults.contains(&v.id) {
            return Err(denied(format!(
                "writes to vault {} are off (the server needs --allow-write --write-vault {})",
                v.name, v.name
            )));
        }
        Ok(v)
    }

    fn list_vaults(&self) -> String {
        self.vaults
            .iter()
            .map(|v| {
                let w = if self.write_vaults.contains(&v.id) {
                    " [write]"
                } else {
                    ""
                };
                format!("{} ({}){w}", v.name, v.id)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn list_items(&self, args: &Value) -> Result<String> {
        let vault = self.vault(str_arg(args, "vault")?)?;
        let mut a = vec!["item", "list", "--vault", &vault.id, "--format", "json"];
        let tag = args["tag"].as_str().unwrap_or_default();
        let category = args["category"].as_str().unwrap_or_default();
        if !tag.is_empty() {
            a.extend(["--tags", tag]);
        }
        if !category.is_empty() {
            a.extend(["--categories", category]);
        }
        let items = self.op.json(&a, None)?;
        let lines: Vec<String> = items
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| {
                let tags = i["tags"]
                    .as_array()
                    .map(|t| {
                        t.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                let tags = if tags.is_empty() {
                    String::new()
                } else {
                    format!(" tags: {tags}")
                };
                format!(
                    "{} ({}) {}{tags}",
                    i["title"].as_str().unwrap_or_default(),
                    i["id"].as_str().unwrap_or_default(),
                    i["category"].as_str().unwrap_or_default()
                )
            })
            .collect();
        Ok(if lines.is_empty() {
            format!("No items in {}.", vault.name)
        } else {
            lines.join("\n")
        })
    }

    fn describe_item(&self, args: &Value) -> Result<String> {
        let vault = self.vault(str_arg(args, "vault")?)?;
        let item = str_arg(args, "item")?;
        let i = self.op.json(
            &[
                "item", "get", item, "--vault", &vault.id, "--format", "json",
            ],
            None,
        )?;
        let title = i["title"].as_str().unwrap_or_default();
        let mut out = vec![format!(
            "{title} ({}) {} in {}",
            i["id"].as_str().unwrap_or_default(),
            i["category"].as_str().unwrap_or_default(),
            vault.name
        )];
        for f in i["fields"].as_array().into_iter().flatten() {
            let label = f["label"].as_str().unwrap_or_default();
            let section = f["section"]["label"].as_str().filter(|s| !s.is_empty());
            let reference = f["reference"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| match section {
                    Some(s) => format!("op://{}/{title}/{s}/{label}", vault.name),
                    None => format!("op://{}/{title}/{label}", vault.name),
                });
            let kind = f["type"].as_str().unwrap_or_default();
            let section = section
                .map(|s| format!(", section {s}"))
                .unwrap_or_default();
            out.push(format!("  {label} ({kind}{section}) {reference}"));
        }
        Ok(out.join("\n"))
    }

    fn read_secret(&self, args: &Value) -> Result<String> {
        let refs: Vec<&str> = args["references"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if refs.is_empty() || refs.len() > MAX_REFERENCES {
            return Err(denied(format!("pass 1 to {MAX_REFERENCES} references")));
        }
        // Check every reference before reading any.
        let mut resolved = Vec::new();
        for r in &refs {
            let parsed = Reference::parse(r)?;
            let vault = self.vault(&parsed.vault)?;
            resolved.push((*r, parsed.with_vault_id(&vault.id)));
        }
        let results: Vec<String> = std::thread::scope(|s| {
            let handles: Vec<_> = resolved
                .iter()
                .map(|(orig, r)| {
                    s.spawn(
                        move || match self.op.run(&["read", "--no-newline", r], None) {
                            Ok(v) => format!("{orig} = {v}"),
                            Err(e) => format!("{orig}: error: {e:#}"),
                        },
                    )
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        });
        if results.iter().all(|l| l.contains(": error: ")) {
            bail!("{}", results.join("\n"));
        }
        Ok(results.join("\n"))
    }

    fn create_item(&self, args: &Value) -> Result<String> {
        let vault = self.writable_vault(str_arg(args, "vault")?)?;
        let title = name_arg(args, "title")?;
        let category = str_arg(args, "category")?;
        let template_name = CATEGORIES
            .iter()
            .find(|c| c.0 == category)
            .map(|c| c.1)
            .ok_or_else(|| {
                denied(format!(
                    "category must be one of {}",
                    CATEGORIES.map(|c| c.0).join(", ")
                ))
            })?;
        let fields = args["fields"].as_array().cloned().unwrap_or_default();
        if fields.is_empty() || fields.len() > MAX_FIELDS {
            return Err(denied(format!("pass 1 to {MAX_FIELDS} fields")));
        }
        let mut template = self.op.json(
            &["item", "template", "get", template_name, "--format", "json"],
            None,
        )?;
        template["title"] = json!(title);
        if let Some(tags) = args["tags"].as_array() {
            template["tags"] = json!(tags);
        }
        let mut labels = Vec::new();
        for f in &fields {
            let label = name_arg(f, "label")?;
            let value = value_arg(f)?;
            let concealed = f["concealed"].as_bool().unwrap_or(true);
            set_field(&mut template, label, value, concealed);
            labels.push(label.to_string());
        }
        let body = serde_json::to_vec(&template)?;
        let created = self.op.json(
            &[
                "item", "create", "--vault", &vault.id, "--format", "json", "-",
            ],
            Some(&body),
        )?;
        let mut out = vec![format!(
            "Created {title} ({}) in {}. References:",
            created["id"].as_str().unwrap_or_default(),
            vault.name
        )];
        for f in created["fields"].as_array().into_iter().flatten() {
            let label = f["label"].as_str().unwrap_or_default();
            let id = f["id"].as_str().unwrap_or_default();
            let asked = labels
                .iter()
                .any(|l| l.eq_ignore_ascii_case(label) || l == id);
            if let (true, Some(r)) = (asked, f["reference"].as_str()) {
                out.push(r.to_string());
            }
        }
        Ok(out.join("\n"))
    }

    fn update_item(&self, args: &Value) -> Result<String> {
        let reference = str_arg(args, "reference")?;
        let r = Reference::parse(reference)?;
        if r.query.is_some() {
            return Err(denied("a reference to update can't have a ?query"));
        }
        let vault = self.writable_vault(&r.vault)?;
        let value = value_arg(args)?;
        let mut item = self.op.json(
            &[
                "item", "get", &r.item, "--vault", &vault.id, "--format", "json",
            ],
            None,
        )?;
        let id = item["id"].as_str().unwrap_or_default().to_string();
        let fields = item["fields"]
            .as_array_mut()
            .ok_or_else(|| anyhow!("op returned an item without fields"))?;
        let hits: Vec<usize> = fields
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                let name_ok = f["label"]
                    .as_str()
                    .is_some_and(|l| l.eq_ignore_ascii_case(&r.field))
                    || f["id"].as_str() == Some(&r.field);
                let section_ok = match &r.section {
                    None => true,
                    Some(s) => {
                        f["section"]["label"]
                            .as_str()
                            .is_some_and(|l| l.eq_ignore_ascii_case(s))
                            || f["section"]["id"].as_str() == Some(s)
                    }
                };
                name_ok && section_ok
            })
            .map(|(i, _)| i)
            .collect();
        match hits.as_slice() {
            [i] => fields[*i]["value"] = json!(value),
            [] => return Err(denied(format!("{reference}: no such field in {}", r.item))),
            _ => {
                return Err(denied(format!(
                    "{reference}: several fields match; add the section (op://vault/item/section/field)"
                )));
            }
        }
        let body = serde_json::to_vec(&item)?;
        self.edit_from_pipe(&id, &vault.id, &body)?;
        Ok(format!("Updated {reference}."))
    }

    /// `op item edit` won't take a template and stdin together, and a value
    /// on the command line shows up in `ps`: hand the template over through
    /// a named pipe in the private config dir.
    fn edit_from_pipe(&self, item_id: &str, vault_id: &str, body: &[u8]) -> Result<()> {
        let fifo = self
            .op
            .config_dir
            .join(format!("edit-{}.json", random_string(12)));
        let ok = Command::new("mkfifo")
            .arg("-m")
            .arg("600")
            .arg(&fifo)
            .status()
            .context("cannot run mkfifo")?
            .success();
        if !ok {
            bail!(
                "cannot create a named pipe in {}",
                self.op.config_dir.display()
            );
        }
        let writer = {
            let (fifo, body) = (fifo.clone(), body.to_vec());
            std::thread::spawn(move || {
                // Blocks until op opens the pipe.
                if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&fifo) {
                    let _ = f.write_all(&body);
                }
            })
        };
        let fifo_arg = fifo.to_string_lossy().into_owned();
        let result = self.op.run(
            &[
                "item",
                "edit",
                item_id,
                "--vault",
                vault_id,
                "--template",
                &fifo_arg,
                "--format",
                "json",
            ],
            None,
        );
        if !writer.is_finished() {
            // op never opened the pipe: open it ourselves so the writer ends.
            if let Ok(mut f) = std::fs::File::open(&fifo) {
                let _ = std::io::copy(&mut f, &mut std::io::sink());
            }
        }
        let _ = writer.join();
        let _ = std::fs::remove_file(&fifo);
        result.map(|_| ())
    }

    /// The Environments this server may use: `--environment`, or all the
    /// service account sees, plus any it created.
    fn environments(&self) -> Result<Vec<Named>> {
        let all = match self
            .op
            .json(&["environment", "list", "--format", "json"], None)
        {
            Ok(v) => named_list(&v),
            Err(e) if format!("{e:#}").contains("unknown command") => {
                bail!(
                    "1Password Environments need the 1Password CLI beta (`op environment`); register this server with --op-bin pointing at it"
                )
            }
            Err(e) => return Err(e),
        };
        let mut allowed: Vec<Named> = if self.environments.is_empty() {
            all
        } else {
            all.into_iter()
                .filter(|n| self.environments.iter().any(|w| n.matches(w)))
                .collect()
        };
        for c in self.created_environments.lock().unwrap().iter() {
            if !allowed.iter().any(|a| a.id == c.id) {
                allowed.push(c.clone());
            }
        }
        Ok(allowed)
    }

    fn environment(&self, want: &str) -> Result<Named> {
        let allowed = self.environments()?;
        allowed
            .iter()
            .find(|e| e.matches(want))
            .cloned()
            .ok_or_else(|| {
                denied(format!(
                    "Environment {want} is not allowed here (allowed: {})",
                    names(&allowed)
                ))
            })
    }

    fn env_writable(&self, e: &Named) -> bool {
        self.allow_write
            && (self
                .created_environments
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.id == e.id)
                || self.write_environments.iter().any(|w| e.matches(w)))
    }

    fn list_environments(&self) -> Result<String> {
        let envs = self.environments()?;
        if envs.is_empty() {
            return Ok("No Environments.".into());
        }
        Ok(envs
            .iter()
            .map(|e| {
                let w = if self.env_writable(e) { " [write]" } else { "" };
                format!("{} ({}){w}", e.name, e.id)
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }

    fn read_environment(&self, args: &Value) -> Result<String> {
        let env = self.environment(str_arg(args, "environment")?)?;
        let only: Vec<&str> = args["names"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let vars = self.op.json(
            &[
                "environment",
                "secret",
                "list",
                &env.id,
                "--reveal",
                "--format",
                "json",
            ],
            None,
        )?;
        let lines: Vec<String> = vars
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let name = v["name"].as_str()?;
                (only.is_empty() || only.contains(&name))
                    .then(|| format!("{name}={}", v["value"].as_str().unwrap_or_default()))
            })
            .collect();
        Ok(if lines.is_empty() {
            format!("No variables in {}.", env.name)
        } else {
            lines.join("\n")
        })
    }

    fn create_environment(&self, args: &Value) -> Result<String> {
        if !(self.allow_write && self.allow_create_environment) {
            return Err(denied(
                "creating Environments is off (the server needs --allow-write --allow-create-environment)",
            ));
        }
        let name = name_arg(args, "name")?;
        let created = match self
            .op
            .json(&["environment", "create", name, "--format", "json"], None)
        {
            Ok(v) => v,
            Err(e) if format!("{e:#}").contains("unknown command") => {
                bail!(
                    "1Password Environments need the 1Password CLI beta (`op environment`); register this server with --op-bin pointing at it"
                )
            }
            Err(e) => return Err(e),
        };
        let env = Named {
            id: created["id"].as_str().unwrap_or_default().to_string(),
            name: created["name"].as_str().unwrap_or(name).to_string(),
        };
        if env.id.is_empty() {
            bail!("op did not return the new Environment's ID");
        }
        let msg = format!("Created Environment {} ({}).", env.name, env.id);
        self.created_environments.lock().unwrap().push(env);
        Ok(msg)
    }

    fn set_environment_variable(&self, args: &Value) -> Result<String> {
        let env = self.environment(str_arg(args, "environment")?)?;
        if !self.env_writable(&env) {
            return Err(denied(format!(
                "writes to Environment {} are off (the server needs --allow-write --write-environment {})",
                env.name, env.name
            )));
        }
        let name = str_arg(args, "name")?;
        if !valid_var_name(name) {
            return Err(denied(format!(
                "{name}: a variable name is letters, digits and _, not starting with a digit"
            )));
        }
        let value = value_arg(args)?;
        let generated = args["generate"].as_bool() == Some(true);
        let concealed = args["concealed"].as_bool().unwrap_or(true);
        let existing = self.op.json(
            &["environment", "secret", "list", &env.id, "--format", "json"],
            None,
        )?;
        let exists = existing
            .as_array()
            .into_iter()
            .flatten()
            .any(|v| v["name"].as_str() == Some(name));
        let verb = if exists { "edit" } else { "create" };
        let concealed_flag = format!("--concealed={concealed}");
        let body = serde_json::to_vec(&json!({"value": value}))?;
        self.op.run(
            &[
                "environment",
                "secret",
                verb,
                name,
                "-",
                "--environment",
                &env.id,
                &concealed_flag,
                "--format",
                "json",
            ],
            Some(&body),
        )?;
        let how = if generated {
            " to a generated value"
        } else {
            ""
        };
        let done = if exists { "Changed" } else { "Added" };
        Ok(format!("{done} {name} in Environment {}{how}.", env.name))
    }
}

fn names(list: &[Named]) -> String {
    if list.is_empty() {
        return "none".into();
    }
    list.iter()
        .map(|n| n.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    match args[key].as_str() {
        Some(s) if !s.trim().is_empty() => Ok(s),
        _ => Err(denied(format!("{key} is required"))),
    }
}

/// A title, label or Environment name: short, printable, and not a flag.
fn name_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    let s = str_arg(args, key)?;
    if s.len() > MAX_NAME || s.starts_with('-') || s.chars().any(char::is_control) {
        return Err(denied(format!(
            "{key} must be 1 to {MAX_NAME} printable characters, not starting with -"
        )));
    }
    Ok(s)
}

/// `value`, or a generated one for `generate: true`; exactly one of them.
fn value_arg(args: &Value) -> Result<String> {
    let generate = args["generate"].as_bool() == Some(true);
    match (args["value"].as_str(), generate) {
        (Some(_), true) => Err(denied("pass value or generate, not both")),
        (None, false) => Err(denied("pass value, or generate: true")),
        (None, true) => Ok(random_string(GENERATED_LEN)),
        (Some(v), false) if v.len() > MAX_VALUE => {
            Err(denied(format!("a value is at most {MAX_VALUE} bytes")))
        }
        (Some(v), false) => Ok(v.to_string()),
    }
}

fn valid_var_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 128
        && !n.starts_with(|c: char| c.is_ascii_digit())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Fill the template field whose ID or label is `label`, or add a custom
/// field.
fn set_field(template: &mut Value, label: &str, value: String, concealed: bool) {
    if !template["fields"].is_array() {
        template["fields"] = json!([]);
    }
    let fields = template["fields"].as_array_mut().unwrap();
    if let Some(f) = fields.iter_mut().find(|f| {
        f["id"].as_str() == Some(label)
            || f["label"]
                .as_str()
                .is_some_and(|l| l.eq_ignore_ascii_case(label))
    }) {
        f["value"] = json!(value);
        return;
    }
    fields.push(json!({
        "label": label,
        "type": if concealed { "CONCEALED" } else { "STRING" },
        "value": value,
    }));
}

/// Letters and digits from the OS random source.
fn random_string(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut f = std::fs::File::open("/dev/urandom").expect("/dev/urandom");
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 64];
    while out.len() < len {
        f.read_exact(&mut buf).expect("/dev/urandom");
        for b in buf {
            // 248 = 4 * 62: drop the rest so every character is as likely.
            if b < 248 && out.len() < len {
                out.push(CHARS[(b % 62) as usize] as char);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_references() {
        let r = Reference::parse("op://Agents/Stripe test/secret key").unwrap();
        assert_eq!(r.vault, "Agents");
        assert_eq!(r.item, "Stripe test");
        assert_eq!(r.section, None);
        assert_eq!(r.field, "secret key");
        assert_eq!(r.with_vault_id("v1"), "op://v1/Stripe test/secret key");
        let r = Reference::parse("op://A/i/s/f?attribute=otp").unwrap();
        assert_eq!(r.section.as_deref(), Some("s"));
        assert_eq!(r.with_vault_id("v1"), "op://v1/i/s/f?attribute=otp");
    }

    #[test]
    fn rejects_bad_references() {
        for bad in [
            "Agents/i/f",
            "op://A/i",
            "op://A//f",
            "op://A/i/s/f/x",
            "op://A/i/f?ssh-format=openssh",
            "op://A/i/f\n",
        ] {
            let e = Reference::parse(bad).unwrap_err();
            assert!(e.downcast_ref::<Denied>().is_some(), "{bad}");
        }
    }

    #[test]
    fn values_and_generation() {
        assert_eq!(value_arg(&json!({"value": "x"})).unwrap(), "x");
        let g = value_arg(&json!({"generate": true})).unwrap();
        assert_eq!(g.len(), GENERATED_LEN);
        assert!(g.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(g, value_arg(&json!({"generate": true})).unwrap());
        assert!(value_arg(&json!({})).is_err());
        assert!(value_arg(&json!({"value": "x", "generate": true})).is_err());
        assert!(value_arg(&json!({"value": "x".repeat(MAX_VALUE + 1)})).is_err());
    }

    #[test]
    fn names_and_variables() {
        assert!(name_arg(&json!({"t": "Stripe test"}), "t").is_ok());
        assert!(name_arg(&json!({"t": "--vault"}), "t").is_err());
        assert!(name_arg(&json!({"t": "a\nb"}), "t").is_err());
        assert!(valid_var_name("DATABASE_URL") && valid_var_name("_x1"));
        assert!(!valid_var_name("1X") && !valid_var_name("A-B") && !valid_var_name(""));
    }

    #[test]
    fn fills_template_fields_or_adds_custom_ones() {
        let mut t = json!({"fields": [
            {"id": "password", "type": "CONCEALED", "purpose": "PASSWORD", "label": "password"},
            {"id": "validFrom", "type": "DATE", "label": "valid from"}
        ]});
        set_field(&mut t, "Password", "p".into(), true);
        set_field(&mut t, "region", "eu".into(), false);
        assert_eq!(t["fields"][0]["value"], "p");
        assert_eq!(
            t["fields"][2],
            json!({"label": "region", "type": "STRING", "value": "eu"})
        );
    }

    #[test]
    fn cleans_op_stderr() {
        let e = "Using configuration at non-standard location \"/x\"\n[ERROR] 2026/12/14 15:31:09 \"probe\" isn't an item\n";
        assert_eq!(clean_stderr(e), "\"probe\" isn't an item");
    }
}
