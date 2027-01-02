//! What the machines of one world say to each other. A helper speaks with the lead only.

use super::{Carried, Sleepers};
use super::owners::{Machine, Move, Tile};
use crate::game::{Event, Shared};
use crate::link::words::one;
use crate::link::frames::{Frame, Pipe, messages};
use crate::link::wire::End;
use crate::replay::codec::Bytes;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::mpsc;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// A helper speaks.
#[derive(Serialize, Deserialize)]
pub enum Up {
    /// It needs this land (`Office::ask`).
    Ask { tiles: Vec<Tile>, from: Option<Tile>, now: bool },
    NeverMind(Vec<Tile>),
    /// It has no use for it any more, and everything is saved.
    Back(Vec<Tile>),
    /// What it was told to give away is saved, and gone from it.
    Left(Move, Vec<Carried>),
    /// Where its players are, one for each, and which of them have to be with the lead.
    Players(Vec<Tile>, Vec<Tile>),
    Chunk { n: u64, folder: String, x: i32, z: i32 },
    /// `late`: it is newer than the moment that is being handed over.
    PutChunk { folder: String, x: i32, z: i32, kind: u8, data: Bytes, late: bool },
    Flush { n: u64 },
    File { n: u64, path: String },
    PutFile { path: String, data: Bytes, late: bool },
    /// From here on comes everything as it is at one moment (`shelf`).
    Moment,
    /// That was all of it.
    Whole,
    /// Whether it has anything to do at all.
    Awake(bool),
    /// Its players were told this, and those of other machines are to hear it as well.
    Tell(#[serde(with = "one")] Arc<Event>),
    /// This is for one player, wherever they are.
    To(i32, #[serde(with = "one")] Arc<Event>),
    /// Who sleeps there, by dimension.
    Sleep(Vec<Sleepers>),
    /// Something was typed that is not for the one where it was.
    Run(Box<Typed>),
    /// Its scoreboard has changed.
    Scores(Box<crate::game::ScoresTold>),
    /// What it had when it was told `Down::Save` is with the lead.
    Saved,
    /// It could go on with the world if the lead dies, and wants to have a copy of all of it.
    StandsIn,
    /// A part of that has come,
    Copied,
    /// and now all of it.
    HasAll,
    /// It is about to go, once all it has is somewhere else.
    Leave,
    /// It lets doors in at this port.
    Doors(u16),
    /// It has done this tick.
    Done(u64),
}

/// The lead speaks.
#[derive(Serialize, Deserialize)]
pub enum Down {
    Begin(Box<Begin>),
    /// This land is the helper's from now on.
    Given(Vec<Tile>),
    /// This patch has to go to another machine.
    Give(Move),
    /// The next tick begins, and this is how the world is.
    Go { tick: u64, shared: Box<Shared> },
    /// Something all players hear.
    Tell(#[serde(with = "one")] Arc<Event>),
    To(i32, #[serde(with = "one")] Arc<Event>),
    Run(Box<Typed>),
    Scores(Box<crate::game::ScoresTold>),
    /// Whoever plays with this account has logged in elsewhere.
    SendAway(Uuid),
    /// The answers, by the numbers of the questions.
    Chunk { n: u64, is: Result<Option<(u8, Bytes)>, String> },
    Flushed { n: u64, is: Result<(), String> },
    /// None: there is no such file.
    File { n: u64, is: Result<Option<Bytes>, String> },
    /// Everything is to be saved now. `tell`: and somebody waits for that.
    Save { tell: bool },
    /// For the one that stands in.
    Copy(super::twin::Copy),
    /// Where the one is that goes on with the world if the lead dies.
    Twin(Option<SocketAddr>),
    /// The world is about to be saved, and to end.
    Stop,
}

/// A command, and where its player is.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Typed {
    /// Who hears the answers (`commands::CONSOLE`: whoever sits at the lead).
    pub id: i32,
    /// Where it is done: where this player is, or (None) at the lead.
    pub with: Option<i32>,
    pub level: u8,
    pub dim: u16,
    pub pos: [f64; 3],
    pub rot: [f32; 2],
    pub line: String,
}

/// What a helper starts with.
#[derive(Serialize, Deserialize)]
pub struct Begin {
    pub you: Machine,
    /// The tick the world is at.
    pub tick: u64,
    /// The settings, without what is secret.
    pub settings: String,
    /// What the lead made of some of them.
    pub view_distance: u32,
    pub difficulty: String,
    pub hardcore: bool,
    /// The small files of the world and of the server (`world/..` and `server/..`).
    pub files: Vec<(String, Bytes)>,
}

/// Where messages for the other end go. They leave in the order they are put in, and nobody waits for that.
pub type Out<T> = mpsc::UnboundedSender<T>;

/// A frame gets no longer than this, give or take a message.
const LONG: usize = 1 << 20;

/// What a frame is made of.
#[derive(Serialize, Deserialize)]
enum Said<T> {
    This(T),
    /// What is not meant any more (`End::outlived`).
    Forget(Vec<u32>),
}

/// How often it looks for that.
const TIDY: Duration = Duration::from_secs(5);

/// Writes down what is said, for as long as somebody has the returned end.
pub fn speak<T: Serialize + Send + 'static>(out: mpsc::Sender<Vec<u8>>) -> Out<T> {
    let (tx, mut rx) = mpsc::unbounded_channel::<T>();
    tokio::spawn(async move {
        let (mut end, mut tidied) = (End::new(None), Instant::now());
        while let Some(first) = rx.recv().await {
            let (mut frame, mut next) = (Frame::default(), Some(first));
            while let Some(m) = next {
                match end.write(&Said::This(&m)) {
                    Ok(b) => frame.put(&b),
                    Err(e) => log::error!("something cannot be said to another machine: {e}"),
                }
                if tidied.elapsed() >= TIDY {
                    tidied = Instant::now();
                    let gone = end.outlived();
                    if let Some(b) = (!gone.is_empty()).then(|| end.write(&Said::<T>::Forget(gone)).ok()).flatten() {
                        frame.put(&b);
                    }
                }
                next = if frame.len() < LONG { rx.try_recv().ok() } else { None };
            }
            if out.send(frame.seal()).await.is_err() {
                return;
            }
        }
    });
    tx
}

/// Hears what comes until the link ends or `f` says that it does.
pub async fn hear<T: DeserializeOwned>(frames: &mut mpsc::UnboundedReceiver<Vec<u8>>, mut f: impl FnMut(T) -> bool) {
    let mut end = End::new(None);
    while let Some(frame) = frames.recv().await {
        for m in messages(&frame) {
            let said = m.ok_or("it is cut off".to_string()).and_then(|m| end.read(m).map_err(|e| e.to_string()));
            match said {
                Ok(Said::Forget(all)) => end.forget(&all),
                Ok(Said::This(m)) => {
                    if !f(m) {
                        return;
                    }
                }
                Err(e) => return log::error!("What another machine says cannot be read: {e}"),
            }
        }
    }
}

/// Both ends of a link whose handshake is done.
pub fn ends<T: Serialize + Send + 'static>(pipe: Pipe) -> (Out<T>, mpsc::UnboundedReceiver<Vec<u8>>) {
    (speak(pipe.out), pipe.frames)
}
