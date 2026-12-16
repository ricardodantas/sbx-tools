//! The terminal relay (docs/delegation-plan.md, DL6, DL9, DL14, DL15).
//!
//! `sbx-tools run` runs `sbx run --name NAME` on a pseudo-terminal it owns
//! instead of `exec`ing it: the user's keys and the agent's screen pass
//! through unchanged, and a socket on the host lets the delegation server
//! hand the relay a message to type into that chat. The relay types only
//! printable text, as a bracketed paste, when the user and the agent are
//! both quiet, and only while its `sbx run` child is alive. Nothing in the
//! sandbox can reach the socket: it lives in the host cache folder, which
//! `sbx-tools run` never mounts.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The longest message the relay types (DL14).
pub const MAX_TEXT: usize = 32 * 1024;
/// Asks waiting per chat, besides the one being answered (DL9).
const QUEUE: usize = 3;
/// No key from the user for this long (DL9).
const QUIET_KEYS: Duration = Duration::from_secs(3);
/// No screen output for this long: five times the longest gap measured
/// while an agent works (P7).
const QUIET_SCREEN: Duration = Duration::from_secs(2);
/// A paste the prompt box doesn't redraw within this long went into
/// something else (a menu): Enter is left to the user (P6).
const ECHO_WAIT: Duration = Duration::from_millis(1500);
/// Enter goes this long after the paste's echo starts.
const ENTER_AFTER_ECHO: Duration = Duration::from_millis(300);
/// The longest socket path the platforms take (`sun_path` is 104 bytes on
/// macOS, 108 on Linux, with the closing NUL).
const MAX_SOCKET_PATH: usize = 100;
/// How long a connection may take to send its one line.
const READ_LINE: Duration = Duration::from_secs(5);

/// `SBX_TOOLS_CHAT_TEST=1` runs the relay with the caller's pipes instead
/// of a terminal (for the shell tests).
const TEST_ENV: &str = "SBX_TOOLS_CHAT_TEST";

// ---------------------------------------------------------------------------
// What the relay types (DL14)

/// Only printable text: C0 and C1 control characters and DEL go (newline
/// and tab stay), so no escape sequence (and so no early end of the
/// bracketed paste) survives; at most `MAX_TEXT` bytes.
pub fn sanitize(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_TEXT));
    for c in text.chars() {
        if c != '\n' && c != '\t' && c.is_control() {
            continue;
        }
        if out.len() + c.len_utf8() > MAX_TEXT {
            break;
        }
        out.push(c);
    }
    out
}

/// The bytes of one message: a bracketed paste of the sanitised text. Enter
/// is sent apart, once the paste is echoed.
pub fn paste(text: &str) -> Vec<u8> {
    let mut b = b"\x1b[200~".to_vec();
    b.extend_from_slice(sanitize(text).as_bytes());
    b.extend_from_slice(b"\x1b[201~");
    b
}

// ---------------------------------------------------------------------------
// When the relay may type (DL9, P6, P7)

/// Where the key parser is inside an escape sequence the user's terminal
/// sent (arrow keys, focus and mouse reports): those are not text.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Esc {
    None,
    Start,
    Csi,
    Ss3,
    Osc,
    /// ESC inside an OSC: the start of its `ESC \` end.
    OscEnd,
}

/// The user's and the agent's activity, with the clock passed in.
#[derive(Debug)]
pub struct Tracker {
    /// The user pressed Enter in this terminal once: the agent's first-run
    /// screens are behind them (P6).
    armed: bool,
    last_key: Option<Instant>,
    /// Characters typed since the last Enter (backspace takes one back).
    pending: usize,
    last_output: Instant,
    esc: Esc,
}

impl Tracker {
    pub fn new(now: Instant) -> Self {
        Tracker {
            armed: false,
            last_key: None,
            pending: 0,
            last_output: now,
            esc: Esc::None,
        }
    }

