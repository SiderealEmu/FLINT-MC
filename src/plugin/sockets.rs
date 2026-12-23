//! Web sockets, for plugins: lines that stay open to a service (a chat bot's gateway, a
//! panel, another server) and carry messages both ways. They go only where the plugin's web
//! requests may go (`net`, `[plugins.network]` in flint.toml).
//!
//! A socket is looked after by one thread of its own runtime, made when the first plugin
//! opens one. What comes in waits in a channel until the plugin clock hands it to the
//! plugin, and when that channel is full nothing more is read: a service that talks faster
//! than the plugin listens is slowed down, and the game never waits for the network.

use super::net::{self, Policy, Trust};
use futures_util::{SinkExt, StreamExt};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::time::{Instant, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message, http};

/// Sockets one plugin may have open.
pub const SOCKETS_MAX: usize = 4;
/// The biggest message a plugin may send, and the biggest it may get.
pub const SEND_MAX: usize = 1 << 20;
const GET_MAX: usize = 4 << 20;
/// Messages that may wait in either direction.
const WAITING: usize = 256;
/// How long connecting may take, all in all.
const CONNECT: Duration = Duration::from_secs(15);
/// How long the other side may take to take a message in, and to say goodbye.
const TAKE: Duration = Duration::from_secs(30);
const GOODBYE: Duration = Duration::from_secs(5);
/// A quiet line is asked for a sign of life, and given up when none came for three of these.
const PING: Duration = Duration::from_secs(30);
/// What a line that just broke off is closed with (RFC 6455, 7.4.1).
const BROKEN: u16 = 1006;

#[derive(Clone, Debug, PartialEq)]
pub enum Word {
    Text(String),
    Data(Vec<u8>),
}

/// What a plugin hears of its socket.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Open,
    Word(Word),
    /// The last thing it hears.
    Closed(u16, String),
}

enum Order {
    Say(Word),
    Close(u16, String),
}

struct Line {
    orders: Sender<Order>,
    news: Receiver<News>,
}

/// A plugin's sockets. They close when this goes (the plugin stopped).
#[derive(Default)]
pub struct Sockets {
    last: u32,
    open: BTreeMap<u32, Line>,
}

impl Sockets {
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Check where it goes and start connecting; the number of the socket.
    pub fn open(&mut self, policy: &Arc<Policy>, plugin: &str, url: &str, headers: Vec<(String, String)>) -> Result<u32, String> {
        if self.open.len() >= SOCKETS_MAX {
            return Err(format!("{SOCKETS_MAX} sockets are open already: close one first"));
        }
        let to = net::socket_target(policy, plugin, url)?;
        net::check_headers(&headers)?;
        let mut request = url.into_client_request().map_err(|e| format!("\"{url}\" is not an address: {e}"))?;
        let agent = http::HeaderValue::from_str(&format!("Flint-plugin/{plugin}")).map_err(|e| e.to_string())?;
        request.headers_mut().insert(http::header::USER_AGENT, agent);
        for (k, v) in &headers {
            let (k, v) = (http::HeaderName::from_bytes(k.as_bytes()), http::HeaderValue::from_str(v));
            request.headers_mut().insert(k.map_err(|e| e.to_string())?, v.map_err(|e| e.to_string())?);
        }
        let ((orders, inbox), (tell, news)) = (channel(WAITING), channel(WAITING));
        runtime()?.spawn(async move {
            let (code, why) = live(to, request, inbox, &tell).await;
            // (Nobody listening: the plugin stopped meanwhile.)
            let _ = tell.send(News::Closed(code, why)).await;
        });
        self.last = self.last.wrapping_add(1).max(1);
        self.open.insert(self.last, Line { orders, news });
        Ok(self.last)
    }

    pub fn send(&mut self, socket: u32, word: Word) -> Result<(), String> {
        let size = match &word {
            Word::Text(t) => t.len(),
            Word::Data(d) => d.len(),
        };
        if size > SEND_MAX {
            return Err(format!("the message is bigger than {} MiB", SEND_MAX >> 20));
        }
        let line = self.open.get(&socket).ok_or("no such socket: it is closed")?;
        line.orders.try_send(Order::Say(word)).map_err(|e| match e {
            tokio::sync::mpsc::error::TrySendError::Full(_) => format!("{WAITING} messages wait to be sent already"),
            tokio::sync::mpsc::error::TrySendError::Closed(_) => "the socket is closed".to_string(),
        })
    }

