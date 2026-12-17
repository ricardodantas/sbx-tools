//! A small ACP (Agent Client Protocol) client for the delegation server:
//! JSON-RPC 2.0, one message per line, over the stdin and stdout of the
//! `sbx exec -i` that runs the agent's ACP command (docs/delegation-plan.md,
//! DL17, DL18, DL20, DL21). Protocol v1 only, threads only.
//!
//! The client advertises no `fs` and no `terminal` capability, so the agent
//! uses its own tools inside the sandbox and never reaches a host file
//! through us; every agent-to-client request but `session/request_permission`
//! gets "method not found". A turn's answer is the agent's last message,
//! assembled from its chunks by `messageId` (a later full message replaces
//! the chunks). Everything that happens goes to a readable transcript, and
//! the raw messages to a capped JSON-lines log.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Longest line read from the agent.
pub const MAX_LINE: usize = 4 << 20;
/// Most bytes written to the raw log.
pub const RAW_CAP: u64 = 10 << 20;
/// How long a cancelled turn may take to say it stopped.
#[cfg(not(test))]
const CANCEL_GRACE: Duration = Duration::from_secs(5);
#[cfg(test)]
const CANCEL_GRACE: Duration = Duration::from_millis(300);

/// What the agent's stdout gave.
#[derive(Debug)]
pub enum Incoming {
    Msg(Value),
    /// Not ACP: a line over `MAX_LINE`, invalid JSON, or JSON that isn't
    /// JSON-RPC 2.0. The run ends.
    Bad(String),
    Eof,
}

/// Read `src` line by line into `tx` until it ends or sends something
/// that isn't ACP.
pub fn spawn_reader(src: impl Read + Send + 'static, tx: Sender<Incoming>) {
    std::thread::spawn(move || {
        let mut r = BufReader::new(src);
        let mut line = Vec::new();
        loop {
            line.clear();
            let n: usize = r
                .by_ref()
                .take(MAX_LINE as u64 + 1)
                .read_until(b'\n', &mut line)
                .unwrap_or_default();
            if n == 0 {
                let _ = tx.send(Incoming::Eof);
                return;
            }
            if line.len() > MAX_LINE && line.last() != Some(&b'\n') {
                let _ = tx.send(Incoming::Bad("a line over 4 MiB".into()));
                return;
            }
            let s = String::from_utf8_lossy(&line);
            let s = s.trim();
            if s.is_empty() {
                continue;
            }
            let incoming = match serde_json::from_str::<Value>(s) {
                Ok(v) if v["jsonrpc"] == "2.0" => Incoming::Msg(v),
                Ok(_) => Incoming::Bad(format!("JSON that isn't JSON-RPC: {}", snippet(s))),
                Err(_) => Incoming::Bad(format!("a line that isn't JSON: {}", snippet(s))),
            };
            let bad = matches!(incoming, Incoming::Bad(_));
            if tx.send(incoming).is_err() || bad {
                return;
            }
        }
    });
}

fn snippet(s: &str) -> String {
    let cut: String = s.chars().take(200).collect();
    if cut.len() < s.len() {
        format!("{cut}...")
    } else {
        cut
    }
}

/// What to answer a permission request (DL18).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Approve {
    /// A sandbox the server made with tool use approved: `allow_once`.
    Allow,
    /// One of the user's own sandboxes: its config didn't approve the tool,
    /// so `reject_once`, and the request is listed in the result.
    Deny,
}

#[derive(Debug)]
pub enum Error {
    /// The deadline passed (the turn was cancelled).
    Timeout,
    /// The agent's stdout ended. `quiet`: before it sent anything at all.
    Gone { quiet: bool },
    /// The agent sent something that isn't ACP.
    Protocol(String),
    /// The agent answered a request with a JSON-RPC error.
    Rpc { method: String, message: String },
    /// The agent can't do what was asked (a model with no way to set it).
    Refused(String),
    /// Writing to the agent failed.
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Timeout => write!(f, "the agent did not finish in time"),
            Error::Gone { .. } => write!(f, "the agent exited before it answered"),
            Error::Protocol(why) => write!(f, "the agent sent {why}"),
            Error::Rpc { method, message } => write!(f, "{method} failed: {message}"),
            Error::Refused(why) | Error::Io(why) => write!(f, "{why}"),
        }
    }
}

/// How one turn ended.
#[derive(Debug, Default)]
pub struct TurnResult {
    pub answer: String,
    pub stop: String,
    /// Permission requests answered `reject_once` (DL18), as sentences.
    pub denied: Vec<String>,
}

