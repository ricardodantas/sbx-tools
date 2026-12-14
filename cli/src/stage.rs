//! What leaves the host: the allowlisted agent config, copied into a private
//! staging folder that a sandbox mounts read-only. Design: docs/config-sync.md
//!
//! The staging folder can sit inside a project that a sandbox writes
//! (`.sbx/host-config`, for `sbx env run`), so nothing here follows a
//! symlink at the staging folder or its parent, and the copy only follows
//! links the user made in their own config folders.

use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::BTreeSet;
use std::collections::hash_map::RandomState;
use std::fmt;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::Ipv4Addr;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The templates this CLI ships (images on GHCR, launched by sbx-launch).
pub const TEMPLATES: [&str; 2] = ["omp", "agy"];

/// Paths relative to $HOME, per agent. Folders are copied whole, minus
/// `EXCLUDES`. The `.json` and `.yml` files are config files: without
/// --with-credentials their secrets are removed (`stage_config_file`).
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
const EXCLUDES: [&str; 15] = [
    "*.db",
    "*.db-*",
    "*.sqlite*",
    "*.lock",
    "*credentials*",
    "*oauth*token*",
    ".env",
    ".env.*",
    "*.pem",
    "*.key",
    "*.p12",
    "id_*",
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

/// Most files and folders, and most bytes, one stage copies. A link maze or
/// a huge folder stops staging with an error instead of filling the disk.
const MAX_ENTRIES: usize = 20_000;
const MAX_BYTES: u64 = 256 << 20;
/// Largest config file read whole (to remove secrets or find MCP hosts).
const MAX_CONFIG_BYTES: u64 = 16 << 20;

/// Written into every staging folder: git then ignores the folder's whole
/// content, this file included, wherever the folder is and whatever the
/// project's other ignore files say.
const GITIGNORE: &str = "# Host config staged by sbx-tools. Never commit it.\n*\n";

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

// ---------------------------------------------------------------------------
// Folders a project may control: checked, never followed

/// The user this process runs as.
fn euid() -> u32 {
    // SAFETY: geteuid takes no arguments, has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// `path`'s parent; `.` for a bare name.
fn parent_of(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// Open `dir` as a folder without following a symlink at its last
/// component, and check who owns it: the current user, or also root when
/// `allow_root` (system folders such as /tmp).
fn open_dir_nofollow(dir: &Path, allow_root: bool) -> Result<File> {
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(dir);
    let file = match opened {
        Ok(f) => f,
        Err(e) => {
            if fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink()) {
                bail!(
                    "{} is a symbolic link; sbx-tools does not stage through links \
                     (remove it and run again)",
                    dir.display()
                );
            }
            return Err(e).with_context(|| format!("cannot open the folder {}", dir.display()));
        }
    };
    let owner = file.metadata()?.uid();
    if owner != euid() && !(allow_root && owner == 0) {
        bail!(
            "{} belongs to another user; sbx-tools does not stage into it",
            dir.display()
        );
    }
    Ok(file)
}

/// Create `dir` (mode 0700) unless it exists. Creating never follows a
/// symlink at `dir`; an existing entry is then checked by
/// `open_dir_nofollow`.
fn make_dir(dir: &Path) -> Result<()> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e).with_context(|| format!("cannot create {}", dir.display())),
    }
}

/// Make sure `parent`, the folder a staging folder goes in, is a real folder
/// of the current user (or of root, like /tmp). Missing folders are created.
/// Returns the path to work in: a symlink owned by root (macOS's /tmp) is
/// resolved; any other symlink is refused.
fn checked_parent(parent: &Path) -> Result<PathBuf> {
    if let Ok(meta) = fs::symlink_metadata(parent)
        && meta.file_type().is_symlink()
    {
        if meta.uid() != 0 {
            bail!(
                "{} is a symbolic link; sbx-tools does not stage through links \
                 (remove it and run again)",
                parent.display()
            );
        }
        let real = fs::canonicalize(parent)
            .with_context(|| format!("cannot resolve {}", parent.display()))?;
        open_dir_nofollow(&real, true)?;
        return Ok(real);
    }
    if let Some(up) = parent.parent().filter(|p| !p.as_os_str().is_empty())
        && !up.exists()
    {
        fs::create_dir_all(up).with_context(|| format!("cannot create {}", up.display()))?;
    }
    make_dir(parent)?;
    open_dir_nofollow(parent, true)?;
    Ok(parent.to_path_buf())
}

/// Fail unless `dir` is still the folder `handle` was opened on.
fn same_dir(dir: &Path, handle: &File) -> Result<()> {
    let (now, then) = (fs::symlink_metadata(dir)?, handle.metadata()?);
    if now.file_type().is_symlink() || now.dev() != then.dev() || now.ino() != then.ino() {
        bail!(
            "{} was replaced while sbx-tools was staging; stopped",
            dir.display()
        );
    }
    Ok(())
}

/// 16 hex digits nobody can guess: `RandomState` is seeded from the OS
/// random source.
fn random_suffix() -> String {
    let mut h = RandomState::new().build_hasher();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    h.write_u128(now);
    h.write_u32(std::process::id());
    format!("{:016x}", h.finish())
}

/// A new, empty folder (mode 0700) in `parent`, with a name nobody can
/// guess, created exclusively.
fn new_temp_dir(parent: &Path, stem: &str) -> Result<PathBuf> {
    for _ in 0..16 {
        let path = parent.join(format!(".{stem}.staging-{}", random_suffix()));
        match DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("cannot create {}", path.display())),
        }
    }
    bail!("cannot create a staging folder in {}", parent.display())
}