    /// Say goodbye. What was sent before still goes out, and the plugin hears when it is over.
    pub fn close(&mut self, socket: u32, code: u16, reason: &str) -> Result<(), String> {
        if !matches!(code, 1000 | 3000..=4999) {
            return Err(format!("{code} is not a code to close with: it is 1000, or one from 3000 to 4999"));
        }
        if reason.len() > 123 {
            return Err("the reason is longer than 123 bytes".into());
        }
        let Some(line) = self.open.get_mut(&socket) else { return Ok(()) };
        if line.orders.try_send(Order::Close(code, reason.into())).is_err() {
            // It takes nothing in any more: hang up. (Dropping the sender ends it.)
            line.orders = channel(1).0;
        }
        Ok(())
    }

    /// The next thing one of them has to say, the oldest socket first. `left`: how many more
    /// each may say this time.
    pub fn next(&mut self, left: &mut BTreeMap<u32, usize>) -> Option<(u32, News)> {
        for (&id, line) in &mut self.open {
            let left = left.entry(id).or_insert(WAITING);
            if *left == 0 {
                continue;
            }
            let news = match line.news.try_recv() {
                Ok(news) => news,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => continue,
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => News::Closed(BROKEN, "it broke off".into()),
            };
            *left -= 1;
            if matches!(news, News::Closed(..)) {
                self.open.remove(&id);
            }
            return Some((id, news));
        }
        None
    }
}

pub(super) fn runtime() -> Result<&'static tokio::runtime::Handle, String> {
    static RT: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();
    let rt = RT.get_or_init(|| {
        let made =
            tokio::runtime::Builder::new_multi_thread().worker_threads(1).max_blocking_threads(4).thread_name("flint-plugin-sockets").enable_all().build();
        made.map_err(|e| format!("cannot open sockets: {e}"))
    });
    rt.as_ref().map(|rt| rt.handle()).map_err(Clone::clone)
}

/// A socket from its first packet to its last; how it ended.
async fn live(to: net::SocketTarget, request: http::Request<()>, orders: Receiver<Order>, tell: &Sender<News>) -> (u16, String) {
    let late = || (BROKEN, format!("no connection within {} seconds", CONNECT.as_secs()));
    let by = Instant::now() + CONNECT;
    let tcp = match tokio::time::timeout_at(by, connect(&to)).await {
        Ok(Ok(tcp)) => tcp,
        Ok(Err(why)) => return (BROKEN, why),
        Err(_) => return late(),
    };
    if !to.tls {
        return match tokio::time::timeout_at(by, shake(request, tcp)).await {
            Ok(Ok(ws)) => talk(ws, orders, tell).await,
            Ok(Err(why)) => (BROKEN, why),
            Err(_) => late(),
        };
    }
    let secured = async {
        let name = rustls::pki_types::ServerName::try_from(to.host.clone()).map_err(|e| e.to_string())?;
        let tls = tokio_rustls::TlsConnector::from(tls_config()).connect(name, tcp).await.map_err(|e| e.to_string())?;
        shake(request, tls).await
    };
    match tokio::time::timeout_at(by, secured).await {
        Ok(Ok(ws)) => talk(ws, orders, tell).await,
        Ok(Err(why)) => (BROKEN, why),
        Err(_) => late(),
    }
}

pub(super) fn tls_config() -> Arc<rustls::ClientConfig> {
    static TLS: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    TLS.get_or_init(|| {
        #[allow(unused_mut)] // the tests bring a root of their own
        let mut roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        #[cfg(test)]
        roots.add(tests::der(tests::ROOT).into()).expect("a root");
        #[allow(deprecated)] // ring has no post-quantum key exchange
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().expect("ring has them");
        Arc::new(config.with_root_certificates(roots).with_no_client_auth())
    })
    .clone()
}

