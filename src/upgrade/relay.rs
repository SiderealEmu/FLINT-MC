//! The link between an old Flint process and the one that replaced it.
//!
//! One loopback TCP connection carries every player session the old process still holds
//! the network end of. Frames are `u32 length | u8 type | u32 session | payload`
//! (little-endian). `DATA` frames carry a session's bytes: for Java the raw TCP stream
//! (still encrypted: the cipher state moved to the new process), for Bedrock whole game
//! batches as the transport (RakNet or NetherNet) delivers and takes them.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

/// New -> old: the token from the environment and what the new process is (JSON).
pub const HELLO: u8 = 1;
/// Old -> new: every parked session and the game facts the new process continues from (JSON).
pub const SESSIONS: u8 = 2;
/// New -> old: the new process is ready; from here the world is its own.
pub const COMMIT: u8 = 3;
/// Old -> new: agreed; session data follows.
pub const COMMIT_OK: u8 = 4;
pub const DATA: u8 = 5;
/// Either way: the session ended (the client left, or the game dropped it).
pub const CLOSE: u8 = 6;
/// New -> old: a UDP datagram for one of the old process's sessions (`addr` string, 0, data).
pub const UDP: u8 = 7;
/// Old -> new: datagrams from this address are (no longer) the old process's.
pub const ROUTE_ADD: u8 = 8;
pub const ROUTE_DEL: u8 = 9;
/// Old -> new: a console line the old process read from the shared terminal.
pub const CONSOLE: u8 = 10;
/// Old -> new: the old process was told to stop (signal): shut the server down.
pub const SHUTDOWN: u8 = 11;

const MAX_FRAME: usize = 64 * 1024 * 1024;

pub async fn write_frame(s: &mut TcpStream, ty: u8, sid: u32, payload: &[u8]) -> io::Result<()> {
    let mut b = Vec::with_capacity(9 + payload.len());
    put_frame(&mut b, ty, sid, payload);
    s.write_all(&b).await
}

pub async fn read_frame(s: &mut TcpStream) -> io::Result<(u8, u32, Vec<u8>)> {
    let mut head = [0u8; 9];
    s.read_exact(&mut head).await?;
    let len = u32::from_le_bytes(head[0..4].try_into().unwrap()) as usize;
    if !(5..=MAX_FRAME).contains(&len) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad relay frame"));
    }
    let mut payload = vec![0u8; len - 5];
    s.read_exact(&mut payload).await?;
    Ok((head[4], u32::from_le_bytes(head[5..9].try_into().unwrap()), payload))
}

fn put_frame(b: &mut Vec<u8>, ty: u8, sid: u32, payload: &[u8]) {
    b.extend_from_slice(&(payload.len() as u32 + 5).to_le_bytes());
    b.push(ty);
    b.extend_from_slice(&sid.to_le_bytes());
    b.extend_from_slice(payload);
}

/// A frame that is not session data.
pub struct Control {
    pub ty: u8,
    pub payload: Vec<u8>,
}

/// One end of the relay connection.
pub struct Mux {
    out: mpsc::UnboundedSender<Vec<u8>>,
    out_rx: Mutex<Option<mpsc::UnboundedReceiver<Vec<u8>>>>,
    sinks: Mutex<HashMap<u32, mpsc::UnboundedSender<Vec<u8>>>>,
    down: AtomicBool,
    down_note: tokio::sync::Notify,
}

impl Mux {
    /// A mux that is not connected yet: sessions can be opened and frames queued.
    pub fn new() -> Arc<Mux> {
        let (out, out_rx) = mpsc::unbounded_channel();
        Arc::new(Mux { out, out_rx: Mutex::new(Some(out_rx)), sinks: Mutex::new(HashMap::new()), down: AtomicBool::new(false), down_note: tokio::sync::Notify::new() })
    }

    /// Receive a session's data from now on. The receiver ends when the session closes or
    /// the relay connection goes down.
    pub fn open(&self, sid: u32) -> mpsc::UnboundedReceiver<Vec<u8>> {
        let (tx, rx) = mpsc::unbounded_channel();
        if !self.is_down() {
            self.sinks.lock().insert(sid, tx);
        }
        rx
    }

    pub fn send(&self, ty: u8, sid: u32, payload: &[u8]) {
        let mut b = Vec::with_capacity(9 + payload.len());
        put_frame(&mut b, ty, sid, payload);
        let _ = self.out.send(b);
    }

