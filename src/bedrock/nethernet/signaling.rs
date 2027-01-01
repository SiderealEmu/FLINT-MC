//! NetherNet HTTP signaling on the Bedrock port's TCP side, as vanilla dedicated servers
//! serve it: `GET /v1/join` (server details, also used for the server list) and
//! `POST /v1/join/{networkId}` (SDP offer in, SDP answer out).
//!
//! Plain HTTP works everywhere; players get a one-time "trust this server" prompt that pins
//! the server's key. With `bedrock.tls_cert`/`tls_key` set, the same port also speaks HTTPS
//! (told apart by the first byte), which skips the prompt and which Xbox consoles on Bedrock
//! 26.70 were reported to insist on.

use super::Refused;
use crate::bedrock::Hub;
use crate::net::door::{Door, Ticket};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 64 * 1024;
/// Requests handled at once, in all (more connections wait in the kernel's backlog) and
/// from one address.
const MAX_CONCURRENT: usize = 512;
const MAX_EACH: usize = 16;
const TIMEOUT: Duration = Duration::from_secs(10);
/// Who has asked for the server's details may join over the same connection, which saves a round
/// trip (with HTTPS two or three). Clients are told that it stays open for the first of these, and
/// it does for the second: an offer on its way finds it open.
const STAYS_OPEN: u64 = 4;
const KEPT_OPEN: Duration = Duration::from_secs(6);

/// How often the certificate's files are looked at for a renewed one.
const CERT_CHECK: Duration = Duration::from_secs(60);

/// The certificate of `bedrock.tls_cert`/`tls_key`. It is read again when its files change:
/// certificates live for weeks, servers run for longer, and consoles only join by address
/// with a valid one.
pub struct Certificate {
    cert: String,
    key: String,
    now: parking_lot::Mutex<Loaded>,
}

struct Loaded {
    /// What serves HTTPS: the newest pair of files that could be used.
    acceptor: Option<tokio_rustls::TlsAcceptor>,
    stamp: Stamp,
    /// The files of `stamp` could be used.
    good: bool,
}

/// Changed and length of both files.
type Stamp = [Option<(std::time::SystemTime, u64)>; 2];

impl Certificate {
    /// None without a certificate in the configuration. One that cannot be used is logged,
    /// and signaling is plain HTTP until its files are put right.
    pub fn load(cert: &str, key: &str) -> Option<Arc<Certificate>> {
        if cert.is_empty() && key.is_empty() {
            return None;
        }
        let nothing = Loaded { acceptor: None, stamp: [None; 2], good: true };
        let c = Certificate { cert: cert.into(), key: key.into(), now: parking_lot::Mutex::new(nothing) };
        c.read(c.stamp());
        Some(Arc::new(c))
    }

    pub fn acceptor(&self) -> Option<tokio_rustls::TlsAcceptor> {
        self.now.lock().acceptor.clone()
    }

    fn stamp(&self) -> Stamp {
        [&self.cert, &self.key].map(|f| std::fs::metadata(f).ok().and_then(|m| Some((m.modified().ok()?, m.len()))))
    }

    /// Look at the files; read them if they changed, or if they could not be used the last
    /// time (their rights may have been put right, which leaves no mark on them).
    fn check(&self) {
        let stamp = self.stamp();
        let same = {
            let now = self.now.lock();
            now.good && now.stamp == stamp
        };
        if !same {
            self.read(stamp);
        }
    }

    fn read(&self, stamp: Stamp) {
        let read = tls_acceptor(&self.cert, &self.key);
        let mut now = self.now.lock();
        let had = now.acceptor.is_some();
        match read {
            Ok(acceptor) => {
                if had {
                    log::info!("Bedrock's HTTPS certificate was renewed: {}", self.cert);
                } else if !now.good {
                    log::info!("Bedrock's signaling speaks HTTPS now: {}", self.cert);
                }
                *now = Loaded { acceptor: Some(acceptor), stamp, good: true };
            }
            Err(e) => {
                // Once for each state of the files, not every minute.
                if now.good || now.stamp != stamp {
                    let meanwhile = if had { "the one before stays in use" } else { "consoles that need HTTPS cannot join" };
                    log::error!("Bedrock's HTTPS certificate cannot be used ({meanwhile}): {e}");
                }
                now.stamp = stamp;
                now.good = false;
            }
        }
    }
}

