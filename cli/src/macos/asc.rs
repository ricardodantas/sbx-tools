//! App Store Connect sign-in for macOS VMs without the key in the VM
//! (MV11 to MV13, Phase 5). The user's `.p8` key stays on the host, read
//! when needed from a 1Password reference, a command or a file
//! (`sbx-tools macos secret set-asc`); sbx-tools stores only the IDs and
//! where to read it. Each VM gets a placeholder key of its own, under the
//! real key ID, and a placeholder token signed with it. The VM's proxy
//! decrypts only App Store Connect's hosts (with a CA limited to them by
//! name constraints, trusted in the VM), and replaces a token the VM's
//! placeholder signed by the same claims signed with the real key (P8).
//! Any other bearer token is refused there. Logs never hold a token.

use super::proxy::{Head, read_head};
use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{
    self, ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The hosts whose tokens are swapped (P8, P12); everything else is
/// tunnelled. The CA can sign for nothing else.
pub const SWAP_HOSTS: [&str; 3] = [
    "api.appstoreconnect.apple.com",
    "appstoreconnect.apple.com",
    "contentdelivery.itunes.apple.com",
];
/// The CA's name constraints: these names and the names under them.
const PERMITTED: [&str; 2] = [
    "appstoreconnect.apple.com",
    "contentdelivery.itunes.apple.com",
];
const AUDIENCE: &str = "appstoreconnect-v1";
/// Apple accepts tokens of at most 20 minutes.
const MAX_TTL: u64 = 20 * 60;

pub fn swaps(host: &str, port: u16) -> bool {
    port == 443 && SWAP_HOSTS.contains(&host.to_ascii_lowercase().as_str())
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `~/.config/sbx-tools/macos`, mode 700.
fn config_dir() -> Result<PathBuf> {
    let dir = super::policy::user_file()?
        .parent()
        .context("no folder")?
        .to_path_buf();
    crate::stage::private_dir(&dir)?;
    Ok(dir)
}

// ---------------------------------------------------------------------------
// The CA

/// The proxy's CA, made once per host: a P-256 key that stays in
/// `~/.config/sbx-tools/macos/ca-key.pem` (mode 600) and a certificate
/// that may sign only for App Store Connect's hosts. Returns the
/// certificate (PEM), which provisioning trusts in the base VM.
pub fn ensure_ca() -> Result<String> {
    let dir = config_dir()?;
    let (cert_path, key_path) = (dir.join("ca.pem"), dir.join("ca-key.pem"));
    if let (Ok(cert), true) = (std::fs::read_to_string(&cert_path), key_path.is_file()) {
        return Ok(cert);
    }
    let key = rcgen::KeyPair::generate().context("cannot make the CA key")?;
    let mut params = rcgen::CertificateParams::default();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "sbx-tools macOS VM proxy CA");
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Constrained(0));
    params.key_usages = vec![
        rcgen::KeyUsagePurpose::KeyCertSign,
        rcgen::KeyUsagePurpose::CrlSign,
    ];
    params.name_constraints = Some(rcgen::NameConstraints {
        permitted_subtrees: PERMITTED
            .iter()
            .map(|d| rcgen::GeneralSubtree::DnsName((*d).to_string()))
            .collect(),
        excluded_subtrees: Vec::new(),
    });
    let start = time::OffsetDateTime::now_utc() - time::Duration::days(1);
    params.not_before = start;
    params.not_after = start + time::Duration::days(3650);
    let cert = params.self_signed(&key).context("cannot make the CA")?;
    crate::stage::replace_file(&dir, "ca-key.pem", key.serialize_pem().as_bytes(), 0o600)?;
    crate::stage::replace_file(&dir, "ca.pem", cert.pem().as_bytes(), 0o644)?;
    Ok(cert.pem())
}

