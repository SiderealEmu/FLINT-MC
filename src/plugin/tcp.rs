//! TCP lines, for plugins that speak a protocol of their own: to a service (a database, a
//! console of another server), and from whoever calls a port the plugin listens on (sites that
//! tell of votes). They go only where the server's owner said (`net`, `[plugins.network]`).
//!
//! The lines are looked after by the thread that has the web sockets (`sockets`). What comes in
//! waits in a channel until the plugin clock hands it to the plugin, and when that channel is
//! full nothing more is read: the game never waits for the network.

use super::net::{self, Policy};
use super::sockets::{connect, runtime, tls_config};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::error::{TryRecvError, TrySendError};
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout, timeout_at};

/// Lines one plugin may have open, and ports it may listen on.
pub const LINES_MAX: usize = 64;
pub const PORTS_MAX: usize = 4;
/// The most a plugin may send at a time.
pub const SEND_MAX: usize = 1 << 20;
/// What is read at a time, and how many of those may wait for the plugin.
const READ: usize = 16 << 10;
const WAITING: usize = 32;
/// How much of what the plugin sends may wait to go out, in pieces.
const TO_SEND: usize = 256;
/// How long connecting may take, all in all.
const CONNECT: Duration = Duration::from_secs(15);
/// How long the other side may take to take something in, and to hang up too.
const TAKE: Duration = Duration::from_secs(30);
const GOODBYE: Duration = Duration::from_secs(5);

/// What a plugin hears of its lines.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The line it opened is through.
    Open,
    /// Somebody called this port, from this address.
    Caller(u16, SocketAddr),
    Data(Vec<u8>),
    /// The last thing it hears of a line: why it ended, nothing if either side hung up.
    Closed(String),
}

enum Order {
    Send(Vec<u8>),
    Close,
}

struct Line {
    orders: Sender<Order>,
    news: Receiver<News>,
    /// Whether it was somebody else who called.
    called: bool,
    /// When something last went through it.
    used: Instant,
}

/// A port the plugin listens on. It is free again when this has gone.
struct Port {
    stop: Option<oneshot::Sender<()>>,
    gone: std::sync::mpsc::Receiver<()>,
    callers: Receiver<(Line, SocketAddr)>,
}

impl Drop for Port {
    fn drop(&mut self) {
        // The next one to listen (the same plugin, loaded again) must find it free.
        drop(self.stop.take());
        let _ = self.gone.recv_timeout(Duration::from_millis(500));
    }
}

/// A plugin's lines and ports. They close when this goes (the plugin stopped).
#[derive(Default)]
pub struct Lines {
    last: u32,
    open: BTreeMap<u32, Line>,
    ports: BTreeMap<u16, Port>,
    /// Somebody who called while all lines were taken.
    waits: Option<(u16, Line, SocketAddr)>,
}

impl Lines {
    pub fn is_empty(&self) -> bool {
        self.open.is_empty() && self.ports.is_empty()
    }

    fn add(&mut self, line: Line) -> u32 {
        self.last = self.last.wrapping_add(1).max(1);
        self.open.insert(self.last, line);
        self.last
    }

    /// Check where it goes and start connecting; the number of the line.
    pub fn connect(&mut self, policy: &Policy, plugin: &str, host: &str, port: u16, tls: bool) -> Result<u32, String> {
        if self.open.len() >= LINES_MAX {
            return Err(format!("{LINES_MAX} lines are open already: close one first"));
        }
        let to = net::line_target(policy, plugin, host, port, tls)?;
        let ((orders, inbox), (tell, news)) = (channel(TO_SEND), channel(WAITING));
        runtime()?.spawn(async move {
            let why = live(to, inbox, &tell).await;
            // (Nobody listening: the plugin stopped meanwhile.)
            let _ = tell.send(News::Closed(why)).await;
        });
        Ok(self.add(Line { orders, news, called: false, used: Instant::now() }))
    }

    /// Listen on a port for whoever calls.
    pub fn listen(&mut self, policy: &Policy, plugin: &str, port: u16) -> Result<(), String> {
        if self.ports.contains_key(&port) {
            return Ok(());
        }
        if self.ports.len() >= PORTS_MAX {
            return Err(format!("the plugin listens on {PORTS_MAX} ports already"));
        }
        let at = net::may_listen(policy, plugin, port)?;
        let rt = runtime()?;
        let listener = {
            let _in = rt.enter();
            bind(at).map_err(|e| format!("cannot listen on {at}: {e}"))?
        };
        let ((stop, stopped), (left, gone), (call, callers)) = (oneshot::channel(), std::sync::mpsc::channel(), channel(LINES_MAX));
        rt.spawn(async move {
            answer(listener, stopped, call).await;
            let _ = left.send(());
        });
        self.ports.insert(port, Port { stop: Some(stop), gone, callers });
        Ok(())
    }