    /// Bytes the user typed.
    pub fn key(&mut self, bytes: &[u8], now: Instant) {
        self.last_key = Some(now);
        for &b in bytes {
            self.esc = match (self.esc, b) {
                (Esc::None, 0x1b) => Esc::Start,
                (Esc::None, b'\r' | b'\n') => {
                    self.armed = true;
                    self.pending = 0;
                    Esc::None
                }
                // Ctrl-C and Ctrl-U clear the prompt in these TUIs.
                (Esc::None, 0x03 | 0x15) => {
                    self.pending = 0;
                    Esc::None
                }
                (Esc::None, 0x7f | 0x08) => {
                    self.pending = self.pending.saturating_sub(1);
                    Esc::None
                }
                (Esc::None, b) if b < 0x20 => Esc::None,
                (Esc::None, b) => {
                    // Count characters, not UTF-8 continuation bytes.
                    if b & 0xc0 != 0x80 {
                        self.pending += 1;
                    }
                    Esc::None
                }
                (Esc::Start, b'[') => Esc::Csi,
                (Esc::Start, b'O') => Esc::Ss3,
                (Esc::Start, b']') => Esc::Osc,
                (Esc::Start, _) => Esc::None,
                (Esc::Csi, 0x40..=0x7e) => Esc::None,
                (Esc::Csi, _) => Esc::Csi,
                (Esc::Ss3, _) => Esc::None,
                (Esc::Osc, 0x07) => Esc::None,
                (Esc::Osc, 0x1b) => Esc::OscEnd,
                (Esc::Osc, _) => Esc::Osc,
                (Esc::OscEnd, _) => Esc::None,
            };
        }
    }

    /// The agent wrote to the screen.
    pub fn output(&mut self, now: Instant) {
        self.last_output = now;
    }

    /// The relay may type now.
    pub fn idle(&self, now: Instant) -> bool {
        self.armed
            && self.pending == 0
            && self
                .last_key
                .is_none_or(|k| now.saturating_duration_since(k) >= QUIET_KEYS)
            && now.saturating_duration_since(self.last_output) >= QUIET_SCREEN
    }
}

/// What the relay tells the delegation server about an ask, one JSON line
/// each: `{"status": "queued"}`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    /// Waiting for its turn and for the chat to be quiet.
    Queued,
    /// Typed and sent with Enter.
    Delivered,
    /// Typed, but the paste wasn't echoed (a menu took it) or the user
    /// typed meanwhile, so Enter is left to the user.
    Typed,
    /// The queue is full.
    Busy,
    /// The chat ended.
    Gone,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Queued => "queued",
            Status::Delivered => "delivered",
            Status::Typed => "typed",
            Status::Busy => "busy",
            Status::Gone => "gone",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        [
            Status::Queued,
            Status::Delivered,
            Status::Typed,
            Status::Busy,
            Status::Gone,
        ]
        .into_iter()
        .find(|st| st.word() == s)
    }
}

/// Something the relay's loop does.
#[derive(Debug, PartialEq)]
pub enum Action {
    /// Bytes for the agent's terminal.
    Type(Vec<u8>),
    /// A status for connection `key`.
    Tell(u64, Status),
}

/// The asks of one chat: a queue, the one being pasted and the one being
/// answered. One at a time (DL9): the next is typed after the delegation
/// server closes the previous one's connection (answered or timed out).
#[derive(Debug)]
pub struct Relay {
    pub tracker: Tracker,
    queue: VecDeque<(u64, String)>,
    /// (connection, pasted at, first echo).
    pasting: Option<(u64, Instant, Option<Instant>)>,
    current: Option<u64>,
    gone: bool,
}

impl Relay {
    pub fn new(now: Instant) -> Self {
        Relay {
            tracker: Tracker::new(now),
            queue: VecDeque::new(),
            pasting: None,
            current: None,
            gone: false,
        }
    }

    /// A new ask: queued, or refused.
    pub fn offer(&mut self, key: u64, text: String) -> Status {
        if self.gone {
            return Status::Gone;
        }
        if self.queue.len() >= QUEUE {
            return Status::Busy;
        }
        self.queue.push_back((key, text));
        Status::Queued
    }

    /// The delegation server closed connection `key`.
    pub fn closed(&mut self, key: u64) {
        self.queue.retain(|(k, _)| *k != key);
        if self.current == Some(key) {
            self.current = None;
        }
        if self.pasting.is_some_and(|(k, _, _)| k == key) {
            // The text is in the prompt already; the next ask waits for
            // the user.
            self.pasting = None;
        }
    }

    pub fn output(&mut self, now: Instant) {
        self.tracker.output(now);
        if let Some((_, _, echo @ None)) = &mut self.pasting {
            *echo = Some(now);
        }
    }