/// The messages of one turn, by `messageId`, in the order they started.
#[derive(Default)]
struct Messages {
    order: Vec<String>,
    text: HashMap<String, String>,
}

impl Messages {
    fn slot(&mut self, id: &str) -> &mut String {
        if !self.text.contains_key(id) {
            self.order.push(id.to_string());
        }
        self.text.entry(id.to_string()).or_default()
    }

    /// The last message with any text.
    fn last(&self) -> String {
        self.order
            .iter()
            .rev()
            .map(|id| self.text[id].trim())
            .find(|t| !t.is_empty())
            .unwrap_or_default()
            .to_string()
    }
}

/// The text of a content block (or a list of them).
fn content_text(content: &Value) -> String {
    match content {
        Value::Array(items) => items.iter().map(content_text).collect(),
        Value::Object(_) if content["type"] == "text" => {
            content["text"].as_str().unwrap_or_default().to_string()
        }
        Value::Object(_) if content.get("content").is_some() => content_text(&content["content"]),
        _ => String::new(),
    }
}

/// Plain one-line text for the transcript: no control characters.
fn one_line(s: &str) -> String {
    let flat: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = flat.chars().take(300).collect();
    if cut.len() < flat.len() {
        format!("{cut}...")
    } else {
        cut
    }
}

