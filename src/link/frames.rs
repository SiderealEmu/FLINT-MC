//! What a link is on the wire: both ends prove that they know the world's secret, and then send each
//! other frames of many messages at once. (It is for machines in a network of their own. What goes over is
//! not encrypted.)

use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::io::{Error, ErrorKind, Result};
use std::time::Duration;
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
const PATIENCE: Duration = Duration::from_secs(10);

/// An end with nothing to say lets the other know this often that it is there.
const BEAT: Duration = Duration::from_millis(250);
/// A machine of which nothing is heard for so long is gone: its power, or its network.
const SILENCE: Duration = Duration::from_secs(2);

/// Which end this is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Door,
    /// The one that was called.
    Machine,
    /// Another machine that wants to run a part of the world.
    Helper,
}

impl Side {
    fn word(self) -> &'static [u8; 4] {
        match self {
            Side::Door => b"door",
            Side::Machine => b"land",
            Side::Helper => b"help",
        }
    }
}

fn wrong(why: impl Into<String>) -> Error {
    Error::new(ErrorKind::PermissionDenied, why.into())
}

/// What both ends say first: who knows the secret can say what comes of the other's number.
struct Hello {
    side: Side,
    number: [u8; 32],
    build: String,
}

impl Hello {
    fn bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.side.word());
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
        let mut word = [0; 4];
        s.read_exact(&mut word).await?;
        let side = [Side::Door, Side::Machine, Side::Helper].into_iter().find(|s| *s.word() == word).ok_or_else(|| wrong("the other end is something else than a door or a machine"))?;
        let mut number = [0; 32];
        s.read_exact(&mut number).await?;
        let len = s.read_u16_le().await?;
        if len > 1024 {
            return Err(wrong("the other end says nothing that could be a build"));
        }
        let mut build = vec![0; len as usize];
        s.read_exact(&mut build).await?;
        Ok(Hello { side, number, build: String::from_utf8_lossy(&build).into_owned() })
    }
}

/// Both ends say who they are. `build`: what both have to have in common to understand each other.
/// Returns what the other end is.
pub async fn shake(s: &mut (impl AsyncRead + AsyncWrite + Unpin), side: Side, secret: &str, build: &str) -> Result<Side> {
    tokio::time::timeout(PATIENCE, shake_now(s, side, secret, build)).await.unwrap_or_else(|_| Err(ErrorKind::TimedOut.into()))
}

async fn shake_now(s: &mut (impl AsyncRead + AsyncWrite + Unpin), side: Side, secret: &str, build: &str) -> Result<Side> {
    if secret.is_empty() {
        return Err(wrong("there is no secret"));
    }
    let mut number = [0; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut number);
    let mine = Hello { side, number, build: build.into() };
    s.write_all(&mine.bytes()).await?;
    s.flush().await?;
    let other = Hello::read(s).await?;
    if (side == Side::Machine) == (other.side == Side::Machine) {
        return Err(wrong("one has to call, and the other has to be the machine that is called"));
    }
    let (caller, machine) = if side == Side::Machine { (&other, &mine) } else { (&mine, &other) };
    let proof = |of: Side| {
        let mut m = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes()).expect("any length will do");
        m.update(of.word());
        m.update(&caller.bytes());
        m.update(&machine.bytes());
        m
    };
    s.write_all(&proof(side).finalize().into_bytes()).await?;
    s.flush().await?;
    let mut said = [0; 32];
    s.read_exact(&mut said).await.map_err(|_| Error::new(ErrorKind::ConnectionAborted, "the other end hung up: does it have another secret?"))?;
    proof(other.side).verify_slice(&said).map_err(|_| wrong("the other end has another secret"))?;
    if other.build != build {
        return Err(wrong(format!("the other end is {}, and this is {build}: both have to be the same", other.build)));
    }
    Ok(other.side)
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

/// Fills `b`, as long as something comes now and then.
async fn read_all(s: &mut (impl AsyncRead + Unpin), b: &mut [u8], silence: Duration) -> Result<()> {
    let mut at = 0;
    while at < b.len() {
        match tokio::time::timeout(silence, s.read(&mut b[at..])).await {
            Ok(Ok(0)) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => at += n?,
            Err(_) => return Err(Error::new(ErrorKind::TimedOut, format!("nothing was heard for {} s", silence.as_secs_f32()))),
        }
    }
    Ok(())
}

async fn read_frame(s: &mut (impl AsyncRead + Unpin), silence: Duration) -> Result<Vec<u8>> {
    let mut head = [0; 8];
    read_all(s, &mut head, silence).await?;
    let of = |b: &[u8]| u32::from_le_bytes(b.try_into().expect("four bytes")) as usize;
    let (len, raw) = (of(&head[..4]), of(&head[4..]));
    if len > MOST || raw > MOST {
        return Err(Error::new(ErrorKind::InvalidData, "no frame is that long"));
    }
    let mut body = vec![0; len];
    read_all(s, &mut body, silence).await?;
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
    pipe_with(s, SILENCE)
}

fn pipe_with(s: impl AsyncRead + AsyncWrite + Send + 'static, silence: Duration) -> Pipe {
    let (mut r, mut w) = tokio::io::split(s);
    let (out, mut to_send) = mpsc::channel::<Vec<u8>>(WAITING);
    let (came, frames) = mpsc::unbounded_channel();
    let reads = tokio::spawn(async move {
        loop {
            match read_frame(&mut r, silence).await {
                // (Only to say that the other end is there.)
                Ok(f) if f.is_empty() => {}
                Ok(f) => {
                    if came.send(f).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    match e.kind() {
                        ErrorKind::UnexpectedEof => {}
                        ErrorKind::TimedOut => log::warn!("A link is given up: {e}"),
                        _ => log::debug!("a link broke off: {e}"),
                    }
                    break;
                }
            }
        }
    });
    tokio::spawn(async move {
        loop {
            let f = match tokio::time::timeout(BEAT, to_send.recv()).await {
                Ok(Some(f)) => f,
                Ok(None) => break,
                Err(_) => vec![0; 8],
            };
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

    async fn both(a: (&str, &str), b: (&str, &str)) -> (Result<Side>, Result<Side>) {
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
        assert_eq!((a.unwrap(), b.unwrap()), (Side::Machine, Side::Door));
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

    #[tokio::test]
    async fn who_falls_silent_is_gone() {
        let silence = BEAT * 3;
        let (x, y) = tokio::io::duplex(999);
        let (_a, mut b) = (pipe_with(x, silence), pipe_with(y, silence));
        // Having nothing to say is fine.
        assert!(tokio::time::timeout(silence * 3, b.frames.recv()).await.is_err());
        // (Its network is still there, and it is not.)
        let (_x, y) = tokio::io::duplex(999);
        let mut b = pipe_with(y, silence);
        assert!(tokio::time::timeout(silence * 20, b.frames.recv()).await.unwrap().is_none());
    }
}
