//! Web sites of plugins: pages and files a plugin shows to browsers, where the server's
//! owner gave it an address (`[plugins.web]` in flint.toml).
//!
//! The server answers every request itself, on the async runtime's threads: a page the
//! plugin set, or a file from a folder it named inside its own. Nothing a visitor does
//! runs the plugin or touches the game. Only `GET` and `HEAD` exist.
//!
//! The listener is opened by `listen` when the server starts, whether the plugin is there or
//! not (then every page is missing), and goes along in a live update like the others.

use flate2::Compression;
use flate2::write::GzEncoder;
use parking_lot::RwLock;
use std::collections::{BTreeMap, HashMap};
use std::io::{self, Write};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// All pages of a plugin together, and how many pages and folders it may have.
const PAGES_MAX: usize = 16 << 20;
const PAGES: usize = 1024;
const FOLDERS: usize = 64;
const PATH_MAX: usize = 1024;
const HEAD_MAX: usize = 16 << 10;
/// Connections one site holds at once, in all and from one address (a proxy in front
/// makes every visitor come from its own).
const CONNECTIONS: usize = 512;
const CONNECTIONS_EACH: usize = 128;
/// How long a browser may take to ask (again), and to take in 64 KiB of an answer.
const ASK: Duration = Duration::from_secs(20);
const TAKE: Duration = Duration::from_secs(30);
const PIECE: usize = 64 << 10;

/// A page the plugin set.
struct Page {
    kind: String,
    body: Arc<Vec<u8>>,
    /// The same, packed, when that is worth it.
    gzip: Option<Arc<Vec<u8>>>,
    tag: String,
}

/// What a plugin shows.
#[derive(Default)]
pub struct Site {
    pages: RwLock<HashMap<String, Page>>,
    /// `/tiles` to the folder it shows, longest first.
    folders: RwLock<Vec<(String, PathBuf)>>,
}

/// Every plugin's site, by its id.
fn sites() -> &'static RwLock<HashMap<String, Arc<Site>>> {
    static S: OnceLock<RwLock<HashMap<String, Arc<Site>>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

pub fn site(plugin: &str) -> Arc<Site> {
    if let Some(s) = sites().read().get(plugin) {
        return s.clone();
    }
    sites().write().entry(plugin.to_string()).or_default().clone()
}

/// Addresses the owner gave plugins, by plugin id.
static ADDRESSES: OnceLock<BTreeMap<String, String>> = OnceLock::new();

/// Remember what flint.toml says, before the plugins start.
pub fn configure(addresses: &BTreeMap<String, String>) {
    let _ = ADDRESSES.set(addresses.iter().map(|(k, v)| (k.clone(), v.trim().to_string())).filter(|(_, v)| !v.is_empty()).collect());
}

/// The address the owner gave a plugin's site.
pub fn address(plugin: &str) -> Option<String> {
    ADDRESSES.get()?.get(plugin).cloned()
}

/// A path a plugin may use: `/`, `/a/b.png`; no empty, dotted or odd parts.
fn valid_path(path: &str) -> Result<(), String> {
    let ok = path == "/" || path.strip_prefix('/').is_some_and(|p| p.split('/').all(plain_name));
    if !ok || path.len() > PATH_MAX {
        return Err(format!("\"{path}\" is not a path: it is / or starts with / and has names of letters, digits and -_.~+@,= between slashes"));
    }
    Ok(())
}

/// A file name that means the same on every system and cannot lead anywhere else.
fn plain_name(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('.') && !n.ends_with('.') && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~+@,=".contains(&b))
}

impl Site {
    pub fn clear(&self) {
        self.pages.write().clear();
        self.folders.write().clear();
    }

    /// Show `root/folder` at `path`.
    pub fn folder(&self, path: &str, root: &Path, folder: &str) -> Result<(), String> {
        valid_path(path)?;
        let folder = folder.trim_matches('/');
        if !folder.split('/').all(plain_name) {
            return Err(format!("\"{folder}\" is not a folder inside the plugin's own (the plugin's whole folder cannot be shown)"));
        }
        let mut list = self.folders.write();
        list.retain(|(p, _)| p != path);
        if list.len() >= FOLDERS {
            return Err(format!("a site shows at most {FOLDERS} folders"));
        }
        list.push((path.to_string(), root.join(folder)));
        list.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        Ok(())
    }