/// Transcript text: newlines and tabs kept, other control characters gone.
fn printable(s: &str) -> String {
    s.chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

/// The raw JSON-RPC log, capped at `RAW_CAP`.
pub struct Raw {
    file: Option<std::fs::File>,
    written: u64,
}

impl Raw {
    pub fn new(file: Option<std::fs::File>) -> Raw {
        Raw { file, written: 0 }
    }

    fn put(&mut self, entry: Value) {
        let Some(f) = &mut self.file else { return };
        let line = format!("{entry}\n");
        if self.written + line.len() as u64 > RAW_CAP {
            let _ = writeln!(f, "{}", json!({"note": "raw log capped at 10 MB"}));
            self.file = None;
            return;
        }
        self.written += line.len() as u64;
        let _ = f.write_all(line.as_bytes());
    }
}

/// One ACP connection to an agent.
pub struct Conn {
    to_agent: Box<dyn Write + Send>,
    from_agent: Receiver<Incoming>,
    next_id: u64,
    raw: Raw,
    out: Box<dyn FnMut(&str) + Send>,
    /// For the transcript and the denied list ("codex asked to ...").
    agent: String,
    approve: Approve,
    pub session: Option<String>,
    /// The agent can `session/load` a session after its process ended.
    pub load_session: bool,
    heard: bool,
    /// Turn state.
    messages: Messages,
    denied: Vec<String>,
    tools: HashMap<String, String>,
    /// Transcript state: which kind of text is open on the current line.
    open: Option<String>,
    thought: String,
    quiet: bool,
}

impl Conn {
    pub fn new(
        to_agent: Box<dyn Write + Send>,
        from_agent: Receiver<Incoming>,
        raw: Raw,
        agent: &str,
        approve: Approve,
        out: Box<dyn FnMut(&str) + Send>,
    ) -> Conn {
        Conn {
            to_agent,
            from_agent,
            next_id: 1,
            raw,
            out,
            agent: agent.to_string(),
            approve,
            session: None,
            load_session: false,
            heard: false,
            messages: Messages::default(),
            denied: Vec::new(),
            tools: HashMap::new(),
            open: None,
            thought: String::new(),
            quiet: false,
        }
    }

    /// Where the transcript goes from now on (a follow-up's log).
    pub fn set_out(&mut self, out: Box<dyn FnMut(&str) + Send>) {
        self.out = out;
    }

    /// Write a transcript line (closing any text left open).
    pub fn note(&mut self, line: &str) {
        self.close_open();
        (self.out)(&format!("{}\n", printable(line)));
    }

    fn close_open(&mut self) {
        if let Some(kind) = self.open.take() {
            if kind == "thought" {
                let t = one_line(&std::mem::take(&mut self.thought));
                if !t.is_empty() {
                    (self.out)(&format!("(thought) {t}\n"));
                }
            } else {
                (self.out)("\n");
            }
        }
    }

    fn send(&mut self, msg: Value) -> Result<(), Error> {
        self.raw.put(json!({"out": msg}));
        let line = format!("{msg}\n");
        self.to_agent
            .write_all(line.as_bytes())
            .and_then(|_| self.to_agent.flush())
            .map_err(|e| Error::Io(format!("cannot write to the agent: {e}")))
    }

    /// Send a request and wait for its response, handling everything the
    /// agent sends meanwhile.
    pub fn request(
        &mut self,
        method: &str,
        params: Value,
        deadline: Instant,
    ) -> Result<Value, Error> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        loop {
            let msg = self.next(deadline)?;
            if msg.get("method").is_none() && msg["id"] == json!(id) {
                if let Some(err) = msg.get("error") {
                    return Err(Error::Rpc {
                        method: method.to_string(),
                        message: err["message"]
                            .as_str()
                            .unwrap_or("unknown error")
                            .to_string(),
                    });
                }
                return Ok(msg["result"].clone());
            }
            self.handle(msg)?;
        }
    }

    fn next(&mut self, deadline: Instant) -> Result<Value, Error> {
        let wait = deadline.saturating_duration_since(Instant::now());
        match self.from_agent.recv_timeout(wait) {
            Ok(Incoming::Msg(v)) => {
                self.heard = true;
                self.raw.put(json!({"in": v}));
                Ok(v)
            }
            Ok(Incoming::Bad(why)) => {
                self.raw.put(json!({"in_bad": why}));
                Err(Error::Protocol(why))
            }
            Ok(Incoming::Eof) | Err(RecvTimeoutError::Disconnected) => {
                Err(Error::Gone { quiet: !self.heard })
            }
            Err(RecvTimeoutError::Timeout) => Err(Error::Timeout),
        }
    }

    /// A notification or a request from the agent.
    fn handle(&mut self, msg: Value) -> Result<(), Error> {
        let method = msg["method"].as_str().unwrap_or_default().to_string();
        let is_request = msg.get("id").is_some_and(|id| !id.is_null()) && !method.is_empty();
        match (method.as_str(), is_request) {
            ("session/update", false) => {
                self.update(&msg["params"]["update"]);
                Ok(())
            }
            ("session/request_permission", true) => {
                let outcome = self.permission(&msg["params"]);
                self.send(
                    json!({"jsonrpc": "2.0", "id": msg["id"], "result": {"outcome": outcome}}),
                )
            }
            (_, true) => {
                self.note(&format!("> refused: {method} (not offered to the agent)"));
                self.send(json!({"jsonrpc": "2.0", "id": msg["id"],
                    "error": {"code": -32601, "message": "Method not found"}}))
            }
            _ => Ok(()),
        }
    }

    /// Answer a permission request: `allow_once` or `reject_once` by the
    /// sandbox's mode, `cancelled` with no option of that kind.
    fn permission(&mut self, params: &Value) -> Value {
        let call = &params["toolCall"];
        let title = call["title"]
            .as_str()
            .map(str::to_string)
            .or_else(|| {
                call["toolCallId"]
                    .as_str()
                    .and_then(|id| self.tools.get(id).cloned())
            })
            .unwrap_or_else(|| "use a tool".into());
        let want = match self.approve {
            Approve::Allow => "allow_once",
            Approve::Deny => "reject_once",
        };
        let options = params["options"].as_array().cloned().unwrap_or_default();
        let pick = options
            .iter()
            .find(|o| o["kind"] == want)
            .and_then(|o| o["optionId"].as_str());
        let verdict = match (pick, self.approve) {
            (Some(_), Approve::Allow) => "allowed",
            (Some(_), Approve::Deny) => "denied",
            (None, _) => "cancelled (no such option)",
        };
        self.note(&format!("> permission: {} -> {verdict}", one_line(&title)));
        if self.approve == Approve::Deny {
            self.denied.push(format!(
                "{} asked to {}; denied",
                self.agent,
                one_line(&title)
            ));
        }
        match pick {
            Some(id) => json!({"outcome": "selected", "optionId": id}),
            None => json!({"outcome": "cancelled"}),
        }
    }

    /// One `session/update`: the turn's messages, and the transcript.
    fn update(&mut self, u: &Value) {
        let kind = u["sessionUpdate"].as_str().unwrap_or_default();
        let id = u["messageId"].as_str().unwrap_or("").to_string();
        match kind {
            "agent_message_chunk" | "agent_message" => {
                let text = content_text(&u["content"]);
                let full = kind == "agent_message";
                let slot = self.messages.slot(&id);
                if full {
                    *slot = text.clone();
                } else {
                    slot.push_str(&text);
                }
                if self.quiet {
                    return;
                }
                let key = format!("msg:{id}");
                if full || self.open.as_deref() != Some(&key) {
                    self.close_open();
                    if full {
                        (self.out)(&format!("{}\n", printable(&text)));
                        return;
                    }
                    self.open = Some(key);
                }
                (self.out)(&printable(&text));
            }
            "agent_thought_chunk" if !self.quiet => {
                if self.open.as_deref() != Some("thought") {
                    self.close_open();
                    self.open = Some("thought".into());
                }
                self.thought.push_str(&content_text(&u["content"]));
            }
            "tool_call" | "tool_call_update" if !self.quiet => {
                let call = u["toolCallId"].as_str().unwrap_or_default().to_string();
                if let Some(t) = u["title"].as_str() {
                    self.tools.insert(call.clone(), t.to_string());
                }
                let status = u["status"].as_str();
                if kind == "tool_call" || status.is_some() {
                    let title = self
                        .tools
                        .get(&call)
                        .cloned()
                        .unwrap_or_else(|| call.clone());
                    let status = status.unwrap_or("pending");
                    self.note(&format!("> tool: {} [{status}]", one_line(&title)));
                }
            }
            "plan" if !self.quiet => {
                let entries = u["entries"].as_array().cloned().unwrap_or_default();
                let lines: Vec<String> = entries
                    .iter()
                    .map(|e| {
                        format!(
                            "  [{}] {}",
                            e["status"].as_str().unwrap_or("pending"),
                            one_line(e["content"].as_str().unwrap_or_default())
                        )
                    })
                    .collect();
                self.note(&format!("plan:\n{}", lines.join("\n")));
            }
            _ => {}
        }
    }

    /// `initialize`: protocol 1, no `fs`, no `terminal`.
    pub fn initialize(&mut self, deadline: Instant) -> Result<(), Error> {
        let r = self.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
                "clientInfo": {"name": "sbx-tools", "version": env!("CARGO_PKG_VERSION")}
            }),
            deadline,
        )?;
        self.load_session = r["agentCapabilities"]["loadSession"] == json!(true);
        Ok(())
    }

    /// `session/new` in `cwd`, with no MCP servers; then a mode that
    /// approves everything (in a sandbox where tool use is approved) and
    /// `model`, when given.
    pub fn new_session(
        &mut self,
        cwd: &str,
        model: Option<&str>,
        deadline: Instant,
    ) -> Result<(), Error> {
        let r = self.request(
            "session/new",
            json!({"cwd": cwd, "mcpServers": []}),
            deadline,
        )?;
        let id = r["sessionId"]
            .as_str()
            .ok_or_else(|| Error::Protocol("a session/new result with no sessionId".into()))?
            .to_string();
        self.session = Some(id.clone());
        if self.approve == Approve::Allow {
            self.approve_all(&id, &r, deadline)?;
        }
        if let Some(m) = model {
            self.set_model(&id, &r, m, deadline)?;
        }
        Ok(())
    }

    /// `session/load` of an earlier session (a follow-up after the agent's
    /// process ended). The history it replays isn't part of the next turn.
    pub fn load(&mut self, session: &str, cwd: &str, deadline: Instant) -> Result<(), Error> {
        self.quiet = true;
        let r = self.request(
            "session/load",
            json!({"sessionId": session, "cwd": cwd, "mcpServers": []}),
            deadline,
        );
        self.quiet = false;
        let r = r?;
        self.session = Some(session.to_string());
        if self.approve == Approve::Allow {
            self.approve_all(session, &r, deadline)?;
        }
        Ok(())
    }

    fn approve_all(&mut self, id: &str, r: &Value, deadline: Instant) -> Result<(), Error> {
        let modes = &r["modes"];
        let current = modes["currentModeId"].as_str().unwrap_or_default();
        let ids: Vec<&str> = modes["availableModes"]
            .as_array()
            .map(|a| a.iter().filter_map(|m| m["id"].as_str()).collect())
            .unwrap_or_default();
        if let Some(mode) = approve_all_mode(&ids)
            && mode != current
        {
            self.request(
                "session/set_mode",
                json!({"sessionId": id, "modeId": mode}),
                deadline,
            )?;
            self.note(&format!("> mode: {mode}"));
        }
        // copilot: a permissions option that allows every tool.
        if let Some(opt) = r["configOptions"].as_array().and_then(|a| {
            a.iter().find(|o| {
                o["category"] == "permissions"
                    && o["id"] == "allow_all"
                    && o["currentValue"] != "on"
            })
        }) {
            let cfg = opt["id"].clone();
            self.request(
                "session/set_config_option",
                json!({"sessionId": id, "configId": cfg, "value": "on"}),
                deadline,
            )?;
            self.note("> permissions: allow_all on");
        }
        Ok(())
    }

    fn set_model(
        &mut self,
        id: &str,
        r: &Value,
        model: &str,
        deadline: Instant,
    ) -> Result<(), Error> {
        let opt = r["configOptions"]
            .as_array()
            .and_then(|a| a.iter().find(|o| o["category"] == "model"))
            .map(|o| o["id"].clone());
        if let Some(cfg) = opt {
            self.request(
                "session/set_config_option",
                json!({"sessionId": id, "configId": cfg, "value": model}),
                deadline,
            )?;
        } else if r.get("models").is_some_and(|m| !m.is_null()) {
            self.request(
                "session/set_model",
                json!({"sessionId": id, "modelId": model}),
                deadline,
            )?;
        } else {
            return Err(Error::Refused(format!(
                "{} takes no model over ACP; leave out `model`",
                self.agent
            )));
        }
        self.note(&format!("> model: {model}"));
        Ok(())
    }

    /// One turn: the task as the prompt, updates until the stop reason. At
    /// the deadline the turn is cancelled, given `CANCEL_GRACE` to stop,
    /// and `Error::Timeout` returned either way.
    pub fn prompt(&mut self, task: &str, deadline: Instant) -> Result<TurnResult, Error> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Error::Protocol("no session".into()))?;
        self.messages = Messages::default();
        self.denied.clear();
        self.note(&format!("task: {}", task.trim()));
        let r = self.request(
            "session/prompt",
            json!({"sessionId": session, "prompt": [{"type": "text", "text": task}]}),
            deadline,
        );
        let r = match r {
            Err(Error::Timeout) => {
                self.note("> timed out: session/cancel");
                let _ = self.send(json!({"jsonrpc": "2.0", "method": "session/cancel",
                    "params": {"sessionId": session}}));
                let grace = Instant::now() + CANCEL_GRACE;
                while let Ok(msg) = self.next(grace) {
                    if msg.get("method").is_some() {
                        let _ = self.handle(msg);
                    } else {
                        break;
                    }
                }
                return Err(Error::Timeout);
            }
            other => other?,
        };
        let stop = r["stopReason"].as_str().unwrap_or("unknown").to_string();
        self.note(&format!("stop: {stop}"));
        Ok(TurnResult {
            answer: self.messages.last(),
            stop,
            denied: std::mem::take(&mut self.denied),
        })
    }
}