/// Write a new file; fails when anything, a symlink included, has the name.
fn write_new(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .with_context(|| format!("cannot create {}", path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("cannot write {}", path.display()))
}

/// Put `bytes` at `dir/name`: written to a new file with a name nobody can
/// guess, then renamed over `name`, so a symlink there is replaced, never
/// followed.
pub fn replace_file(dir: &Path, name: &str, bytes: &[u8], mode: u32) -> Result<()> {
    for _ in 0..16 {
        let tmp = dir.join(format!(".{name}.{}", random_suffix()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&tmp)
        {
            Ok(mut file) => {
                let done = file
                    .write_all(bytes)
                    .map_err(anyhow::Error::from)
                    .and_then(|()| fs::rename(&tmp, dir.join(name)).map_err(Into::into));
                if done.is_err() {
                    let _ = fs::remove_file(&tmp);
                }
                return done.with_context(|| format!("cannot write {}", dir.join(name).display()));
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("cannot write in {}", dir.display())),
        }
    }
    bail!("cannot write {}", dir.join(name).display())
}

/// Make `dir` exist as an empty folder with mode 0700, keeping the folder
/// itself, so a running sandbox that mounts it keeps its mount. Returns a
/// handle on it.
fn empty_dir(dir: &Path) -> Result<File> {
    make_dir(dir)?;
    let handle = open_dir_nofollow(dir, false)?;
    // fchmod on the open folder: never through a link.
    handle
        .set_permissions(fs::Permissions::from_mode(0o700))
        .with_context(|| format!("cannot chmod {}", dir.display()))?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        same_dir(dir, &handle)?;
        let path = entry.path();
        // file_type() does not follow links, and remove_dir_all removes a
        // folder's content without following the links in it.
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        }
        .with_context(|| format!("cannot remove {}", path.display()))?;
    }
    Ok(handle)
}

/// Make `dir` a folder of the current user with mode 0700 (created, with
/// its parents, when missing). Refuses a symlink or another user's folder.
pub fn private_dir(dir: &Path) -> Result<()> {
    if let Some(up) = dir.parent().filter(|p| !p.as_os_str().is_empty())
        && !up.exists()
    {
        fs::create_dir_all(up).with_context(|| format!("cannot create {}", up.display()))?;
    }
    make_dir(dir)?;
    open_dir_nofollow(dir, false)?
        .set_permissions(fs::Permissions::from_mode(0o700))
        .with_context(|| format!("cannot chmod {}", dir.display()))
}

/// Make `dir` an empty folder with mode 0700, keeping the folder itself.
/// Refuses a symlink, or a folder of another user, at `dir` or its parent.
pub fn empty_private_dir(dir: &Path) -> Result<()> {
    let name = dir
        .file_name()
        .with_context(|| format!("{} does not name a folder", dir.display()))?;
    let parent = checked_parent(parent_of(dir))?;
    empty_dir(&parent.join(name)).map(drop)
}

/// Create `dir` for `sbx-tools init`: the staging folder, holding only the
/// `.gitignore` that keeps it out of git. Same checks as `stage`.
pub fn prepare_staging_dir(dir: &Path) -> Result<()> {
    let name = dir
        .file_name()
        .with_context(|| format!("{} does not name a folder", dir.display()))?;
    let parent = checked_parent(parent_of(dir))?;
    let dir = parent.join(name);
    make_dir(&dir)?;
    open_dir_nofollow(&dir, false)?;
    replace_file(&dir, ".gitignore", GITIGNORE.as_bytes(), 0o644)
}

// ---------------------------------------------------------------------------
// Copying from the host: links only inside the user's own config folders

/// Staging went over `MAX_ENTRIES` or `MAX_BYTES`: stops the whole stage.
#[derive(Debug)]
struct OverBudget(String);

impl fmt::Display for OverBudget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} makes the staged config larger than {} files or {} MiB; \
             staging stopped (look for a symlink loop or a large folder there)",
            self.0,
            MAX_ENTRIES,
            MAX_BYTES >> 20
        )
    }
}

impl std::error::Error for OverBudget {}

/// Where a walk is. `Own`: in the user's own config folder (`~/.omp`,
/// `~/.gemini`, wherever it really lives), whose symlinks the user made, so
/// they are followed wherever they point. `Linked`: in a folder one of those
/// links led to. A sandbox may be able to write there (a skills repo that is
/// also a workspace), so a link in it is followed only when it stays inside
/// that folder.
#[derive(Clone, Debug)]
enum Scope {
    Own(PathBuf),
    Linked(PathBuf),
}

impl Scope {
    /// The scope at `target` (a resolved path), or None when a link may not
    /// go there.
    fn enter(&self, target: &Path) -> Option<Scope> {
        match self {
            Scope::Own(root) if target.starts_with(root) => Some(self.clone()),
            Scope::Own(_) => Some(Scope::Linked(target.to_path_buf())),
            Scope::Linked(root) => target.starts_with(root).then(|| self.clone()),
        }
    }

    fn root(&self) -> &Path {
        match self {
            Scope::Own(r) | Scope::Linked(r) => r,
        }
    }
}

struct Copier {
    entries: usize,
    bytes: u64,
    max_entries: usize,
    max_bytes: u64,
}

impl Copier {
    fn new() -> Self {
        Copier {
            entries: 0,
            bytes: 0,
            max_entries: MAX_ENTRIES,
            max_bytes: MAX_BYTES,
        }
    }

    fn take(&mut self, src: &Path, bytes: u64) -> Result<()> {
        self.entries += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        if self.entries > self.max_entries || self.bytes > self.max_bytes {
            return Err(OverBudget(src.display().to_string()).into());
        }
        Ok(())
    }