/// Look the host up and connect to an address the plugin may reach: the one that is checked
/// is the one connected to.
pub(super) async fn connect(to: &net::SocketTarget) -> Result<TcpStream, String> {
    let found: Vec<SocketAddr> = tokio::net::lookup_host((to.host.as_str(), to.port)).await.map_err(|_| "the host was not found".to_string())?.collect();
    let may: Vec<SocketAddr> = found.into_iter().filter(|a| to.trust == Trust::Named || net::public(a.ip())).collect();
    if may.is_empty() {
        return Err(format!("{} is an address on a private network; the owner can allow it by writing that very host in [plugins.network]", to.host));
    }
    let tcp = TcpStream::connect(&may[..]).await.map_err(|e| e.to_string())?;
    let _ = tcp.set_nodelay(true);
    Ok(tcp)
}

async fn shake<S: AsyncRead + AsyncWrite + Unpin>(request: http::Request<()>, stream: S) -> Result<WebSocketStream<S>, String> {
    let config = WebSocketConfig::default().max_message_size(Some(GET_MAX)).max_frame_size(Some(GET_MAX));
    match tokio_tungstenite::client_async_with_config(request, stream, Some(config)).await {
        Ok((ws, _)) => Ok(ws),
        Err(Error::Http(answer)) => Err(format!("the service answered {}", answer.status())),
        Err(e) => Err(explain(e)),
    }
}

fn explain(e: Error) -> String {
    match e {
        Error::Io(io) => io.to_string(),
        Error::Capacity(_) => format!("a message was bigger than {} MiB", GET_MAX >> 20),
        other => other.to_string(),
    }
}

/// Messages both ways until one side has enough.
async fn talk<S: AsyncRead + AsyncWrite + Unpin>(mut ws: WebSocketStream<S>, mut orders: Receiver<Order>, tell: &Sender<News>) -> (u16, String) {
    if tell.send(News::Open).await.is_err() {
        return goodbye(ws, 1001, "").await;
    }
    let mut ping = tokio::time::interval_at(Instant::now() + PING, PING);
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            order = orders.recv() => {
                let word = match order {
                    Some(Order::Say(Word::Text(t))) => Message::Text(t.into()),
                    Some(Order::Say(Word::Data(d))) => Message::Binary(d.into()),
                    Some(Order::Close(code, why)) => return goodbye(ws, code, &why).await,
                    // The plugin is gone.
                    None => return goodbye(ws, 1001, "").await,
                };
                match timeout(TAKE, ws.send(word)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => return (BROKEN, explain(e)),
                    Err(_) => return (BROKEN, format!("a message was not taken in within {} seconds", TAKE.as_secs())),
                }
            }
            got = ws.next() => {
                heard = Instant::now();
                let word = match got {
                    Some(Ok(Message::Text(t))) => Word::Text(t.as_str().to_string()),
                    Some(Ok(Message::Binary(d))) => Word::Data(d.to_vec()),
                    Some(Ok(Message::Close(frame))) => {
                        // (The answer to it is on its way: `ws` sends it as it is asked for more.)
                        let _ = timeout(GOODBYE, ws.next()).await;
                        return frame.map_or((1005, String::new()), |f| (f.code.into(), f.reason.as_str().to_string()));
                    }
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => return (BROKEN, explain(e)),
                    None => return (BROKEN, "it broke off".into()),
                };
                if tell.send(News::Word(word)).await.is_err() {
                    return goodbye(ws, 1001, "").await;
                }
                // (Waiting for the plugin is not the other side's silence.)
                heard = Instant::now();
            }
            _ = ping.tick() => {
                if heard.elapsed() > PING * 3 {
                    return (BROKEN, format!("no sign of life for {} seconds", (PING * 3).as_secs()));
                }
                if timeout(TAKE, ws.send(Message::Ping(Vec::new().into()))).await.is_err() {
                    return (BROKEN, "nothing goes out any more".into());
                }
            }
        }
    }
}

