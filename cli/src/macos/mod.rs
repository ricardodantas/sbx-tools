//! macOS VMs with Tart: `sbx run macos` (`sbx-tools run macos`) and
//! `sbx-tools macos ls|stop|rm|update`. sbx can't run macOS, so this is a
//! second backend sbx-tools owns, next to sbx (docs/macos-vm-plan.md).
//!
//! The first run pulls the pinned Xcode image once and provisions a base VM
//! (`sbx-tools-macos-golden`); every project then gets a copy-on-write
//! clone of it, `sbx-macos-<folder>`, booted headless with the workspace
//! shared at the host's path and the staged host config shared read-only.
//! Only VMs recorded in the state file are ever stopped or removed.

mod asc;
mod policy;
mod proxy;

pub use asc::{
    Source as SecretSource, ls as secret_ls, rm as secret_rm, set_asc as secret_set_asc,
};
pub use policy::{allow as policy_allow, ls as policy_ls, rm as policy_rm};
pub use proxy::serve as serve_proxy;

use crate::agents::{self, Agent, Parts};
use crate::run::{self, Guest};
use crate::stage;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The image the base VM is made from: Cirrus Labs' macOS Tahoe with Xcode
/// 27.2, pinned by digest (MV5). `SBX_MACOS_IMAGE` overrides it.
pub const IMAGE: &str = "ghcr.io/cirruslabs/macos-tahoe-xcode@sha256:f8315a2f627daf64ab2c4e11d29a4d267953902a16151ee28fcdd7185927c317";
/// What `IMAGE` is, for people.
pub const IMAGE_LABEL: &str = "macos-tahoe-xcode:27.2";
const IMAGE_ENV: &str = "SBX_MACOS_IMAGE";
/// The provisioned base VM every VM is cloned from.
pub const GOLDEN: &str = "sbx-tools-macos-golden";
/// Where a new base VM is built before it replaces `GOLDEN`.
const BUILD: &str = "sbx-tools-macos-golden-build";
/// Every VM sbx-tools makes for a project is called `PREFIX<folder>`.
pub const PREFIX: &str = "sbx-macos-";

/// Embedded copies of macos/provision.sh and macos/agents.mise.toml
/// (`scripts/sync-shared` keeps them in step).
const PROVISION: &str = include_str!("provision.sh");
pub const AGENTS_TOML: &str = include_str!("agents.mise.toml");
/// The mise release provisioning installs, and its SHA-256.
const MISE_VERSION: &str = "2026.12.3";
const MISE_SHA256: &str = "ab31c418030fe7d384d7bdf78917e6acd63f130eb9129879dea2cbb394481dc2";

/// Where the staged host config and sign-ins are mounted in a VM.
const GUEST_CONFIG: &str = "/private/var/sbx-tools/host-config";
const GUEST_AUTH: &str = "/private/var/sbx-tools/host-auth";

/// How long a booting VM may take before its guest agent answers.
const BOOT_TIMEOUT: Duration = Duration::from_secs(600);

pub fn tart_bin() -> String {
    std::env::var("TART_BIN").unwrap_or_else(|_| "tart".into())
}

fn image() -> String {
    std::env::var(IMAGE_ENV)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| IMAGE.into())
}

/// Agents of `agents::AGENTS` that a macOS VM doesn't install, and why.
/// Every other row has a tool in agents.mise.toml (`mise_tool`).
pub const NOT_ON_MACOS: [(&str, &str); 6] = [
    (
        "claude-acp",
        "a Linux template; in the VM, claude is installed itself",
    ),
    (
        "codex-acp",
        "a Linux template; in the VM, codex is installed itself",
    ),
    ("devin", "mise has no entry for it"),
    ("droid", "mise has no entry for it"),
    ("kiro", "mise has no entry for it"),
    ("shell", "the VM's own shell"),
];

/// The tool in agents.mise.toml that installs agent `name`.
#[cfg(test)]
fn mise_tool(name: &str) -> &str {
    match name {
        "omp" => "oh-my-pi",
        "cursor" => "cursor-agent",
        "docker-agent" => "github:docker/docker-agent",
        other => other,
    }
}

/// The rows whose host config a VM gets: every agent it installs.
pub fn rows() -> Vec<&'static Agent> {
    agents::AGENTS
        .iter()
        .filter(|a| !NOT_ON_MACOS.iter().any(|(n, _)| *n == a.name))
        .collect()
}

// ---------------------------------------------------------------------------
// Host checks

/// `sbx run macos` runs only on a Mac with Apple silicon (F20).
/// `SBX_TOOLS_PLATFORM` (`OS-ARCH`, as Rust names them) stands in for the
/// host in tests.
fn check_platform() -> Result<()> {
    let fake = std::env::var("SBX_TOOLS_PLATFORM").ok();
    let (os, arch) = match fake.as_deref().and_then(|p| p.split_once('-')) {
        Some((o, a)) => (o.to_string(), a.to_string()),
        None => (
            std::env::consts::OS.to_string(),
            std::env::consts::ARCH.to_string(),
        ),
    };
    if os != "macos" {
        bail!(
            "macOS VMs run only on a Mac with Apple silicon (Tart needs Apple's \
             Virtualization framework); this host runs {os}"
        );
    }
    if arch != "aarch64" {
        bail!(
            "macOS VMs run only on a Mac with Apple silicon (Tart needs it); this Mac has \
             an Intel processor"
        );
    }
    Ok(())
}

/// Tart answers `--version`, or the user learns how to get it.
fn check_tart() -> Result<()> {
    let tart = tart_bin();
    match Command::new(&tart)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => bail!("{tart} --version failed; is Tart installed correctly?"),
        Err(_) => bail!(
            "macOS VMs need Tart (https://tart.run), and {tart} was not found. Install it with \
             brew install cirruslabs/cli/tart (or mise use -g tart), or set TART_BIN"
        ),
    }
}

/// Softnet must be installed setuid root before a VM can start without a
/// password prompt (Tart asks for one on a terminal it doesn't have here).
fn check_softnet() -> Result<()> {
    if std::env::var_os("SBX_TOOLS_SKIP_SOFTNET_CHECK").is_some() {
        return Ok(());
    }
    use std::os::unix::fs::MetadataExt;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|d| d.join("softnet"))
        .find(|p| p.is_file());
    let Some(found) = found else {
        bail!(
            "macOS VMs use Softnet to keep the VM off your network, and softnet was not found \
             on PATH. Install it once from https://github.com/openai/softnet/releases (check \
             the SHA-256 against the release's checksums file), then: sudo install -d -m 755 \
             /usr/local/bin && sudo install -o root -g wheel -m 4755 softnet /usr/local/bin/softnet"
        );
    };
    let real = std::fs::canonicalize(&found).unwrap_or(found);
    let meta = std::fs::metadata(&real)?;
    if meta.uid() != 0 || meta.mode() & 0o4000 == 0 {
        bail!(
            "Softnet must run as root, and {} isn't setuid root. Run once: \
             sudo chown root {p} && sudo chmod u+s {p}",
            real.display(),
            p = real.display()
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Tart

/// One VM in `tart list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TartVm {
    pub name: String,
    pub running: bool,
    /// `local` VMs; `OCI` entries are pulled images in Tart's cache.
    pub local: bool,
}

/// Parse `tart list --format json`.
pub fn parse_list(json: &str) -> Result<Vec<TartVm>> {
    let v: Value = serde_json::from_str(json).context("tart list: not JSON")?;
    let items = v.as_array().context("tart list: not a list")?;
    Ok(items
        .iter()
        .filter_map(|i| {
            Some(TartVm {
                name: i["Name"].as_str()?.to_string(),
                running: i["State"].as_str() == Some("running") || i["Running"] == true,
                local: i["Source"].as_str() != Some("OCI"),
            })
        })
        .collect())
}

fn tart_list() -> Result<Vec<TartVm>> {
    let out = Command::new(tart_bin())
        .args(["list", "--format", "json"])
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("cannot run {}", tart_bin()))?;
    if !out.status.success() {
        bail!("tart list failed");
    }
    Ok(parse_list(&String::from_utf8_lossy(&out.stdout))?
        .into_iter()
        .filter(|v| v.local)
        .collect())
}