    /// What to do now.
    pub fn tick(&mut self, now: Instant) -> Vec<Action> {
        let mut out = Vec::new();
        if self.gone {
            return out;
        }
        if let Some((key, at, echo)) = self.pasting {
            let user_typed = self.tracker.last_key.is_some_and(|k| k > at);
            let status = match echo {
                _ if user_typed => Some(Status::Typed),
                Some(e) if now.saturating_duration_since(e) >= ENTER_AFTER_ECHO => {
                    out.push(Action::Type(b"\r".to_vec()));
                    Some(Status::Delivered)
                }
                None if now.saturating_duration_since(at) >= ECHO_WAIT => Some(Status::Typed),
                _ => None,
            };
            if let Some(s) = status {
                out.push(Action::Tell(key, s));
                self.pasting = None;
                self.current = Some(key);
            }
            return out;
        }
        if self.current.is_none()
            && !self.queue.is_empty()
            && self.tracker.idle(now)
            && let Some((key, text)) = self.queue.pop_front()
        {
            out.push(Action::Type(paste(&text)));
            self.pasting = Some((key, now, None));
        }
        out
    }

    /// The chat ended: every open ask hears so.
    pub fn gone(&mut self) -> Vec<Action> {
        self.gone = true;
        let mut keys: Vec<u64> = self.queue.drain(..).map(|(k, _)| k).collect();
        keys.extend(self.pasting.take().map(|(k, _, _)| k));
        keys.extend(self.current.take());
        keys.into_iter()
            .map(|k| Action::Tell(k, Status::Gone))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// The registry and the socket (DL15)

/// `~/.cache/sbx-tools/chats`, made `0700`.
pub fn chats_dir() -> Result<PathBuf> {
    let dir = crate::mcp_common::cache_dir()?.join("chats");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .with_context(|| format!("cannot create {}", dir.display()))?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

fn fits(socket: &Path) -> bool {
    socket.as_os_str().len() <= MAX_SOCKET_PATH
}

/// The socket's file name in the short folder: a hash of the chats folder
/// and the sandbox, so two cache folders never share one.
fn hashed_name(dir: &Path, sandbox: &str) -> String {
    use std::os::unix::ffi::OsStrExt;
    // FNV-1a: stable, no dependency.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in dir
        .as_os_str()
        .as_bytes()
        .iter()
        .chain(b"/")
        .chain(sandbox.as_bytes())
    {
        h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}.sock")
}

/// Where sockets go when the chats folder's path is too long for one
/// (macOS's `$TMPDIR`, a deep `XDG_CACHE_HOME`): `/tmp/sbx-tools-<uid>`,
/// made `0700`, and used only when it is this user's own folder.
fn short_dir() -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::geteuid() };
    let dir = PathBuf::from(format!("/tmp/sbx-tools-{uid}"));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&dir);
    let meta =
        std::fs::symlink_metadata(&dir).with_context(|| format!("cannot use {}", dir.display()))?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        bail!("{} is not a private folder of this user", dir.display());
    }
    Ok(dir)
}

/// The socket for `sandbox`: `<sandbox>.sock` in the chats folder, or in
/// `short_dir` when that path is too long for a socket.
fn socket_path(dir: &Path, sandbox: &str) -> Result<PathBuf> {
    let plain = dir.join(format!("{sandbox}.sock"));
    if fits(&plain) {
        return Ok(plain);
    }
    let short = short_dir()?.join(hashed_name(dir, sandbox));
    if !fits(&short) {
        bail!("{} is too long a path for a socket", short.display());
    }
    Ok(short)
}

/// An open chat, from its registry file.
#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub sandbox: String,
    pub agent: String,
    /// The sandbox's primary workspace on the host.
    pub workspace: Option<String>,
    /// How messages reach it: `relay`, or a live path (`claude`, `codex`,
    /// `opencode`: `sbx-tools run --live`, DL22) with the relay behind it.
    pub path: String,
    /// The agent session a live path delivers to, when it needs one known
    /// at start (claude's background session).
    pub session: Option<String>,
    /// Its agent has its own delegation server, so it can call
    /// `answer_delegation` (no `--no-delegate`).
    pub answers: bool,
    pub pid: u32,
    pub socket: PathBuf,
}

fn alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn read_chat(path: &Path) -> Option<Chat> {
    let v: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(Chat {
        sandbox: v["sandbox"].as_str()?.to_string(),
        agent: v["agent"].as_str()?.to_string(),
        workspace: v["workspace"].as_str().map(str::to_string),
        path: v["path"].as_str().unwrap_or("relay").to_string(),
        session: v["session"].as_str().map(str::to_string),
        answers: v["answers"].as_bool().unwrap_or(false),
        pid: u32::try_from(v["pid"].as_u64()?).ok()?,
        socket: PathBuf::from(v["socket"].as_str()?),
    })
}

