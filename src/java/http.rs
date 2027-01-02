//! The resource pack download, on the Java game port.
//!
//! Java clients fetch a server's resource pack over HTTP. Flint answers that on the port
//! the game itself uses, so the pack built from plugin items needs no second port, no
//! forwarding rule and no web host: a client that reached the server to play can fetch
//! the pack the same way. A request is told from the game by its first bytes (`GET `;
//! a game handshake starts with its length and packet id 0).
//!
//! Only that file and the pack with Bedrock's look (`looks`) are served, to anyone who asks:
//! they hold nothing but the textures and names every joining player is sent anyway.

use crate::memory::Cold;
use crate::plugin::content;
use std::io;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// The folder part of the pack's address: `http://<host>:<port>/flint-pack/<sha1>.zip`.
const PATH: &str = "flint-pack";
/// How long a request may take to come, all of it.
const TIMEOUT: Duration = Duration::from_secs(10);
/// A request's head is a few hundred bytes; anything much longer is not one of ours.
const MAX_HEAD: usize = 8192;
/// How long a download of the pack may take.
const LONGEST: Duration = Duration::from_secs(3600);
/// How long a piece of it may wait for room on the line.
const STANDS_STILL: Duration = Duration::from_secs(120);

/// The pack's address for a client that connected to `host`:`port` (what its handshake
/// says it dialled), or None when the handshake names nothing usable.
pub fn pack_url(host: &str, port: u16, sha1: &str) -> Option<String> {
    // Some proxies and mod loaders append their own data after a NUL.
    let host = host.split('\0').next().unwrap_or("").trim_end_matches('.');
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'_')) {
        return None;
    }
    let host = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
    Some(format!("http://{host}:{port}/{PATH}/{sha1}.zip"))
}

/// Whether a new connection opens with an HTTP request rather than the game. Looks at
/// its first bytes without taking them.
pub async fn is_request(sock: &TcpStream) -> bool {
    let mut b = [0u8; 4];
    for _ in 0..50 {
        match tokio::time::timeout(TIMEOUT, sock.peek(&mut b)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return false,
            Ok(Ok(n)) if n == b.len() => return b == *b"GET " || b == *b"HEAD",
            // Fewer bytes than needed so far: still possibly a request?
            Ok(Ok(n)) if b"GET ".starts_with(&b[..n]) || b"HEAD".starts_with(&b[..n]) => tokio::time::sleep(Duration::from_millis(10)).await,
            Ok(Ok(_)) => return false,
        }
    }
    false
}

/// A request's head, or None if it is none.
async fn read_head(sock: &mut TcpStream) -> io::Result<Option<Vec<u8>>> {
    let mut head = Vec::with_capacity(512);
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut buf).await?;
        if n == 0 || head.len() + n > MAX_HEAD {
            return Ok(None);
        }
        head.extend_from_slice(&buf[..n]);
    }
    Ok(Some(head))
}

/// Answer one request and close: the pack for its own address, 404 for anything else.
pub async fn serve(mut sock: TcpStream) -> io::Result<()> {
    let Some(head) = tokio::time::timeout(TIMEOUT, read_head(&mut sock)).await?? else { return Ok(()) };
    let head = String::from_utf8_lossy(&head);
    let mut words = head.lines().next().unwrap_or("").split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let pack = content::get().map(|c| &c.java).into_iter().chain(crate::looks::java_pack()).find(|p| {
        path.strip_prefix('/').and_then(|p| p.strip_prefix(PATH)).and_then(|p| p.strip_prefix('/')).and_then(|p| p.strip_suffix(".zip"))
            == Some(p.sha1.as_str())
    });
    match pack {
        Some(p) => {
            let headers = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nCache-Control: public, max-age=31536000, immutable\r\nConnection: close\r\n\r\n",
                p.zip.len()
            );
            sock.write_all(headers.as_bytes()).await?;
            if method == "GET" {
                // (However slow the line is, it does not stay for ever.)
                tokio::time::timeout(LONGEST, send(&mut sock, &p.zip)).await??;
            }
        }
        None => sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?,
    }
    sock.shutdown().await
}

/// A pack, a piece at a time.
async fn send(sock: &mut TcpStream, zip: &Cold) -> io::Result<()> {
    const PIECE: usize = 64 << 10;
    let mut line = crate::net::line::Line::default();
    for from in (0..zip.len()).step_by(PIECE) {
        tokio::time::timeout(STANDS_STILL, sock.write_all(&zip.part(from, PIECE)?)).await??;
        line.busy(sock, "A player");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two ends of a connection.
    async fn line() -> (TcpStream, TcpStream) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
        (client, listener.accept().await.unwrap().0)
    }

    /// Whoever asks gets an answer, and a request has to be there in time as a whole.
    #[tokio::test]
    async fn a_request_comes_in_time() {
        let (mut client, server) = line().await;
        client.write_all(b"GET /other HTTP/1.1\r\n").await.unwrap();
        let answering = tokio::spawn(serve(server));
        client.write_all(b"Host: a\r\n\r\n").await.unwrap();
        let mut said = String::new();
        client.read_to_string(&mut said).await.unwrap();
        assert!(said.starts_with("HTTP/1.1 404 "), "{said}");
        answering.await.unwrap().unwrap();

        let (mut client, server) = line().await;
        let answering = tokio::spawn(serve(server));
        let began = std::time::Instant::now();
        while !answering.is_finished() {
            assert!(began.elapsed() < TIMEOUT + Duration::from_secs(5), "it is still waited for");
            let _ = client.write_all(b"a").await;
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert_eq!(answering.await.unwrap().unwrap_err().kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn the_pack_address_is_where_the_client_connected() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(pack_url("play.example.com", 25565, sha).unwrap(), format!("http://play.example.com:25565/flint-pack/{sha}.zip"));
        // an SRV target's trailing dot, a mod loader's marker after a NUL, IPv6
        assert_eq!(pack_url("mc.example.com.", 25570, sha).unwrap(), format!("http://mc.example.com:25570/flint-pack/{sha}.zip"));
        assert_eq!(pack_url("192.168.1.20\0FML3\0", 25565, sha).unwrap(), format!("http://192.168.1.20:25565/flint-pack/{sha}.zip"));
        assert_eq!(pack_url("::1", 25565, sha).unwrap(), format!("http://[::1]:25565/flint-pack/{sha}.zip"));
        assert_eq!(pack_url("", 25565, sha), None);
        assert_eq!(pack_url("bad host/../x", 25565, sha), None);
    }
}