    /// Copy `src` to the new path `dst`, dereferencing the symlinks `scope`
    /// allows and skipping excluded names. `ancestors` holds the (dev, inode)
    /// of the folders the walk is in, so a link back into one is skipped.
    fn copy(
        &mut self,
        src: &Path,
        dst: &Path,
        scope: &Scope,
        ancestors: &mut Vec<(u64, u64)>,
    ) -> Result<()> {
        let name = src.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if excluded(name) {
            return Ok(());
        }
        let lmeta =
            fs::symlink_metadata(src).with_context(|| format!("cannot read {}", src.display()))?;
        let (path, scope) = if lmeta.file_type().is_symlink() {
            let target = fs::canonicalize(src)
                .with_context(|| format!("{} points to nothing", src.display()))?;
            match scope.enter(&target) {
                Some(s) => (target, s),
                None => bail!(
                    "{} points outside {}; links there are not followed",
                    src.display(),
                    scope.root().display()
                ),
            }
        } else {
            (src.to_path_buf(), scope.clone())
        };
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            let id = (meta.dev(), meta.ino());
            if ancestors.contains(&id) {
                bail!("{} loops back into a folder it is in", src.display());
            }
            self.take(src, 0)?;
            DirBuilder::new()
                .mode(0o700)
                .create(dst)
                .with_context(|| format!("cannot create {}", dst.display()))?;
            ancestors.push(id);
            let copied = self.copy_children(&path, dst, &scope, ancestors);
            ancestors.pop();
            copied
        } else if meta.is_file() {
            self.take(src, meta.len())?;
            copy_file(&path, dst, meta.len(), meta.mode())
        } else {
            Ok(())
        }
    }

    fn copy_children(
        &mut self,
        dir: &Path,
        dst: &Path,
        scope: &Scope,
        ancestors: &mut Vec<(u64, u64)>,
    ) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let src = entry.path();
            if let Err(e) = self.copy(&src, &dst.join(entry.file_name()), scope, ancestors) {
                if e.is::<OverBudget>() {
                    return Err(e);
                }
                crate::log(&format!("not copied: {e:#}"));
            }
        }
        Ok(())
    }

    /// Stage one allowlisted config file with its secrets taken out, or
    /// leave it on the host (with a message) when they can't be.
    fn stage_config_file(&mut self, src: &Path, dst: &Path, rel: &str) -> Result<()> {
        let Some(bytes) = read_config(src, true) else {
            bail!(
                "cannot read ~/{rel} (or it is over {} MiB)",
                MAX_CONFIG_BYTES >> 20
            );
        };
        self.take(src, bytes.len() as u64)?;
        let file = format!("~/{rel}");
        let out = if rel.ends_with(".json") {
            let Ok(mut json) = serde_json::from_slice::<Value>(&bytes) else {
                crate::log(&format!(
                    "left {file} on the host: it is not plain JSON, so its secrets can't be \
                     taken out (pass --with-credentials to copy it as it is)"
                ));
                return Ok(());
            };
            let mut found = Scrubbed::default();
            if !scrub_json(&mut json, "", &mut found) {
                json = Value::Object(serde_json::Map::new());
            }
            found.report(&file);
            if found.is_empty() {
                bytes
            } else {
                serde_json::to_vec_pretty(&json)?
            }
        } else {
            let text = String::from_utf8_lossy(&bytes);
            if let Some(why) = yaml_secret(&text) {
                crate::log(&format!(
                    "left {file} on the host: it holds what looks like a secret ({why}); \
                     use an environment variable name or a !command there, or pass \
                     --with-credentials to copy it as it is"
                ));
                return Ok(());
            }
            bytes
        };
        write_new(dst, &out, 0o600)
    }
}

/// Copy the regular file `src` (at most `len` bytes) to the new file `dst`.
fn copy_file(src: &Path, dst: &Path, len: u64, mode: u32) -> Result<()> {
    // O_NONBLOCK: a FIFO swapped in after the check must not hang staging.
    let from = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(src)
        .with_context(|| format!("cannot read {}", src.display()))?;
    if !from.metadata()?.is_file() {
        bail!("{} is not a file", src.display());
    }
    let mut to = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode((mode & 0o755) | 0o600)
        .open(dst)
        .with_context(|| format!("cannot create {}", dst.display()))?;
    std::io::copy(&mut from.take(len), &mut to)
        .with_context(|| format!("cannot copy {}", src.display()))?;
    Ok(())
}