    pub fn page(&self, path: &str, kind: &str, body: Option<Vec<u8>>) -> Result<(), String> {
        valid_path(path)?;
        let Some(body) = body else {
            self.pages.write().remove(path);
            return Ok(());
        };
        if kind.is_empty() || kind.len() > 256 || !kind.bytes().all(|b| (0x20..0x7f).contains(&b)) {
            return Err(format!("\"{kind}\" is not a content type (such as text/html; charset=utf-8)"));
        }
        let mut pages = self.pages.write();
        let others: usize = pages.iter().filter(|(p, _)| *p != path).map(|(_, p)| p.body.len()).sum();
        if others + body.len() > PAGES_MAX {
            return Err(format!("the pages of a site hold at most {} MiB together: show big things as files", PAGES_MAX >> 20));
        }
        if pages.len() >= PAGES && !pages.contains_key(path) {
            return Err(format!("a site has at most {PAGES} pages: show more as files"));
        }
        let texts = kind.starts_with("text/") || ["json", "javascript", "xml", "svg"].iter().any(|t| kind.contains(t));
        let gzip = (texts && body.len() > 1400).then(|| {
            let mut e = GzEncoder::new(Vec::with_capacity(body.len() / 3), Compression::fast());
            let _ = e.write_all(&body);
            Arc::new(e.finish().unwrap_or_default())
        });
        // FNV-1a: the tag only has to change when the page does.
        let hash = body.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
        let tag = format!("\"{hash:016x}-{:x}\"", body.len());
        pages.insert(path.to_string(), Page { kind: kind.to_string(), body: Arc::new(body), gzip, tag });
        Ok(())
    }

    #[cfg(test)]
    pub fn page_body(&self, path: &str) -> Option<Arc<Vec<u8>>> {
        self.pages.read().get(path).map(|p| p.body.clone())
    }

    /// The file at a (decoded) path, if a folder shows one.
    fn file(&self, path: &str) -> Option<PathBuf> {
        let list = self.folders.read();
        list.iter().find_map(|(at, dir)| {
            let rest = if at == "/" { path.strip_prefix('/')? } else { path.strip_prefix(at.as_str())?.strip_prefix('/')? };
            if !rest.split('/').all(plain_name) {
                return None;
            }
            let file = dir.join(rest);
            // A link inside the folder must not lead out of it.
            let (real, home) = (file.canonicalize().ok()?, dir.canonicalize().ok()?);
            (real.starts_with(&home) && real.is_file()).then_some(real)
        })
    }
}

/// `%41` and the like, once; None for anything that is not text.
fn decode(path: &str) -> Option<String> {
    let b = path.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b.get(i + 1..i + 3).filter(|h| h.iter().all(u8::is_ascii_hexdigit))?;
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn kind_of(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// Open the sites' listeners, one for each address in flint.toml.
pub async fn listen() {
    for (plugin, bind) in ADDRESSES.get().into_iter().flatten() {
        match crate::upgrade::tcp_listener(&format!("web-{plugin}"), bind).await {
            Ok(l) => {
                log::info!("Web site of plugin {plugin} on http://{}", l.local_addr().map_or_else(|_| bind.clone(), |a| a.to_string()));
                tokio::spawn(accept(l, site(plugin)));
            }
            Err(e) => log::error!("[plugins.web] {plugin}: cannot listen on \"{bind}\": {e}"),
        }
    }
}

/// How many connections each address has open.
type Open = Arc<parking_lot::Mutex<HashMap<IpAddr, usize>>>;

/// One open connection; it is counted until it is dropped.
struct Seat(Open, IpAddr);

impl Seat {
    fn take(open: &Open, ip: IpAddr) -> Option<Seat> {
        let mut g = open.lock();
        if g.values().sum::<usize>() >= CONNECTIONS || g.get(&ip).is_some_and(|n| *n >= CONNECTIONS_EACH) {
            return None;
        }
        *g.entry(ip).or_default() += 1;
        Some(Seat(open.clone(), ip))
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut g = self.0.lock();
        if let Some(n) = g.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                g.remove(&self.1);
            }
        }
    }
}