/// Every open chat.
pub fn chats() -> Vec<Chat> {
    let Ok(dir) = crate::mcp_common::cache_dir().map(|d| d.join("chats")) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<Chat> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| read_chat(&e.path()))
        .filter(|c| alive(c.pid))
        .collect();
    out.sort_by(|a, b| a.sandbox.cmp(&b.sandbox));
    out
}

/// The uid of the process at the other end of `s`.
fn peer_uid(s: &UnixStream) -> Option<u32> {
    let fd = s.as_raw_fd();
    #[cfg(target_os = "linux")]
    {
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast(),
                &mut len,
            )
        };
        (rc == 0).then_some(cred.uid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let (mut uid, mut gid) = (0, 0);
        let rc = unsafe { libc::getpeereid(fd, &mut uid, &mut gid) };
        (rc == 0).then_some(uid)
    }
}

/// An ask a connection brought.
struct Incoming {
    id: String,
    text: String,
    stream: UnixStream,
}

/// An ask id: what the delegation server makes (DL13), so it can't hold
/// anything that needs quoting.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn tell(stream: &mut UnixStream, status: Status) {
    let _ = writeln!(stream, "{}", json!({"status": status.word()}));
}

/// Accept connections from this user only, each with one JSON line
/// `{"id", "text"}`.
fn accept_loop(listener: UnixListener, tx: mpsc::Sender<Incoming>) {
    let me = unsafe { libc::geteuid() };
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        if peer_uid(&stream) != Some(me) {
            continue; // dropped: closed without a word
        }
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(READ_LINE));
            let mut line = String::new();
            let read = stream
                .try_clone()
                .map(|s| BufReader::new(s.take(MAX_TEXT as u64 * 6 + 1024)).read_line(&mut line));
            let ask = matches!(read, Ok(Ok(n)) if n > 0)
                .then(|| serde_json::from_str::<Value>(&line).ok())
                .flatten()
                .and_then(|v| {
                    let id = v["id"].as_str().filter(|i| valid_id(i))?.to_string();
                    let text = v["text"].as_str()?.to_string();
                    Some((id, text))
                });
            match ask {
                Some((id, text)) => {
                    let _ = stream.set_read_timeout(None);
                    let _ = tx.send(Incoming { id, text, stream });
                }
                None => {
                    let _ = writeln!(stream, "{}", json!({"status": "invalid"}));
                }
            }
        });
    }
}

/// This relay's claim on its sandbox's chat: the lock (held while it runs,
/// so a second `sbx-tools run` can tell), the socket and the registry file.
struct Claim {
    _lock: File,
    socket: PathBuf,
    entry: PathBuf,
}

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.entry);
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Why a relay runs without a socket, for the line it prints.
enum NoClaim {
    Taken,
    Other(String),
}

/// What the registry says about a chat besides its sandbox.
pub struct Info<'a> {
    pub agent: &'a str,
    pub workspace: Option<&'a str>,
    pub answers: bool,
    /// `relay`, or a live path.
    pub path: &'a str,
    pub session: Option<&'a str>,
}

fn claim(sandbox: &str, info: &Info, tx: mpsc::Sender<Incoming>) -> Result<Claim, NoClaim> {
    let other = |e: anyhow::Error| NoClaim::Other(format!("{e:#}"));
    let dir = chats_dir().map_err(other)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(dir.join(format!("{sandbox}.lock")))
        .map_err(|e| other(e.into()))?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(NoClaim::Taken);
    }
    let socket = socket_path(&dir, sandbox).map_err(other)?;
    let _ = std::fs::remove_file(&socket); // a dead relay's
    let listener = UnixListener::bind(&socket).map_err(|e| other(e.into()))?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| other(e.into()))?;
    let entry = dir.join(format!("{sandbox}.json"));
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let body = json!({
        "sandbox": sandbox,
        "agent": info.agent,
        "workspace": info.workspace,
        "path": info.path,
        "session": info.session,
        "answers": info.answers,
        "pid": std::process::id(),
        "started": started,
        "socket": socket,
    });
    let tmp = dir.join(format!(".{sandbox}.json.tmp"));
    std::fs::write(&tmp, format!("{body}\n"))
        .and_then(|()| std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)))
        .and_then(|()| std::fs::rename(&tmp, &entry))
        .map_err(|e| other(e.into()))?;
    std::thread::spawn(move || accept_loop(listener, tx));
    Ok(Claim {
        _lock: lock,
        socket,
        entry,
    })
}