/// Read a whole config file, at most `MAX_CONFIG_BYTES`, or None. With
/// `follow_links` false a symlink at `path` is refused; a FIFO or device
/// never is read.
fn read_config(path: &Path, follow_links: bool) -> Option<Vec<u8>> {
    let flags = libc::O_NONBLOCK | if follow_links { 0 } else { libc::O_NOFOLLOW };
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let mut buf = Vec::new();
    file.take(MAX_CONFIG_BYTES).read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn is_config_file(rel: &str) -> bool {
    [".json", ".yml", ".yaml"].iter().any(|e| rel.ends_with(e))
}

// ---------------------------------------------------------------------------
// Staging

/// Make `out` hold exactly the allowlisted host config for `template`, with
/// secrets in config files taken out. `sbx-tools stage` and `sbx env run`.
pub fn stage(template: &str, out: &Path) -> Result<()> {
    stage_with(template, out, false)
}

/// `stage`; with `with_credentials` the config files are copied as they are
/// (`sbx-tools run --with-credentials`).
pub fn stage_with(template: &str, out: &Path, with_credentials: bool) -> Result<()> {
    let agents = agents_for(template)?;
    let home = home()?;
    let name = out
        .file_name()
        .with_context(|| format!("{} does not name a folder", out.display()))?;
    let parent = checked_parent(parent_of(out))?;
    let out = parent.join(name);
    let tmp = new_temp_dir(&parent, &name.to_string_lossy())?;
    let staged = fill(&tmp, agents, &home, with_credentials).and_then(|()| move_into(&tmp, &out));
    if staged.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    staged
}

/// Copy the config into the new folder `tmp`.
fn fill(tmp: &Path, agents: &[&str], home: &Path, with_credentials: bool) -> Result<()> {
    // First, so an interrupted stage leaves nothing git would pick up.
    write_new(&tmp.join(".gitignore"), GITIGNORE.as_bytes(), 0o644)?;
    let mut copier = Copier::new();
    for agent in agents {
        for rel in allow_list(agent) {
            let src = home.join(rel);
            if fs::metadata(&src).is_err() {
                continue;
            }
            let dst = tmp.join(rel);
            if let Some(p) = dst.parent() {
                DirBuilder::new().recursive(true).mode(0o700).create(p)?;
            }
            let copied = if !with_credentials && is_config_file(rel) {
                copier.stage_config_file(&src, &dst, rel)
            } else {
                start_scope(home, rel, &src)
                    .and_then(|scope| copier.copy(&src, &dst, &scope, &mut Vec::new()))
            };
            if let Err(e) = copied {
                if e.is::<OverBudget>() {
                    return Err(e);
                }
                crate::log(&format!("could not copy ~/{rel}: {e:#}"));
            }
        }
    }
    if agents.contains(&"claude") {
        stage_claude_mcp(home, tmp, false)?;
    }
    write_new(
        &tmp.join(".sbx-meta"),
        format!("host_home={}\n", home.display()).as_bytes(),
        0o600,
    )
}

/// The scope a walk of `~/rel` starts in: `Own` inside the agent's config
/// folder (the first component of `rel`), `Linked` when `~/rel` really lives
/// elsewhere.
fn start_scope(home: &Path, rel: &str, src: &Path) -> Result<Scope> {
    let top = rel.split('/').next().unwrap_or(rel);
    let root = fs::canonicalize(home.join(top))?;
    let real = fs::canonicalize(src)?;
    Ok(Scope::Own(root).enter(&real).unwrap_or(Scope::Linked(real)))
}

/// Empty `out` in place and move `tmp`'s content into it.
fn move_into(tmp: &Path, out: &Path) -> Result<()> {
    let handle = empty_dir(out)?;
    for entry in fs::read_dir(tmp)? {
        let entry = entry?;
        same_dir(out, &handle)?;
        fs::rename(entry.path(), out.join(entry.file_name()))
            .with_context(|| format!("cannot move staged config into {}", out.display()))?;
    }
    fs::remove_dir(tmp).with_context(|| format!("cannot remove {}", tmp.display()))
}

/// Stage host sign-ins into `out` (emptied first). A dry run runs no host
/// program (`omp auth export`).
pub fn stage_credentials(template: &str, out: &Path, dry_run: bool) -> Result<()> {
    let home = home()?;
    empty_private_dir(out)?;
    for rel in CREDENTIAL_FILES {
        let src = home.join(rel);
        if !src.is_file() {
            continue;
        }
        let dst = out.join(rel);
        if let Some(p) = dst.parent() {
            DirBuilder::new().recursive(true).mode(0o700).create(p)?;
        }
        fs::copy(&src, &dst)?;
        fs::set_permissions(&dst, fs::Permissions::from_mode(0o600))?;
    }
    if template == "claude" {
        stage_claude_mcp(&home, out, true)?;
    }
    if template == "omp" {
        if dry_run {
            crate::log("dry run: not running omp auth export");
            return Ok(());
        }
        // In the private auth folder, not the project: omp loads project
        // config and extensions from the folder it runs in.
        let exported = Command::new("omp")
            .args(["auth", "export"])
            .current_dir(out)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        if let Ok(o) = exported
            && o.status.success()
        {
            write_new(&out.join("omp-auth.json"), &o.stdout, 0o600)?;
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
/// sandbox doesn't have. Secrets (`headers`, credentials in the URL) are
/// kept only for the credentials folder (--with-credentials).
fn stage_claude_mcp(home: &Path, out: &Path, keep_secrets: bool) -> Result<()> {
    let Ok(text) = fs::read_to_string(home.join(".claude.json")) else {
        return Ok(());
    };
    let json: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            crate::log(&format!("could not read ~/.claude.json: {e}"));
            return Ok(());
        }
    };
    let mut servers = serde_json::Map::new();
    let mut found = Scrubbed::default();
    if let Some(map) = json.get("mcpServers").and_then(|v| v.as_object()) {
        for (name, server) in map {
            let Some(mut server) = server.as_object().cloned() else {
                continue;
            };
            // sbx's own gateway entry is the sandbox's, never the host's.
            if name == "mcp-gateway" || !server.get("url").is_some_and(|u| u.is_string()) {
                continue;
            }
            if !keep_secrets {
                // Always dropped, as documented, so not reported.
                server.remove("headers");
                let mut entry = Value::Object(server);
                if !scrub_json(&mut entry, name, &mut found) {
                    found.dropped.insert(name.clone());
                    continue;
                }
                servers.insert(name.clone(), entry);
            } else {
                servers.insert(name.clone(), server.into());
            }
        }
    }
    found.report("~/.claude.json");
    if servers.is_empty() {
        return Ok(());
    }
    let file = out.join(CLAUDE_MCP);
    if let Some(p) = file.parent() {
        DirBuilder::new().recursive(true).mode(0o700).create(p)?;
    }
    write_new(
        &file,
        serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": servers }))?.as_bytes(),
        0o600,
    )
}

// ---------------------------------------------------------------------------
// Secrets in config files

/// What `scrub_json` took out, by name only (never a value).
#[derive(Default)]
struct Scrubbed {
    /// Keys removed, `server.key` or `key`.
    removed: BTreeSet<String>,
    /// MCP servers whose URL lost its user name, password or query string.
    urls: BTreeSet<String>,
    /// MCP servers left out: their URL path looks like it holds a token.
    dropped: BTreeSet<String>,
}

impl Scrubbed {
    fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.urls.is_empty() && self.dropped.is_empty()
    }

    fn report(&self, file: &str) {
        let list = |s: &BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>().join(", ");
        if !self.removed.is_empty() {
            crate::log(&format!(
                "{file}: left out secret values ({}); pass --with-credentials to copy them",
                list(&self.removed)
            ));
        }
        if !self.urls.is_empty() {
            crate::log(&format!(
                "{file}: removed the user name, password or query string from the URL of {} \
                 (pass --with-credentials to keep them)",
                list(&self.urls)
            ));
        }
        if !self.dropped.is_empty() {
            crate::log(&format!(
                "{file}: left out MCP server {}: its URL looks like it holds a token \
                 (pass --with-credentials to use it)",
                list(&self.dropped)
            ));
        }
    }
}

/// Keys whose string value is a server URL.
const URL_KEYS: [&str; 3] = ["url", "serverUrl", "httpUrl"];

/// Take secrets out of a parsed config file: `headers` and `env` entries,
/// secret-named keys (`apiKey`, `token`, `password`, ...) whose value is
/// not a reference (an environment variable name, `${VAR}`, `!command`),
/// and credentials in server URLs. Returns false when `value`, an object,
/// must go entirely (a server whose URL path looks like a token). `ctx` is
/// the key `value` sits under, for messages.
fn scrub_json(value: &mut Value, ctx: &str, found: &mut Scrubbed) -> bool {
    match value {
        Value::Object(map) => {
            let mut keep = true;
            map.retain(|key, child| {
                if key == "headers" || key == "env" {
                    match child {
                        Value::Object(entries) => entries.retain(|name, v| {
                            let ok = match v {
                                Value::String(s) => harmless(s),
                                Value::Number(_) | Value::Bool(_) | Value::Null => true,
                                _ => false,
                            };
                            if !ok {
                                found
                                    .removed
                                    .insert(qualified(ctx, &format!("{key}.{name}")));
                            }
                            ok
                        }),
                        _ => {
                            found.removed.insert(qualified(ctx, key));
                            return false;
                        }
                    }
                    return true;
                }
                if secret_name(key) {
                    let ok = match child {
                        Value::String(s) => harmless(s),
                        Value::Number(_) | Value::Bool(_) | Value::Null => true,
                        _ => false,
                    };
                    if !ok {
                        found.removed.insert(qualified(ctx, key));
                    }
                    return ok;
                }
                if URL_KEYS.contains(&key.as_str())
                    && let Value::String(url) = child
                {
                    match scrub_url(url) {
                        UrlScrub::Same => {}
                        UrlScrub::Clean(clean) => {
                            found.urls.insert(if ctx.is_empty() {
                                key.clone()
                            } else {
                                ctx.into()
                            });
                            *url = clean;
                        }
                        UrlScrub::Token => keep = false,
                    }
                    return true;
                }
                if !scrub_json(child, key, found) {
                    found.dropped.insert(key.clone());
                    return false;
                }
                true
            });
            keep
        }
        Value::Array(items) => {
            items.retain_mut(|v| scrub_json(v, ctx, found));
            true
        }
        _ => true,
    }
}

fn qualified(ctx: &str, key: &str) -> String {
    if ctx.is_empty() {
        key.to_string()
    } else {
        format!("{ctx}.{key}")
    }
}

/// Whether a key names a secret: `apiKey`, `api_key`, `clientSecret`,
/// `password`, `Authorization`, `accessToken`, ... but not `maxTokens`.
fn secret_name(key: &str) -> bool {
    let k: String = key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    const WORDS: [&str; 9] = [
        "apikey",
        "secret",
        "password",
        "passwd",
        "authorization",
        "bearer",
        "credential",
        "privatekey",
        "accesskey",
    ];
    WORDS.iter().any(|w| k.contains(w))
        || (k.contains("token") && !k.ends_with("tokens") && !k.contains("tokenizer"))
}

/// A value that names a secret without holding it: empty, a number or
/// boolean, an environment variable name (`GITHUB_TOKEN`), a `!command`, or
/// `${VAR}` references around short words (`Bearer ${TOKEN}`).
fn harmless(value: &str) -> bool {
    let v = value.trim();
    v.is_empty()
        || v.starts_with('!')
        || env_name(v)
        || matches!(v, "true" | "false" | "null" | "~" | "none")
        || v.parse::<f64>().is_ok()
        || (v.contains('$') && !long_word(&strip_refs(v)))
}

fn env_name(v: &str) -> bool {
    let b = v.as_bytes();
    !b.is_empty()
        && (b[0].is_ascii_uppercase() || b[0] == b'_')
        && b.iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_')
        && (v.contains('_') || v.len() <= 16)
}

/// `v` without its `${...}` and `$NAME` references.
fn strip_refs(v: &str) -> String {
    let mut out = String::new();
    let mut rest = v;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        rest = if let Some(inner) = after.strip_prefix('{') {
            inner.find('}').map_or("", |j| &inner[j + 1..])
        } else {
            let n = after
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(after.len());
            &after[n..]
        };
    }
    out.push_str(rest);
    out
}