/// A certificate for `host`, signed by the CA (cached per proxy).
fn leaf_for(host: &str) -> Result<Arc<rustls::sign::CertifiedKey>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<rustls::sign::CertifiedKey>>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(k) = cache
        .lock()
        .map_err(|_| anyhow::anyhow!("poisoned"))?
        .get(host)
    {
        return Ok(Arc::clone(k));
    }
    let dir = config_dir()?;
    let ca_pem = std::fs::read_to_string(dir.join("ca.pem")).context("no proxy CA")?;
    let ca_key = rcgen::KeyPair::from_pem(&std::fs::read_to_string(dir.join("ca-key.pem"))?)
        .context("cannot read the CA key")?;
    let issuer = rcgen::Issuer::from_ca_cert_pem(&ca_pem, ca_key).context("cannot read the CA")?;
    let key = rcgen::KeyPair::generate()?;
    let mut params = rcgen::CertificateParams::new(vec![host.to_string()])?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, host);
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;
    let start = time::OffsetDateTime::now_utc() - time::Duration::days(1);
    params.not_before = start;
    params.not_after = start + time::Duration::days(30);
    let cert = params.signed_by(&key, &issuer)?;
    let signing = provider()
        .key_provider
        .load_private_key(rustls::pki_types::PrivateKeyDer::Pkcs8(
            key.serialize_der().into(),
        ))
        .map_err(|e| anyhow::anyhow!("leaf key: {e}"))?;
    let certified = Arc::new(rustls::sign::CertifiedKey::new(
        vec![cert.der().clone()],
        signing,
    ));
    cache
        .lock()
        .map_err(|_| anyhow::anyhow!("poisoned"))?
        .insert(host.to_string(), Arc::clone(&certified));
    Ok(certified)
}

// ---------------------------------------------------------------------------
// The stored key: IDs and where to read it, never the key

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A 1Password reference, read with the host's `op read`.
    Ref(String),
    /// A program that prints the key.
    Command(String),
    File(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secret {
    pub key_id: String,
    pub issuer_id: String,
    /// `team` or `individual` (individual keys sign with `sub: "user"`).
    pub key_type: String,
    pub source: Source,
}

fn secrets_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("secrets.toml"))
}

pub fn load_secret() -> Option<Secret> {
    let text = std::fs::read_to_string(secrets_file().ok()?).ok()?;
    let doc: toml_edit::DocumentMut = text.parse().ok()?;
    let t = doc.get("asc")?.as_table()?;
    let s = |k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_string);
    let source = match s("source")?.as_str() {
        "ref" => Source::Ref(s("value")?),
        "command" => Source::Command(s("value")?),
        "file" => Source::File(s("value")?),
        _ => return None,
    };
    Some(Secret {
        key_id: s("key_id")?,
        issuer_id: s("issuer_id").unwrap_or_default(),
        key_type: s("key_type").unwrap_or_else(|| "team".into()),
        source,
    })
}

fn check_id(what: &str, v: &str) -> Result<()> {
    if v.is_empty() || v.len() > 64 || !v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        bail!("{what} {v:?}: letters, digits and '-' only");
    }
    Ok(())
}

/// Read the key from its source: PKCS#8 DER.
pub fn read_key(source: &Source) -> Result<Vec<u8>> {
    let text = match source {
        Source::Ref(r) => {
            let out = Command::new("op")
                .args(["read", r])
                .stdin(Stdio::null())
                .stderr(Stdio::inherit())
                .output()
                .context("cannot run op (1Password CLI) to read the key")?;
            if !out.status.success() {
                bail!("op read failed for the App Store Connect key");
            }
            String::from_utf8(out.stdout).context("key is not text")?
        }
        Source::Command(c) => {
            let out = Command::new(c)
                .stdin(Stdio::null())
                .stderr(Stdio::inherit())
                .output()
                .with_context(|| format!("cannot run {c}"))?;
            if !out.status.success() {
                bail!("{c} failed");
            }
            String::from_utf8(out.stdout).context("key is not text")?
        }
        Source::File(f) => {
            std::fs::read_to_string(f).with_context(|| format!("cannot read {f}"))?
        }
    };
    pem_pkcs8(&text)
}