// ---------------------------------------------------------------------------
// Sending an ask (the delegation server's side)

/// A message handed to a chat: read its statuses with `next`. Closing it
/// (drop) tells the relay the ask is over, so the chat takes the next one.
pub struct Delivery {
    reader: BufReader<UnixStream>,
}

impl Delivery {
    /// The next status, waiting up to `wait`; None on timeout. A closed
    /// connection reads as `gone`.
    pub fn next(&mut self, wait: Duration) -> Option<Status> {
        let _ = self
            .reader
            .get_ref()
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))));
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => Some(Status::Gone),
            Ok(_) => serde_json::from_str::<Value>(&line)
                .ok()
                .and_then(|v| v["status"].as_str().and_then(Status::parse))
                .or(Some(Status::Gone)),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => None,
            Err(_) => Some(Status::Gone),
        }
    }
}

/// Hand `text` to the open chat of `sandbox`, under ask `id`.
pub fn send(chat: &Chat, id: &str, text: &str) -> Result<Delivery> {
    let mut stream = UnixStream::connect(&chat.socket)
        .with_context(|| format!("cannot reach the chat of {}", chat.sandbox))?;
    writeln!(stream, "{}", json!({"id": id, "text": text}))?;
    Ok(Delivery {
        reader: BufReader::new(stream),
    })
}

// ---------------------------------------------------------------------------
// The terminal

static WINCH: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
/// The user's terminal settings before raw mode, restored on every exit.
static SAVED: Mutex<Option<libc::termios>> = Mutex::new(None);

extern "C" fn on_winch(_: libc::c_int) {
    WINCH.store(true, Ordering::Relaxed);
}

extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn restore_terminal() {
    if let Ok(mut saved) = SAVED.lock()
        && let Some(t) = saved.take()
    {
        unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &t) };
    }
}

/// Raw mode on the user's terminal until dropped (or a panic).
struct RawMode;

impl RawMode {
    fn enter() -> Result<Self> {
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(0, &mut t) } != 0 {
            bail!("cannot read the terminal settings");
        }
        *SAVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_terminal();
            prev(info);
        }));
        let mut raw = t;
        unsafe { libc::cfmakeraw(&mut raw) };
        if unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &raw) } != 0 {
            restore_terminal();
            bail!("cannot put the terminal in raw mode");
        }
        Ok(RawMode)
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        restore_terminal();
    }
}

fn window_size(fd: RawFd) -> Option<libc::winsize> {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    (unsafe { libc::ioctl(fd, libc::TIOCGWINSZ as _, &mut ws) } == 0 && ws.ws_row > 0).then_some(ws)
}

fn tty(fd: RawFd) -> bool {
    unsafe { libc::isatty(fd) == 1 }
}

/// Whether `sbx-tools run` should run the relay: stdin and stdout are a
/// terminal (or the test switch is on), and neither `--no-chat` nor
/// `SBX_TOOLS_CHAT=0` turned it off.
pub fn wanted(no_chat: bool) -> bool {
    if no_chat || std::env::var("SBX_TOOLS_CHAT").is_ok_and(|v| v == "0") {
        return false;
    }
    std::env::var(TEST_ENV).is_ok_and(|v| v == "1") || (tty(0) && tty(1))
}

fn set_nonblocking(fd: RawFd) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
}

fn exit_code(status: std::process::ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(1))
}

