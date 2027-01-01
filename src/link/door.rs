//! The door's end of a link: for connections, the game behind it is like one in their own process.

use super::frames::{Frame, Pipe, messages};
use super::wire::End;
use super::words::{Answer, Down, Home, Up};
use crate::game::{EventTx, GameHandle, JoinInfo, ToGame, post};
use crate::plugin::server_menu::Menu;
use crate::text::Text;
use crate::world::mirror::{Ask, Packs};
use crate::world::{World, Worlds};
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::io::{Error, ErrorKind, Result};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, mpsc, oneshot};

/// What players do within this time goes over together.
const TOGETHER: Duration = Duration::from_millis(1);
/// Chunks nobody has seen for so many seconds go.
const UNSEEN: u32 = 15;
const TIDY: Duration = Duration::from_secs(5);

/// Worth a line in the log, for whoever looks for what takes long.
const SLOW: Duration = Duration::from_millis(2);

/// Who waits for an answer.
enum Waits {
    Join(EventTx, oneshot::Sender<std::result::Result<JoinInfo, Text>>),
    Admit(oneshot::Sender<Option<Text>>),
    Menu(oneshot::Sender<Menu>),
}

/// What a `GameHandle` of a door has beside the others.
#[derive(Default)]
pub struct Desk {
    waits: Mutex<(u64, FxHashMap<u64, Waits>)>,
    listed: Mutex<Vec<(i32, bool)>>,
    /// The machine is gone.
    shut: AtomicBool,
    pub gone: Notify,
    /// The door is to close.
    close: Notify,
}

impl Desk {
    /// A player's "Allow Server Listings" option changed.
    pub fn listed(&self, id: i32, allows: bool) {
        self.listed.lock().push((id, allows));
    }

    /// Everybody is sent home.
    pub fn shut(&self) {
        self.close.notify_one();
    }

    fn waits(&self, w: Waits) -> u64 {
        let mut all = self.waits.lock();
        all.0 += 1;
        let n = all.0;
        // (Dropping it tells whoever waits that nobody answers.)
        if !self.shut.load(Ordering::Acquire) {
            all.1.insert(n, w);
        }
        n
    }

    fn shuts(&self) {
        self.shut.store(true, Ordering::Release);
        self.waits.lock().1.clear();
        self.gone.notify_one();
    }

    /// A message as it goes over.
    fn over(&self, mut m: ToGame) -> Up {
        let (to_nobody, nobody) = (|| post::post().0, || oneshot::channel().0);
        let n = match &mut m {
            ToGame::Join { tx, reply, .. } => self.waits(Waits::Join(std::mem::replace(tx, to_nobody()), std::mem::replace(reply, nobody()))),
            ToGame::Admit { reply, .. } => self.waits(Waits::Admit(std::mem::replace(reply, oneshot::channel().0))),
            ToGame::MenuFor { reply, .. } => self.waits(Waits::Menu(std::mem::replace(reply, oneshot::channel().0))),
            _ => return Up::Say(m),
        };
        Up::Ask(n, m)
    }
}

/// The game behind a link whose handshake is done.
/// `settle`: what has to be done first with what the machine says of its world.
pub async fn open(pipe: Pipe, packs: Packs, settle: impl FnOnce(&Home) -> Result<()>) -> Result<(GameHandle, Home)> {
    let Pipe { out, mut frames } = pipe;
    let first = frames.recv().await.ok_or(ErrorKind::UnexpectedEof)?;
    let mut first = messages(&first);
    let mut reads = End::new(None);
    // (The world comes first, as soon as the machine knows where it begins.)
    let Down::Home(home, facts) = read(&mut reads, first.next().flatten())? else {
        return Err(Error::new(ErrorKind::InvalidData, "the machine does not say what world it has"));
    };
    settle(&home)?;
    let (ask, asks) = mpsc::unbounded_channel();
    let desk = Arc::new(Desk::default());
    let world = World::mirror(&facts, packs, ask);
    let worlds = Worlds::new(world);
    reads.know(worlds.clone());
    let (tx, rx) = post::post();
    let game = GameHandle::at_door(tx, worlds.clone(), desk.clone());
    let mut door = Door { game: game.clone(), worlds, desk: desk.clone(), reads, players: Default::default(), batch: Vec::new(), rung: Vec::new() };
    for m in first {
        door.read(m)?;
    }
    tokio::spawn(up(rx, asks, desk.clone(), out));
    let rt = tokio::runtime::Handle::current();
    std::thread::Builder::new().name("flint-door".into()).spawn(move || {
        let _ctx = rt.enter();
        if let Err(e) = rt.block_on(door.run(&mut frames)) {
            log::error!("What the machine says cannot be read: {e}");
        }
        door.desk.shuts();
    })?;
    Ok((game, *home))
}

fn read(end: &mut End, m: Option<&[u8]>) -> Result<Down> {
    let m = m.ok_or_else(|| Error::new(ErrorKind::InvalidData, "a frame is cut off"))?;
    end.read(m).map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))
}

