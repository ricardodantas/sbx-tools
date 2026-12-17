//! The egress proxy of one macOS VM (MV16, Phase 4). VMs boot with
//! Softnet's default deny: the only host they can reach is their gateway,
//! on the proxy port and DNS (P7). Each VM gets its own gateway (a `/29`
//! per VM, new on every boot), so each running VM gets its own proxy,
//! `sbx-tools macos proxy NAME`, bound to that gateway address only and
//! answering only that VM's address. It tunnels `CONNECT` and forwards
//! plain HTTP to the hosts the policy allows, and logs host, method and
//! status, never headers or bodies.

use super::{policy, tart_bin};
use anyhow::{Context, Result, bail};
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The port every VM's proxy listens on, at that VM's gateway.
const PORT: u16 = 3128;

/// `PORT`, or `SBX_TOOLS_PROXY_PORT` (tests, which have no Softnet).
pub fn port() -> u16 {
    std::env::var("SBX_TOOLS_PROXY_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(PORT)
}

/// Softnet's rules for a VM behind the proxy: nothing but the proxy port
/// and DNS on the host (P7).
pub fn net_args() -> Vec<String> {
    vec![
        "--net-softnet-block=0.0.0.0/0".into(),
        format!(
            "--net-softnet-allow=out proto tcp @host port {},out proto udp @host port 53",
            port()
        ),
    ]
}

/// The VM's address, from `tart ip`.
pub fn vm_ip(name: &str) -> Result<Ipv4Addr> {
    let out = Command::new(tart_bin())
        .args(["ip", name, "--wait", "60"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .with_context(|| format!("cannot run {}", tart_bin()))?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .with_context(|| format!("tart ip {name} gave no IPv4 address"))
}

/// The host's address on the bridge `vm` is on: the interface address in
/// the same subnet (Softnet gives each VM a `/29`, P7).
pub fn gateway_for(vm: Ipv4Addr) -> Option<Ipv4Addr> {
    if let Ok(fake) = std::env::var("SBX_TOOLS_TEST_GATEWAY") {
        return fake.parse().ok();
    }
    let mut found = None;
    // SAFETY: getifaddrs fills a list freed with freeifaddrs below; each
    // entry is read only while the list is alive.
    unsafe {
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut list) != 0 {
            return None;
        }
        let mut cur = list;
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_addr.is_null()
                && !ifa.ifa_netmask.is_null()
                && i32::from((*ifa.ifa_addr).sa_family) == libc::AF_INET
            {
                let addr = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                let mask = &*(ifa.ifa_netmask as *const libc::sockaddr_in);
                let a = u32::from_be(addr.sin_addr.s_addr);
                let m = u32::from_be(mask.sin_addr.s_addr);
                let v = u32::from(vm);
                if m != 0 && a != v && a & m == v & m {
                    found = Some(Ipv4Addr::from(a));
                }
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(list);
    }
    found
}

fn pid_file(name: &str) -> Result<PathBuf> {
    Ok(super::macos_dir()?.join(format!("{name}.proxy.pid")))
}

pub fn log_file(name: &str) -> Result<PathBuf> {
    Ok(super::macos_dir()?.join(format!("{name}.proxy.log")))
}

/// Whether a proxy answers at `addr`.
fn listening(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// Start VM `name`'s proxy unless one answers at its gateway; returns the
/// gateway address the guest uses.
pub fn ensure(name: &str) -> Result<Ipv4Addr> {
    let ip = vm_ip(name)?;
    let gw = gateway_for(ip)
        .with_context(|| format!("no host address on the network of {name} ({ip})"))?;
    let addr = SocketAddr::new(IpAddr::V4(gw), port());
    if listening(addr) {
        return Ok(gw);
    }
    let exe = std::env::current_exe().context("cannot find the sbx-tools binary")?;
    let log = log_file(name)?;
    let out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .with_context(|| format!("cannot write {}", log.display()))?;
    let err = out.try_clone()?;
    let mut cmd = Command::new(exe);
    cmd.args(["macos", "proxy", name])
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    use std::os::unix::process::CommandExt;
    // SAFETY: setsid is async-signal-safe; the proxy outlives this run.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().context("cannot start the proxy")?;
    for _ in 0..50 {
        if listening(addr) {
            return Ok(gw);
        }
        if let Some(status) = child.try_wait()? {
            bail!(
                "the proxy for {name} ended ({status}); its log: {}",
                log.display()
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!(
        "the proxy for {name} did not start; its log: {}",
        log.display()
    )
}

/// Whether VM `name` still runs.
fn vm_running(name: &str) -> bool {
    let out = Command::new(tart_bin())
        .args(["list", "--format", "json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => super::parse_list(&String::from_utf8_lossy(&o.stdout))
            .map(|l| l.iter().any(|v| v.name == name && v.running))
            .unwrap_or(true),
        // Tart answered badly: keep serving.
        Ok(_) => true,
        // No Tart to ask any more.
        Err(_) => false,
    }
}

/// Per-connection context: which VM it serves and its log.
struct Ctx {
    vm: String,
    log: Mutex<()>,
}

impl Ctx {
    /// One line per request: names and verdicts only.
    fn log(&self, line: &str) {
        let _guard = self.log.lock();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        println!("{now} {} {line}", self.vm);
    }
}

/// `sbx-tools macos proxy NAME`: serve until the VM stops.
pub fn serve(name: &str) -> Result<()> {
    let ip = vm_ip(name)?;
    let gw = gateway_for(ip).with_context(|| format!("no host address on {name}'s network"))?;
    let port = port();
    let listener = TcpListener::bind(SocketAddr::new(IpAddr::V4(gw), port))
        .with_context(|| format!("cannot listen on {gw}:{port}"))?;
    std::fs::write(pid_file(name)?, format!("{}\n", std::process::id()))?;
    let ctx = Arc::new(Ctx {
        vm: name.to_string(),
        log: Mutex::new(()),
    });
    ctx.log(&format!("listening on {gw}:{port} for {ip}"));
    let watch = name.to_string();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            if !vm_running(&watch) || gateway_for(ip) != Some(gw) {
                let _ = pid_file(&watch).map(std::fs::remove_file);
                std::process::exit(0);
            }
        }
    });
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        // Only this VM: the gateway is reachable by nothing else but the
        // host itself.
        if stream.peer_addr().ok().map(|a| a.ip()) != Some(IpAddr::V4(ip)) {
            let _ = stream.shutdown(Shutdown::Both);
            continue;
        }
        let ctx = Arc::clone(&ctx);
        std::thread::spawn(move || {
            if let Err(e) = handle(stream, &ctx) {
                ctx.log(&format!("error {e:#}"));
            }
        });
    }
    Ok(())
}

/// A request head: the request line and the header lines, as read.
pub struct Head {
    pub method: String,
    pub target: String,
    pub version: String,
    pub headers: Vec<(String, String)>,
}

/// Read one request head (at most 64 KiB) from `r`.
pub fn read_head(r: &mut impl BufRead) -> Result<Head> {
    let mut line = String::new();
    let mut total = 0;
    let mut read_line = |buf: &mut String| -> Result<usize> {
        buf.clear();
        let n = r.read_line(buf)?;
        total += n;
        if total > 64 << 10 {
            bail!("request head too large");
        }
        Ok(n)
    };
    if read_line(&mut line)? == 0 {
        bail!("connection closed");
    }
    let mut parts = line.trim_end().splitn(3, ' ');
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        bail!("bad request line");
    };
    let mut head = Head {
        method: method.into(),
        target: target.into(),
        version: version.into(),
        headers: Vec::new(),
    };
    loop {
        let mut h = String::new();
        if read_line(&mut h)? == 0 {
            bail!("connection closed in the head");
        }
        let h = h.trim_end_matches(['\r', '\n']);
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            head.headers
                .push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    Ok(head)
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The head as bytes, for `target`, without proxy headers and with
    /// `Connection: close` (one request per upstream connection).
    pub fn bytes_for(&self, target: &str) -> Vec<u8> {
        let mut out = format!("{} {target} {}\r\n", self.method, self.version);
        for (k, v) in &self.headers {
            let l = k.to_ascii_lowercase();
            if l.starts_with("proxy-") || l == "connection" || l == "keep-alive" {
                continue;
            }
            out.push_str(&format!("{k}: {v}\r\n"));
        }
        out.push_str("Connection: close\r\n\r\n");
        out.into_bytes()
    }
}

/// Split `host:port` (or `[v6]:port`); `default` when there is no port.
pub fn host_port(s: &str, default: u16) -> Option<(String, u16)> {
    if let Some(rest) = s.strip_prefix('[') {
        let (h, p) = rest.split_once(']')?;
        let port = p
            .strip_prefix(':')
            .map_or(Some(default), |p| p.parse().ok())?;
        return Some((h.to_string(), port));
    }
    match s.rsplit_once(':') {
        Some((h, p)) => Some((h.to_string(), p.parse().ok()?)),
        None => Some((s.to_string(), default)),
    }
}

fn deny(mut client: TcpStream, host: &str, port: u16) -> Result<()> {
    let body = format!(
        "sbx-tools: {host}:{port} is not in this VM's network policy. On the host: \
         sbx-tools macos policy allow {host}{}\n",
        if port == 443 {
            String::new()
        } else {
            format!(":{port}")
        }
    );
    write!(
        client,
        "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    Ok(())
}

fn connect(host: &str, port: u16) -> Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .with_context(|| format!("cannot resolve {host}"))?
        .collect();
    let mut last = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, Duration::from_secs(10)) {
            Ok(s) => return Ok(s),
            Err(e) => last = Some(e),
        }
    }
    Err(last.map_or_else(|| anyhow::anyhow!("no address for {host}"), Into::into))
}

/// Copy both ways until either side closes.
pub fn pipe(a: TcpStream, b: TcpStream, a_buffered: &[u8]) -> Result<()> {
    let (mut a_r, mut b_w) = (a.try_clone()?, b.try_clone()?);
    if !a_buffered.is_empty() {
        b_w.write_all(a_buffered)?;
    }
    let up = std::thread::spawn(move || {
        let _ = std::io::copy(&mut a_r, &mut b_w);
        let _ = b_w.shutdown(Shutdown::Write);
    });
    let (mut b_r, mut a_w) = (b, a);
    let _ = std::io::copy(&mut b_r, &mut a_w);
    let _ = a_w.shutdown(Shutdown::Write);
    let _ = up.join();
    Ok(())
}

fn handle(client: TcpStream, ctx: &Ctx) -> Result<()> {
    client.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(client.try_clone()?);
    let head = read_head(&mut reader)?;
    client.set_read_timeout(None)?;
    let buffered = reader.buffer().to_vec();
    let rules = policy::load();
    if head.method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = host_port(&head.target, 443).context("bad CONNECT target")?;
        if !policy::allows(&rules, &host, port) {
            ctx.log(&format!("CONNECT {host}:{port} deny"));
            return deny(client, &host, port);
        }
        // App Store Connect, with a key stored and a placeholder in this
        // VM: decrypt and swap the token (Phase 5); `intercept` makes its
        // own upstream connection.
        if super::asc::swaps(&host, port)
            && let Some(swap) = super::asc::Swap::for_vm(&ctx.vm)
        {
            ctx.log(&format!("CONNECT {host}:{port} allow"));
            let mut c = client.try_clone()?;
            c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
            return super::asc::intercept(client, &buffered, &host, &swap, &|l| ctx.log(l));
        }
        let upstream = match connect(&host, port) {
            Ok(s) => s,
            Err(e) => {
                ctx.log(&format!("CONNECT {host}:{port} fail"));
                let mut c = client;
                write!(c, "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n")?;
                return Err(e);
            }
        };
        ctx.log(&format!("CONNECT {host}:{port} allow"));
        let mut c = client.try_clone()?;
        c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
        return pipe(client, upstream, &buffered);
    }
    // Plain HTTP: an absolute URI.
    let Some(rest) = head.target.strip_prefix("http://") else {
        ctx.log(&format!("{} - refuse", head.method));
        let mut c = client;
        write!(c, "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")?;
        return Ok(());
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = host_port(authority, 80).context("bad URI")?;
    if !policy::allows(&rules, &host, port) {
        ctx.log(&format!("{} {host}:{port} deny", head.method));
        return deny(client, &host, port);
    }
    let mut upstream = connect(&host, port)?;
    ctx.log(&format!("{} {host}:{port} allow", head.method));
    upstream.write_all(&head.bytes_for(path))?;
    pipe(client, upstream, &buffered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_host_and_port() {
        assert_eq!(host_port("a.b:8443", 443), Some(("a.b".into(), 8443)));
        assert_eq!(host_port("a.b", 80), Some(("a.b".into(), 80)));
        assert_eq!(host_port("[::1]:9", 1), Some(("::1".into(), 9)));
        assert_eq!(host_port("a:b", 1), None);
    }

    #[test]
    fn reads_a_head_and_rewrites_it_for_upstream() {
        let raw = b"GET http://ocsp2.apple.com/x HTTP/1.1\r\nHost: ocsp2.apple.com\r\nProxy-Connection: keep-alive\r\nAccept: */*\r\n\r\nBODY";
        let mut r = BufReader::new(&raw[..]);
        let h = read_head(&mut r).unwrap();
        assert_eq!(h.method, "GET");
        assert_eq!(h.header("host"), Some("ocsp2.apple.com"));
        let out = String::from_utf8(h.bytes_for("/x")).unwrap();
        assert!(out.starts_with("GET /x HTTP/1.1\r\n"), "{out}");
        assert!(!out.to_lowercase().contains("proxy-connection"), "{out}");
        assert!(out.ends_with("Connection: close\r\n\r\n"), "{out}");
        assert_eq!(r.buffer(), b"BODY");
    }

    #[test]
    fn refuses_a_huge_head() {
        let raw = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(70 << 10));
        assert!(read_head(&mut BufReader::new(raw.as_bytes())).is_err());
    }

    #[test]
    fn softnet_lets_only_the_proxy_and_dns_reach_the_host() {
        let a = net_args();
        assert_eq!(a[0], "--net-softnet-block=0.0.0.0/0");
        assert_eq!(
            a[1],
            "--net-softnet-allow=out proto tcp @host port 3128,out proto udp @host port 53"
        );
    }
}
