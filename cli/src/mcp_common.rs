//! The stdio JSON-RPC loop of the host-side MCP server (`sbx-tools mcp`),
//! kept apart from its tools. Hand-written on purpose: the server needs
//! initialize, tools/list and tools/call, nothing more.

use anyhow::Result;
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// Longest JSON-RPC line read, in bytes. A longer one is skipped and
/// answered with an error, so a caller can't grow the server without limit.
pub const MAX_LINE: usize = 4 << 20;
/// Most background tools/calls at once; one more gets a busy error.
pub const MAX_BACKGROUND: usize = 16;

/// A tools/call result now, or a wait that produces it.
pub enum Reply {
    Now(Value),
    /// Runs on its own thread (counted with the background calls); the
    /// call's start already happened in order with the other requests.
    Later(Box<dyn FnOnce() -> Value + Send>),
}

pub trait Handler: Send + Sync + 'static {
    /// Text for the `instructions` field of the initialize reply.
    fn instructions(&self) -> &str;
    /// The `tools` array for tools/list.
    fn tools(&self) -> Value;
    /// Run one tools/call and return its result object.
    fn call_tool(self: &Arc<Self>, params: &Value) -> Value;
    /// Start one tools/call in order with the other requests, and wait for
    /// its result off the main loop when that takes a while (`delegate`:
    /// start the run here, so a `delegation_result` right after it finds
    /// the run, then wait for the answer on a thread).
    fn call_tool_staged(self: &Arc<Self>, params: &Value) -> Reply {
        Reply::Now(self.call_tool(params))
    }
    /// Tools that wait: they run on their own thread so other requests are
    /// answered meanwhile (at most `MAX_BACKGROUND` at once). Every other
    /// call runs in order.
    fn runs_in_background(&self, _tool: &str) -> bool {
        false
    }
}

/// One background call in flight; dropping it frees the slot, also when
/// the thread could not be started or the handler panicked.
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

/// Serve MCP over stdin/stdout until stdin closes.
pub fn serve<H: Handler>(handler: Arc<H>) -> Result<()> {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let busy = Arc::new(AtomicUsize::new(0));
    let mut workers: Vec<std::thread::JoinHandle<()>> = Vec::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match read_line(&mut input, &mut buf, MAX_LINE)? {
            Line::End => break,
            Line::TooLong => {
                send(&out, error(Value::Null, -32600, "request too large"));
                continue;
            }
            Line::Read => {}
        }
        let Ok(line) = std::str::from_utf8(&buf) else {
            send(
                &out,
                error(Value::Null, -32700, "parse error: invalid UTF-8"),
            );
            continue;
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            send(&out, error(Value::Null, -32700, "parse error"));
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
                // Finished threads: dropping a handle frees what is left of them.
                workers.retain(|w| !w.is_finished());
                if busy.fetch_add(1, Ordering::SeqCst) >= MAX_BACKGROUND {
                    busy.fetch_sub(1, Ordering::SeqCst);
                    send(
                        &out,
                        error(
                            id,
                            -32000,
                            "server busy: too many calls are waiting; try again shortly",
                        ),
                    );
                    continue;
                }
                let slot = Slot(busy.clone());
                let (handler, worker_out, reply_id) = (handler.clone(), out.clone(), id.clone());
                let spawned = std::thread::Builder::new().spawn(move || {
                    let _slot = slot;
                    let reply = handler.call_tool(&params);
                    send(
                        &worker_out,
                        json!({"jsonrpc":"2.0","id":reply_id,"result":reply}),
                    );
                });
                match spawned {
                    Ok(w) => workers.push(w),
                    Err(e) => send(
                        &out,
                        error(id, -32000, &format!("cannot start a thread: {e}")),
                    ),
                }
            } else {
                match handler.call_tool_staged(&params) {
                    Reply::Now(reply) => {
                        send(&out, json!({"jsonrpc":"2.0","id":id,"result":reply}));
                    }
                    Reply::Later(wait) => {
                        workers.retain(|w| !w.is_finished());
                        // Over the limit, wait here rather than drop the
                        // started call's answer.
                        if busy.fetch_add(1, Ordering::SeqCst) >= MAX_BACKGROUND {
                            busy.fetch_sub(1, Ordering::SeqCst);
                            send(&out, json!({"jsonrpc":"2.0","id":id,"result":wait()}));
                            continue;
                        }
                        let slot = Slot(busy.clone());
                        let (worker_out, reply_id) = (out.clone(), id.clone());
                        let spawned = std::thread::Builder::new().spawn(move || {
                            let _slot = slot;
                            send(
                                &worker_out,
                                json!({"jsonrpc":"2.0","id":reply_id,"result":wait()}),
                            );
                        });
                        match spawned {
                            Ok(w) => workers.push(w),
                            Err(e) => send(
                                &out,
                                error(id, -32000, &format!("cannot start a thread: {e}")),
                            ),
                        }
                    }
                }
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
                Err((code, message)) => error(id, code, &message),
            },
        );
    }
    for w in workers {
        let _ = w.join();
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Line {
    /// A line (or the last bytes before end of input) is in the buffer.
    Read,
    /// The line was longer than the limit; it was skipped.
    TooLong,
    /// End of input.
    End,
}

/// Read one line into `buf`, keeping at most `max` bytes before the newline.
fn read_line(r: &mut impl BufRead, buf: &mut Vec<u8>, max: usize) -> std::io::Result<Line> {
    let n = r.by_ref().take(max as u64 + 1).read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(Line::End);
    }
    if buf.len() > max && buf.last() != Some(&b'\n') {
        r.skip_until(b'\n')?;
        return Ok(Line::TooLong);
    }
    Ok(Line::Read)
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

    fn lines(input: &[u8], max: usize) -> Vec<(Line, Vec<u8>)> {
        let mut r = std::io::Cursor::new(input.to_vec());
        let mut got = Vec::new();
        loop {
            let mut buf = Vec::new();
            let l = read_line(&mut r, &mut buf, max).unwrap();
            if l == Line::End {
                return got;
            }
            got.push((l, buf));
        }
    }

    #[test]
    fn skips_a_line_over_the_limit_and_reads_the_next() {
        let got = lines(b"0123456789abc\n{}\n", 8);
        assert_eq!(got[0].0, Line::TooLong);
        assert_eq!(got[1], (Line::Read, b"{}\n".to_vec()));
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn a_line_of_exactly_the_limit_is_read() {
        let got = lines(b"12345678\nlast", 8);
        assert_eq!(got[0], (Line::Read, b"12345678\n".to_vec()));
        assert_eq!(got[1], (Line::Read, b"last".to_vec()));
    }
}