    /// Nobody can call this port any more. The lines that are open stay so.
    pub fn stop_listening(&mut self, port: u16) {
        self.ports.remove(&port);
        self.waits.take_if(|w| w.0 == port);
    }

    pub fn send(&mut self, line: u32, data: Vec<u8>) -> Result<(), String> {
        if data.len() > SEND_MAX {
            return Err(format!("that is more than {} MiB at a time", SEND_MAX >> 20));
        }
        let line = self.open.get_mut(&line).ok_or("no such line: it is closed")?;
        line.used = Instant::now();
        line.orders.try_send(Order::Send(data)).map_err(|e| match e {
            TrySendError::Full(_) => format!("{TO_SEND} pieces wait to be sent already"),
            TrySendError::Closed(_) => "the line is closed".to_string(),
        })
    }

    /// Hang up. What was sent before still goes out, and the plugin hears when it is over.
    pub fn close(&mut self, line: u32) {
        let Some(line) = self.open.get_mut(&line) else { return };
        if line.orders.try_send(Order::Close).is_err() {
            // It takes nothing in any more. (Dropping the sender ends it.)
            line.orders = channel(1).0;
        }
    }

    /// The next thing there is to hear: who called, then what the lines have, the oldest first.
    /// `left`: how many more each may say this time.
    pub fn next(&mut self, left: &mut BTreeMap<u32, usize>) -> Option<(u32, News)> {
        if self.waits.is_none() {
            self.waits = self.ports.iter_mut().find_map(|(&port, p)| p.callers.try_recv().ok().map(|(line, from)| (port, line, from)));
        }
        if let Some((port, line, from)) = self.waits.take() {
            if self.open.len() < LINES_MAX {
                return Some((self.add(line), News::Caller(port, from)));
            }
            // Who called and has been quiet for the longest makes room. (Nobody can keep others
            // out by calling and saying nothing.) Without one the caller finds nobody.
            let quiet = self.open.iter().filter(|(_, l)| l.called).min_by_key(|(id, l)| (l.used, **id)).map(|(id, _)| *id);
            if let Some(id) = quiet {
                self.open.remove(&id);
                self.waits = Some((port, line, from));
                return Some((id, News::Closed(format!("somebody else called, and {LINES_MAX} lines were open"))));
            }
        }
        for (&id, line) in &mut self.open {
            let left = left.entry(id).or_insert(WAITING);
            if *left == 0 {
                continue;
            }
            let news = match line.news.try_recv() {
                Ok(news) => news,
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => News::Closed("it broke off".into()),
            };
            *left -= 1;
            line.used = Instant::now();
            if matches!(news, News::Closed(..)) {
                self.open.remove(&id);
            }
            return Some((id, news));
        }
        None
    }
}

fn bind(at: SocketAddr) -> std::io::Result<TcpListener> {
    let socket = if at.is_ipv4() { tokio::net::TcpSocket::new_v4() } else { tokio::net::TcpSocket::new_v6() }?;
    // (Lines that were just closed do not keep the port. On Windows this would let two have it.)
    #[cfg(unix)]
    socket.set_reuseaddr(true)?;
    socket.bind(at)?;
    socket.listen(128)
}