/// What the door's players do, and what land they need, on its way to the machine.
async fn up(mut said: post::Rx<ToGame>, mut asks: mpsc::UnboundedReceiver<Ask>, desk: Arc<Desk>, out: mpsc::Sender<Vec<u8>>) {
    let mut writes = End::new(None);
    let mut tidied = Instant::now();
    loop {
        let gone = if tidied.elapsed() >= TIDY { writes.outlived() } else { Vec::new() };
        let mut frame = Frame::default();
        let mut put = |u: Up| match writes.write(&u) {
            Ok(b) => frame.put(&b),
            Err(e) => log::error!("something cannot be told to the machine: {e}"),
        };
        if !gone.is_empty() {
            put(Up::Forget(gone));
            tidied = Instant::now();
        }
        tokio::select! {
            m = said.recv() => match m {
                Some(m) => put(desk.over(m)),
                None => return,
            },
            Some(a) = asks.recv() => put(Up::Land(a)),
            _ = out.closed() => return,
        }
        tokio::time::sleep(TOGETHER).await;
        // (Where somebody looks before the land they need there, and both before what they do there.)
        while let Ok(a) = asks.try_recv() {
            put(Up::Land(a));
        }
        while let Ok(m) = said.try_recv() {
            put(desk.over(m));
        }
        for (id, allows) in std::mem::take(&mut *desk.listed.lock()) {
            put(Up::Listed(id, allows));
        }
        if !frame.is_empty() && out.send(frame.seal()).await.is_err() {
            return;
        }
    }
}

struct Door {
    game: GameHandle,
    worlds: Arc<Worlds>,
    desk: Arc<Desk>,
    reads: End,
    players: FxHashMap<i32, EventTx>,
    /// Events that came since somebody was told some.
    batch: Vec<Arc<crate::game::Event>>,
    rung: Vec<i32>,
}

impl Door {
    async fn run(&mut self, frames: &mut mpsc::UnboundedReceiver<Vec<u8>>) -> Result<()> {
        let mut tidied = Instant::now();
        let desk = self.desk.clone();
        loop {
            let f = tokio::select! {
                _ = desk.close.notified() => return Ok(()),
                f = frames.recv() => match f {
                    Some(f) => Some(f),
                    None => return Ok(()),
                },
                _ = tokio::time::sleep(Duration::from_secs(1)) => None,
            };
            if let Some(f) = f {
                for m in messages(&f) {
                    self.read(m)?;
                }
                // (All of a frame is one moment of the game.)
                for id in std::mem::take(&mut self.rung) {
                    if let Some(tx) = self.players.get(&id) {
                        tx.ring();
                    }
                }
            }
            if tidied.elapsed() >= TIDY {
                tidied = Instant::now();
                for w in self.worlds.open() {
                    w.let_go_unseen(UNSEEN);
                    w.stow_idle();
                }
            }
        }
    }

    fn read(&mut self, m: Option<&[u8]>) -> Result<()> {
        let begun = Instant::now();
        let d = read(&mut self.reads, m)?;
        if begun.elapsed() > SLOW {
            log::debug!("{:?} to read {} bytes: {}", begun.elapsed(), m.map_or(0, <[u8]>::len), d.name());
        }
        self.take(d)
    }

    fn take(&mut self, d: Down) -> Result<()> {
        match d {
            Down::Home(..) => {}
            Down::State(s) => s.put(&self.game),
            Down::Land(n) => self.worlds.hear(n).map_err(|e| Error::new(ErrorKind::InvalidData, e))?,
            Down::Answer(n, a) => {
                let waits = self.desk.waits.lock().1.remove(&n);
                match (waits, a) {
                    (Some(Waits::Join(tx, reply)), Answer::Join(j)) => {
                        if let Ok(info) = &*j {
                            self.players.insert(info.id, tx);
                        }
                        let _ = reply.send(*j);
                    }
                    (Some(Waits::Admit(reply)), Answer::Admit(a)) => _ = reply.send(a),
                    (Some(Waits::Menu(reply)), Answer::Menu(m)) => _ = reply.send(m),
                    _ => {}
                }
            }
            Down::Event(e) => {
                if let crate::game::Event::Tags(body) = &*e {
                    crate::data::set_java_tags(Some(body.clone()));
                }
                self.batch.push(e);
            }
            Down::To(all) => {
                for (id, list) in all {
                    let Some(tx) = self.players.get(&id) else { continue };
                    for i in list {
                        let e = self.batch.get(i as usize).ok_or_else(|| Error::new(ErrorKind::InvalidData, "an event is meant that never came"))?;
                        let _ = tx.send(e.clone());
                    }
                    self.rung.push(id);
                }
                self.batch.clear();
            }
            Down::Forget(all) => self.reads.forget(&all),
            Down::Gone(id) => _ = self.players.remove(&id),
        }
        Ok(())
    }
}