/// Whether `v` has 8 or more letters and digits in a row.
fn long_word(v: &str) -> bool {
    v.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w.len() >= 8)
}

enum UrlScrub {
    Same,
    Clean(String),
    Token,
}

/// A URL without its user name, password, query string and fragment, or
/// `Token` when a path segment looks like a secret that can't be taken out.
fn scrub_url(url: &str) -> UrlScrub {
    let Some((scheme, rest)) = url.split_once("://") else {
        return UrlScrub::Same;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let path = &tail[..tail.find(['?', '#']).unwrap_or(tail.len())];
    if path.split('/').any(token_like) {
        return UrlScrub::Token;
    }
    let clean = format!("{scheme}://{host}{path}");
    if clean == url {
        UrlScrub::Same
    } else {
        UrlScrub::Clean(clean)
    }
}

/// A path segment that looks like a key: a UUID, or 16 or more letters and
/// digits in a row with both kinds in them.
fn token_like(segment: &str) -> bool {
    let b = segment.as_bytes();
    let uuid = b.len() == 36
        && b.iter().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                *c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        });
    uuid || segment
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| {
            w.len() >= 16
                && w.bytes().any(|c| c.is_ascii_digit())
                && w.bytes().any(|c| c.is_ascii_alphabetic())
        })
}