/// The DER inside a `-----BEGIN PRIVATE KEY-----` block.
fn pem_pkcs8(text: &str) -> Result<Vec<u8>> {
    let body: String = text
        .lines()
        .skip_while(|l| !l.starts_with("-----BEGIN PRIVATE KEY-----"))
        .skip(1)
        .take_while(|l| !l.starts_with("-----END"))
        .collect();
    if body.is_empty() {
        bail!("not a .p8 key (no PRIVATE KEY block)");
    }
    let der = STANDARD
        .decode(body.trim())
        .context("bad base64 in the key")?;
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &SystemRandom::new())
        .map_err(|e| anyhow::anyhow!("not a P-256 App Store Connect key: {e}"))?;
    Ok(der)
}

/// `sbx-tools macos secret set-asc`.
pub fn set_asc(
    key_id: &str,
    issuer_id: Option<&str>,
    key_type: &str,
    source: Source,
) -> Result<()> {
    check_id("--key-id", key_id)?;
    if !matches!(key_type, "team" | "individual") {
        bail!("--key-type: team or individual");
    }
    let issuer = issuer_id.unwrap_or("");
    if key_type == "team" {
        check_id("--issuer-id", issuer).context("a team key needs --issuer-id")?;
    }
    // Read it once now, so a wrong reference fails here, not in a VM.
    read_key(&source).context("checking the key")?;
    let (kind, value) = match &source {
        Source::Ref(v) => ("ref", v),
        Source::Command(v) => ("command", v),
        Source::File(v) => ("file", v),
    };
    let mut doc = toml_edit::DocumentMut::new();
    let mut t = toml_edit::Table::new();
    t["key_id"] = toml_edit::value(key_id);
    t["issuer_id"] = toml_edit::value(issuer);
    t["key_type"] = toml_edit::value(key_type);
    t["source"] = toml_edit::value(kind);
    t["value"] = toml_edit::value(value.as_str());
    doc["asc"] = toml_edit::Item::Table(t);
    let dir = config_dir()?;
    crate::stage::replace_file(&dir, "secrets.toml", doc.to_string().as_bytes(), 0o600)?;
    crate::log(&format!(
        "stored App Store Connect key {key_id} ({kind}); VMs started from now on sign in with it"
    ));
    Ok(())
}

/// `sbx-tools macos secret ls`.
pub fn ls() -> Result<()> {
    match load_secret() {
        Some(s) => {
            let src = match &s.source {
                Source::Ref(r) => format!("ref {r}"),
                Source::Command(c) => format!("command {c}"),
                Source::File(f) => format!("file {f}"),
            };
            println!(
                "asc  key {}  issuer {}  {}  {src}",
                s.key_id,
                if s.issuer_id.is_empty() {
                    "-"
                } else {
                    &s.issuer_id
                },
                s.key_type
            );
        }
        None => println!("no secrets (sbx-tools macos secret set-asc stores one)"),
    }
    Ok(())
}

/// `sbx-tools macos secret rm asc`.
pub fn rm(name: &str) -> Result<()> {
    if name != "asc" {
        bail!("unknown secret {name:?} (the only one is asc)");
    }
    let path = secrets_file()?;
    match std::fs::remove_file(&path) {
        Ok(()) => crate::log("removed the App Store Connect key; running VMs lose it at once"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            crate::log("no App Store Connect key stored")
        }
        Err(e) => return Err(e).with_context(|| format!("cannot remove {}", path.display())),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// JWTs

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Sign `header` and `claims` with an ES256 PKCS#8 key.
pub fn sign(pkcs8: &[u8], header: &Value, claims: &Value) -> Result<String> {
    let rng = SystemRandom::new();
    let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8, &rng)
        .map_err(|e| anyhow::anyhow!("bad key: {e}"))?;
    let input = format!(
        "{}.{}",
        b64(serde_json::to_string(header)?.as_bytes()),
        b64(serde_json::to_string(claims)?.as_bytes())
    );
    let sig = key
        .sign(&rng, input.as_bytes())
        .map_err(|_| anyhow::anyhow!("signing failed"))?;
    Ok(format!("{input}.{}", b64(sig.as_ref())))
}

/// A token split: header, claims, and whether `public` (an uncompressed
/// P-256 point) signed it.
pub fn parse(token: &str, public: &[u8]) -> Option<(Value, Value, bool)> {
    let mut parts = token.split('.');
    let (h, c, s) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let header: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(h).ok()?).ok()?;
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(c).ok()?).ok()?;
    let sig = URL_SAFE_NO_PAD.decode(s).ok()?;
    let ok = signature::UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, public)
        .verify(format!("{h}.{c}").as_bytes(), &sig)
        .is_ok();
    Some((header, claims, ok))
}

