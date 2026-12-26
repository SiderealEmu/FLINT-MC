//! TCP lines, for plugins that speak a protocol of their own.

use crate::server;

/// A TCP line: to a service the plugin called, or from somebody who called a port it listens on
/// ([`tcp::listen`](crate::tcp::listen)). What comes from it is told to
/// [`Plugin::on_tcp`](crate::Plugin::on_tcp). The server's owner says where a plugin may call and
/// where it may listen: `[plugins.network]` in flint.toml.
///
/// <!-- code: self.inbox: TcpInbox -->
/// ```ignore
/// fn on_tcp(&mut self, line: TcpLine, event: TcpEvent) -> Outcome {
///     match event {
///         TcpEvent::Open => { let _ = line.send("hello\n"); }
///         TcpEvent::Caller(who) => info!("{} calls port {}", who.address, who.port),
///         TcpEvent::Data(bytes) => {
///             self.inbox.push(&bytes);
///             while let Some(text) = self.inbox.line() { /* a whole line of text */ }
///         }
///         TcpEvent::Closed(why) => {}
///     }
///     Outcome::Allow
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TcpLine(pub u32);

impl TcpLine {
    /// Start calling a service.
    pub fn connect(host: &str, port: u16) -> Result<TcpLine, String> {
        server::tcp_connect(host, port, false).map(TcpLine)
    }
    /// The same with TLS: encrypted, and the service has to show a certificate for its name.
    pub fn connect_tls(host: &str, port: u16) -> Result<TcpLine, String> {
        server::tcp_connect(host, port, true).map(TcpLine)
    }
    /// Send bytes or text, at most 1 MiB at a time.
    pub fn send(&self, data: impl AsRef<[u8]>) -> Result<(), String> {
        server::tcp_send(self.0, data.as_ref())
    }
    /// Hang up once what was sent is out.
    pub fn close(&self) {
        server::tcp_close(self.0);
    }
}

/// What came through a line and was not read yet. TCP keeps the order of bytes but knows no
/// messages: one can come in two pieces, or two in one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TcpInbox(Vec<u8>);

impl TcpInbox {
    /// Add what came.
    pub fn push(&mut self, data: &[u8]) {
        self.0.extend_from_slice(data);
    }
    /// All that waits, to look at.
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
    /// The next so many bytes, once they are all there.
    pub fn take(&mut self, count: usize) -> Option<Vec<u8>> {
        (self.0.len() >= count).then(|| self.0.drain(..count).collect())
    }
    /// The next line of text, once its end is there; without it.
    pub fn line(&mut self) -> Option<String> {
        let end = self.0.iter().position(|b| *b == b'\n')?;
        let line = self.take(end + 1)?;
        let line = &line[..end];
        Some(String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned())
    }
}

/// Listen on a port of the server's machine for whoever calls. Every call is a [`TcpLine`]. The
/// owner has to allow it: `votes = ["listen 8192"]` under `[plugins.network]`.
pub fn listen(port: u16) -> Result<(), String> {
    server::tcp_listen(port)
}

/// Take no more calls on a port. Lines that are open stay so.
pub fn stop_listening(port: u16) {
    server::tcp_stop_listening(port);
}

/// Whether the owner allowed this plugin to call there.
pub fn allowed(host: &str, port: u16) -> bool {
    server::http_allowed(&if host.contains(':') { format!("tcp://[{host}]:{port}") } else { format!("tcp://{host}:{port}") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_when_they_are_whole() {
        let mut i = TcpInbox::default();
        i.push(b"one\r\ntw");
        assert_eq!((i.line().as_deref(), i.line()), (Some("one"), None));
        i.push(b"o\n\n\x00\x05hel");
        assert_eq!([i.line(), i.line(), i.line()], [Some("two".into()), Some(String::new()), None]);
        assert_eq!((i.take(2), i.take(5), i.bytes()), (Some(vec![0, 5]), None, &b"hel"[..]));
        i.push(b"lo!");
        assert_eq!((i.take(5), i.bytes()), (Some(b"hello".to_vec()), &b"!"[..]));
    }
}