/// Why a YAML config file must stay on the host, or None. There is no YAML
/// parser here, so a file with a secret is kept back whole rather than
/// edited: a secret-named key with a literal value, any key with a literal
/// value under `headers:` or `env:`, or a URL with credentials in it. Block
/// and flow style both count.
fn yaml_secret(text: &str) -> Option<String> {
    // Indent of an open `headers:` or `env:` block.
    let mut block: Option<usize> = None;
    for line in text.lines() {
        let body = strip_yaml_comment(line);
        if body.trim().is_empty() {
            continue;
        }
        let indent = body.len() - body.trim_start().len();
        if block.is_some_and(|b| indent <= b) {
            block = None;
        }
        if let Some(why) = url_secret(body) {
            return Some(why.into());
        }
        let mut flow_block = false;
        for (key, value) in yaml_pairs(body) {
            if key == "headers" || key == "env" {
                if value.is_empty() {
                    block = Some(indent);
                } else if value == "{" {
                    flow_block = true;
                }
                continue;
            }
            let in_block = block.is_some() || flow_block;
            if (secret_name(&key) || in_block)
                && !value.is_empty()
                && value != "{"
                && !harmless(&value)
            {
                return Some(format!("a value for {key}"));
            }
        }
    }
    None
}

/// `line` up to a `#` comment (one that starts the line or follows a space,
/// outside quotes).
fn strip_yaml_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' && prev.is_whitespace() => return &line[..i],
            None => {}
        }
        prev = c;
    }
    line
}

/// The `key: value` pairs on one YAML line, block or flow style. A value
/// that opens a flow mapping or sequence is given as `{`.
fn yaml_pairs(line: &str) -> Vec<(String, String)> {
    let bytes = line.as_bytes();
    let mut pairs = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            b':' if bytes.get(i + 1).is_none_or(|n| n.is_ascii_whitespace()) => {
                let key = line[..i]
                    .trim_end()
                    .trim_end_matches(['"', '\''])
                    .rsplit(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
                    .next()
                    .unwrap_or_default()
                    .to_string();
                let rest = line[i + 1..].trim_start();
                let value = if rest.starts_with(['{', '[']) {
                    "{".to_string()
                } else {
                    let stop = if depth > 0 {
                        rest.find([',', '}', ']']).unwrap_or(rest.len())
                    } else {
                        rest.len()
                    };
                    rest[..stop].trim().trim_matches(['"', '\'']).to_string()
                };
                if !key.is_empty() {
                    pairs.push((key, value));
                }
            }
            _ => {}
        }
        i += 1;
    }
    pairs
}

/// Why a URL in `text` carries credentials: a user name and password, a
/// key in its query string, or a path segment that looks like a token.
fn url_secret(text: &str) -> Option<&'static str> {
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let after = &rest[i + 3..];
        let end = after
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '}' | ']'))
            .unwrap_or(after.len());
        let url = &after[..end];
        let authority = &url[..url.find(['/', '?', '#']).unwrap_or(url.len())];
        if authority.contains('@') {
            return Some("a URL with a user name and password");
        }
        if let Some((path, query)) = url.split_once('?') {
            let secret_param = query.split('&').any(|p| {
                let name = p.split('=').next().unwrap_or_default();
                secret_name(name)
                    || matches!(
                        name.to_ascii_lowercase().as_str(),
                        "key" | "sig" | "signature" | "code" | "auth"
                    )
            });
            if secret_param {
                return Some("a URL with a key in its query string");
            }
            if path.split('/').any(token_like) {
                return Some("a URL that looks like it holds a token");
            }
        } else if url.split('/').any(token_like) {
            return Some("a URL that looks like it holds a token");
        }
        rest = &after[end..];
    }
    None
}

// ---------------------------------------------------------------------------
// MCP hosts for the sandbox network policy

/// The MCP config files `stage` writes, relative to a staging folder. Only
/// these grant network access: files of the same name in skill or agent
/// packages don't.
const MCP_FILES: [&str; 4] = [
    ".omp/agent/mcp.json",
    ".gemini/config/mcp_config.json",
    ".gemini/antigravity/mcp_config.json",
    CLAUDE_MCP,
];

/// The URLs of the servers under `mcpServers` (`url`, `serverUrl`,
/// `httpUrl`). `skip` names a server to leave out.
fn server_urls(json: &Value, skip: Option<&str>) -> Vec<String> {
    let Some(servers) = json.get("mcpServers").and_then(Value::as_object) else {
        return Vec::new();
    };
    servers
        .iter()
        .filter(|(name, _)| Some(name.as_str()) != skip)
        .flat_map(|(_, server)| URL_KEYS.iter().filter_map(|k| server.get(*k)?.as_str()))
        .map(str::to_string)
        .collect()
}