    pub fn data(&self, sid: u32, payload: &[u8]) {
        self.send(DATA, sid, payload);
    }

    /// End a session: the other side drops it too.
    pub fn close(&self, sid: u32) {
        self.sinks.lock().remove(&sid);
        self.send(CLOSE, sid, &[]);
    }

    pub fn sessions(&self) -> usize {
        self.sinks.lock().len()
    }

    pub fn is_down(&self) -> bool {
        self.down.load(Ordering::Acquire)
    }

    /// Resolves once the relay connection is gone.
    pub async fn wait_down(&self) {
        loop {
            let note = self.down_note.notified();
            if self.is_down() {
                return;
            }
            note.await;
        }
    }

    fn set_down(&self) {
        self.down.store(true, Ordering::Release);
        self.sinks.lock().clear();
        self.down_note.notify_waiters();
    }

    /// Run the connection: session data goes to the sessions' receivers, everything else
    /// to `control`.
    pub fn start(self: &Arc<Self>, stream: TcpStream, control: mpsc::UnboundedSender<Control>) {
        let _ = stream.set_nodelay(true);
        let (mut rd, mut wr) = stream.into_split();
        let mut out_rx = self.out_rx.lock().take().expect("relay started twice");
        let me = self.clone();
        tokio::spawn(async move {
            let mut buf = Vec::new();
            while let Some(first) = out_rx.recv().await {
                buf.clear();
                buf.extend_from_slice(&first);
                // Everything already queued goes out in the same write.
                while buf.len() < 1 << 20 {
                    match out_rx.try_recv() {
                        Ok(b) => buf.extend_from_slice(&b),
                        Err(_) => break,
                    }
                }
                if wr.write_all(&buf).await.is_err() {
                    break;
                }
            }
            me.set_down();
        });
        let me = self.clone();
        tokio::spawn(async move {
            let mut head = [0u8; 9];
            loop {
                if rd.read_exact(&mut head).await.is_err() {
                    break;
                }
                let len = u32::from_le_bytes(head[0..4].try_into().unwrap()) as usize;
                if !(5..=MAX_FRAME).contains(&len) {
                    break;
                }
                let mut payload = vec![0u8; len - 5];
                if rd.read_exact(&mut payload).await.is_err() {
                    break;
                }
                let sid = u32::from_le_bytes(head[5..9].try_into().unwrap());
                match head[4] {
                    DATA => {
                        let tx = me.sinks.lock().get(&sid).cloned();
                        if let Some(tx) = tx {
                            let _ = tx.send(payload);
                        }
                    }
                    CLOSE => {
                        me.sinks.lock().remove(&sid);
                    }
                    ty => {
                        let _ = control.send(Control { ty, payload });
                    }
                }
            }
            me.set_down();
        });
    }
}

/// A Java connection whose socket an older process holds: reads and writes go through the
/// relay. Dropping it ends the session.
pub struct Stream {
    mux: Arc<Mux>,
    sid: u32,
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    cur: Vec<u8>,
    pos: usize,
}

impl Stream {
    pub fn new(mux: Arc<Mux>, sid: u32) -> Stream {
        let rx = mux.open(sid);
        Stream { mux, sid, rx, cur: Vec::new(), pos: 0 }
    }
}