/// What the proxy does with one request's `Authorization`.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// Forward as it is: no token, or one for another key (MV13: the VM's
    /// own business). The reason goes in the log.
    Pass(&'static str),
    /// Forward with this header value instead.
    Replace(String),
    /// Answer 403 with the reason, and log it.
    Refuse(&'static str),
}

/// What a VM's placeholder is, as the proxy needs it.
#[derive(Debug, Clone)]
pub struct Placeholder {
    pub key_id: String,
    /// The placeholder key's public point.
    pub public: Vec<u8>,
    /// SHA-256 of the placeholder token.
    pub token_sha: String,
}

fn sha256(s: &str) -> String {
    super::hex(ring::digest::digest(&ring::digest::SHA256, s.as_bytes()).as_ref())
}

/// The claims of a fresh token for the real key.
fn standard_claims(secret: &Secret, now: u64) -> Value {
    let mut c = json!({ "iat": now, "exp": now + MAX_TTL, "aud": AUDIENCE });
    if secret.key_type == "individual" {
        c["sub"] = json!("user");
    } else {
        c["iss"] = json!(secret.issuer_id);
    }
    c
}

/// Decide on `auth` (the `Authorization` value) for a VM with placeholder
/// `ph`. A token under the stored key's ID is swapped only when this VM's
/// placeholder signed it with sane claims; any other token under that ID
/// (another VM's, a forged one) is refused. `real` reads the real key; it
/// is called only for a swap.
pub fn decide(
    auth: Option<&str>,
    ph: &Placeholder,
    secret: &Secret,
    now: u64,
    real: &dyn Fn() -> Result<Vec<u8>>,
) -> Decision {
    let Some(token) = auth.and_then(|a| a.strip_prefix("Bearer ")).map(str::trim) else {
        return Decision::Pass("no bearer token");
    };
    let header = json!({ "alg": "ES256", "kid": secret.key_id, "typ": "JWT" });
    let claims = if sha256(token) == ph.token_sha {
        if ph.key_id != secret.key_id {
            return Decision::Refuse("the stored key changed: run sbx run macos again");
        }
        standard_claims(secret, now)
    } else {
        let Some((h, claims, signed)) = parse(token, &ph.public) else {
            return Decision::Pass("not a JWT");
        };
        if h["kid"] != secret.key_id.as_str() && h["kid"] != ph.key_id.as_str() {
            return Decision::Pass("another key");
        }
        if !signed {
            return Decision::Refuse("not signed by this VM's placeholder key");
        }
        if ph.key_id != secret.key_id {
            return Decision::Refuse("the stored key changed: run sbx run macos again");
        }
        let aud_ok = claims["aud"] == AUDIENCE
            || claims["aud"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == AUDIENCE));
        if !aud_ok {
            return Decision::Refuse("wrong audience");
        }
        let exp = claims["exp"].as_u64().unwrap_or(0);
        if exp <= now || exp > now + MAX_TTL + 60 {
            return Decision::Refuse("expiry missing, past or over 20 minutes");
        }
        claims
    };
    match real().and_then(|k| sign(&k, &header, &claims)) {
        Ok(t) => Decision::Replace(format!("Bearer {t}")),
        Err(_) => Decision::Refuse("cannot read the App Store Connect key on the host"),
    }
}