fn hosts_in(bytes: Option<Vec<u8>>, skip: Option<&str>) -> Vec<String> {
    bytes
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .map(|json| server_urls(&json, skip))
        .unwrap_or_default()
        .iter()
        .filter_map(|u| host_port(u))
        .collect()
}

/// Remote MCP hosts in the user's own config on the host ($HOME), for every
/// agent sbx-tools stages.
fn own_mcp_hosts(home: &Path) -> BTreeSet<String> {
    let mut hosts: BTreeSet<String> = MCP_FILES[..3]
        .iter()
        .flat_map(|rel| hosts_in(read_config(&home.join(rel), true), None))
        .collect();
    hosts.extend(hosts_in(
        read_config(&home.join(".claude.json"), true),
        Some("mcp-gateway"),
    ));
    hosts
}

/// Remote MCP hosts, as `host:port`, sorted: those named by the MCP config
/// files in the staging folders `dirs` that the user's own host config also
/// names. A staging folder in a project can be written by a sandbox; a host
/// only it names is skipped, with a message.
pub fn mcp_hosts(dirs: &[&Path]) -> Result<Vec<String>> {
    let own = own_mcp_hosts(&home()?);
    let mut hosts = BTreeSet::new();
    for dir in dirs {
        for rel in MCP_FILES {
            for host in hosts_in(read_config(&dir.join(rel), false), None) {
                if own.contains(&host) {
                    hosts.insert(host);
                } else {
                    crate::log(&format!(
                        "skipped MCP host {host} in {}: your own MCP config doesn't name it",
                        dir.join(rel).display()
                    ));
                }
            }
        }
    }
    Ok(hosts.into_iter().collect())
}

/// `host:port` of an http(s) URL, for `sbx policy allow network`: a public
/// DNS name or public IPv4 address only. No wildcards, commas, user names,
/// IPv6 literals, localhost, or private, loopback or link-local addresses.
fn host_port(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme.to_ascii_lowercase().as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if hostport.starts_with('[') {
        return None;
    }
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok().filter(|p| *p != 0)?),
        None => (hostport, default),
    };
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    public_host(&host).then(|| format!("{host}:{port}"))
}

fn public_host(host: &str) -> bool {
    if host.len() > 253 || !host.contains('.') || host.ends_with(".localhost") {
        return false;
    }
    let labels_ok = host.split('.').all(|l| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    });
    if !labels_ok {
        return false;
    }
    if host
        .rsplit('.')
        .next()
        .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()))
    {
        return host.parse::<Ipv4Addr>().is_ok_and(public_ipv4);
    }
    true
}