fn tart_vm(list: &[TartVm], name: &str) -> Option<TartVm> {
    list.iter().find(|v| v.name == name).cloned()
}

/// `tart ARGS`, its output on the user's terminal (stderr when `quiet`
/// would hide it from a pipe).
fn tart(args: &[&str], dry_run: bool) -> Result<()> {
    if dry_run {
        let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
        println!("+ '{}' {}", tart_bin(), quoted.join(" "));
        return Ok(());
    }
    let status = Command::new(tart_bin())
        .args(args)
        .stdin(Stdio::null())
        .stdout(std::io::stderr())
        .status()
        .with_context(|| format!("cannot run {}", tart_bin()))?;
    if !status.success() {
        bail!("tart {} failed", args.first().copied().unwrap_or(""));
    }
    Ok(())
}

/// `tart exec NAME /usr/bin/true` succeeds: the guest agent answers.
fn guest_ready(name: &str) -> bool {
    exec_quiet(name, &["/usr/bin/true"], Duration::from_secs(15))
}

/// `tart exec NAME CMD`, given up after `limit`: a `tart exec` sent while
/// the guest boots, or to a guest whose agent is gone, can hang (P1).
fn exec_quiet(name: &str, cmd: &[&str], limit: Duration) -> bool {
    let mut child = match Command::new(tart_bin())
        .args(["exec", name])
        .args(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// The last lines of a log file, for an error message.
fn log_tail(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(5)..].join("\n")
}

/// Tart's words when it refuses a third macOS VM (P5), or when
/// Virtualization.framework does (another app's VMs count too).
fn is_vm_limit(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("exceeds the system limit") || t.contains("number of active virtual machines")
}

/// A share for `tart run --dir`: `PATH:OPTIONS` with a tag of its own, which
/// the guest mounts at `guest` (P3: a named share would appear as a
/// subfolder of the mount).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    pub tag: String,
    pub host: PathBuf,
    pub guest: String,
    pub read_only: bool,
}

impl Share {
    fn arg(&self) -> String {
        let ro = if self.read_only { "ro," } else { "" };
        format!("--dir={}:{ro}tag={}", self.host.display(), self.tag)
    }
}

/// `tart run` for VM `name`, detached from this terminal: the VM keeps
/// running after the shell ends, as an sbx sandbox does. Output goes to
/// `log`. `net` is Softnet's default deny with the proxy (Phase 4).
/// `screen` gives it a screen on a VNC server on this Mac's loopback
/// (`--vnc-experimental`, Virtualization.framework's own), for
/// `macos gui`; otherwise it runs headless.
fn boot(
    name: &str,
    shares: &[Share],
    net: &[String],
    log: &Path,
    screen: bool,
    dry_run: bool,
) -> Result<Option<Child>> {
    let display = if screen {
        "--vnc-experimental"
    } else {
        "--no-graphics"
    };
    let mut args = vec!["run".to_string(), display.into()];
    args.extend(net.iter().cloned());
    args.extend(shares.iter().map(Share::arg));
    args.push(name.into());
    if dry_run {
        let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
        println!("+ '{}' {}", tart_bin(), quoted.join(" "));
        return Ok(None);
    }
    if let Some(dir) = log.parent() {
        stage::private_dir(dir)?;
    }
    let out =
        std::fs::File::create(log).with_context(|| format!("cannot write {}", log.display()))?;
    let err = out.try_clone()?;
    let mut cmd = Command::new(tart_bin());
    cmd.args(&args).stdin(Stdio::null()).stdout(out).stderr(err);
    // SAFETY: setsid is async-signal-safe; the child leaves this terminal's
    // session so closing the terminal doesn't stop the VM.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let child = cmd
        .spawn()
        .with_context(|| format!("cannot run {}", tart_bin()))?;
    Ok(Some(child))
}