async fn accept(listener: tokio::net::TcpListener, site: Arc<Site>) {
    let open = Open::default();
    let mut gate = crate::upgrade::gate();
    loop {
        if !crate::upgrade::accepting(&mut gate).await {
            return;
        }
        let accepted = tokio::select! {
            r = listener.accept() => r,
            _ = gate.changed() => continue,
        };
        let (sock, peer): (TcpStream, SocketAddr) = match accepted {
            Ok(a) => a,
            // Out of file handles, most likely: let some go before trying again.
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let Some(seat) = Seat::take(&open, peer.ip().to_canonical()) else { continue };
        let site = site.clone();
        tokio::spawn(async move {
            let _ = sock.set_nodelay(true);
            let _ = serve(sock, &site).await;
            drop(seat);
        });
    }
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "too slow")
}

/// A request's first line and the headers that matter here.
struct Ask<'a> {
    method: &'a str,
    path: &'a str,
    keep: bool,
    gzip: bool,
    known: Option<&'a str>,
    body: bool,
}

fn parse(head: &str) -> Option<Ask<'_>> {
    let mut lines = head.split("\r\n");
    let mut words = lines.next()?.split(' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    if words.next().is_some() || !version.starts_with("HTTP/1.") {
        return None;
    }
    let mut ask = Ask { method, path: target.split(['?', '#']).next()?, keep: version != "HTTP/1.0", gzip: false, known: None, body: false };
    for l in lines.filter(|l| !l.is_empty()) {
        let (k, v) = l.split_once(':')?;
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "connection" if v.eq_ignore_ascii_case("close") => ask.keep = false,
            "accept-encoding" => ask.gzip = v.split(',').any(|e| e.trim().eq_ignore_ascii_case("gzip") || e.trim().to_ascii_lowercase().starts_with("gzip;q=1")),
            "if-none-match" => ask.known = Some(v),
            "content-length" if v != "0" => ask.body = true,
            "transfer-encoding" => ask.body = true,
            _ => {}
        }
    }
    Some(ask)
}

enum Body {
    None,
    Bytes(Arc<Vec<u8>>),
    File(PathBuf, u64),
}

/// Answer requests on a connection until it ends.
async fn serve(mut sock: TcpStream, site: &Site) -> io::Result<()> {
    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    loop {
        let end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            if buf.len() > HEAD_MAX {
                return answer(&mut sock, "431 Request Header Fields Too Large", "", Body::None, false, false).await;
            }
            let n = tokio::time::timeout(ASK, sock.read_buf(&mut buf)).await.map_err(|_| timed_out())??;
            if n == 0 {
                return Ok(());
            }
        };
        let head: Vec<u8> = buf.drain(..end + 4).collect();
        let ask = std::str::from_utf8(&head[..end]).ok().and_then(parse);
        let Some(ask) = ask else {
            return answer(&mut sock, "400 Bad Request", "", Body::None, false, false).await;
        };
        if ask.body || !matches!(ask.method, "GET" | "HEAD") {
            return answer(&mut sock, "405 Method Not Allowed", "Allow: GET, HEAD\r\n", Body::None, false, false).await;
        }
        let (status, headers, body) = find(site, &ask).await;
        answer(&mut sock, status, &headers, body, ask.keep, ask.method == "HEAD").await?;
        if !ask.keep {
            return Ok(());
        }
    }
}

/// The answer to a request: its status, headers and body.
async fn find(site: &Site, ask: &Ask<'_>) -> (&'static str, String, Body) {
    // Everything is asked about again each time and answered "not changed" (304) while it
    // is the same, so a browser never shows an old tile.
    let known = |tag: &str| ask.known.is_some_and(|k| k == "*" || k.split(',').any(|t| t.trim().trim_start_matches("W/") == tag));
    let Some(path) = decode(ask.path).filter(|p| p.len() <= PATH_MAX) else { return ("400 Bad Request", String::new(), Body::None) };
    if let Some(p) = site.pages.read().get(&path) {
        let mut h = format!("ETag: {}\r\nCache-Control: no-cache\r\n", p.tag);
        if p.gzip.is_some() {
            h.push_str("Vary: Accept-Encoding\r\n");
        }
        if known(&p.tag) {
            return ("304 Not Modified", h, Body::None);
        }
        h.push_str(&format!("Content-Type: {}\r\n", p.kind));
        return match &p.gzip {
            Some(z) if ask.gzip => ("200 OK", h + "Content-Encoding: gzip\r\n", Body::Bytes(z.clone())),
            _ => ("200 OK", h, Body::Bytes(p.body.clone())),
        };
    }
    let missing = ("404 Not Found", "Cache-Control: no-cache\r\n".to_string(), Body::None);
    let Some(file) = tokio::task::block_in_place(|| site.file(&path)) else { return missing };
    let Ok(meta) = tokio::task::block_in_place(|| std::fs::metadata(&file)) else { return missing };
    let at = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let tag = format!("\"{at:x}-{:x}\"", meta.len());
    let mut h = format!("ETag: {tag}\r\nCache-Control: no-cache\r\n");
    if known(&tag) {
        return ("304 Not Modified", h, Body::None);
    }
    h.push_str(&format!("Content-Type: {}\r\n", kind_of(&file)));
    ("200 OK", h, Body::File(file, meta.len()))
}