/// Take calls until nobody wants them any more.
async fn answer(listener: TcpListener, mut stopped: oneshot::Receiver<()>, call: Sender<(Line, SocketAddr)>) {
    loop {
        let (tcp, from) = tokio::select! {
            _ = &mut stopped => return,
            got = listener.accept() => match got {
                Ok(got) => got,
                // (Too many files are open, or the caller is gone again.)
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
        };
        let _ = tcp.set_nodelay(true);
        let ((orders, inbox), (tell, news)) = (channel(TO_SEND), channel(WAITING));
        tokio::spawn(async move {
            let why = talk(tcp, inbox, &tell).await;
            let _ = tell.send(News::Closed(why)).await;
        });
        // An address is written the way it is everywhere else, also if the port is one for both kinds.
        let from = SocketAddr::new(from.ip().to_canonical(), from.port());
        tokio::select! {
            _ = &mut stopped => return,
            sent = call.send((Line { orders, news, called: true, used: Instant::now() }, from)) => if sent.is_err() { return },
        }
    }
}

/// A line the plugin opened, from its first packet to its last; why it ended.
async fn live(to: net::SocketTarget, orders: Receiver<Order>, tell: &Sender<News>) -> String {
    let late = || format!("no connection within {} seconds", CONNECT.as_secs());
    let by = Instant::now() + CONNECT;
    let tcp: TcpStream = match timeout_at(by, connect(&to)).await {
        Ok(Ok(tcp)) => tcp,
        Ok(Err(why)) => return why,
        Err(_) => return late(),
    };
    if !to.tls {
        return if tell.send(News::Open).await.is_ok() { talk(tcp, orders, tell).await } else { String::new() };
    }
    let secured = async {
        let name = rustls::pki_types::ServerName::try_from(to.host.clone()).map_err(|e| e.to_string())?;
        tokio_rustls::TlsConnector::from(tls_config()).connect(name, tcp).await.map_err(|e| e.to_string())
    };
    match timeout_at(by, secured).await {
        Ok(Ok(tls)) if tell.send(News::Open).await.is_ok() => talk(tls, orders, tell).await,
        Ok(Ok(_)) => String::new(),
        Ok(Err(why)) => why,
        Err(_) => late(),
    }
}

/// Bytes both ways until one side hangs up.
async fn talk<S: AsyncRead + AsyncWrite + Unpin>(stream: S, mut orders: Receiver<Order>, tell: &Sender<News>) -> String {
    let (mut from, mut to) = tokio::io::split(stream);
    let mut buf = vec![0; READ];
    loop {
        tokio::select! {
            order = orders.recv() => match order {
                Some(Order::Send(data)) => if let Err(why) = put(&mut to, &data).await { return why },
                // (None: the plugin is gone.)
                Some(Order::Close) | None => break,
            },
            got = from.read(&mut buf) => match got {
                Ok(0) => {
                    // The other side has said all. What the plugin sent already still goes out.
                    while let Ok(Order::Send(data)) = orders.try_recv() {
                        if put(&mut to, &data).await.is_err() {
                            break;
                        }
                    }
                    let _ = timeout(GOODBYE, to.shutdown()).await;
                    return String::new();
                }
                Ok(n) => if tell.send(News::Data(buf[..n].to_vec())).await.is_err() { break },
                Err(e) => return e.to_string(),
            },
        }
    }
    // Hang up, and hear the other side out: a line that is dropped with something unread takes
    // back what was sent last.
    let _ = timeout(GOODBYE, async {
        to.shutdown().await?;
        while from.read(&mut buf).await? > 0 {}
        Ok::<(), std::io::Error>(())
    })
    .await;
    String::new()
}

async fn put<W: AsyncWrite + Unpin>(to: &mut W, data: &[u8]) -> Result<(), String> {
    let write = async {
        to.write_all(data).await?;
        to.flush().await
    };
    match timeout(TAKE, write).await {
        Ok(done) => done.map_err(|e| e.to_string()),
        Err(_) => Err(format!("nothing was taken in for {} seconds", TAKE.as_secs())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn policy(entries: &[&str]) -> Policy {
        Policy::parse(&[("votes".to_string(), entries.iter().map(|e| e.to_string()).collect())].into())
    }

    /// The next thing the lines say.
    fn hear(l: &mut Lines) -> (u32, News) {
        for _ in 0..1000 {
            if let Some(news) = l.next(&mut BTreeMap::new()) {
                return news;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("nothing heard for ten seconds");
    }

    /// All the data there is up to the end of a line, and how it ended.
    fn rest(l: &mut Lines, line: u32) -> (Vec<u8>, String) {
        let mut all = Vec::new();
        loop {
            match hear(l) {
                (id, News::Data(d)) if id == line => all.extend(d),
                (id, News::Closed(why)) if id == line => return (all, why),
                other => panic!("{other:?}"),
            }
        }
    }

    /// A port nobody has.
    fn free() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[test]
    fn a_line_to_a_service_carries_bytes_both_ways() {
        let service = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = service.local_addr().unwrap().port();
        let (mut l, p) = (Lines::default(), policy(&[&format!("127.0.0.1:{port}")]));
        assert!(l.is_empty());
        let id = l.connect(&p, "votes", "127.0.0.1", port, false).unwrap();
        // Sent before it is through: it goes out then.
        let big: Vec<u8> = (0..SEND_MAX).map(|i| (i * 7) as u8).collect();
        l.send(id, big.clone()).unwrap();
        l.send(id, b"end".to_vec()).unwrap();
        let there = std::thread::spawn(move || {
            let (mut s, _) = service.accept().unwrap();
            let mut got = vec![0; SEND_MAX + 3];
            s.read_exact(&mut got).unwrap();
            s.write_all(&got).unwrap();
            got
        });
        assert_eq!(hear(&mut l), (id, News::Open));
        let (back, why) = rest(&mut l, id);
        assert_eq!(why, "", "the service hung up");
        assert!(back == there.join().unwrap() && back.starts_with(&big) && back.ends_with(b"end"));
        assert!(l.is_empty() && l.send(id, vec![1]).unwrap_err().contains("closed"));
        l.close(id);
        assert!(l.connect(&p, "votes", "127.0.0.1", port, false).is_ok_and(|n| n == id + 1), "every line has a number of its own");
        assert!(matches!(hear(&mut l).1, News::Closed(why) if !why.is_empty()), "nobody is there any more");
    }

    #[test]
    fn whoever_calls_a_port_is_answered() {
        let port = free();
        let (mut l, p) = (Lines::default(), policy(&[&format!("listen 127.0.0.1:{port}")]));
        l.listen(&p, "votes", port).unwrap();
        l.listen(&p, "votes", port).unwrap();
        assert!(!l.is_empty());
        let mut caller = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (id, news) = hear(&mut l);
        assert_eq!(news, News::Caller(port, caller.local_addr().unwrap()));
        l.send(id, b"HELLO\n".to_vec()).unwrap();
        let mut got = [0; 6];
        caller.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"HELLO\n");
        caller.write_all(b"a vote").unwrap();
        assert_eq!(hear(&mut l), (id, News::Data(b"a vote".to_vec())));
        // What is said last arrives, though the caller said more that nobody read.
        caller.write_all(&[9; 50_000]).unwrap();
        l.send(id, b"ok".to_vec()).unwrap();
        l.close(id);
        let mut last = Vec::new();
        caller.read_to_end(&mut last).unwrap();
        assert_eq!(last, b"ok");
        drop(caller);
        assert_eq!(rest(&mut l, id).1, "");

        // Loaded again, the plugin finds the port free; and nobody answers when it is gone.
        for _ in 0..20 {
            l = Lines::default();
            l.listen(&p, "votes", port).unwrap();
        }
        l.stop_listening(port);
        assert!(l.is_empty() && std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
    }

    #[test]
    fn who_calls_and_says_nothing_keeps_nobody_out() {
        let port = free();
        let (mut l, p) = (Lines::default(), policy(&[&format!("listen 127.0.0.1:{port}")]));
        l.listen(&p, "votes", port).unwrap();
        let call = |l: &mut Lines| {
            let c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            (c, hear(l))
        };
        let mut all: Vec<_> = (0..LINES_MAX).map(|_| call(&mut l)).collect();
        // The first says something: the second is the quietest now.
        all[0].0.write_all(b"x").unwrap();
        let first = all[0].1.0;
        assert_eq!(hear(&mut l), (first, News::Data(b"x".to_vec())));
        let (_late, news) = call(&mut l);
        assert!(news.0 == all[1].1.0 && matches!(&news.1, News::Closed(why) if why.contains("somebody else")), "{news:?}");
        assert!(matches!(hear(&mut l), (_, News::Caller(..))));
        assert_eq!(all[1].0.read(&mut [0; 9]).unwrap(), 0, "it was hung up on");
        assert_eq!(l.open.len(), LINES_MAX);
        assert!(l.connect(&policy(&["127.0.0.1:*"]), "votes", "127.0.0.1", port, false).unwrap_err().contains("close one first"));
    }

    #[test]
    fn lines_go_only_where_the_owner_said() {
        let mut l = Lines::default();
        let p = policy(&["db.example.org:3306", "example.org", "listen 8192", "*.example.net:*"]);
        let ok = |plugin: &str, to: &str| net::allowed(&p, plugin, &format!("tcp://{to}"));
        let refused = |l: &mut Lines, p: &Policy, host: &str, port: u16| l.connect(p, "votes", host, port, false).unwrap_err();
        assert!(refused(&mut l, &Policy::default(), "db.example.org", 3306).contains("votes = [\"db.example.org:3306\"]"));
        assert!(refused(&mut l, &p, "db.example.org", 3307).contains("has not allowed plugin votes to reach db.example.org:3307"));
        // (A host without a port is for the web alone.)
        assert!(refused(&mut l, &p, "example.org", 443).contains("example.org:443"));
        assert!(refused(&mut l, &p, "", 443).contains("no host"));
        assert!(ok("votes", "db.example.org:3306") && ok("votes", "a.example.net:9") && !ok("other", "a.example.net:9"));

        let mut no = |p: &Policy, port: u16| l.listen(p, "votes", port).unwrap_err();
        assert!(no(&Policy::default(), 8192).contains("votes = [\"listen 8192\"]"));
        assert!(no(&p, 8193).contains("has not allowed plugin votes to listen on port 8193"));
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(no(&policy(&[&format!("listen 127.0.0.1:{port}")]), port).contains("cannot listen on 127.0.0.1"));
        assert_eq!(net::may_listen(&p, "votes", 8192), Ok("0.0.0.0:8192".parse().unwrap()));
        assert_eq!(net::may_listen(&policy(&["listen [::1]:8192"]), "votes", 8192), Ok("[::1]:8192".parse().unwrap()));
        // What is meant for listening opens no way out.
        assert!(!ok("votes", "listen:8192") && !ok("votes", "0.0.0.0:8192"));
    }
}