impl AsyncRead for Stream {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let me = &mut *self;
        while me.pos >= me.cur.len() {
            match me.rx.poll_recv(cx) {
                Poll::Ready(Some(v)) => {
                    me.cur = v;
                    me.pos = 0;
                }
                // Closed: end of stream.
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Pending => return Poll::Pending,
            }
        }
        let n = buf.remaining().min(me.cur.len() - me.pos);
        buf.put_slice(&me.cur[me.pos..me.pos + n]);
        me.pos += n;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Stream {
    fn poll_write(self: Pin<&mut Self>, _: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        if self.mux.is_down() {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        self.mux.data(self.sid, buf);
        Poll::Ready(Ok(buf.len()))
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.mux.close(self.sid);
    }
}

/// The old process's side of a byte-stream session: copy between the socket (or an even
/// older process's relay stream) and the new process until either ends.
pub async fn pump_stream<S: AsyncRead + AsyncWrite + Unpin>(mut s: S, mux: Arc<Mux>, sid: u32, mut rx: mpsc::UnboundedReceiver<Vec<u8>>) {
    let mut buf = bytes::BytesMut::with_capacity(4096);
    loop {
        tokio::select! {
            n = s.read_buf(&mut buf) => {
                match n {
                    Ok(n) if n > 0 => {
                        mux.data(sid, &buf);
                        buf.clear();
                    }
                    _ => {
                        mux.close(sid);
                        return;
                    }
                }
            }
            m = rx.recv() => {
                match m {
                    Some(v) => {
                        // A client that stopped reading must not grow the queue forever.
                        if s.write_all(&v).await.is_err() || rx.len() > 65536 {
                            mux.close(sid);
                            return;
                        }
                    }
                    None => {
                        let _ = s.shutdown().await;
                        return;
                    }
                }
            }
        }
    }
}

/// `addr` as the UDP and route frames carry it.
pub fn put_addr(b: &mut Vec<u8>, addr: &SocketAddr) {
    let s = addr.to_string();
    b.push(s.len() as u8);
    b.extend_from_slice(s.as_bytes());
}

pub fn take_addr(b: &[u8]) -> Option<(SocketAddr, &[u8])> {
    let n = *b.first()? as usize;
    let s = std::str::from_utf8(b.get(1..1 + n)?).ok()?;
    Some((s.parse().ok()?, &b[1 + n..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        let (b, _) = l.accept().await.unwrap();
        (a, b)
    }

    #[tokio::test]
    async fn sessions_and_control_frames_cross_the_relay() {
        let (a, b) = pair().await;
        let (old, new) = (Mux::new(), Mux::new());
        // Sessions exist and frames are queued before the connection runs.
        let mut at_new = new.open(7);
        let mut at_old = old.open(7);
        old.data(7, b"from the client");
        let (ctl_old, mut got_old) = mpsc::unbounded_channel();
        let (ctl_new, mut got_new) = mpsc::unbounded_channel();
        old.start(a, ctl_old);
        new.start(b, ctl_new);
        assert_eq!(at_new.recv().await.unwrap(), b"from the client");
        new.data(7, b"from the game");
        assert_eq!(at_old.recv().await.unwrap(), b"from the game");

        // Order holds between data and other frames; unknown sessions are dropped.
        let mut addr = Vec::new();
        put_addr(&mut addr, &"192.0.2.7:19132".parse().unwrap());
        addr.extend_from_slice(b"datagram");
        new.data(99, b"nobody");
        new.send(UDP, 0, &addr);
        old.send(CONSOLE, 0, b"say hi");
        let c = got_old.recv().await.unwrap();
        assert_eq!(c.ty, UDP);
        let (from, data) = take_addr(&c.payload).unwrap();
        assert_eq!((from.to_string().as_str(), data), ("192.0.2.7:19132", &b"datagram"[..]));
        let c = got_new.recv().await.unwrap();
        assert_eq!((c.ty, c.payload.as_slice()), (CONSOLE, &b"say hi"[..]));

        // Closing a session ends the other side's receiver, and only that session.
        let mut other = old.open(8);
        new.close(7);
        assert!(at_old.recv().await.is_none());
        new.data(8, b"still here");
        assert_eq!(other.recv().await.unwrap(), b"still here");
        assert_eq!(old.sessions(), 1);
        assert!(!old.is_down());
        drop(at_new);
    }

    #[tokio::test]
    async fn a_java_stream_reads_and_writes_through_the_relay() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (a, b) = pair().await;
        let (old, new) = (Mux::new(), Mux::new());
        let mut game_side = Stream::new(new.clone(), 3);
        let from_game = old.open(3);
        let (ctl, _keep_a) = mpsc::unbounded_channel();
        old.start(a, ctl);
        let (ctl, _keep_b) = mpsc::unbounded_channel();
        new.start(b, ctl);
        // The old process's end: a socket pair stands in for the player's connection.
        let (mut player, held) = pair().await;
        tokio::spawn(pump_stream(held, old.clone(), 3, from_game));
        player.write_all(b"serverbound bytes").await.unwrap();
        let mut buf = [0u8; 17];
        game_side.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"serverbound bytes");
        game_side.write_all(b"clientbound").await.unwrap();
        game_side.flush().await.unwrap();
        let mut buf = [0u8; 11];
        player.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"clientbound");
        // The game drops the connection: the player's socket closes.
        drop(game_side);
        assert_eq!(player.read(&mut buf).await.unwrap(), 0);
    }
}