/// Close the line from this side, and give the other side a moment to answer.
async fn goodbye<S: AsyncRead + AsyncWrite + Unpin>(mut ws: WebSocketStream<S>, code: u16, why: &str) -> (u16, String) {
    let frame = CloseFrame { code: CloseCode::from(code), reason: why.to_string().into() };
    let _ = timeout(GOODBYE, async {
        ws.close(Some(frame)).await?;
        while let Some(more) = ws.next().await {
            more?;
        }
        Ok::<(), Error>(())
    })
    .await;
    (code, why.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::mpsc;
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

    // A root made for these tests, and what it vouches for: `localhost`. Its own key is gone.
    pub const ROOT: &str = "\
        MIIBizCCATGgAwIBAgIUL+18+zGy8ydrfPbCfXunFPTwxPkwCgYIKoZIzj0EAwIwGjEYMBYGA1UEAwwPRmxpbnQgdGVzdCByb290MCAXDTI2MTIyMzAwMjExNloYDzIxMjYxMTI5MDAy\
        MTE2WjAaMRgwFgYDVQQDDA9GbGludCB0ZXN0IHJvb3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAASLnLOkBTuPqV9Zq2/NL1s6jBxryMEVDAxtlooXk+09CCR+XZYFhDdOL35XxRwl\
        JEpxzQoWCL+GCTXgxB2nTNefo1MwUTAdBgNVHQ4EFgQUD2Wq0mci77ioz08c9DEJz+K6IjwwHwYDVR0jBBgwFoAUD2Wq0mci77ioz08c9DEJz+K6IjwwDwYDVR0TAQH/BAUwAwEB/zAK\
        BggqhkjOPQQDAgNIADBFAiEAqmtXOdgcKFOpMkm6Ii0ItPCuyd6N7BUm41Xbeq9qQmYCIGvB7cL4t0fOQfr6eWmJjc1dK3jrfZmh8n5U1+3Rvs+S\
    ";
    const LEAF: &str = "\
        MIIBqjCCAVCgAwIBAgIUWljMR31PSdyRAK2hWLx9vhLVmTMwCgYIKoZIzj0EAwIwGjEYMBYGA1UEAwwPRmxpbnQgdGVzdCByb290MCAXDTI2MTIyMzAwMjExNloYDzIxMjYxMTI5MDAy\
        MTE2WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAASeF/jTaggJNW4Qj1gzhGNgGXDp6aH/WGtBV9/JZsDNUasROO8oT2V1vLVc02YqCkVtoxXN\
        EVTDyRta3xzLZMieo3gwdjAUBgNVHREEDTALgglsb2NhbGhvc3QwCQYDVR0TBAIwADATBgNVHSUEDDAKBggrBgEFBQcDATAdBgNVHQ4EFgQU68m5aUl1Wo0Ej/SzjuN2MHCj5aQwHwYD\
        VR0jBBgwFoAUD2Wq0mci77ioz08c9DEJz+K6IjwwCgYIKoZIzj0EAwIDSAAwRQIhAMP6pxUSR4nH61MujQVa4vKLKGZFDhG8YVuBW7ic7cU/AiAaM6BhCqN25D+g9OMT4jUNRHrzuspJ\
        RqBgaimhd133sQ==\
    ";
    const KEY: &str = "\
        MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg7p67O2YCR17ZT+It2FJi2M7dcdXVr5N9CR5TRDNwpU6hRANCAASeF/jTaggJNW4Qj1gzhGNgGXDp6aH/WGtBV9/JZsDN\
        UasROO8oT2V1vLVc02YqCkVtoxXNEVTDyRta3xzLZMie\
    ";

    pub fn der(text: &str) -> Vec<u8> {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(text.trim()).unwrap()
    }

    fn policy(host: &str) -> Arc<Policy> {
        Arc::new(Policy::parse(&[("bridge".to_string(), vec![host.to_string()])].into()))
    }

    /// The next thing the sockets say.
    fn hear(s: &mut Sockets) -> (u32, News) {
        for _ in 0..1000 {
            if let Some(news) = s.next(&mut BTreeMap::new()) {
                return news;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("nothing heard for ten seconds");
    }

    fn text(t: &str) -> Word {
        Word::Text(t.into())
    }

    /// What the service below heard from its callers.
    #[derive(Debug, PartialEq)]
    pub enum Said {
        /// Someone calls: the path, and the `Host`, `User-Agent` and `Authorization` they name.
        Hello([String; 4]),
        Text(String),
        Left(u16, String),
    }

    /// A service that says back what it hears, and hangs up (4001) when that ends in `bye`.
    pub fn service(tls: bool) -> (u16, mpsc::Receiver<Said>) {
        let (told, tells) = mpsc::channel();
        let (at, port) = mpsc::channel();
        runtime().unwrap().spawn(async move {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            at.send(l.local_addr().unwrap().port()).unwrap();
            loop {
                let (tcp, _) = l.accept().await.unwrap();
                if !tls {
                    serve(tcp, &told).await;
                    continue;
                }
                let (cert, key) = (der(LEAF).into(), rustls::pki_types::PrivatePkcs8KeyDer::from(der(KEY)).into());
                #[allow(deprecated)]
                let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()));
                let config = config.with_safe_default_protocol_versions().unwrap().with_no_client_auth().with_single_cert(vec![cert], key).unwrap();
                if let Ok(tls) = tokio_rustls::TlsAcceptor::from(Arc::new(config)).accept(tcp).await {
                    serve(tls, &told).await;
                }
            }
        });
        (port.recv().unwrap(), tells)
    }

    /// One caller. (Nobody may be left to be told: the test is over.)
    async fn serve<S: AsyncRead + AsyncWrite + Unpin>(stream: S, told: &mpsc::Sender<Said>) {
        #[allow(clippy::result_large_err)] // as the library wants it
        let seen = |r: &Request, answer: Response| {
            let head = |k: &str| r.headers().get(k).map_or("", |v| v.to_str().unwrap()).to_string();
            let _ = told.send(Said::Hello([r.uri().to_string(), head("host"), head("user-agent"), head("authorization")]));
            Ok(answer)
        };
        let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, seen).await else { return };
        while let Some(Ok(got)) = ws.next().await {
            match got {
                Message::Text(t) => {
                    let _ = told.send(Said::Text(t.as_str().to_string()));
                    if t.as_str().ends_with("bye") {
                        let _ = ws.close(Some(CloseFrame { code: CloseCode::from(4001), reason: "as you wish".into() })).await;
                    } else {
                        let _ = ws.send(Message::Text(t)).await;
                    }
                }
                Message::Close(f) => _ = told.send(f.map_or(Said::Left(1005, String::new()), |f| Said::Left(f.code.into(), f.reason.as_str().to_string()))),
                m @ Message::Binary(_) => _ = ws.send(m).await,
                _ => {}
            }
        }
    }

    fn hello(tells: &mpsc::Receiver<Said>) -> String {
        let Said::Hello(of) = tells.recv().unwrap() else { panic!("no hello") };
        of.join(" ")
    }

    #[test]
    fn a_socket_carries_messages_both_ways_until_either_side_closes_it() {
        let (port, tells) = service(false);
        let (mut s, local) = (Sockets::default(), policy(&format!("127.0.0.1:{port}")));
        assert!(s.is_empty());
        let url = format!("ws://127.0.0.1:{port}/room?v=1");
        let id = s.open(&local, "bridge", &url, vec![("Authorization".into(), "Bearer x".into())]).unwrap();
        // Said before it is open: it goes out then.
        s.send(id, text("first")).unwrap();
        assert_eq!(hear(&mut s), (id, News::Open));
        assert_eq!(hello(&tells), format!("/room?v=1 127.0.0.1:{port} Flint-plugin/bridge Bearer x"));
        assert_eq!(hear(&mut s), (id, News::Word(text("first"))));
        let big = Word::Data((0..SEND_MAX).map(|i| i as u8).collect());
        s.send(id, big.clone()).unwrap();
        s.send(id, text("übrig")).unwrap();
        assert_eq!(hear(&mut s), (id, News::Word(big)));
        assert_eq!(hear(&mut s), (id, News::Word(text("übrig"))));
        assert!(s.send(id, Word::Data(vec![0; SEND_MAX + 1])).unwrap_err().contains("bigger than 1 MiB"));
        s.send(id, text("bye")).unwrap();
        assert_eq!(hear(&mut s), (id, News::Closed(4001, "as you wish".into())));
        assert!(s.is_empty() && s.send(id, text("more")).is_err() && s.close(id, 1000, "").is_ok());

        // Closed by the plugin, with what it said before still going out; and by its end.
        for stops in [false, true] {
            while tells.try_recv().is_ok() {}
            let id = s.open(&local, "bridge", &url, vec![]).unwrap();
            assert_eq!(hear(&mut s), (id, News::Open));
            hello(&tells);
            s.send(id, text("last words")).unwrap();
            let left = if stops {
                s = Sockets::default();
                Said::Left(1001, String::new())
            } else {
                assert!(s.close(id, 1006, "").unwrap_err().contains("3000 to 4999") && s.close(id, 1000, &"x".repeat(124)).is_err());
                s.close(id, 4000, "enough").unwrap();
                Said::Left(4000, "enough".into())
            };
            assert_eq!([tells.recv().unwrap(), tells.recv().unwrap()], [Said::Text("last words".into()), left]);
            if !stops {
                // (Its last words may have come back before it was closed.)
                let last = std::iter::repeat_with(|| hear(&mut s).1).find(|n| matches!(n, News::Closed(..)));
                assert_eq!(last, Some(News::Closed(4000, "enough".into())));
            }
        }
    }

    #[test]
    fn a_secure_socket_knows_who_it_talks_to() {
        let (port, tells) = service(true);
        let mut s = Sockets::default();
        let id = s.open(&policy("localhost:*"), "bridge", &format!("wss://localhost:{port}/"), vec![]).unwrap();
        assert_eq!(hear(&mut s), (id, News::Open));
        assert_eq!(hello(&tells), format!("/ localhost:{port} Flint-plugin/bridge "));
        s.send(id, text("hush")).unwrap();
        assert_eq!(hear(&mut s), (id, News::Word(text("hush"))));
        s.close(id, 1000, "").unwrap();
        assert_eq!(hear(&mut s), (id, News::Closed(1000, String::new())));
        // The same certificate under another name is somebody else.
        s.open(&policy("127.0.0.1:*"), "bridge", &format!("wss://127.0.0.1:{port}/"), vec![]).unwrap();
        let (_, end) = hear(&mut s);
        assert!(matches!(&end, News::Closed(BROKEN, why) if why.contains("certificate")), "{end:?}");
    }

    #[test]
    fn a_socket_goes_only_where_it_may_and_says_why_it_came_to_nothing() {
        let mut s = Sockets::default();
        let local = policy("127.0.0.1:*");
        let mut refused = |p: &Arc<Policy>, url: &str, h: &[(&str, &str)]| {
            s.open(p, "bridge", url, h.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()).unwrap_err()
        };
        assert!(refused(&Arc::default(), "wss://example.org/", &[]).contains("bridge = [\"example.org\"]"));
        assert!(refused(&local, "wss://example.org/", &[]).contains("has not allowed plugin bridge to reach example.org"));
        assert!(refused(&local, "http://127.0.0.1/", &[]).contains("ws:// or wss://"));
        assert!(refused(&local, "ws://127.0.0.1/", &[("Host", "x")]).contains("server's to set"));
        assert!(refused(&local, "ws://127.0.0.1/", &[("Sec-WebSocket-Key", "x")]).contains("server's to set"));
        assert!(net::allowed(&local, "bridge", "ws://127.0.0.1:9/") && !net::allowed(&local, "bridge", "wss://example.org/"));

        // Nobody there.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let id = s.open(&local, "bridge", &format!("ws://127.0.0.1:{port}/"), vec![]).unwrap();
        let end = hear(&mut s);
        assert!(end.0 == id && matches!(end.1, News::Closed(BROKEN, _)), "{end:?}");
        // A web server that knows no sockets.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let web = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut c, _) = l.accept().unwrap();
            let _ = c.read(&mut [0; 4096]).unwrap();
            c.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        s.open(&local, "bridge", &format!("ws://127.0.0.1:{port}/"), vec![]).unwrap();
        assert_eq!(hear(&mut s).1, News::Closed(BROKEN, "the service answered 403 Forbidden".into()));
        web.join().unwrap();
        // A wide pattern never leads to this machine.
        s.open(&policy("*:*"), "bridge", &format!("ws://127.0.0.1:{port}/"), vec![]).unwrap();
        let end = hear(&mut s).1;
        assert!(matches!(&end, News::Closed(BROKEN, why) if why.contains("private network")), "{end:?}");
        // Four at once are enough.
        for _ in 0..SOCKETS_MAX {
            s.open(&local, "bridge", "ws://127.0.0.1:9/", vec![]).unwrap();
        }
        assert!(s.open(&local, "bridge", "ws://127.0.0.1:9/", vec![]).unwrap_err().contains("close one first"));
    }
}