fn tls_acceptor(cert: &str, key: &str) -> Result<tokio_rustls::TlsAcceptor, String> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    if cert.is_empty() || key.is_empty() {
        return Err("tls_cert and tls_key must both be set".into());
    }
    let certs: Vec<CertificateDer> = CertificateDer::pem_file_iter(cert).map_err(|e| format!("{cert}: {e}"))?.collect::<Result<_, _>>().map_err(|e| format!("{cert}: {e}"))?;
    let key = PrivateKeyDer::from_pem_file(key).map_err(|e| format!("{key}: {e}"))?;
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| e.to_string())?;
    Ok(tokio_rustls::TlsAcceptor::from(Arc::new(config)))
}

pub async fn serve(hub: Arc<Hub>, listener: TcpListener, tls: Option<Arc<Certificate>>) {
    if let Some(c) = tls.clone() {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(CERT_CHECK).await;
                let c = c.clone();
                let _ = tokio::task::spawn_blocking(move || c.check()).await;
            }
        });
    }
    let limit = Arc::new(Semaphore::new(MAX_CONCURRENT));
    let door = Door::new(MAX_EACH, MAX_CONCURRENT);
    let mut gate = crate::upgrade::gate();
    loop {
        let Ok(permit) = limit.clone().acquire_owned().await else { return };
        // During a live update offers wait in the backlog; afterwards the listener is the
        // next process's.
        if !crate::upgrade::accepting(&mut gate).await {
            return;
        }
        let accepted = tokio::select! {
            r = listener.accept() => r,
            _ = gate.changed() => continue,
        };
        let (stream, peer) = match accepted {
            Ok(v) => v,
            Err(e) => {
                log::trace!("signaling accept: {e}");
                tokio::time::sleep(Duration::from_millis(20)).await;
                continue;
            }
        };
        let Some(ticket) = (if hub.waterdog.has(peer.ip()) { door.ticket_of_proxy(peer.ip()) } else { door.ticket(peer.ip()) }) else { continue };
        let (hub, tls) = (hub.clone(), tls.as_ref().and_then(|c| c.acceptor()));
        tokio::spawn(async move {
            let _place = permit;
            crate::net::lively(&stream);
            if tokio::time::timeout(TIMEOUT, connection(hub, stream, peer, tls, &ticket)).await.is_err() {
                log::debug!("signaling {peer}: timed out");
            }
        });
    }
}

async fn connection(hub: Arc<Hub>, stream: TcpStream, peer: SocketAddr, tls: Option<tokio_rustls::TlsAcceptor>, ticket: &Ticket) {
    let local = stream.local_addr().ok();
    let mut first = [0u8; 1];
    if stream.peek(&mut first).await.unwrap_or(0) == 0 {
        return;
    }
    if first[0] == 0x16 {
        // A TLS ClientHello.
        match tls {
            Some(acceptor) => match acceptor.accept(stream).await {
                Ok(s) => request(hub, s, peer, local, ticket).await,
                Err(e) => log::debug!("signaling {peer}: TLS: {e}"),
            },
            None => {
                // No certificate configured: refuse the handshake quickly (fatal
                // handshake_failure alert), as vanilla servers do, so clients fall back.
                let mut stream = stream;
                let _ = stream.write_all(&[0x15, 0x03, 0x01, 0x00, 0x02, 0x02, 0x28]).await;
            }
        }
    } else {
        request(hub, stream, peer, local, ticket).await;
    }
}

struct Request {
    /// The client can ask more over the same connection.
    more: bool,
    method: String,
    path: String,
    host: Option<String>,
    body: Vec<u8>,
}