fn public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || (a == 100 && (64..128).contains(&b))
        || a >= 240)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder under the system temp dir, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("sbx-tools-test-{}", random_suffix()));
            fs::create_dir(&p).unwrap();
            TempDir(fs::canonicalize(&p).unwrap())
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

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
    fn excludes_common_secret_files() {
        for name in [
            ".env",
            ".env.local",
            "server.pem",
            "tls.key",
            "id_ed25519",
            "c.p12",
        ] {
            assert!(excluded(name), "{name} should be excluded");
        }
        assert!(!excluded("SKILL.md"));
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
        assert_eq!(
            host_port("https://user:pw@d.example.com/x").as_deref(),
            Some("d.example.com:443")
        );
        assert_eq!(host_port("http://8.8.8.8/x").as_deref(), Some("8.8.8.8:80"));
        assert_eq!(host_port("npx foo"), None);
    }

    #[test]
    fn host_port_refuses_local_wildcard_and_odd_hosts() {
        for url in [
            "http://localhost:3000",
            "http://127.0.0.1:3000",
            "http://0.0.0.0/",
            "http://10.1.2.3/",
            "http://192.168.1.2/",
            "http://172.16.0.1/",
            "http://169.254.169.254/latest",
            "http://100.100.1.1/",
            "http://[::1]:8080/",
            "http://[fe80::1]/",
            "https://*.example.com/",
            "https://a.example.com,b.example.com/",
            "https://evil.example.com:0/",
            "https://a.example.com:99999/",
            "http://gw",
            "http://0x7f.1/",
            "http://app.localhost/",
            "ftp://files.example.com/",
        ] {
            assert_eq!(host_port(url), None, "{url}");
        }
    }

    #[test]
    fn scrub_url_strips_userinfo_query_and_fragment() {
        let UrlScrub::Clean(c) = scrub_url("https://u:p@mcp.example.org/mcp?api_key=K#x") else {
            panic!("not cleaned");
        };
        assert_eq!(c, "https://mcp.example.org/mcp");
        assert!(matches!(
            scrub_url("https://mcp.example.org/mcp"),
            UrlScrub::Same
        ));
    }

    #[test]
    fn scrub_url_drops_path_tokens() {
        for url in [
            "https://mcp.example.com/s/aB3dE5fG7hJ9kL1mN3pQ/mcp",
            "https://mcp.example.com/server/123e4567-e89b-12d3-a456-426614174000/mcp",
        ] {
            assert!(matches!(scrub_url(url), UrlScrub::Token), "{url}");
        }
        for url in [
            "https://mcp.example.com/v1/mcp",
            "https://example.com/server-everything-2025/mcp",
        ] {
            assert!(!matches!(scrub_url(url), UrlScrub::Token), "{url}");
        }
    }

    #[test]
    fn secret_names() {
        for k in [
            "apiKey",
            "api_key",
            "clientSecret",
            "Authorization",
            "accessToken",
            "token",
        ] {
            assert!(secret_name(k), "{k}");
        }
        for k in ["maxTokens", "url", "tokenizer", "model", "name"] {
            assert!(!secret_name(k), "{k}");
        }
    }

    #[test]
    fn harmless_values_are_references() {
        for v in [
            "MY_GATEWAY_API_KEY",
            "!op read op://v/i/f",
            "${TOKEN}",
            "Bearer ${ACME_TOKEN}",
            "",
            "8192",
        ] {
            assert!(harmless(v), "{v}");
        }
        for v in [
            "sk-live-0123456789abcdef",
            "Bearer abcdef0123456789",
            "hunter2hunter2",
        ] {
            assert!(!harmless(v), "{v}");
        }
    }

    #[test]
    fn scrub_json_takes_out_secrets_and_keeps_the_rest() {
        let mut v: Value = serde_json::json!({"mcpServers": {
            "a": {"type": "http", "url": "https://u:p@a.example.com/mcp?key=K",
                  "headers": {"Authorization": "Bearer DUMMY-H", "X-Ref": "${REF}"}},
            "b": {"command": "npx", "args": ["x"], "env": {"API_KEY": "DUMMY-E", "MODE": "MODE_VAR"}},
            "c": {"url": "https://c.example.com/s/aB3dE5fG7hJ9kL1mN3pQ/mcp"},
            "d": {"url": "https://d.example.com/mcp", "apiKey": "DUMMY-K", "maxTokens": 10}
        }});
        let mut found = Scrubbed::default();
        assert!(scrub_json(&mut v, "", &mut found));
        let s = v.to_string();
        for secret in ["DUMMY-H", "DUMMY-E", "DUMMY-K", "u:p@", "key=K", "aB3dE5"] {
            assert!(!s.contains(secret), "{secret} left in {s}");
        }
        assert_eq!(v["mcpServers"]["a"]["url"], "https://a.example.com/mcp");
        assert_eq!(v["mcpServers"]["a"]["headers"]["X-Ref"], "${REF}");
        assert_eq!(v["mcpServers"]["b"]["env"]["MODE"], "MODE_VAR");
        assert_eq!(v["mcpServers"]["d"]["maxTokens"], 10);
        assert!(v["mcpServers"].get("c").is_none());
        assert!(found.dropped.contains("c"));
    }

    #[test]
    fn yaml_with_literal_keys_stays_on_the_host() {
        let block = "providers:\n  gw:\n    baseUrl: https://gw.example.com/v1\n    apiKey: sk-DUMMY0123456789\n";
        assert!(yaml_secret(block).is_some());
        let flow =
            "providers: {gw: {baseUrl: https://gw.example.com, apiKey: sk-DUMMY0123456789}}\n";
        assert!(yaml_secret(flow).is_some());
        let headers = "providers:\n  gw:\n    headers:\n      X-Custom: dummyvalue0123\n";
        assert!(yaml_secret(headers).is_some());
        let url = "providers:\n  gw:\n    baseUrl: https://gw.example.com/v1?key=DUMMY\n";
        assert!(yaml_secret(url).is_some());
    }

    #[test]
    fn yaml_with_references_is_staged() {
        let refs = "providers:\n  gw:\n    baseUrl: https://gw.example.com/v1\n    apiKey: MY_GATEWAY_API_KEY # env var\n    models:\n      - id: fast\n        maxTokens: 8192\n  other:\n    apiKey: \"!op read op://v/i/f\"\nhotkeys: {submit: enter}\n";
        assert_eq!(yaml_secret(refs), None);
    }

    #[test]
    fn copy_skips_links_out_of_a_linked_folder_and_loops() {
        let t = TempDir::new();
        let repo = t.0.join("repo");
        fs::create_dir_all(repo.join("sub")).unwrap();
        fs::write(repo.join("sub/ok.md"), "ok").unwrap();
        fs::write(t.0.join("secret.txt"), "DUMMY").unwrap();
        std::os::unix::fs::symlink("../secret.txt", repo.join("leak.txt")).unwrap();
        std::os::unix::fs::symlink(".", repo.join("loop")).unwrap();
        std::os::unix::fs::symlink("sub/ok.md", repo.join("inside.md")).unwrap();
        let dst = t.0.join("out");
        let mut c = Copier::new();
        let scope = Scope::Linked(repo.clone());
        c.copy(&repo, &dst, &scope, &mut Vec::new()).unwrap();
        assert!(dst.join("sub/ok.md").is_file());
        assert!(dst.join("inside.md").is_file());
        assert!(!dst.join("leak.txt").exists());
        assert!(!dst.join("loop").exists());
    }

    #[test]
    fn copy_stops_over_budget() {
        let t = TempDir::new();
        let src = t.0.join("src");
        fs::create_dir(&src).unwrap();
        for i in 0..5 {
            fs::write(src.join(format!("f{i}")), "x").unwrap();
        }
        let mut c = Copier::new();
        c.max_entries = 3;
        let err = c
            .copy(
                &src,
                &t.0.join("out"),
                &Scope::Linked(src.clone()),
                &mut Vec::new(),
            )
            .unwrap_err();
        assert!(err.is::<OverBudget>());
    }

    #[test]
    fn empty_private_dir_refuses_a_symlink() {
        let t = TempDir::new();
        let victim = t.0.join("victim");
        fs::create_dir(&victim).unwrap();
        fs::write(victim.join("keep"), "x").unwrap();
        std::os::unix::fs::symlink(&victim, t.0.join("link")).unwrap();
        assert!(empty_private_dir(&t.0.join("link")).is_err());
        assert!(victim.join("keep").is_file());
    }
}
