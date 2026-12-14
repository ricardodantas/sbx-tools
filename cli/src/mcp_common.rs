//! The stdio JSON-RPC loop shared by the host-side MCP servers
//! (`sbx-tools mcp` and `sbx-tools op-mcp`). Hand-written on purpose: the
//! servers need initialize, tools/list and tools/call, nothing more.

use anyhow::Result;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub trait Handler: Send + Sync + 'static {
    /// Text for the `instructions` field of the initialize reply.
    fn instructions(&self) -> &str;
    /// The `tools` array for tools/list.
    fn tools(&self) -> Value;
    /// Run one tools/call and return its result object.
    fn call_tool(self: &Arc<Self>, params: &Value) -> Value;
    /// Tools that wait: they run on their own thread so other requests are
    /// answered meanwhile. Every other call runs in order.
    fn runs_in_background(&self, _tool: &str) -> bool {
        false
    }
}

/// Serve MCP over stdin/stdout until stdin closes.
pub fn serve<H: Handler>(handler: Arc<H>) -> Result<()> {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let stdin = std::io::stdin();
    let mut workers = Vec::new();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            send(
                &out,
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}}),
            );
            continue;
        };
        let Some(id) = msg.get("id").cloned() else {
            continue;
        }; // a notification
        let method = msg["method"].as_str().unwrap_or_default().to_string();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        if method == "tools/call" {
            let tool = params["name"].as_str().unwrap_or_default();
            if handler.runs_in_background(tool) {
                let (handler, out) = (handler.clone(), out.clone());
                workers.push(std::thread::spawn(move || {
                    let reply = handler.call_tool(&params);
                    send(&out, json!({"jsonrpc":"2.0","id":id,"result":reply}));
                }));
            } else {
                let reply = handler.call_tool(&params);
                send(&out, json!({"jsonrpc":"2.0","id":id,"result":reply}));
            }
            continue;
        }
        let reply = match method.as_str() {
            "initialize" => Ok(initialize(&params, handler.instructions())),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": handler.tools()})),
            _ => Err((-32601, format!("unknown method {method}"))),
        };
        send(
            &out,
            match reply {
                Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                Err((code, message)) => {
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
                }
            },
        );
    }
    for w in workers {
        let _ = w.join();
    }
    Ok(())
}

fn send(out: &Mutex<std::io::Stdout>, msg: Value) {
    let mut o = out.lock().unwrap();
    let _ = writeln!(o, "{msg}");
    let _ = o.flush();
}

pub fn initialize(params: &Value, instructions: &str) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or_default();
    let version = if PROTOCOL_VERSIONS.contains(&asked) {
        asked
    } else {
        PROTOCOL_VERSIONS[0]
    };
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": "sbx-tools", "version": env!("CARGO_PKG_VERSION")},
        "instructions": instructions
    })
}

/// A tools/call result holding one text block.
pub fn text(t: impl Into<String>, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": t.into()}], "isError": is_error})
}

/// `$XDG_CACHE_HOME/sbx-tools`, else `~/.cache/sbx-tools`.
pub fn cache_dir() -> Result<std::path::PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME") {
        Some(d) if !d.is_empty() => std::path::PathBuf::from(d),
        _ => crate::stage::home()?.join(".cache"),
    };
    Ok(base.join("sbx-tools"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiates_protocol_version() {
        let v = initialize(&json!({"protocolVersion": "2025-03-26"}), "x");
        assert_eq!(v["protocolVersion"], "2025-03-26");
        let v = initialize(&json!({"protocolVersion": "1999-01-01"}), "x");
        assert_eq!(v["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }
}