async fn answer(sock: &mut TcpStream, status: &str, headers: &str, body: Body, keep: bool, head_only: bool) -> io::Result<()> {
    // A small file is read whole before the length is said, so one that changes meanwhile
    // is still sent as it was at one moment.
    let body = match body {
        Body::File(f, len) if len <= PIECE as u64 * 16 => match tokio::task::block_in_place(|| std::fs::read(&f)) {
            Ok(b) => Body::Bytes(Arc::new(b)),
            Err(_) => return Box::pin(answer(sock, "404 Not Found", "", Body::None, keep, head_only)).await,
        },
        b => b,
    };
    let len = match &body {
        Body::None => 0,
        Body::Bytes(b) => b.len() as u64,
        Body::File(_, n) => *n,
    };
    let mut out = format!("HTTP/1.1 {status}\r\n{headers}X-Content-Type-Options: nosniff\r\nConnection: {}\r\n", if keep { "keep-alive" } else { "close" });
    if !status.starts_with("304") {
        out.push_str(&format!("Content-Length: {len}\r\n"));
    }
    out.push_str("\r\n");
    let mut out = out.into_bytes();
    match body {
        Body::Bytes(b) if !head_only => {
            if b.len() <= PIECE {
                out.extend_from_slice(&b);
                put(sock, &out).await?;
            } else {
                put(sock, &out).await?;
                for piece in b.chunks(PIECE) {
                    put(sock, piece).await?;
                }
            }
        }
        Body::File(f, n) if !head_only => {
            put(sock, &out).await?;
            let mut file = tokio::task::block_in_place(|| std::fs::File::open(f))?;
            let mut left = n;
            let mut buf = vec![0u8; PIECE];
            while left > 0 {
                let want = left.min(PIECE as u64) as usize;
                // Shorter than it was: end the connection, the length said was wrong.
                tokio::task::block_in_place(|| io::Read::read_exact(&mut file, &mut buf[..want]))?;
                put(sock, &buf[..want]).await?;
                left -= want as u64;
            }
        }
        _ => put(sock, &out).await?,
    }
    if !keep {
        sock.shutdown().await?;
    }
    Ok(())
}

