//! What a link is on the wire: both ends prove that they know the world's secret, and then send each
//! other frames of many messages at once. (It is for machines in a network of their own. What goes over is
//! not encrypted.)

use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::io::{Error, ErrorKind, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

const MAGIC: &[u8; 8] = b"FlintLnk";
/// More than this is no frame of ours.
const MOST: usize = 256 << 20;
/// Less than this is not worth packing.
const SMALL: usize = 256;
/// So many frames wait to be sent before whoever makes them has to wait.
const WAITING: usize = 16;
/// Who has not said who it is by then is nobody.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

/// Which end this is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Door,
    Machine,
}

fn wrong(why: impl Into<String>) -> Error {
    Error::new(ErrorKind::PermissionDenied, why.into())
}

/// What both ends say first: who knows the secret can say what comes of the other's number.
struct Hello {
    number: [u8; 32],
    build: String,
}

impl Hello {
    fn bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.number);
        out.extend((self.build.len() as u16).to_le_bytes());
        out.extend(self.build.as_bytes());
        out
    }

    async fn read(s: &mut (impl AsyncRead + Unpin)) -> Result<Hello> {
        let mut magic = [0; 8];
        s.read_exact(&mut magic).await?;
        if &magic != MAGIC {
            return Err(wrong("the other end is no door and no machine of Flint"));
        }
        let mut number = [0; 32];
        s.read_exact(&mut number).await?;
        let len = s.read_u16_le().await?;
        if len > 1024 {
            return Err(wrong("the other end says nothing that could be a build"));
        }
        let mut build = vec![0; len as usize];
        s.read_exact(&mut build).await?;
        Ok(Hello { number, build: String::from_utf8_lossy(&build).into_owned() })
    }
}

/// Both ends say who they are. `build`: what both have to have in common to understand each other.
pub async fn shake(s: &mut (impl AsyncRead + AsyncWrite + Unpin), side: Side, secret: &str, build: &str) -> Result<()> {
    tokio::time::timeout(PATIENCE, shake_now(s, side, secret, build)).await.unwrap_or_else(|_| Err(ErrorKind::TimedOut.into()))
}

async fn shake_now(s: &mut (impl AsyncRead + AsyncWrite + Unpin), side: Side, secret: &str, build: &str) -> Result<()> {
    if secret.is_empty() {
        return Err(wrong("there is no secret"));
    }
    let mut number = [0; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut number);
    let mine = Hello { number, build: build.into() };
    s.write_all(&mine.bytes()).await?;
    s.flush().await?;
    let other = Hello::read(s).await?;
    let (door, machine) = if side == Side::Door { (&mine, &other) } else { (&other, &mine) };
    let proof = |of: Side| {
        let mut m = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes()).expect("any length will do");
        m.update(if of == Side::Door { b"door" } else { b"land" });
        m.update(&door.bytes());
        m.update(&machine.bytes());
        m
    };
    s.write_all(&proof(side).finalize().into_bytes()).await?;
    s.flush().await?;
    let mut said = [0; 32];
    s.read_exact(&mut said).await.map_err(|_| Error::new(ErrorKind::ConnectionAborted, "the other end hung up: does it have another secret?"))?;
    let theirs = if side == Side::Door { Side::Machine } else { Side::Door };
    proof(theirs).verify_slice(&said).map_err(|_| wrong("the other end has another secret"))?;
    if other.build != build {
        return Err(wrong(format!("the other end is {}, and this is {build}: both have to be the same", other.build)));
    }
    Ok(())
}

/// Messages on their way into one frame.
#[derive(Default)]
pub struct Frame(Vec<u8>);