/// `buf`: what has come of this request already; afterwards, of the next.
async fn read_request<S: AsyncRead + Unpin>(s: &mut S, buf: &mut Vec<u8>) -> Option<Request> {
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > MAX_HEAD {
            return None;
        }
        let mut chunk = [0u8; 4096];
        let n = s.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = std::str::from_utf8(&buf[..head_end]).ok()?;
    let mut lines = head.split("\r\n");
    let mut start = lines.next()?.split(' ');
    let (method, path) = (start.next()?.to_string(), start.next()?.to_string());
    let mut more = start.next() == Some("HTTP/1.1");
    let (mut len, mut host) = (0usize, None);
    for l in lines {
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim();
        if k.eq_ignore_ascii_case("content-length") {
            len = v.parse().ok()?;
        } else if k.eq_ignore_ascii_case("host") {
            host = Some(v.to_string());
        } else if k.eq_ignore_ascii_case("connection") {
            more &= !v.split(',').any(|w| w.trim().eq_ignore_ascii_case("close"));
        } else if k.eq_ignore_ascii_case("transfer-encoding") && !v.eq_ignore_ascii_case("identity") {
            return None; // chunked bodies are not used by clients
        }
    }
    if len > MAX_BODY {
        return None;
    }
    buf.drain(..head_end);
    let next = buf.split_off(len.min(buf.len()));
    let mut body = std::mem::replace(buf, next);
    while body.len() < len {
        let mut chunk = vec![0u8; len - body.len()];
        let n = s.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some(Request { more, method, path, host, body })
}

/// The last answer over this connection.
async fn respond<S: AsyncWrite + Unpin>(s: &mut S, status: u16, ty: &str, body: &[u8]) {
    answer(s, status, ty, body, false).await;
    let _ = s.shutdown().await;
}

async fn answer<S: AsyncWrite + Unpin>(s: &mut S, status: u16, ty: &str, body: &[u8], more: bool) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let then = if more { format!("keep-alive\r\nKeep-Alive: timeout={STAYS_OPEN}") } else { "close".into() };
    let head = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nConnection: {then}\r\n\r\n", body.len());
    let mut out = Vec::with_capacity(head.len() + body.len());
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(body);
    let _ = s.write_all(&out).await;
    let _ = s.flush().await;
}

fn is_join(path: &str) -> bool {
    matches!(path.split('?').next(), Some("/v1/join" | "/v1/join/"))
}