async fn put(sock: &mut TcpStream, b: &[u8]) -> io::Result<()> {
    tokio::time::timeout(TAKE, sock.write_all(b)).await.map_err(|_| timed_out())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("flint-web-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("web/tiles/0")).unwrap();
        d
    }

    #[test]
    fn only_what_the_plugin_shows_can_be_reached() {
        let d = dir("reach");
        std::fs::write(d.join("secret.txt"), "no").unwrap();
        std::fs::write(d.join("web/tiles/0/a.bin"), "tile").unwrap();
        std::fs::write(d.join("web/.hidden"), "no").unwrap();
        let s = Site::default();
        s.folder("/tiles", &d, "web/tiles").unwrap();
        s.folder("/", &d, "web").unwrap();
        for bad in ["", ".", "..", "../x", "/", "a//b", "a/../..", "a\\b", "C:"] {
            assert!(s.folder("/x", &d, bad).is_err(), "{bad:?}");
        }
        for bad in ["", "x", "//", "/a/", "/..", "/a b", "/a?b"] {
            assert!(s.page(bad, "text/plain", Some(vec![])).is_err(), "{bad:?}");
        }
        assert!(s.page("/a", "text/plain\r\nX: y", Some(vec![])).is_err());
        assert!(s.file("/tiles/0/a.bin").is_some());
        for bad in ["/tiles", "/tiles/", "/tiles/0", "/tiles/../secret.txt", "/../secret.txt", "/.hidden", "/tiles/0/a.bin/", "/tiles//0/a.bin", "/tiles0/a.bin", "/secret.txt"] {
            assert!(s.file(bad).is_none(), "{bad:?}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.join("secret.txt"), d.join("web/out.txt")).unwrap();
            assert!(s.file("/out.txt").is_none(), "a link that leads out");
        }
        assert_eq!(decode("/a%2e%2E/%62").as_deref(), Some("/a../b"));
        assert_eq!((decode("/%"), decode("/%zz"), decode("/%ff")), (None, None, None));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pages_are_limited() {
        let s = Site::default();
        s.page("/a", "text/plain", Some(vec![0; PAGES_MAX - 10])).unwrap();
        assert!(s.page("/b", "text/plain", Some(vec![0; 11])).is_err());
        s.page("/a", "text/plain", Some(vec![0; 5])).unwrap();
        s.page("/b", "text/plain", Some(vec![0; 11])).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn browsers_get_pages_and_files() {
        let d = dir("serve");
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 >> 3) as u8).collect();
        std::fs::write(d.join("web/tiles/0/a.bin"), &big).unwrap();
        let s = Arc::new(Site::default());
        s.folder("/tiles", &d, "web/tiles").unwrap();
        let text = "hello ".repeat(1000);
        s.page("/", "text/html", Some(text.clone().into_bytes())).unwrap();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        tokio::spawn(accept(l, s.clone()));
        let mut c = TcpStream::connect(at).await.unwrap();
        // Two questions on one connection, sent together.
        c.write_all(b"GET /?v=1 HTTP/1.1\r\nHost: x\r\n\r\nGET /tiles/0/a%2Ebin HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
        async fn read(c: &mut TcpStream) -> (String, Vec<u8>) {
            let mut b = Vec::new();
            let end = loop {
                if let Some(i) = b.windows(4).position(|w: &[u8]| w == b"\r\n\r\n") {
                    break i + 4;
                }
                assert!(c.read_buf(&mut b).await.unwrap() > 0);
            };
            let head = String::from_utf8(b[..end].to_vec()).unwrap();
            let len: usize = head.split("Content-Length: ").nth(1).map_or(0, |l| l.split("\r\n").next().unwrap().parse().unwrap());
            let mut body = b.split_off(end);
            // (Whatever follows belongs to the next answer: these tests read it as one.)
            while body.len() < len {
                assert!(c.read_buf(&mut body).await.unwrap() > 0);
            }
            (head, body)
        }
        let (head, mut body) = read(&mut c).await;
        assert!(head.starts_with("HTTP/1.1 200 OK") && head.contains("Content-Type: text/html\r\n") && head.contains("Vary"), "{head}");
        assert_eq!(&body[..text.len()], text.as_bytes());
        body.drain(..text.len());
        while body.len() < big.len() {
            assert!(c.read_buf(&mut body).await.unwrap() > 0);
        }
        assert_eq!(&body[body.len() - big.len()..], &big[..]);
        // Known already, packed, only the head, missing, not a question.
        let tag = head.split("ETag: ").nth(1).unwrap().split("\r\n").next().unwrap().to_string();
        c.write_all(format!("GET / HTTP/1.1\r\nIf-None-Match: {tag}\r\n\r\n").as_bytes()).await.unwrap();
        let (head, body) = read(&mut c).await;
        assert!(head.starts_with("HTTP/1.1 304") && body.is_empty(), "{head}");
        c.write_all(b"GET / HTTP/1.1\r\nAccept-Encoding: br, gzip\r\n\r\n").await.unwrap();
        let (head, body) = read(&mut c).await;
        assert!(head.contains("Content-Encoding: gzip"), "{head}");
        let mut out = String::new();
        io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&body[..]), &mut out).unwrap();
        assert_eq!(out, text);
        c.write_all(b"GET /nope HTTP/1.1\r\n\r\n").await.unwrap();
        assert!(read(&mut c).await.0.starts_with("HTTP/1.1 404"));
        c.write_all(b"POST / HTTP/1.1\r\nContent-Length: 3\r\n\r\nabc").await.unwrap();
        assert!(read(&mut c).await.0.starts_with("HTTP/1.1 405"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