/// Wait until VM `name`'s guest agent answers. `child` is the `tart run`
/// that boots it: if it ends first, its log says why.
fn wait_ready(name: &str, child: Option<&mut Child>, log: &Path) -> Result<()> {
    let start = Instant::now();
    let mut child = child;
    loop {
        if let Some(c) = child.as_deref_mut()
            && let Some(status) = c.try_wait()?
        {
            let tail = log_tail(log);
            if is_vm_limit(&tail) {
                bail!(
                    "macOS allows two macOS VMs at once, and two are running (other apps' VMs \
                     count too). Stop one first: sbx-tools macos stop NAME\n{tail}"
                );
            }
            bail!("tart run {name} ended ({status}) before the VM was ready:\n{tail}");
        }
        if guest_ready(name) {
            return Ok(());
        }
        if start.elapsed() > BOOT_TIMEOUT {
            bail!(
                "{name} did not answer within {} s; its log: {}",
                BOOT_TIMEOUT.as_secs(),
                log.display()
            );
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Stop VM `name` and wait for its `tart run` to end. The guest flushes
/// its disk first: `tart stop` lost the last writes of provisioning (the
/// new auto-login password among them, which locked the account).
fn stop(name: &str, child: Option<&mut Child>) -> Result<()> {
    exec_quiet(name, &["/bin/sync"], Duration::from_secs(30));
    tart(&["stop", name], false)?;
    if let Some(c) = child {
        let _ = c.wait();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// State: the VMs sbx-tools made

fn macos_dir() -> Result<PathBuf> {
    Ok(run::cache_dir()?.join("macos"))
}

fn state_file() -> Result<PathBuf> {
    Ok(macos_dir()?.join("vms.json"))
}

fn vm_log(name: &str) -> Result<PathBuf> {
    Ok(macos_dir()?.join(format!("{name}.log")))
}

/// Read the state file: `{"golden": {...}, "vms": {NAME: {...}}}`.
pub fn read_state() -> Result<Value> {
    let path = state_file()?;
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("cannot read {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// Change the state file under a lock, so two runs don't lose each
/// other's VMs.
fn update_state<T>(f: impl FnOnce(&mut Value) -> Result<T>) -> Result<T> {
    let dir = macos_dir()?;
    stage::private_dir(&run::cache_dir()?)?;
    stage::private_dir(&dir)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("vms.lock"))?;
    use std::os::fd::AsRawFd;
    // SAFETY: flock on a file this process owns; released when `lock` closes.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } != 0 {
        bail!("cannot lock {}", dir.join("vms.lock").display());
    }
    let mut state = read_state()?;
    let out = f(&mut state)?;
    let text = serde_json::to_string_pretty(&state)? + "\n";
    stage::replace_file(&dir, "vms.json", text.as_bytes(), 0o600)?;
    Ok(out)
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// What the base VM is built from: the image and a digest of everything
/// provisioning puts in it.
/// The proxy CA it trusts (Phase 5) is part of it: a new CA rebuilds it.
fn provision_id() -> String {
    let ca = asc::ensure_ca().unwrap_or_default();
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    for part in [PROVISION, AGENTS_TOML, MISE_SHA256, &ca] {
        ctx.update(part.as_bytes());
        ctx.update(b"\0");
    }
    hex(&ctx.finish().as_ref()[..8])
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The base VM sbx-tools records, if it matches the current image and
/// provisioning.
fn golden_current(state: &Value) -> bool {
    state["golden"]["image"] == image().as_str() && state["golden"]["provision"] == provision_id()
}

// ---------------------------------------------------------------------------
// The base VM

/// The script provisioning runs: its inputs as shell assignments, then
/// macos/provision.sh.
fn provision_script() -> String {
    let q = shell_quote;
    format!(
        "SBX_MISE_URL={}\nSBX_MISE_SHA256={}\nSBX_AGENTS_TOML={}\nSBX_CA_PEM={}\nSBX_PROVISION_ID={}\nexport SBX_MISE_URL SBX_MISE_SHA256 SBX_AGENTS_TOML SBX_CA_PEM SBX_PROVISION_ID\n{}",
        q(&format!(
            "https://github.com/jdx/mise/releases/download/v{MISE_VERSION}/mise-v{MISE_VERSION}-macos-arm64"
        )),
        q(MISE_SHA256),
        q(AGENTS_TOML),
        q(&asc::ensure_ca().unwrap_or_default()),
        q(&provision_id()),
        PROVISION
    )
}

/// Single-quote `s` for sh.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Make sure the base VM exists and is current: pull the image (once),
/// clone it, boot it, provision it and stop it (MV6, MV7).
fn ensure_golden(dry_run: bool) -> Result<()> {
    // The base VM trusts the proxy CA (Phase 5): make it first.
    asc::ensure_ca()?;
    let list = tart_list()?;
    let state = read_state()?;
    if golden_current(&state) && tart_vm(&list, GOLDEN).is_some() {
        return Ok(());
    }
    let img = image();
    if tart_vm(&list, GOLDEN).is_none() {
        crate::log(&format!(
            "first run: pulling {} (about 70 GB, once) and setting up the base VM",
            if img == IMAGE {
                IMAGE_LABEL
            } else {
                img.as_str()
            }
        ));
    } else {
        crate::log("the base VM is out of date (new image or provisioning): rebuilding it");
    }
    if tart_vm(&list, BUILD).is_some() {
        if tart_vm(&list, BUILD).is_some_and(|v| v.running) {
            tart(&["stop", BUILD], dry_run)?;
        }
        tart(&["delete", BUILD], dry_run)?;
    }
    tart(&["clone", &img, BUILD], dry_run)?;
    let log = vm_log(BUILD)?;
    let mut child = boot(BUILD, &[], &["--net-softnet".into()], &log, false, dry_run)?;
    if dry_run {
        println!(
            "+ '{}' 'exec' '-i' '{BUILD}' '/bin/bash' '-s' '<macos/provision.sh>'",
            tart_bin()
        );
    } else {
        wait_ready(BUILD, child.as_mut(), &log)?;
        let mut p = Command::new(tart_bin())
            .args(["exec", "-i", BUILD, "/bin/bash", "-s"])
            .stdin(Stdio::piped())
            .stdout(std::io::stderr())
            .spawn()
            .with_context(|| format!("cannot run {}", tart_bin()))?;
        p.stdin
            .take()
            .context("no stdin")?
            .write_all(provision_script().as_bytes())?;
        let ok = p.wait()?.success();
        if !ok {
            let _ = stop(BUILD, child.as_mut());
            bail!("provisioning the base VM failed; see the lines above");
        }
        stop(BUILD, child.as_mut())?;
    }
    if tart_vm(&list, GOLDEN).is_some() {
        tart(&["delete", GOLDEN], dry_run)?;
    }
    tart(&["rename", BUILD, GOLDEN], dry_run)?;
    if !dry_run {
        update_state(|s| {
            s["golden"] = json!({
                "image": img,
                "provision": provision_id(),
                "created": now(),
            });
            Ok(())
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// sbx run macos

#[derive(Debug, Default)]
pub struct RunArgs {
    pub paths: Vec<String>,
    pub name: Option<String>,
    pub sync: Option<Parts>,
    pub with_credentials: bool,
    /// `--with-signing`: a `.p12` (`op://` reference or path) to import.
    pub signing: Option<String>,
    pub dry_run: bool,
}

pub fn parse(args: &[String]) -> Result<RunArgs> {
    let mut r = RunArgs::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--with-credentials" => r.with_credentials = true,
            "--no-sync" => r.sync = Some(Parts::NONE),
            "--sync" => {
                i += 1;
                r.sync = Some(Parts::parse(args.get(i).context("--sync needs a value")?)?);
            }
            "--name" => {
                i += 1;
                r.name = Some(args.get(i).context("--name needs a value")?.clone());
            }
            "--dry-run" => r.dry_run = true,
            "--with-signing" => {
                i += 1;
                r.signing = Some(
                    args.get(i)
                        .context("--with-signing needs a .p12: an op:// reference or a path")?
                        .clone(),
                );
            }
            _ if a.starts_with("--with-signing=") => {
                r.signing = Some(a["--with-signing=".len()..].to_string());
            }
            _ if a.starts_with("--sync=") => r.sync = Some(Parts::parse(&a["--sync=".len()..])?),
            _ if a.starts_with("--name=") => r.name = Some(a["--name=".len()..].to_string()),
            _ if a.starts_with('-') => bail!(
                "sbx run macos: unknown option {a} (it takes workspace paths, --name, --sync, \
                 --no-sync, --with-credentials, --with-signing and --dry-run)"
            ),
            _ => r.paths.push(a.into()),
        }
        i += 1;
    }
    if r.paths.is_empty() {
        r.paths.push(".".into());
    }
    Ok(r)
}

/// The shares for workspace arguments `PATH[:TARGET][:ro]`: each at its
/// host path in the VM unless TARGET says otherwise (F8, P3).
pub fn workspace_shares(paths: &[String]) -> Result<Vec<Share>> {
    let mut shares = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        let mut parts: Vec<&str> = p.split(':').collect();
        let read_only = parts.len() > 1 && parts.last() == Some(&"ro");
        if read_only {
            parts.pop();
        }
        if parts.len() > 2 || parts[0].is_empty() {
            bail!("workspace {p:?}: expected PATH[:TARGET][:ro]");
        }
        let host = Path::new(parts[0])
            .canonicalize()
            .with_context(|| format!("no such workspace: {}", parts[0]))?;
        let host_str = host.to_str().context("workspace path is not UTF-8")?;
        if host_str.contains([',', ':']) {
            bail!("workspace {host_str}: Tart can't share a path with ',' or ':' in it");
        }
        let guest = match parts.get(1) {
            Some(t) if t.starts_with('/') => t.to_string(),
            Some(t) => bail!("workspace {p:?}: TARGET must be an absolute path, not {t}"),
            None => host_str.to_string(),
        };
        shares.push(Share {
            tag: format!("sbx-ws{i}"),
            host,
            guest,
            read_only,
        });
    }
    Ok(shares)
}

/// The VM name for workspace `ws` (MV3).
pub fn vm_name(ws: &Path) -> String {
    let base = ws
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    let short = run::sanitize_name(base);
    let mut name = format!("{PREFIX}{short}");
    name.truncate(63);
    name.trim_end_matches('-').to_string()
}

fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 63
        && !name.starts_with(['.', '-'])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !ok || name == GOLDEN || name == BUILD {
        bail!("--name {name:?}: use up to 63 letters, digits, '.', '_' and '-'");
    }
    Ok(())
}

/// Running macOS VMs (MV4): running Tart VMs whose `tart get` says
/// `"OS": "darwin"` (Linux VMs don't count). VMs of other apps are caught
/// when Tart refuses to boot (P5).
fn running_macos(list: &[TartVm]) -> Vec<String> {
    list.iter()
        .filter(|v| v.running && is_darwin(&v.name))
        .map(|v| v.name.clone())
        .collect()
}

fn is_darwin(name: &str) -> bool {
    Command::new(tart_bin())
        .args(["get", name, "--format", "json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
        .is_none_or(|v| v["OS"].as_str().is_none_or(|os| os == "darwin"))
}

/// Stage every row's config (and sign-ins) for VM `name`; returns the
/// staging folders (config, auth).
fn stage_vm(
    name: &str,
    parts: Parts,
    with_credentials: bool,
    dry_run: bool,
) -> Result<(PathBuf, PathBuf)> {
    let cache = run::cache_dir()?;
    let dir = cache.join(name);
    stage::private_dir(&cache)?;
    stage::private_dir(&dir)?;
    let (config, auth) = (dir.join("config"), dir.join("auth"));
    let rows = rows();
    if parts.is_none() {
        stage::empty_private_dir(&config)?;
    } else {
        let totals = stage::stage_rows(&rows, &config, with_credentials, parts)?;
        if dry_run {
            crate::log(&format!("dry run: {totals}"));
        }
    }
    if with_credentials {
        stage::stage_credentials_rows(&rows, &auth, dry_run)?;
    } else {
        stage::empty_private_dir(&auth)?;
    }
    Ok((config, auth))
}

/// The shares every VM boots with: its workspaces, then the staged config
/// and sign-ins, read-only.
fn all_shares(workspaces: &[Share], config: &Path, auth: &Path) -> Vec<Share> {
    let mut shares = workspaces.to_vec();
    shares.push(Share {
        tag: "sbx-config".into(),
        host: config.to_path_buf(),
        guest: GUEST_CONFIG.into(),
        read_only: true,
    });
    shares.push(Share {
        tag: "sbx-auth".into(),
        host: auth.to_path_buf(),
        guest: GUEST_AUTH.into(),
        read_only: true,
    });
    shares
}

/// Mount the shares in the guest (each by its tag, at its guest path; P3),
/// name the VM after itself, write the per-VM environment, and copy
/// sign-ins. Runs on every attach; a share already mounted stays. One
/// function, run with stdin closed, so no command eats the script (P6).
const GUEST_SETUP: &str = r#"main() {
  set -u
  log() { printf 'sbx-tools: %s\n' "$*" >&2; }
  name="$1" env_file="$2" with_credentials="$3" proxy="$4"; shift 4
  mkdir -p "$HOME/.sbx-tools" && chmod 700 "$HOME/.sbx-tools"
  while [ $# -ge 3 ]; do
    tag="$1" dir="$2" ro="$3"; shift 3
    if /sbin/mount | grep -qF " on $dir ("; then continue; fi
    if ! { sudo mkdir -p "$dir" && sudo chown "$(id -u):$(id -g)" "$dir"; }; then
      log "cannot create $dir"; continue
    fi
    if [ "$ro" = ro ]; then
      sudo /sbin/mount_virtiofs -r "$tag" "$dir" || log "cannot mount $tag at $dir"
    else
      sudo /sbin/mount_virtiofs "$tag" "$dir" || log "cannot mount $tag at $dir"
    fi
  done
  host="$(printf '%s' "$name" | tr -c 'A-Za-z0-9-' '-')"
  if [ "$(scutil --get LocalHostName 2>/dev/null)" != "$host" ]; then
    for k in ComputerName HostName LocalHostName; do sudo scutil --set "$k" "$host"; done
  fi
  # The system proxy, for Xcode and everything else that asks macOS for it
  # (the gateway's address changes on every boot).
  if [ -n "$proxy" ]; then
    hp="${proxy#http://}" ph="${hp%:*}" pp="${hp##*:}"
    networksetup -listallnetworkservices | sed 1d | grep -v '^\*' | while IFS= read -r svc; do
      sudo networksetup -setwebproxy "$svc" "$ph" "$pp" off
      sudo networksetup -setsecurewebproxy "$svc" "$ph" "$pp" off
      sudo networksetup -setproxybypassdomains "$svc" localhost 127.0.0.1 '*.local'
    done
  fi
  umask 077
  printf '%s' "$env_file" > "$HOME/.sbx-tools/env.zsh.new" && mv -f "$HOME/.sbx-tools/env.zsh.new" "$HOME/.sbx-tools/env.zsh"
  auth="/private/var/sbx-tools/host-auth"
  if [ "$with_credentials" = 1 ] && [ -d "$auth" ]; then
    (cd "$auth" && find . -type f ! -path './.sbx-tools/*' ! -name omp-auth.json ! -name .gitignore) | while IFS= read -r f; do
      f="${f#./}"; mkdir -p "$HOME/$(dirname "$f")" && cp "$auth/$f" "$HOME/$f" && chmod 600 "$HOME/$f"
    done
    if [ -f "$auth/omp-auth.json" ]; then
      cp "$auth/omp-auth.json" "$HOME/.sbx-tools/omp-auth.json"
      zsh -lc 'omp auth import "$HOME/.sbx-tools/omp-auth.json"' >/dev/null 2>&1 \
        || log "omp sign-in not imported; in the VM: omp auth import ~/.sbx-tools/omp-auth.json"
    fi
  fi
}
main "$@" </dev/null
"#;

/// The per-VM environment `~/.sbx-tools/env.zsh` (read by every zsh): the
/// VM's name, and the proxy for tools that read the variables.
fn env_zsh(name: &str, proxy: Option<&str>) -> String {
    let mut env = format!("export SBX_TOOLS_VM={}\n", shell_quote(name));
    if let Some(p) = proxy {
        let p = shell_quote(p);
        for var in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
            env.push_str(&format!("export {var}={p}\n"));
        }
        env.push_str("export NO_PROXY=localhost,127.0.0.1 no_proxy=localhost,127.0.0.1\n");
    }
    // The App Store Connect placeholder, when there is one (Phase 5).
    env.push_str("[ -r \"$HOME/.sbx-tools/asc.zsh\" ] && . \"$HOME/.sbx-tools/asc.zsh\"\n");
    env
}

/// Run `script` in VM `name` with `input` on stdin.
fn exec_with_input(name: &str, script: &str, input: &[u8]) -> Result<bool> {
    let mut p = Command::new(tart_bin())
        .args(["exec", "-i", name, "/bin/sh", "-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .with_context(|| format!("cannot run {}", tart_bin()))?;
    p.stdin.take().context("no stdin")?.write_all(input)?;
    Ok(p.wait()?.success())
}

/// Give VM `name` its App Store Connect placeholder when a key is stored
/// (MV12): a P-256 key under the real key ID, written as
/// `~/.sbx-tools/asc/AuthKey_<ID>.p8`, and `~/.sbx-tools/asc.zsh` with the
/// `ASC_*` variables and the placeholder token. Without a stored key,
/// takes them out again.
fn setup_asc(name: &str) -> Result<()> {
    let Some(secret) = asc::load_secret() else {
        if read_state()?["vms"][name]["asc"].is_object() {
            exec_with_input(
                name,
                "rm -f \"$HOME/.sbx-tools/asc.zsh\"; rm -rf \"$HOME/.sbx-tools/asc\"",
                b"",
            )?;
            update_state(|s| {
                if let Some(v) = s["vms"][name].as_object_mut() {
                    v.remove("asc");
                }
                Ok(())
            })?;
        }
        return Ok(());
    };
    let current = asc::Placeholder::from_json(&read_state()?["vms"][name]["asc"]);
    if current.is_some_and(|p| p.key_id == secret.key_id) {
        return Ok(());
    }
    if !exec_with_input(name, "test -s \"$HOME/.sbx-tools/proxy-ca.pem\"", b"")? {
        crate::log(&format!(
            "{name} was made from a base VM without the proxy CA, so App Store Connect sign-in \
             can't work there; for it: sbx-tools macos rm {name}, then run again"
        ));
        return Ok(());
    }
    let (pkcs8, token, ph) = asc::new_placeholder(&secret)?;
    let id = &secret.key_id;
    let key_ok = exec_with_input(
        name,
        &format!(
            "umask 077 && mkdir -p \"$HOME/.sbx-tools/asc\" && cat > \"$HOME/.sbx-tools/asc/AuthKey_{id}.p8\""
        ),
        asc::to_pem(&pkcs8).as_bytes(),
    )?;
    let mut vars = format!(
        "export ASC_KEY_ID={}\nexport ASC_PRIVATE_KEY_PATH=\"$HOME/.sbx-tools/asc/AuthKey_{id}.p8\"\nexport ASC_BEARER_TOKEN={}\n",
        shell_quote(id),
        shell_quote(&token)
    );
    if !secret.issuer_id.is_empty() {
        vars.push_str(&format!(
            "export ASC_ISSUER_ID={}\n",
            shell_quote(&secret.issuer_id)
        ));
    }
    let env_ok = exec_with_input(
        name,
        "umask 077 && cat > \"$HOME/.sbx-tools/asc.zsh\"",
        vars.as_bytes(),
    )?;
    if !(key_ok && env_ok) {
        bail!("could not give {name} its App Store Connect placeholder");
    }
    update_state(|s| {
        s["vms"][name]["asc"] = ph.to_json();
        Ok(())
    })?;
    crate::log(&format!(
        "{name} signs in to App Store Connect as key {id}, through the proxy; the key itself stays on this Mac"
    ));
    Ok(())
}

fn guest_setup(
    name: &str,
    shares: &[Share],
    with_credentials: bool,
    proxy: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    let mut args = vec![
        "exec".to_string(),
        "-i".into(),
        name.into(),
        "/bin/bash".into(),
        "-s".into(),
        "--".into(),
        name.into(),
        env_zsh(name, proxy),
        if with_credentials { "1" } else { "0" }.into(),
        proxy.unwrap_or("").into(),
    ];
    for s in shares {
        args.extend([
            s.tag.clone(),
            s.guest.clone(),
            if s.read_only { "ro" } else { "rw" }.into(),
        ]);
    }
    if dry_run {
        println!(
            "+ '{}' 'exec' '-i' '{name}' '/bin/bash' '-s' '<mount the shares>'",
            tart_bin()
        );
        return Ok(());
    }
    let mut p = Command::new(tart_bin())
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(std::io::stderr())
        .spawn()
        .with_context(|| format!("cannot run {}", tart_bin()))?;
    p.stdin
        .take()
        .context("no stdin")?
        .write_all(GUEST_SETUP.as_bytes())?;
    if !p.wait()?.success() {
        bail!("could not set up {name}");
    }
    Ok(())
}

/// A digest of the staging folders and what the sync does with them: the
/// same digest as at the last sync means there is nothing to copy (P4).
pub fn staging_digest(dirs: &[&Path], parts: Parts, with_credentials: bool) -> String {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    ctx.update(format!("{parts:?} {with_credentials}\n").as_bytes());
    for dir in dirs {
        let mut files = Vec::new();
        walk(dir, dir, &mut files);
        files.sort();
        for rel in files {
            let path = dir.join(&rel);
            ctx.update(rel.as_bytes());
            ctx.update(b"\0");
            match std::fs::read_link(&path) {
                Ok(target) => ctx.update(target.to_string_lossy().as_bytes()),
                Err(_) => {
                    if let Ok(bytes) = std::fs::read(&path) {
                        ctx.update(&bytes);
                    }
                }
            }
            ctx.update(b"\0");
        }
    }
    hex(ctx.finish().as_ref())
}

/// Every file and link under `dir`, relative to `root`.
fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_string_lossy().into_owned());
        }
    }
}

/// Copy the staged config in and merge MCP servers (MV10), as `run` does
/// for sbx's own agents, unless it is what the last sync copied. Failures
/// are logged; the shell still opens.
fn sync_config(
    name: &str,
    parts: Parts,
    with_credentials: bool,
    digest: &str,
    dry_run: bool,
) -> Result<()> {
    if parts.is_none() {
        return Ok(());
    }
    if !dry_run && read_state()?["vms"][name]["synced"] == digest {
        return Ok(());
    }
    if dry_run {
        println!(
            "+ '{}' 'exec' '{name}' '/usr/bin/env' 'SBX_HOST_CONFIG={GUEST_CONFIG}' 'sh' '-c' '<copy your config into the VM>'",
            tart_bin()
        );
        return Ok(());
    }
    let guest = Guest::Tart {
        config: GUEST_CONFIG.into(),
    };
    match run::copy_config(name, &guest)? {
        Some(0) => {}
        _ => {
            crate::log(&format!("could not copy your config into {name}"));
            return Ok(());
        }
    }
    let mut ok = true;
    for agent in rows()
        .into_iter()
        .filter(|a| parts.mcp && a.entry == agents::Entry::Builtin)
    {
        if let Some(mcp) = agent.mcp.first()
            && let Err(e) = run::merge_mcp(name, agent, mcp, with_credentials, &guest)
        {
            ok = false;
            crate::log(&format!(
                "could not add your {} MCP servers to {name}: {e:#}",
                agent.name
            ));
        }
    }
    if ok {
        update_state(|s| {
            if s["vms"][name].is_object() {
                s["vms"][name]["synced"] = json!(digest);
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// The VM record for `name`, if sbx-tools made it.
fn record(state: &Value, name: &str) -> Option<Value> {
    state["vms"].get(name).cloned()
}

pub fn cmd_run(args: &[String]) -> Result<()> {
    check_platform()?;
    let r = parse(args)?;
    check_tart()?;
    let parts = match r.sync {
        Some(p) => p,
        None => match std::env::var(run::SYNC_ENV) {
            Ok(v) if !v.trim().is_empty() => Parts::parse(&v)?,
            _ => Parts::DEFAULT,
        },
    };
    let mut workspaces = workspace_shares(&r.paths)?;
    if let Some(n) = &r.name {
        check_name(n)?;
    }
    let name = r
        .name
        .clone()
        .unwrap_or_else(|| vm_name(&workspaces[0].host));

    let state = read_state()?;
    let list = tart_list()?;
    let existing = record(&state, &name);
    match (&existing, tart_vm(&list, &name)) {
        (None, Some(_)) => bail!(
            "a Tart VM called {name} exists, and sbx-tools didn't make it; pass --name to use \
             another name (sbx-tools never changes VMs it didn't make)"
        ),
        (Some(rec), Some(_)) => {
            let ws = rec["workspace"].as_str().unwrap_or("");
            if Path::new(ws) != workspaces[0].host {
                bail!(
                    "VM {name} already exists for another folder ({ws}); pass --name to use \
                     another VM, or remove it with: sbx-tools macos rm {name}"
                );
            }
            // The shares were fixed when the VM was made.
            workspaces = shares_of(rec)?;
            if r.paths.len() > 1 {
                crate::log(&format!(
                    "{name} exists, so the extra workspaces were ignored; to change them: \
                     sbx-tools macos rm {name}"
                ));
            }
        }
        (Some(_), None) => {
            crate::log(&format!(
                "{name} was removed outside sbx-tools; making it again"
            ));
            if !r.dry_run {
                update_state(|s| {
                    if let Some(vms) = s["vms"].as_object_mut() {
                        vms.remove(&name);
                    }
                    Ok(())
                })?;
            }
        }
        (None, None) => {}
    }
    let exists = existing.is_some() && tart_vm(&list, &name).is_some();
    let vm = tart_vm(&list, &name);
    let running_now = vm.as_ref().is_some_and(|v| v.running);
    if !running_now {
        // Before anything is made: a VM that can't boot is no use.
        let up = running_macos(&list);
        if up.len() >= 2 {
            bail!(
                "two macOS VMs are running ({}), and macOS allows two at once. Stop one \
                 first: sbx-tools macos stop NAME (or tart stop NAME for a VM sbx-tools didn't make)",
                up.join(", ")
            );
        }
        check_softnet()?;
    }

    if !exists {
        ensure_golden(r.dry_run)?;
        let started = Instant::now();
        tart(&["clone", GOLDEN, &name], r.dry_run)?;
        if !r.dry_run {
            let gold = read_state()?["golden"].clone();
            let ws_json: Vec<Value> = workspaces
                .iter()
                .map(|s| {
                    json!({
                        "host": s.host.to_string_lossy(),
                        "guest": s.guest,
                        "read_only": s.read_only,
                    })
                })
                .collect();
            update_state(|s| {
                if !s["vms"].is_object() {
                    s["vms"] = json!({});
                }
                s["vms"][&name] = json!({
                    "workspace": workspaces[0].host.to_string_lossy(),
                    "workspaces": ws_json,
                    "image": gold["image"],
                    "provision": gold["provision"],
                    "created": now(),
                });
                Ok(())
            })?;
            crate::log(&format!(
                "created VM {name} from the base VM ({} s)",
                started.elapsed().as_secs()
            ));
        }
    } else if !golden_current(&state)
        || existing
            .as_ref()
            .is_some_and(|e| e["provision"] != state["golden"]["provision"])
    {
        crate::log(&format!(
            "{name} was made from an older base VM; it keeps running on it (for the new one: \
             sbx-tools macos rm {name}, then run again)"
        ));
    }

    let (config, auth) = stage_vm(&name, parts, r.with_credentials, r.dry_run)?;
    let shares = all_shares(&workspaces, &config, &auth);
    let log = vm_log(&name)?;
    if !running_now {
        let mut child = boot(&name, &shares, &proxy::net_args(), &log, false, r.dry_run)?;
        if !r.dry_run {
            wait_ready(&name, child.as_mut(), &log)?;
            // The VM keeps running when this process execs into the shell.
            std::mem::forget(child);
            update_state(|s| {
                s["vms"][&name]["net"] = json!(NET);
                Ok(())
            })?;
        }
    } else if !r.dry_run {
        wait_ready(&name, None, &log)?;
        if read_state()?["vms"][&name]["net"] != NET {
            crate::log(&format!(
                "{name} was started with open internet access by an older sbx-tools; for the \
                 network policy, restart it: sbx-tools macos stop {name}, then run again"
            ));
        }
    }
    let proxy_url = if r.dry_run {
        println!("+ '<sbx-tools>' 'macos' 'proxy' '{name}'");
        None
    } else {
        let gw = proxy::ensure(&name)?;
        Some(format!("http://{gw}:{}", proxy::port()))
    };
    guest_setup(
        &name,
        &shares,
        r.with_credentials,
        proxy_url.as_deref(),
        r.dry_run,
    )?;
    if !r.dry_run {
        setup_asc(&name)?;
    }
    if let Some(src) = &r.signing {
        import_signing(&name, src, r.dry_run)?;
    }
    let digest = staging_digest(&[&config, &auth], parts, r.with_credentials);
    sync_config(&name, parts, r.with_credentials, &digest, r.dry_run)?;

    crate::log(&format!(
        "network: only the hosts in the policy, through {} (sbx-tools macos policy ls; \
         allow one with sbx-tools macos policy allow HOST)",
        proxy_url.as_deref().unwrap_or("the VM's proxy")
    ));
    let dir = &workspaces[0].guest;
    let script = format!("cd {} && exec /bin/zsh -l", shell_quote(dir));
    let mut cmd = vec![tart_bin(), "exec".into(), "-i".into()];
    if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        cmd.push("-t".into());
    }
    cmd.extend([
        name.clone(),
        "/bin/zsh".into(),
        "-l".into(),
        "-c".into(),
        script,
    ]);
    if r.dry_run {
        let quoted: Vec<String> = cmd.iter().map(|a| format!("'{a}'")).collect();
        println!("+ {}", quoted.join(" "));
        return Ok(());
    }
    let err = Command::new(&cmd[0]).args(&cmd[1..]).exec();
    Err(err).with_context(|| format!("cannot run {}", tart_bin()))
}

/// Import a signing identity (`.p12`) into VM `name`'s login keychain
/// (MV14, opt-in). Unlike the App Store Connect key, `codesign` needs the
/// private key itself, so this copies it into the VM: anything there can
/// sign as that identity until the VM is removed. The `.p12` comes from
/// `op read` or a file; its password from `SBX_TOOLS_P12_PASSWORD` or a
/// prompt. Both reach the VM on stdin and only the keychain keeps them.
fn import_signing(name: &str, source: &str, dry_run: bool) -> Result<()> {
    if dry_run {
        println!(
            "+ '{}' 'exec' '-i' '{name}' '/bin/bash' '-c' '<import the .p12 into the login keychain>'",
            tart_bin()
        );
        return Ok(());
    }
    let p12 = if source.starts_with("op://") {
        let out = Command::new("op")
            .args(["read", source])
            .stdin(Stdio::null())
            .stderr(Stdio::inherit())
            .output()
            .context("cannot run op (1Password CLI) to read the .p12")?;
        if !out.status.success() {
            bail!("op read failed for the .p12");
        }
        out.stdout
    } else {
        std::fs::read(source).with_context(|| format!("cannot read {source}"))?
    };
    let password = match std::env::var("SBX_TOOLS_P12_PASSWORD") {
        Ok(p) => p,
        Err(_) => read_secret_line("password of the .p12 (empty for none): ")?,
    };
    if password.contains('\n') {
        bail!("the .p12 password has a line break");
    }
    use base64::Engine;
    let input = format!(
        "{password}\n{}\n",
        base64::engine::general_purpose::STANDARD.encode(&p12)
    );
    let script = r#"set -eu
IFS= read -r pw
umask 077
mkdir -p "$HOME/.sbx-tools"
f="$HOME/.sbx-tools/signing.p12"
trap 'rm -f "$f"' EXIT
base64 -D > "$f"
kc="$HOME/Library/Keychains/login.keychain-db"
admin="$(cat "$HOME/.sbx-tools/admin-password")"
ids() { security find-identity -p codesigning "$kc" | sed -n 's/^ *[0-9]*) [0-9A-F]* "\(.*\)".*/\1/p' | sort -u; }
before="$(ids)"
security unlock-keychain -p "$admin" "$kc"
if ! out="$(security import "$f" -k "$kc" -P "$pw" -T /usr/bin/codesign -T /usr/bin/productsign -T /usr/bin/productbuild -T /usr/bin/security 2>&1)"; then
  case "$out" in *"already exists"*) ;; *) printf '%s\n' "$out" >&2; exit 1 ;; esac
fi
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$admin" "$kc" > /dev/null
comm -13 <(printf '%s\n' "$before") <(ids)
"#;
    let mut p = Command::new(tart_bin())
        .args(["exec", "-i", name, "/bin/bash", "-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("cannot run {}", tart_bin()))?;
    p.stdin
        .take()
        .context("no stdin")?
        .write_all(input.as_bytes())?;
    let out = p.wait_with_output()?;
    if !out.status.success() {
        bail!("could not import the .p12 into {name} (wrong password?)");
    }
    let ids = String::from_utf8_lossy(&out.stdout);
    let ids: Vec<&str> = ids.lines().filter(|l| !l.is_empty()).collect();
    crate::log(&format!(
        "WARNING: {name}'s keychain now holds the private key of {}: anything running in \
         that VM can sign as it, until sbx-tools macos rm {name}",
        if ids.is_empty() {
            "the .p12".to_string()
        } else {
            ids.join(", ")
        }
    ));
    Ok(())
}

/// Read a line from the terminal without echo.
fn read_secret_line(prompt: &str) -> Result<String> {
    use std::io::BufRead;
    let tty = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .context("no terminal to ask for the .p12 password; set SBX_TOOLS_P12_PASSWORD")?;
    let fd = std::os::fd::AsRawFd::as_raw_fd(&tty);
    // SAFETY: plain termios calls on a terminal this function opened.
    let mut term: libc::termios = unsafe { std::mem::zeroed() };
    let saved = unsafe { libc::tcgetattr(fd, &mut term) } == 0;
    if saved {
        let mut quiet = term;
        quiet.c_lflag &= !libc::ECHO;
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &quiet) };
    }
    let mut w = &tty;
    write!(w, "{prompt}")?;
    w.flush()?;
    let mut line = String::new();
    let read = std::io::BufReader::new(&tty).read_line(&mut line);
    if saved {
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &term) };
    }
    writeln!(w)?;
    read?;
    Ok(line.trim_end_matches(['\n', '\r']).to_string())
}

/// `sbx-tools macos gui NAME`: show VM `name`'s screen, for what can only
/// be done by hand there, like signing in to Xcode with an Apple ID
/// (MV14). Softnet keeps the host out of the VM's own Screen Sharing, so
/// the VM restarts with Virtualization.framework's VNC server on this
/// Mac's loopback, and Screen Sharing opens it. It keeps the screen until
/// it stops; the next start is headless again.
pub fn gui(name: &str) -> Result<()> {
    check_platform()?;
    check_tart()?;
    let state = read_state()?;
    let rec = ours(&state, name)?;
    let list = tart_list()?;
    let vm = tart_vm(&list, name).with_context(|| format!("Tart has no VM called {name}"))?;
    if vm.running {
        crate::log(&format!(
            "restarting {name} with a screen (shells open in it end; run sbx run macos again)"
        ));
        stop(name, None)?;
    } else {
        let up = running_macos(&list);
        if up.len() >= 2 {
            bail!(
                "two macOS VMs are running ({}), and macOS allows two at once. Stop one \
                 first: sbx-tools macos stop NAME",
                up.join(", ")
            );
        }
    }
    check_softnet()?;
    let workspaces = shares_of(&rec)?;
    let dir = run::cache_dir()?.join(name);
    let (config, auth) = (dir.join("config"), dir.join("auth"));
    for d in [&dir, &config, &auth] {
        stage::private_dir(d)?;
    }
    let shares = all_shares(&workspaces, &config, &auth);
    let log = vm_log(name)?;
    let mut child = boot(name, &shares, &proxy::net_args(), &log, true, false)?;
    let url = wait_vnc_url(&log, child.as_mut())?;
    wait_ready(name, child.as_mut(), &log)?;
    std::mem::forget(child);
    update_state(|s| {
        s["vms"][name]["net"] = json!(NET);
        Ok(())
    })?;
    let gw = proxy::ensure(name)?;
    let proxy_url = format!("http://{gw}:{}", proxy::port());
    guest_setup(name, &shares, false, Some(&proxy_url), false)?;
    setup_asc(name)?;
    let open = std::env::var("SBX_TOOLS_OPEN").unwrap_or_else(|_| "open".into());
    let opened = Command::new(&open)
        .arg(&url)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    crate::log(&format!(
        "{name}'s screen {}: {url} (this Mac only). Sign in to Xcode there with \
         Xcode > Settings > Accounts. It keeps the screen until it stops (sbx-tools macos stop \
         {name}); the next start is headless.",
        if opened {
            "is open in Screen Sharing"
        } else {
            "is at"
        }
    ));
    Ok(())
}

/// The `vnc://` URL `tart run --vnc-experimental` prints.
fn wait_vnc_url(log: &Path, mut child: Option<&mut Child>) -> Result<String> {
    let start = Instant::now();
    loop {
        let text = std::fs::read_to_string(log).unwrap_or_default();
        if let Some(url) = text.split_whitespace().find(|w| w.starts_with("vnc://")) {
            return Ok(url.to_string());
        }
        if let Some(c) = child.as_deref_mut()
            && c.try_wait()?.is_some()
        {
            bail!(
                "tart run ended before the screen was up:\n{}",
                log_tail(log)
            );
        }
        if start.elapsed() > Duration::from_secs(120) {
            bail!("no screen after 2 minutes; the VM's log: {}", log.display());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// How VMs boot now: Softnet's default deny with the proxy (MV16). A VM
/// started by an older sbx-tools had open internet access.
const NET: &str = "policy";

/// The workspace shares recorded for a VM.
fn shares_of(rec: &Value) -> Result<Vec<Share>> {
    let list = rec["workspaces"]
        .as_array()
        .context("no workspaces recorded")?;
    Ok(list
        .iter()
        .enumerate()
        .map(|(i, w)| Share {
            tag: format!("sbx-ws{i}"),
            host: PathBuf::from(w["host"].as_str().unwrap_or("")),
            guest: w["guest"].as_str().unwrap_or("").to_string(),
            read_only: w["read_only"] == true,
        })
        .collect())
}

// ---------------------------------------------------------------------------
// sbx-tools macos ls|stop|rm|update

/// The VM `name`, if sbx-tools made it; otherwise an error that says so.
fn ours(state: &Value, name: &str) -> Result<Value> {
    record(state, name).with_context(|| {
        format!(
            "{name} is not a VM sbx-tools made (sbx-tools macos ls lists them); leaving it alone"
        )
    })
}

pub fn ls() -> Result<()> {
    check_platform()?;
    check_tart()?;
    let state = read_state()?;
    let list = tart_list()?;
    let home = stage::home()?;
    let mut rows = vec![[
        "NAME".to_string(),
        "STATUS".into(),
        "WORKSPACE".into(),
        "IMAGE".into(),
    ]];
    if let Some(vms) = state["vms"].as_object() {
        for (name, rec) in vms {
            let status = match tart_vm(&list, name) {
                Some(v) if v.running => "running",
                Some(_) => "stopped",
                None => "missing",
            };
            let mut ws = rec["workspace"].as_str().unwrap_or("").to_string();
            if let Some(rest) = ws.strip_prefix(&*home.to_string_lossy()) {
                ws = format!("~{rest}");
            }
            let mut img = short_image(rec["image"].as_str().unwrap_or(""));
            if rec["provision"] != state["golden"]["provision"]
                || rec["image"] != state["golden"]["image"]
            {
                img.push_str(" (older base)");
            }
            rows.push([name.clone(), status.into(), ws, img]);
        }
    }
    let widths: Vec<usize> = (0..4)
        .map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0))
        .collect();
    for r in &rows {
        let line: Vec<String> = (0..4)
            .map(|i| format!("{:w$}", r[i], w = widths[i]))
            .collect();
        println!("{}", line.join("  ").trim_end());
    }
    Ok(())
}

/// `ghcr.io/cirruslabs/macos-tahoe-xcode@sha256:abcd…` as
/// `macos-tahoe-xcode@sha256:abcdef012345`.
fn short_image(image: &str) -> String {
    let last = image.rsplit('/').next().unwrap_or(image);
    match last.split_once("@sha256:") {
        Some((repo, digest)) => format!("{repo}@sha256:{}", &digest[..digest.len().min(12)]),
        None => last.to_string(),
    }
}

pub fn stop_vm(name: &str) -> Result<()> {
    check_platform()?;
    check_tart()?;
    ours(&read_state()?, name)?;
    match tart_vm(&tart_list()?, name) {
        Some(v) if v.running => stop(name, None),
        Some(_) => {
            crate::log(&format!("{name} is not running"));
            Ok(())
        }
        None => bail!("Tart has no VM called {name}"),
    }
}

pub fn rm(names: &[String]) -> Result<()> {
    check_platform()?;
    check_tart()?;
    let state = read_state()?;
    for name in names {
        ours(&state, name)?;
    }
    let list = tart_list()?;
    for name in names {
        if let Some(v) = tart_vm(&list, name) {
            if v.running {
                stop(name, None)?;
            }
            tart(&["delete", name], false)?;
        }
        update_state(|s| {
            if let Some(vms) = s["vms"].as_object_mut() {
                vms.remove(name);
            }
            Ok(())
        })?;
        let staging = run::cache_dir()?.join(name);
        if staging.exists() {
            std::fs::remove_dir_all(&staging)
                .with_context(|| format!("cannot remove {}", staging.display()))?;
        }
        let _ = std::fs::remove_file(vm_log(name)?);
        crate::log(&format!("removed {name}"));
    }
    Ok(())
}

/// Rebuild the base VM when the image or provisioning changed. Existing
/// VMs keep the base they were made from.
pub fn update(dry_run: bool) -> Result<()> {
    check_platform()?;
    check_tart()?;
    if golden_current(&read_state()?) && tart_vm(&tart_list()?, GOLDEN).is_some() {
        crate::log(&format!(
            "the base VM is up to date ({})",
            short_image(&image())
        ));
        return Ok(());
    }
    ensure_golden(dry_run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_is_installed_or_said_not_to_be() {
        let toml: toml_edit::DocumentMut = AGENTS_TOML.parse().unwrap();
        let tools = toml["tools"].as_table().unwrap();
        for a in agents::AGENTS.iter() {
            if NOT_ON_MACOS.iter().any(|(n, _)| *n == a.name) {
                continue;
            }
            let tool = mise_tool(a.name);
            assert!(
                tools.contains_key(tool),
                "{} ({tool}) not in agents.mise.toml",
                a.name
            );
            assert_eq!(tools[tool]["lazy"].as_bool(), Some(true), "{tool} not lazy");
        }
        for (n, _) in NOT_ON_MACOS {
            assert!(agents::row(n).is_some(), "{n} is not an agent");
        }
        assert!(tools.contains_key("github:rorkai/App-Store-Connect-CLI"));
    }

    #[test]
    fn parses_tart_list() {
        let vms = parse_list(
            r#"[{"Name":"a","State":"running","Source":"local"},
                {"Name":"ghcr.io/x@sha256:1","State":"stopped","Source":"OCI"},
                {"Name":"b","State":"stopped","Source":"local"}]"#,
        )
        .unwrap();
        assert_eq!(vms.len(), 3);
        assert!(vms[0].running && vms[0].local);
        assert!(!vms[1].local);
        assert!(!vms[2].running);
    }

    #[test]
    fn names_vms_after_the_folder() {
        assert_eq!(vm_name(Path::new("/x/My App")), "sbx-macos-my-app");
        assert_eq!(
            vm_name(&PathBuf::from(format!("/x/{}", "a".repeat(90)))).len(),
            63
        );
        assert!(check_name(GOLDEN).is_err() && check_name("-x").is_err());
        assert!(check_name("sbx-macos-ok").is_ok());
    }

    #[test]
    fn workspace_arguments() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sbxm-ws-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let p = tmp.to_str().unwrap();
        let s = workspace_shares(&[p.into(), format!("{p}:/opt/x:ro")]).unwrap();
        assert_eq!(s[0].guest, p);
        assert!(!s[0].read_only);
        assert_eq!(s[1].guest, "/opt/x");
        assert!(s[1].read_only);
        assert_eq!(s[1].arg(), format!("--dir={p}:ro,tag=sbx-ws1"));
        assert!(workspace_shares(&[format!("{p}:rel")]).is_err());
        assert!(workspace_shares(&["/no/such/dir".into()]).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn parses_run_flags() {
        let a: Vec<String> = ["--sync", "skills", "--name=x", "--with-credentials", "ws"]
            .map(String::from)
            .to_vec();
        let r = parse(&a).unwrap();
        assert_eq!(r.name.as_deref(), Some("x"));
        assert!(r.with_credentials && r.sync.unwrap().skills && !r.sync.unwrap().mcp);
        assert_eq!(r.paths, ["ws"]);
        assert!(parse(&["--kit".into()]).is_err());
        assert_eq!(parse(&[]).unwrap().paths, ["."]);
    }

    #[test]
    fn short_images() {
        assert_eq!(short_image(IMAGE), "macos-tahoe-xcode@sha256:f8315a2f627d");
        assert_eq!(short_image("ghcr.io/a/b:1"), "b:1");
    }

    #[test]
    fn vm_limit_errors_are_recognised() {
        assert!(is_vm_limit(
            "The number of VMs exceeds the system limit (other running VMs: a, b)"
        ));
        assert!(!is_vm_limit("Error: disk full"));
    }
}