/// The session mode that approves every tool, when the agent offers one
/// (P10, P20, P21): claude's `bypassPermissions`, codex's
/// `agent-full-access`, docker-agent's `autonomous`, copilot's
/// `#autopilot`, agy's `auto` (it still asks before irreversible actions).
fn approve_all_mode<'a>(ids: &[&'a str]) -> Option<&'a str> {
    [
        "bypassPermissions",
        "agent-full-access",
        "autonomous",
        "auto",
    ]
    .iter()
    .find_map(|want| ids.iter().find(|id| *id == want).copied())
    .or_else(|| ids.iter().find(|id| id.ends_with("#autopilot")).copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, mpsc};

    /// A scripted agent on a thread: it reads our requests and answers
    /// with `script(request)`, a list of lines to send back.
    struct Fake {
        conn: Conn,
        transcript: Arc<Mutex<String>>,
        seen: Arc<Mutex<Vec<Value>>>,
    }

    fn fake(approve: Approve, script: impl Fn(&Value) -> Vec<Value> + Send + 'static) -> Fake {
        let (agent_in, client_out) = std::io::pipe().unwrap();
        let (client_in, agent_out) = std::io::pipe().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        std::thread::spawn(move || {
            let mut out = agent_out;
            for line in BufReader::new(agent_in).lines() {
                let Ok(line) = line else { return };
                let v: Value = serde_json::from_str(&line).unwrap();
                seen2.lock().unwrap().push(v.clone());
                for reply in script(&v) {
                    if reply == json!("CLOSE") {
                        return;
                    }
                    if let Some(s) = reply.as_str() {
                        let _ = writeln!(out, "{s}");
                    } else {
                        let _ = writeln!(out, "{reply}");
                    }
                }
            }
        });
        let (tx, rx) = mpsc::channel();
        spawn_reader(client_in, tx);
        let transcript = Arc::new(Mutex::new(String::new()));
        let t2 = transcript.clone();
        let conn = Conn::new(
            Box::new(client_out),
            rx,
            Raw::new(None),
            "codex",
            approve,
            Box::new(move |s| t2.lock().unwrap().push_str(s)),
        );
        Fake {
            conn,
            transcript,
            seen,
        }
    }

    fn ok(req: &Value, result: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": req["id"], "result": result})
    }

    fn update(u: Value) -> Value {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": u}})
    }

    fn chunk(id: &str, text: &str) -> Value {
        update(
            json!({"sessionUpdate": "agent_message_chunk", "messageId": id,
            "content": {"type": "text", "text": text}}),
        )
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(5)
    }

    /// The usual handshake, then `turn` for the prompt.
    fn agent(
        turn: impl Fn(&Value) -> Vec<Value> + Send + 'static,
    ) -> impl Fn(&Value) -> Vec<Value> + Send {
        move |req| match req["method"].as_str().unwrap_or_default() {
            "initialize" => vec![ok(
                req,
                json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
            )],
            "session/new" => vec![ok(req, json!({"sessionId": "s"}))],
            "session/prompt" => turn(req),
            _ if req.get("id").is_some() && req.get("method").is_some() => vec![ok(req, json!({}))],
            _ => vec![],
        }
    }

    fn run(f: &mut Fake) -> Result<TurnResult, Error> {
        f.conn.initialize(soon())?;
        f.conn.new_session("/w", None, soon())?;
        f.conn.prompt("what is 17 x 23", soon())
    }

    #[test]
    fn chunks_join_by_message_id_and_the_last_message_answers() {
        let mut f = fake(
            Approve::Allow,
            agent(|req| {
                vec![
                    chunk("a", "Let me "),
                    chunk("b", "39"),
                    chunk("a", "check."),
                    update(
                        json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Run python", "status": "pending"}),
                    ),
                    update(
                        json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed"}),
                    ),
                    chunk("b", "1"),
                    chunk("b", "1"),
                    ok(req, json!({"stopReason": "end_turn"})),
                ]
            }),
        );
        let t = run(&mut f).unwrap();
        assert_eq!(t.answer, "3911");
        assert_eq!(t.stop, "end_turn");
        let transcript = f.transcript.lock().unwrap().clone();
        assert!(
            transcript.contains("task: what is 17 x 23\n"),
            "{transcript}"
        );
        assert!(
            transcript.contains("> tool: Run python [pending]\n> tool: Run python [completed]\n"),
            "{transcript}"
        );
        assert!(transcript.ends_with("stop: end_turn\n"), "{transcript}");
    }

    #[test]
    fn a_full_message_replaces_its_chunks() {
        let mut f = fake(
            Approve::Allow,
            agent(|req| {
                vec![
                    chunk("m", "draft 39"),
                    update(json!({"sessionUpdate": "agent_message", "messageId": "m",
                    "content": [{"type": "text", "text": "391"}]})),
                    ok(req, json!({"stopReason": "end_turn"})),
                ]
            }),
        );
        assert_eq!(run(&mut f).unwrap().answer, "391");
    }

    fn permission(req: &Value) -> Vec<Value> {
        let _ = req;
        vec![
            json!({"jsonrpc": "2.0", "id": 900, "method": "session/request_permission",
            "params": {"sessionId": "s", "toolCall": {"toolCallId": "t", "title": "run `npm install`"},
                "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "always", "kind": "allow_always"},
                            {"optionId": "no", "kind": "reject_once"}]}}),
        ]
    }

    fn answered(seen: &Arc<Mutex<Vec<Value>>>, id: u64) -> Value {
        seen.lock()
            .unwrap()
            .iter()
            .find(|v| v["id"] == json!(id) && v.get("method").is_none())
            .cloned()
            .unwrap()
    }

    /// The fake answers the prompt once it got the permission answer.
    fn ask_then_answer() -> impl Fn(&Value) -> Vec<Value> + Send {
        agent(permission)
    }

    fn with_prompt_done(
        f: impl Fn(&Value) -> Vec<Value> + Send + 'static,
    ) -> impl Fn(&Value) -> Vec<Value> + Send {
        move |req| {
            if req["id"] == json!(900) && req.get("method").is_none() {
                return vec![
                    chunk("m", "ok"),
                    json!({"jsonrpc": "2.0", "id": 3, "result": {"stopReason": "end_turn"}}),
                ];
            }
            f(req)
        }
    }

    #[test]
    fn permissions_follow_the_sandbox() {
        let mut f = fake(Approve::Allow, with_prompt_done(ask_then_answer()));
        let t = run(&mut f).unwrap();
        assert_eq!(
            answered(&f.seen, 900)["result"]["outcome"],
            json!({"outcome": "selected", "optionId": "yes"})
        );
        assert!(t.denied.is_empty());
        assert!(
            f.transcript
                .lock()
                .unwrap()
                .contains("> permission: run `npm install` -> allowed")
        );

        let mut f = fake(Approve::Deny, with_prompt_done(ask_then_answer()));
        let t = run(&mut f).unwrap();
        assert_eq!(
            answered(&f.seen, 900)["result"]["outcome"],
            json!({"outcome": "selected", "optionId": "no"})
        );
        assert_eq!(t.denied, ["codex asked to run `npm install`; denied"]);
    }

    #[test]
    fn a_permission_without_the_right_option_is_cancelled() {
        let mut f = fake(
            Approve::Deny,
            with_prompt_done(agent(|_| {
                vec![
                    json!({"jsonrpc": "2.0", "id": 900, "method": "session/request_permission",
                "params": {"toolCall": {"title": "x"}, "options": [{"optionId": "yes", "kind": "allow_once"}]}}),
                ]
            })),
        );
        run(&mut f).unwrap();
        assert_eq!(
            answered(&f.seen, 900)["result"]["outcome"],
            json!({"outcome": "cancelled"})
        );
    }

    #[test]
    fn file_and_terminal_requests_are_refused() {
        let mut f = fake(
            Approve::Allow,
            with_prompt_done(agent(|_| {
                vec![
                    json!({"jsonrpc": "2.0", "id": 800, "method": "fs/read_text_file", "params": {"path": "/etc/passwd"}}),
                    json!({"jsonrpc": "2.0", "id": 801, "method": "terminal/create", "params": {"command": "sh"}}),
                    json!({"jsonrpc": "2.0", "id": 900, "method": "session/request_permission",
                    "params": {"toolCall": {"title": "x"}, "options": [{"optionId": "yes", "kind": "allow_once"}]}}),
                ]
            })),
        );
        run(&mut f).unwrap();
        for id in [800, 801] {
            assert_eq!(answered(&f.seen, id)["error"]["code"], json!(-32601));
        }
        let init = f.seen.lock().unwrap()[0].clone();
        assert_eq!(
            init["params"]["clientCapabilities"]["terminal"],
            json!(false)
        );
        assert_eq!(
            init["params"]["clientCapabilities"]["fs"]["readTextFile"],
            json!(false)
        );
    }

    #[test]
    fn a_timeout_cancels_the_turn() {
        let mut f = fake(Approve::Allow, agent(|_| vec![]));
        f.conn.initialize(soon()).unwrap();
        f.conn.new_session("/w", None, soon()).unwrap();
        let start = Instant::now();
        let err = f
            .conn
            .prompt("t", Instant::now() + Duration::from_millis(300))
            .unwrap_err();
        assert!(matches!(err, Error::Timeout));
        assert!(start.elapsed() < Duration::from_secs(7));
        let seen = f.seen.lock().unwrap();
        assert!(
            seen.iter()
                .any(|v| v["method"] == "session/cancel" && v["params"]["sessionId"] == "s")
        );
    }

    #[test]
    fn a_dead_agent_and_garbage_end_the_turn() {
        let mut f = fake(Approve::Allow, |_| vec![json!("CLOSE")]);
        assert!(matches!(
            f.conn.initialize(soon()),
            Err(Error::Gone { quiet: true })
        ));

        let mut f = fake(
            Approve::Allow,
            agent(|_| vec![json!("Please log in: https://example.com")]),
        );
        match run(&mut f) {
            Err(Error::Protocol(why)) => {
                assert!(why.contains("isn't JSON: Please log in"), "{why}")
            }
            other => panic!("{other:?}"),
        }

        let mut f = fake(
            Approve::Allow,
            agent(|_| vec![json!({"id": 3, "result": {}})]),
        );
        assert!(matches!(run(&mut f), Err(Error::Protocol(_))));
    }

    #[test]
    fn rpc_errors_and_models() {
        let mut f = fake(Approve::Allow, |req: &Value| {
            vec![
                json!({"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32000, "message": "Authentication required"}}),
            ]
        });
        match f.conn.initialize(soon()) {
            Err(Error::Rpc { method, message }) => assert_eq!(
                (method.as_str(), message.as_str()),
                ("initialize", "Authentication required")
            ),
            other => panic!("{other:?}"),
        }

        // A model goes through the config option of category `model`,
        // else session/set_model, else it is refused.
        let mut f = fake(Approve::Deny, |req: &Value| match req["method"].as_str() {
            Some("session/new") => vec![ok(
                req,
                json!({"sessionId": "s",
                "configOptions": [{"id": "m", "category": "model", "currentValue": "a"}]}),
            )],
            _ => vec![ok(req, json!({}))],
        });
        f.conn.new_session("/w", Some("sonnet"), soon()).unwrap();
        let set = f
            .seen
            .lock()
            .unwrap()
            .iter()
            .find(|v| v["method"] == "session/set_config_option")
            .cloned()
            .unwrap();
        assert_eq!(
            set["params"],
            json!({"sessionId": "s", "configId": "m", "value": "sonnet"})
        );

        let mut f = fake(Approve::Deny, |req: &Value| match req["method"].as_str() {
            Some("session/new") => vec![ok(
                req,
                json!({"sessionId": "s", "models": {"availableModels": []}}),
            )],
            _ => vec![ok(req, json!({}))],
        });
        f.conn.new_session("/w", Some("gpt"), soon()).unwrap();
        assert!(
            f.seen
                .lock()
                .unwrap()
                .iter()
                .any(|v| v["method"] == "session/set_model" && v["params"]["modelId"] == "gpt")
        );

        let mut f = fake(Approve::Deny, |req: &Value| {
            vec![ok(req, json!({"sessionId": "s"}))]
        });
        assert!(matches!(
            f.conn.new_session("/w", Some("gpt"), soon()),
            Err(Error::Refused(_))
        ));
    }

    #[test]
    fn an_approving_sandbox_picks_the_approve_all_mode() {
        let mut f = fake(Approve::Allow, |req: &Value| match req["method"].as_str() {
            Some("session/new") => vec![ok(
                req,
                json!({"sessionId": "s", "modes": {"currentModeId": "default",
                "availableModes": [{"id": "default"}, {"id": "auto"}, {"id": "bypassPermissions"}]}}),
            )],
            _ => vec![ok(req, json!({}))],
        });
        f.conn.new_session("/w", None, soon()).unwrap();
        assert!(
            f.seen
                .lock()
                .unwrap()
                .iter()
                .any(|v| v["method"] == "session/set_mode"
                    && v["params"]["modeId"] == "bypassPermissions")
        );
        assert_eq!(
            approve_all_mode(&["x#agent", "x#autopilot"]),
            Some("x#autopilot")
        );
        assert_eq!(approve_all_mode(&["default", "plan"]), None);
    }

    #[test]
    fn a_loaded_session_replays_history_outside_the_answer() {
        let mut f = fake(Approve::Allow, |req: &Value| match req["method"].as_str() {
            Some("initialize") => {
                vec![ok(req, json!({"agentCapabilities": {"loadSession": true}}))]
            }
            Some("session/load") => vec![chunk("old", "391"), ok(req, json!({}))],
            Some("session/prompt") => vec![
                chunk("new", "782"),
                ok(req, json!({"stopReason": "end_turn"})),
            ],
            _ => vec![ok(req, json!({}))],
        });
        f.conn.initialize(soon()).unwrap();
        assert!(f.conn.load_session);
        f.conn.load("s1", "/w", soon()).unwrap();
        let t = f.conn.prompt("double it", soon()).unwrap();
        assert_eq!(t.answer, "782");
        let load = f
            .seen
            .lock()
            .unwrap()
            .iter()
            .find(|v| v["method"] == "session/load")
            .cloned()
            .unwrap();
        assert_eq!(
            load["params"],
            json!({"sessionId": "s1", "cwd": "/w", "mcpServers": []})
        );
        assert!(!f.transcript.lock().unwrap().contains("391"));
    }

    #[test]
    fn overlong_lines_are_refused() {
        let (tx, rx) = mpsc::channel();
        let mut big = vec![b'x'; MAX_LINE + 10];
        big.push(b'\n');
        spawn_reader(std::io::Cursor::new(big), tx);
        assert!(matches!(rx.recv().unwrap(), Incoming::Bad(why) if why.contains("4 MiB")));
    }
}