/// A new placeholder for a VM: its PKCS#8 key (written into the VM), the
/// long-lived token `asc` sends (P14), and what the proxy keeps.
pub fn new_placeholder(secret: &Secret) -> Result<(Vec<u8>, String, Placeholder)> {
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
        .map_err(|_| anyhow::anyhow!("cannot make a key"))?;
    let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
        .map_err(|_| anyhow::anyhow!("cannot read the new key"))?;
    let header = json!({ "alg": "ES256", "kid": secret.key_id, "typ": "JWT" });
    // asc refuses a token without a future `exp` (P14); this one is useless
    // anywhere but this VM's proxy.
    let mut claims = standard_claims(secret, now());
    claims["exp"] = json!(now() + 10 * 365 * 24 * 3600);
    let token = sign(pkcs8.as_ref(), &header, &claims)?;
    let ph = Placeholder {
        key_id: secret.key_id.clone(),
        public: key.public_key().as_ref().to_vec(),
        token_sha: sha256(&token),
    };
    Ok((pkcs8.as_ref().to_vec(), token, ph))
}

pub fn to_pem(pkcs8: &[u8]) -> String {
    let b = STANDARD.encode(pkcs8);
    let lines: Vec<&str> = b
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        lines.join("\n")
    )
}

impl Placeholder {
    pub fn to_json(&self) -> Value {
        json!({ "key_id": self.key_id, "public": STANDARD.encode(&self.public), "token_sha": self.token_sha })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        Some(Self {
            key_id: v["key_id"].as_str()?.to_string(),
            public: STANDARD.decode(v["public"].as_str()?).ok()?,
            token_sha: v["token_sha"].as_str()?.to_string(),
        })
    }
}

// ---------------------------------------------------------------------------
// The swap in the proxy

/// The real key, read at most every five minutes, kept in memory only.
fn real_key(source: &Source) -> Result<Vec<u8>> {
    /// When it was read, from where, and the key.
    type Cached = (Instant, Source, Vec<u8>);
    static CACHE: OnceLock<Mutex<Option<Cached>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut guard = cache.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
    if let Some((at, src, key)) = guard.as_ref()
        && src == source
        && at.elapsed() < Duration::from_secs(300)
    {
        return Ok(key.clone());
    }
    let key = read_key(source)?;
    *guard = Some((Instant::now(), source.clone(), key.clone()));
    Ok(key)
}

/// The swap for VM `vm`, when a key is stored and the VM has a placeholder.
pub struct Swap {
    pub secret: Secret,
    pub placeholder: Placeholder,
}

impl Swap {
    pub fn for_vm(vm: &str) -> Option<Swap> {
        let secret = load_secret()?;
        let state = super::read_state().ok()?;
        let placeholder = Placeholder::from_json(&state["vms"][vm]["asc"])?;
        Some(Swap {
            secret,
            placeholder,
        })
    }
}

/// A `Read + Write` over a byte prefix, then a stream.
struct Prefixed {
    prefix: Vec<u8>,
    pos: usize,
    inner: TcpStream,
}

impl Read for Prefixed {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos < self.prefix.len() {
            let n = (self.prefix.len() - self.pos).min(buf.len());
            buf[..n].copy_from_slice(&self.prefix[self.pos..self.pos + n]);
            self.pos += n;
            return Ok(n);
        }
        self.inner.read(buf)
    }
}