/// Run `cmd` (`sbx run --name SANDBOX ...`) under the relay; returns its
/// exit code. Every path out restores the terminal.
pub fn run(sandbox: &str, info: &Info, cmd: &[String]) -> Result<i32> {
    let test = std::env::var(TEST_ENV).is_ok_and(|v| v == "1");
    let mut ws = window_size(0).unwrap_or(libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    });
    let (mut master, mut slave): (RawFd, RawFd) = (-1, -1);
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            // `*mut` on macOS, `*const` on Linux.
            &mut ws as *mut libc::winsize as _,
        )
    };
    if rc != 0 {
        bail!(
            "cannot open a pseudo-terminal: {}",
            std::io::Error::last_os_error()
        );
    }
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    let slave = unsafe { OwnedFd::from_raw_fd(slave) };

    let (tx, rx) = mpsc::channel();
    let claim = match claim(sandbox, info, tx) {
        Ok(c) => Some(c),
        Err(NoClaim::Taken) => {
            crate::log(&format!(
                "another sbx-tools run has the chat of {sandbox} open; questions from other agents go there, not here"
            ));
            None
        }
        Err(NoClaim::Other(e)) => {
            crate::log(&format!("chat: other agents can't ask this chat ({e})"));
            None
        }
    };

    let mut command = Command::new(&cmd[0]);
    command
        .args(&cmd[1..])
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("cannot run {}", cmd[0]))?;
    drop(command); // closes the parent's copies of the terminal's other end

    let raw = if test { None } else { Some(RawMode::enter()?) };
    unsafe {
        libc::signal(libc::SIGWINCH, on_winch as *const () as libc::sighandler_t);
        for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT] {
            libc::signal(sig, on_stop as *const () as libc::sighandler_t);
        }
    }
    let code = pump(&mut child, &master, rx);
    drop(raw);
    drop(claim);
    code
}