impl Frame {
    pub fn put(&mut self, message: &[u8]) {
        self.0.extend((message.len() as u32).to_le_bytes());
        self.0.extend(message);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// As it is sent: its length, how long it is unpacked (0: it is not packed), and the rest.
    pub fn seal(self) -> Vec<u8> {
        let raw = self.0;
        let mut out = Vec::new();
        if raw.len() >= SMALL {
            out.resize(8 + lz4_flex::block::get_maximum_output_size(raw.len()), 0);
            let n = lz4_flex::block::compress_into(&raw, &mut out[8..]).expect("there is room for the worst");
            if n < raw.len() {
                out.truncate(8 + n);
                out[..4].copy_from_slice(&(n as u32).to_le_bytes());
                out[4..8].copy_from_slice(&(raw.len() as u32).to_le_bytes());
                return out;
            }
            out.clear();
        }
        out.extend((raw.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend(raw);
        out
    }
}

/// The messages in a frame that came. None: it is cut off.
pub fn messages(frame: &[u8]) -> impl Iterator<Item = Option<&[u8]>> {
    let mut left = frame;
    std::iter::from_fn(move || {
        if left.is_empty() {
            return None;
        }
        let one = left.split_at_checked(4).and_then(|(n, rest)| rest.split_at_checked(u32::from_le_bytes(n.try_into().ok()?) as usize));
        left = one.map_or(&[], |o| o.1);
        Some(one.map(|o| o.0))
    })
}

async fn read_frame(s: &mut (impl AsyncRead + Unpin)) -> Result<Vec<u8>> {
    let (len, raw) = (s.read_u32_le().await? as usize, s.read_u32_le().await? as usize);
    if len > MOST || raw > MOST {
        return Err(Error::new(ErrorKind::InvalidData, "no frame is that long"));
    }
    let mut body = vec![0; len];
    s.read_exact(&mut body).await?;
    if raw == 0 {
        return Ok(body);
    }
    lz4_flex::block::decompress(&body, raw).map_err(|e| Error::new(ErrorKind::InvalidData, e))
}

/// The two ends of an open link, for threads that are not to wait for the network: sealed frames go in, and
/// opened ones come out. The link is at its end when nothing comes any more.
pub struct Pipe {
    pub out: mpsc::Sender<Vec<u8>>,
    pub frames: mpsc::UnboundedReceiver<Vec<u8>>,
}

pub fn pipe(s: impl AsyncRead + AsyncWrite + Send + 'static) -> Pipe {
    let (mut r, mut w) = tokio::io::split(s);
    let (out, mut to_send) = mpsc::channel::<Vec<u8>>(WAITING);
    let (came, frames) = mpsc::unbounded_channel();
    let reads = tokio::spawn(async move {
        loop {
            match read_frame(&mut r).await {
                Ok(f) => {
                    if came.send(f).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    if e.kind() != ErrorKind::UnexpectedEof {
                        log::debug!("a link broke off: {e}");
                    }
                    break;
                }
            }
        }
    });
    tokio::spawn(async move {
        while let Some(f) = to_send.recv().await {
            if w.write_all(&f).await.is_err() {
                break;
            }
            if to_send.is_empty() && w.flush().await.is_err() {
                break;
            }
        }
        let _ = w.shutdown().await;
        // (Who does not send any more does not want to hear either.)
        reads.abort();
    });
    Pipe { out, frames }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn both(a: (&str, &str), b: (&str, &str)) -> (Result<()>, Result<()>) {
        let (mut x, mut y) = tokio::io::duplex(1 << 16);
        let door = async {
            let r = shake(&mut x, Side::Door, a.0, a.1).await;
            drop(x);
            r
        };
        let machine = async {
            let r = shake(&mut y, Side::Machine, b.0, b.1).await;
            drop(y);
            r
        };
        tokio::join!(door, machine)
    }

    #[tokio::test]
    async fn only_who_knows_the_secret_comes_in() {
        let (a, b) = both(("s", "1"), ("s", "1")).await;
        assert!(a.is_ok() && b.is_ok());
        for (x, y, why) in [(("s", "1"), ("t", "1"), "secret"), (("s", "1"), ("s", "2"), "the same"), (("", "1"), ("", "1"), "no secret")] {
            let (a, b) = both(x, y).await;
            assert!(a.unwrap_err().to_string().contains(why) || why == "secret", "{why}");
            assert!(b.is_err(), "{why}");
        }
        // Whoever only says back what it hears knows nothing.
        let (mut x, mut y) = tokio::io::duplex(1 << 16);
        let echo = tokio::spawn(async move {
            let mut b = [0; 1];
            while x.read_exact(&mut b).await.is_ok() && x.write_all(&b).await.is_ok() {}
        });
        assert!(shake(&mut y, Side::Machine, "s", "1").await.is_err());
        echo.abort();
        // Nor is some other program a door.
        let (mut x, mut y) = tokio::io::duplex(1 << 16);
        x.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
        assert!(shake(&mut y, Side::Machine, "s", "1").await.is_err());
    }

    #[tokio::test]
    async fn frames_come_as_they_went() {
        let (x, y) = tokio::io::duplex(999);
        let (a, mut b) = (pipe(x), pipe(y));
        let mut rng = fastrand::Rng::with_seed(1);
        for i in 0..60 {
            let all: Vec<Vec<u8>> = (0..rng.usize(1..20)).map(|_| (0..rng.usize(..3000)).map(|_| if i % 2 == 0 { rng.u8(..) } else { 7 }).collect()).collect();
            let mut f = Frame::default();
            all.iter().for_each(|m| f.put(m));
            a.out.send(f.seal()).await.unwrap();
            let got = b.frames.recv().await.unwrap();
            assert_eq!(messages(&got).map(|m| m.unwrap().to_vec()).collect::<Vec<_>>(), all);
        }
        assert!(messages(&[9, 0, 0, 0, 1]).eq([None]) && messages(&[1]).eq([None]));
        drop(a);
        assert!(b.frames.recv().await.is_none());
    }
}