async fn request<S: AsyncRead + AsyncWrite + Unpin>(hub: Arc<Hub>, mut s: S, peer: SocketAddr, local: Option<SocketAddr>, ticket: &Ticket) {
    let mut buf = Vec::with_capacity(2048);
    let mut read = read_request(&mut s, &mut buf).await;
    // The details can be asked for again and again, and an offer may follow.
    while let Some(req) = read.as_ref().filter(|r| r.more && r.method == "GET" && is_join(&r.path) && hub.cfg.bedrock.quick_join) {
        let mut gate = crate::upgrade::gate();
        // During a live update offers are the next process's. And many who only look (a school
        // behind one address) must not keep others out.
        if ticket.crowded() || *gate.borrow_and_update() != crate::upgrade::Gate::Open {
            break;
        }
        log::trace!("signaling {peer}: {} {}", req.method, req.path);
        answer(&mut s, 200, "application/json", hub.status_json().as_bytes(), true).await;
        if buf.is_empty() {
            let mut first = [0u8; 1];
            let n = tokio::select! {
                n = tokio::time::timeout(KEPT_OPEN, s.read(&mut first)) => n,
                _ = gate.changed() => return,
            };
            // Nothing more: most connections end here.
            let Ok(Ok(1)) = n else {
                let _ = s.shutdown().await;
                return;
            };
            buf.push(first[0]);
        }
        read = read_request(&mut s, &mut buf).await;
    }
    let Some(req) = read else {
        respond(&mut s, 400, "text/plain", b"Bad request").await;
        return;
    };
    let path = req.path.split('?').next().unwrap_or("");
    match (req.method.as_str(), path.strip_prefix("/v1/join")) {
        ("GET", Some("" | "/")) => {
            let body = hub.status_json();
            respond(&mut s, 200, "application/json", body.as_bytes()).await;
        }
        ("POST", Some(rest)) if rest.len() > 1 && rest.starts_with('/') && !rest[1..].contains('/') => {
            let network_id = &rest[1..];
            let Ok(offer) = String::from_utf8(req.body) else {
                respond(&mut s, 400, "text/plain", b"SDP offer is not UTF-8").await;
                return;
            };
            if offer.is_empty() {
                respond(&mut s, 400, "text/plain", b"Missing SDP offer").await;
                return;
            }
            let addrs = candidate_addrs(&hub, req.host.as_deref(), local, peer).await;
            match hub.accept_offer(&offer, &addrs, true, peer) {
                Ok(answer) => {
                    log::debug!("NetherNet offer from {peer} (network ID {network_id}) answered with {addrs:?}");
                    respond(&mut s, 200, "application/sdp", answer.as_bytes()).await;
                }
                Err(Refused::Identity(e)) => {
                    log::info!("NetherNet connection from {peer} refused: {e}");
                    respond(&mut s, 403, "text/plain", e.as_bytes()).await;
                }
                Err(Refused::Offer(e)) => {
                    log::debug!("NetherNet offer from {peer} not usable: {e}");
                    respond(&mut s, 400, "text/plain", e.as_bytes()).await;
                }
            }
        }
        (_, Some(_)) => respond(&mut s, 405, "text/plain", b"Method not allowed").await,
        _ => respond(&mut s, 404, "text/plain", b"Not found").await,
    }
}

/// Where the client can reach our UDP port: configured public addresses, the address it
/// dialed (Host header, resolved if a name), and the address its TCP connection came in on.
/// Port forwarding usually maps TCP and UDP of the same port, so the dialed address is the
/// right one for clients on the internet and the local one for clients on the LAN.
async fn candidate_addrs(hub: &Hub, host: Option<&str>, local: Option<SocketAddr>, peer: SocketAddr) -> Vec<SocketAddr> {
    let port = hub.addr.port();
    let bound = hub.addr.ip();
    let mut out = Vec::new();
    let mut add = |ip: IpAddr, public: bool| {
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
            v4 => v4,
        };
        // A socket bound to one address only answers there (a configured public address is
        // forwarded to it); 0.0.0.0 only reaches IPv4.
        let family = bound.is_ipv6() || ip.is_ipv4();
        let usable = !ip.is_unspecified() && family && (public || bound.is_unspecified() || ip == bound);
        let a = SocketAddr::new(ip, port);
        if usable && !out.contains(&a) {
            out.push(a);
        }
    };
    for ip in hub.nn.as_ref().map(|n| n.public.clone()).unwrap_or_default() {
        add(ip, true);
    }
    if let Some(h) = host {
        let name = match h.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or(""),
            None => h.rsplit_once(':').map(|(n, p)| if p.chars().all(|c| c.is_ascii_digit()) { n } else { h }).unwrap_or(h),
        };
        if let Ok(ip) = name.parse::<IpAddr>() {
            add(ip, false);
        } else if !name.is_empty() {
            for ip in look_up(name.to_string(), port).await {
                add(ip, false);
            }
        }
    }
    if let Some(l) = local {
        add(l.ip(), false);
    }
    for ip in super::lan::reply_ips(peer.ip()) {
        add(ip, false);
    }
    if out.is_empty() && !bound.is_unspecified() {
        out.push(hub.addr);
    }
    out
}