/// Copy bytes both ways until the child exits, typing asks when `Relay`
/// says so.
fn pump(child: &mut Child, master: &OwnedFd, rx: mpsc::Receiver<Incoming>) -> Result<i32> {
    let m = master.as_raw_fd();
    set_nonblocking(m);
    let mut relay = Relay::new(Instant::now());
    let mut streams: HashMap<u64, UnixStream> = HashMap::new();
    let mut next_key: u64 = 0;
    let mut to_agent: Vec<u8> = Vec::new();
    let mut stdin_open = true;
    let mut stdout = std::io::stdout().lock();
    let mut buf = [0u8; 16 * 1024];
    let mut stop_at: Option<Instant> = None;
    let mut status = None;

    let apply =
        |actions: Vec<Action>, to_agent: &mut Vec<u8>, streams: &mut HashMap<u64, UnixStream>| {
            for a in actions {
                match a {
                    Action::Type(b) => to_agent.extend_from_slice(&b),
                    Action::Tell(k, s) => {
                        if let Some(st) = streams.get_mut(&k) {
                            tell(st, s);
                        }
                        if matches!(s, Status::Busy | Status::Gone) {
                            streams.remove(&k);
                        }
                    }
                }
            }
        };

    loop {
        if WINCH.swap(false, Ordering::Relaxed)
            && let Some(ws) = window_size(0)
        {
            unsafe { libc::ioctl(m, libc::TIOCSWINSZ as _, &ws) };
        }
        if STOP.load(Ordering::Relaxed) && stop_at.is_none() {
            unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGHUP) };
            stop_at = Some(Instant::now());
        }
        if stop_at.is_some_and(|t| t.elapsed() > Duration::from_secs(3)) {
            let _ = child.kill();
        }

        let mut fds = vec![libc::pollfd {
            fd: m,
            events: libc::POLLIN
                | if to_agent.is_empty() {
                    0
                } else {
                    libc::POLLOUT
                },
            revents: 0,
        }];
        if stdin_open {
            fds.push(libc::pollfd {
                fd: 0,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, 50) };
        let now = Instant::now();

        // The agent's screen.
        let mut ended = false;
        if fds[0].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            match unsafe { libc::read(m, buf.as_mut_ptr().cast(), buf.len()) } {
                n if n > 0 => {
                    let n = n as usize;
                    let _ = stdout.write_all(&buf[..n]);
                    let _ = stdout.flush();
                    relay.output(now);
                }
                0 => ended = true,
                _ => {
                    let e = std::io::Error::last_os_error();
                    if e.kind() != ErrorKind::WouldBlock && e.kind() != ErrorKind::Interrupted {
                        ended = true; // EIO: the terminal's other end closed
                    }
                }
            }
        }
        if !to_agent.is_empty() && fds[0].revents & libc::POLLOUT != 0 {
            let n = unsafe { libc::write(m, to_agent.as_ptr().cast(), to_agent.len()) };
            if n > 0 {
                to_agent.drain(..n as usize);
            }
        }

        // The user's keys.
        if stdin_open
            && fds
                .get(1)
                .is_some_and(|f| f.revents & (libc::POLLIN | libc::POLLHUP) != 0)
        {
            match unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) } {
                n if n > 0 => {
                    let n = n as usize;
                    to_agent.extend_from_slice(&buf[..n]);
                    relay.tracker.key(&buf[..n], now);
                }
                0 => stdin_open = false,
                _ => {
                    let e = std::io::Error::last_os_error();
                    if e.kind() != ErrorKind::WouldBlock && e.kind() != ErrorKind::Interrupted {
                        stdin_open = false;
                    }
                }
            }
        }

        // New asks, and asks the delegation server is done with.
        while let Ok(inc) = rx.try_recv() {
            let key = next_key;
            next_key += 1;
            let mut stream = inc.stream;
            let st = relay.offer(key, inc.text);
            tell(&mut stream, st);
            if st == Status::Queued {
                let _ = stream.set_nonblocking(true);
                streams.insert(key, stream);
            }
            let _ = inc.id;
        }
        let closed: Vec<u64> = streams
            .iter_mut()
            .filter_map(|(k, s)| {
                let mut one = [0u8; 64];
                match s.read(&mut one) {
                    Ok(0) => Some(*k),
                    Ok(_) => None,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => None,
                    Err(_) => Some(*k),
                }
            })
            .collect();
        for k in closed {
            streams.remove(&k);
            relay.closed(k);
        }

        if !ended && status.is_none() {
            status = child.try_wait().ok().flatten();
        }
        if ended || status.is_some() {
            let actions = relay.gone();
            apply(actions, &mut to_agent, &mut streams);
            break;
        }
        let actions = relay.tick(now);
        apply(actions, &mut to_agent, &mut streams);
    }
    // Whatever the agent wrote last.
    loop {
        match unsafe { libc::read(m, buf.as_mut_ptr().cast(), buf.len()) } {
            n if n > 0 => {
                let _ = stdout.write_all(&buf[..n as usize]);
            }
            _ => break,
        }
    }
    let _ = stdout.flush();
    let status = match status {
        Some(s) => s,
        None => child.wait().context("cannot wait for sbx run")?,
    };
    Ok(exit_code(status))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    /// A relay whose user pressed Enter at 0 and whose screen went quiet.
    fn armed(t0: Instant) -> Relay {
        let mut r = Relay::new(t0);
        r.tracker.key(b"\r", t0);
        r
    }

    #[test]
    fn sanitizer_keeps_printable_text_only() {
        assert_eq!(sanitize("a\x1b[31mred\x1b[0m"), "a[31mred[0m");
        assert_eq!(sanitize("x\x1b]0;title\x07y"), "x]0;titley");
        assert_eq!(
            sanitize("bell\x07 del\x7f c1\u{9b}31m nl\n tab\t cr\r"),
            "bell del c131m nl\n tab\t cr"
        );
        // An end marker inside the text can't end the paste early.
        let p = paste("a\x1b[201~b");
        assert_eq!(p, b"\x1b[200~a[201~b\x1b[201~");
        assert_eq!(sanitize("é😀"), "é😀");
        let long = "é".repeat(MAX_TEXT);
        let s = sanitize(&long);
        assert!(s.len() <= MAX_TEXT && s.len() > MAX_TEXT - 2);
    }

    #[test]
    fn not_before_the_first_enter() {
        let t0 = Instant::now();
        let mut r = Relay::new(t0);
        assert_eq!(r.offer(1, "q".into()), Status::Queued);
        assert!(r.tick(at(t0, 60_000)).is_empty());
        r.tracker.key(b"\r", at(t0, 60_000));
        assert!(r.tick(at(t0, 62_000)).is_empty(), "keys quiet for 3 s");
        assert_eq!(r.tick(at(t0, 63_000)), vec![Action::Type(paste("q"))]);
    }

    #[test]
    fn waits_while_the_agent_draws() {
        let t0 = Instant::now();
        let mut r = armed(t0);
        r.offer(1, "q".into());
        r.output(at(t0, 2500));
        assert!(r.tick(at(t0, 4000)).is_empty(), "screen changed 1.5 s ago");
        assert_eq!(r.tick(at(t0, 4500)).len(), 1);
    }

    #[test]
    fn waits_while_the_user_types_and_for_pending_input() {
        let t0 = Instant::now();
        let mut r = armed(t0);
        r.offer(1, "q".into());
        r.tracker.key(b"ab", at(t0, 1000));
        assert!(r.tick(at(t0, 10_000)).is_empty(), "two characters pending");
        r.tracker.key(b"\x7f\x7f", at(t0, 10_000));
        assert!(r.tick(at(t0, 12_000)).is_empty(), "keys 2 s ago");
        assert_eq!(r.tick(at(t0, 13_000)).len(), 1, "backspaced away");
        // Arrow keys and focus reports are no text.
        let mut r = armed(t0);
        r.offer(1, "q".into());
        r.tracker
            .key(b"\x1b[A\x1bOB\x1b[I\x1b]11;rgb:0/0/0\x07", at(t0, 100));
        assert_eq!(r.tick(at(t0, 3100)).len(), 1);
        // Ctrl-C clears what was typed.
        let mut r = armed(t0);
        r.offer(1, "q".into());
        r.tracker.key("ça".as_bytes(), at(t0, 100));
        assert_eq!(r.tracker.pending, 2);
        r.tracker.key(b"\x03", at(t0, 200));
        assert_eq!(r.tick(at(t0, 3200)).len(), 1);
    }

    #[test]
    fn enter_follows_the_echo_and_one_ask_at_a_time() {
        let t0 = Instant::now();
        let mut r = armed(t0);
        r.offer(1, "first".into());
        r.offer(2, "second".into());
        assert_eq!(r.tick(at(t0, 3000)), vec![Action::Type(paste("first"))]);
        r.output(at(t0, 3030));
        assert!(r.tick(at(t0, 3200)).is_empty());
        assert_eq!(
            r.tick(at(t0, 3400)),
            vec![
                Action::Type(b"\r".to_vec()),
                Action::Tell(1, Status::Delivered)
            ]
        );
        // The second waits for the first to be answered.
        assert!(r.tick(at(t0, 60_000)).is_empty());
        r.closed(1);
        assert_eq!(r.tick(at(t0, 60_001)), vec![Action::Type(paste("second"))]);
    }

    #[test]
    fn no_echo_or_the_user_typing_leaves_enter_to_the_user() {
        let t0 = Instant::now();
        let mut r = armed(t0);
        r.offer(1, "q".into());
        r.tick(at(t0, 3000));
        assert!(r.tick(at(t0, 4000)).is_empty());
        assert_eq!(r.tick(at(t0, 4500)), vec![Action::Tell(1, Status::Typed)]);
        let mut r = armed(t0);
        r.offer(1, "q".into());
        r.tick(at(t0, 3000));
        r.output(at(t0, 3010));
        r.tracker.key(b"x", at(t0, 3100));
        assert_eq!(r.tick(at(t0, 3400)), vec![Action::Tell(1, Status::Typed)]);
    }

    #[test]
    fn queue_full_and_child_gone() {
        let t0 = Instant::now();
        let mut r = Relay::new(t0);
        for k in 0..3 {
            assert_eq!(r.offer(k, "q".into()), Status::Queued);
        }
        assert_eq!(r.offer(3, "q".into()), Status::Busy);
        r.closed(1);
        assert_eq!(r.offer(4, "q".into()), Status::Queued);
        let mut told = r.gone();
        told.sort_by_key(|a| format!("{a:?}"));
        assert_eq!(
            told,
            vec![
                Action::Tell(0, Status::Gone),
                Action::Tell(2, Status::Gone),
                Action::Tell(4, Status::Gone)
            ]
        );
        assert_eq!(r.offer(5, "q".into()), Status::Gone);
        assert!(r.tick(at(t0, 99_000)).is_empty());
    }

    #[test]
    fn long_socket_paths_move_to_a_short_private_folder() {
        let dir = Path::new("/tmp/c");
        assert_eq!(
            socket_path(dir, "omp-x").unwrap(),
            PathBuf::from("/tmp/c/omp-x.sock")
        );
        let long = "a".repeat(98);
        let p = socket_path(dir, &long).unwrap();
        assert!(fits(&p), "{}", p.display());
        assert_eq!(p.file_name().unwrap().len(), 16 + 5);
        assert_eq!(p, socket_path(dir, &long).unwrap(), "stable");
        assert_ne!(
            hashed_name(dir, &long),
            hashed_name(Path::new("/tmp/d"), &long)
        );
        let meta = std::fs::metadata(p.parent().unwrap()).unwrap();
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777,
            0o700
        );
    }

    #[test]
    fn ids_are_plain() {
        assert!(valid_id("7f3a0b"));
        assert!(!valid_id(""));
        assert!(!valid_id("a b"));
        assert!(!valid_id(&"a".repeat(65)));
    }
}