impl Write for Prefixed {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// rustls on *ring*, which this crate already uses for keys. Deprecated
/// for lacking post-quantum key exchange; a proxy on one Mac doesn't need
/// it.
#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Copy a request body (`Content-Length` or chunked) from `r` to `w`.
fn copy_body(head: &Head, r: &mut impl BufRead, w: &mut impl Write) -> Result<()> {
    if head
        .header("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        loop {
            let mut line = String::new();
            r.read_line(&mut line)?;
            w.write_all(line.as_bytes())?;
            let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or("0"), 16)
                .context("bad chunk size")?;
            if size == 0 {
                // Trailers, then the blank line.
                loop {
                    let mut t = String::new();
                    if r.read_line(&mut t)? == 0 {
                        return Ok(());
                    }
                    w.write_all(t.as_bytes())?;
                    if t == "\r\n" || t == "\n" {
                        return Ok(());
                    }
                }
            }
            std::io::copy(&mut r.take(size as u64 + 2), w)?;
        }
    }
    let len: u64 = head
        .header("content-length")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    std::io::copy(&mut r.take(len), w)?;
    Ok(())
}

/// Serve one decrypted request on a `CONNECT` to `host` (after the 200):
/// TLS with the CA's certificate for `host` toward the VM, TLS to the real
/// host, the token decided on, then the response back.
pub fn intercept(
    client: TcpStream,
    buffered: &[u8],
    host: &str,
    swap: &Swap,
    log: &dyn Fn(&str),
) -> Result<()> {
    let certified = leaf_for(host)?;
    let mut server_cfg = rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(certified)));
    server_cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let conn = rustls::ServerConnection::new(Arc::new(server_cfg))?;
    let io = Prefixed {
        prefix: buffered.to_vec(),
        pos: 0,
        inner: client,
    };
    let mut tls = rustls::StreamOwned::new(conn, io);
    let mut reader = BufReader::new(&mut tls);
    let head = match read_head(&mut reader) {
        Ok(h) => h,
        Err(e) => {
            log(&format!(
                "SWAP {host} TLS from the VM failed (is the proxy CA trusted there?)"
            ));
            return Err(e);
        }
    };
    let path = head.target.split('?').next().unwrap_or("").to_string();
    let decision = decide(
        head.header("authorization"),
        &swap.placeholder,
        &swap.secret,
        now(),
        &|| real_key(&swap.secret.source),
    );
    let mut head = head;
    match &decision {
        Decision::Pass(why) => log(&format!(
            "SWAP {} {host}{path} not swapped: {why}",
            head.method
        )),
        Decision::Replace(v) => {
            for (k, val) in head.headers.iter_mut() {
                if k.eq_ignore_ascii_case("authorization") {
                    *val = v.clone();
                }
            }
            log(&format!("SWAP {} {host}{path} swapped", head.method));
        }
        Decision::Refuse(why) => {
            log(&format!("SWAP {} {host}{path} refused: {why}", head.method));
            let body = format!("sbx-tools: no App Store Connect token for {host}: {why}\n");
            let w = reader.get_mut();
            write!(
                w,
                "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )?;
            w.flush()?;
            w.conn.send_close_notify();
            let _ = w.flush();
            return Ok(());
        }
    }
    let expect = head
        .header("expect")
        .is_some_and(|v| v.eq_ignore_ascii_case("100-continue"));
    head.headers
        .retain(|(k, _)| !k.eq_ignore_ascii_case("expect"));
    if expect {
        let w = reader.get_mut();
        w.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        w.flush()?;
    }
    // Upstream, verified against the public roots.
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let mut client_cfg = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    client_cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let name = rustls::pki_types::ServerName::try_from(host.to_string())?;
    let up_conn = rustls::ClientConnection::new(Arc::new(client_cfg), name)?;
    let tcp = TcpStream::connect((host, 443))?;
    tcp.set_read_timeout(Some(Duration::from_secs(300)))?;
    let mut up = rustls::StreamOwned::new(up_conn, tcp);
    let target = head.target.clone();
    up.write_all(&head.bytes_for(&target))?;
    copy_body(&head, &mut reader, &mut up)?;
    up.flush()?;
    // The response, until upstream closes (`Connection: close`).
    let w = reader.get_mut();
    let mut buf = [0u8; 16 << 10];
    loop {
        match up.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => w.write_all(&buf[..n])?,
            // A peer that closes without close_notify ends the response too.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        }
    }
    w.flush()?;
    w.conn.send_close_notify();
    let _ = w.flush();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret() -> Secret {
        Secret {
            key_id: "ABC123DEF4".into(),
            issuer_id: "00000000-0000-0000-0000-000000000000".into(),
            key_type: "team".into(),
            source: Source::File("/nonexistent".into()),
        }
    }

    fn key() -> Vec<u8> {
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
            .unwrap()
            .as_ref()
            .to_vec()
    }

    fn public(pkcs8: &[u8]) -> Vec<u8> {
        EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            pkcs8,
            &SystemRandom::new(),
        )
        .unwrap()
        .public_key()
        .as_ref()
        .to_vec()
    }

    #[test]
    fn signs_and_verifies_es256() {
        let k = key();
        let t = sign(&k, &json!({"alg": "ES256", "kid": "K"}), &json!({"a": 1})).unwrap();
        let (h, c, ok) = parse(&t, &public(&k)).unwrap();
        assert!(ok);
        assert_eq!(h["kid"], "K");
        assert_eq!(c["a"], 1);
        assert!(!parse(&t, &public(&key())).unwrap().2);
        assert!(parse("a.b", &public(&k)).is_none());
    }

    #[test]
    fn swaps_a_placeholder_signed_token_and_refuses_forgeries() {
        let s = secret();
        let (ph_key, ph_token, ph) = new_placeholder(&s).unwrap();
        let real = key();
        let real_pub = public(&real);
        let get = || Ok(real.clone());
        let now = now();
        let h = json!({"alg": "ES256", "kid": s.key_id, "typ": "JWT"});
        let claims = json!({"iss": s.issuer_id, "iat": now, "exp": now + 1200, "aud": "appstoreconnect-v1", "scope": ["GET /v1/apps"]});

        // A token the VM signed with its placeholder key: same claims, real key.
        let t = sign(&ph_key, &h, &claims).unwrap();
        let Decision::Replace(v) = decide(Some(&format!("Bearer {t}")), &ph, &s, now, &get) else {
            panic!("not swapped");
        };
        let (h2, c2, ok) = parse(v.strip_prefix("Bearer ").unwrap(), &real_pub).unwrap();
        assert!(ok, "not signed by the real key");
        assert_eq!(h2["kid"], s.key_id.as_str());
        assert_eq!(c2, claims);

        // The long-lived placeholder token asc sends: standard claims.
        let Decision::Replace(v) = decide(Some(&format!("Bearer {ph_token}")), &ph, &s, now, &get)
        else {
            panic!("placeholder token not swapped");
        };
        let (_, c3, ok) = parse(v.strip_prefix("Bearer ").unwrap(), &real_pub).unwrap();
        assert!(ok);
        assert_eq!(c3["iss"], s.issuer_id.as_str());
        assert_eq!(c3["aud"], "appstoreconnect-v1");
        assert_eq!(
            c3["exp"].as_u64().unwrap() - c3["iat"].as_u64().unwrap(),
            1200
        );

        // An audience list (asc's) is fine.
        let t = sign(
            &ph_key,
            &h,
            &json!({"iss": "x", "exp": now + 600, "aud": ["appstoreconnect-v1"]}),
        )
        .unwrap();
        assert!(matches!(
            decide(Some(&format!("Bearer {t}")), &ph, &s, now, &get),
            Decision::Replace(_)
        ));

        // Refused: a token under the key's ID that this VM's placeholder
        // didn't sign (another VM's placeholder, a forgery).
        let t = sign(&key(), &h, &claims).unwrap();
        assert_eq!(
            decide(Some(&format!("Bearer {t}")), &ph, &s, now, &get),
            Decision::Refuse("not signed by this VM's placeholder key")
        );
        // Refused: a long-lived JWT that isn't the placeholder token,
        // expired, the wrong audience.
        for c in [
            json!({"iss": "x", "exp": now + 7200, "aud": "appstoreconnect-v1"}),
            json!({"exp": now - 1, "aud": "appstoreconnect-v1"}),
            json!({"exp": now + 600, "aud": "other"}),
        ] {
            let t = sign(&ph_key, &h, &c).unwrap();
            assert!(matches!(
                decide(Some(&format!("Bearer {t}")), &ph, &s, now, &get),
                Decision::Refuse(_)
            ));
        }
        // Passed unchanged: a token for another key (the user's own), not
        // a JWT, no bearer token.
        let t = sign(
            &key(),
            &json!({"alg": "ES256", "kid": "OTHERKEY12"}),
            &claims,
        )
        .unwrap();
        assert_eq!(
            decide(Some(&format!("Bearer {t}")), &ph, &s, now, &get),
            Decision::Pass("another key")
        );
        assert_eq!(
            decide(Some("Bearer sbx-ph-x"), &ph, &s, now, &get),
            Decision::Pass("not a JWT")
        );
        assert_eq!(
            decide(None, &ph, &s, now, &get),
            Decision::Pass("no bearer token")
        );
        assert_eq!(
            decide(Some("Basic eA=="), &ph, &s, now, &get),
            Decision::Pass("no bearer token")
        );
        // A placeholder from before the stored key changed.
        let mut other = s.clone();
        other.key_id = "NEWKEY1234".into();
        assert!(matches!(
            decide(Some(&format!("Bearer {ph_token}")), &ph, &other, now, &get),
            Decision::Refuse(_)
        ));
        // The placeholder, but the real key can't be read: a clear 403.
        let fail = || -> Result<Vec<u8>> { bail!("op not signed in") };
        assert!(matches!(
            decide(Some(&format!("Bearer {ph_token}")), &ph, &s, now, &fail),
            Decision::Refuse(_)
        ));
    }

    #[test]
    fn individual_keys_sign_with_sub_user() {
        let mut s = secret();
        s.key_type = "individual".into();
        let c = standard_claims(&s, 100);
        assert_eq!(c["sub"], "user");
        assert!(c.get("iss").is_none());
    }

    #[test]
    fn reads_p8_files_and_refuses_other_text() {
        let pem = to_pem(&key());
        assert!(pem_pkcs8(&format!("junk\n{pem}")).is_ok());
        assert!(
            pem_pkcs8("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n").is_err()
        );
        assert!(pem_pkcs8("hello").is_err());
    }

    #[test]
    fn only_app_store_connect_hosts_are_decrypted() {
        assert!(swaps("api.appstoreconnect.apple.com", 443));
        assert!(swaps("contentdelivery.itunes.apple.com", 443));
        assert!(!swaps("api.appstoreconnect.apple.com", 80));
        assert!(!swaps("developer.apple.com", 443));
    }

    #[test]
    fn placeholder_round_trips_through_the_state_file() {
        let (_, _, ph) = new_placeholder(&secret()).unwrap();
        let back = Placeholder::from_json(&ph.to_json()).unwrap();
        assert_eq!(back.public, ph.public);
        assert_eq!(back.token_sha, ph.token_sha);
    }

    #[test]
    fn copies_chunked_and_sized_bodies() {
        let head = |h: &str| {
            let raw = format!("POST / HTTP/1.1\r\n{h}\r\n\r\n");
            read_head(&mut BufReader::new(raw.as_bytes())).unwrap()
        };
        let mut out = Vec::new();
        copy_body(
            &head("Content-Length: 3"),
            &mut BufReader::new(&b"abcdef"[..]),
            &mut out,
        )
        .unwrap();
        assert_eq!(out, b"abc");
        let mut out = Vec::new();
        let body = b"3\r\nabc\r\n0\r\n\r\nNEXT";
        copy_body(
            &head("Transfer-Encoding: chunked"),
            &mut BufReader::new(&body[..]),
            &mut out,
        )
        .unwrap();
        assert_eq!(out, b"3\r\nabc\r\n0\r\n\r\n");
    }
}