/// The addresses of a name a client dialed. A look-up goes on after nobody waits for it any
/// more, and takes a thread: only a few are under way at once.
async fn look_up(name: String, port: u16) -> Vec<IpAddr> {
    static UNDER_WAY: Semaphore = Semaphore::const_new(16);
    let Ok(place) = UNDER_WAY.try_acquire() else { return Vec::new() };
    let task = tokio::spawn(async move {
        let _place = place;
        tokio::net::lookup_host((name.as_str(), port)).await.map(|found| found.take(4).map(|a| a.ip()).collect())
    });
    match tokio::time::timeout(Duration::from_secs(2), task).await {
        Ok(Ok(Ok(found))) => found,
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pem(what: &str, der: &[u8]) -> String {
        use base64::Engine;
        format!("-----BEGIN {what}-----\n{}\n-----END {what}-----\n", base64::engine::general_purpose::STANDARD.encode(der))
    }

    /// The offer may come right behind the question for the details, or in pieces.
    #[tokio::test]
    async fn requests_follow_each_other() {
        let all = b"GET /v1/join?id=1 HTTP/1.1\r\nHost: a:1\r\n\r\nPOST /v1/join/7 HTTP/1.1\r\nhost: b\r\ncontent-length: 5\r\n\r\nofferGET / HTTP/1.1\r\nConnection: Close\r\n\r\nGET / HTTP/1.0\r\n\r\n";
        for piece in [1, 7, 60, 4096] {
            let (mut us, mut client) = tokio::io::duplex(64);
            tokio::spawn(async move {
                for p in all.chunks(piece) {
                    client.write_all(p).await.unwrap();
                }
            });
            let mut buf = Vec::new();
            let mut got = Vec::new();
            while let Some(r) = read_request(&mut us, &mut buf).await {
                got.push((r.method, r.path, r.host.unwrap_or_default(), r.body, r.more));
            }
            let told = |m: &str, p: &str, h: &str, b: &[u8], more| (m.to_string(), p.to_string(), h.to_string(), b.to_vec(), more);
            assert_eq!(got, [told("GET", "/v1/join?id=1", "a:1", b"", true), told("POST", "/v1/join/7", "b", b"offer", true), told("GET", "/", "", b"", false), told("GET", "/", "", b"", false)]);
            assert!(buf.is_empty());
        }
    }

    /// A certificate that turns up, or is renewed, while the server runs is used without a
    /// restart, and one that is broken does not take the working one away.
    #[test]
    fn the_certificate_is_read_again_when_its_files_change() {
        let (certs, key) = crate::management::pkcs12::read(include_bytes!("../../textfilter/test_certificate.p12"), "flint").unwrap();
        let chain: String = certs.iter().map(|c| pem("CERTIFICATE", c.as_ref())).collect();
        let key = pem("PRIVATE KEY", key.secret_der());
        let dir = std::env::temp_dir().join(format!("flint-signaling-cert-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (cert_file, key_file) = (dir.join("fullchain.pem"), dir.join("privkey.pem"));
        let (c, k) = (cert_file.to_str().unwrap(), key_file.to_str().unwrap());

        assert!(Certificate::load("", "").is_none());
        assert!(Certificate::load(c, "").unwrap().acceptor().is_none());
        let tls = Certificate::load(c, k).unwrap();
        assert!(tls.acceptor().is_none(), "no files yet");
        std::fs::write(&cert_file, &chain).unwrap();
        tls.check();
        assert!(tls.acceptor().is_none(), "half of it");
        std::fs::write(&key_file, &key).unwrap();
        tls.check();
        let config = |t: &Certificate| Arc::as_ptr(t.acceptor().expect("HTTPS").config()) as usize;
        let first = config(&tls);
        tls.check();
        assert_eq!(config(&tls), first, "nothing changed");
        std::fs::write(&cert_file, "not a certificate").unwrap();
        tls.check();
        assert_eq!(config(&tls), first, "the one before stays");
        std::fs::write(&cert_file, format!("{chain}\n")).unwrap();
        tls.check();
        assert_ne!(config(&tls), first, "the new one is used");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
