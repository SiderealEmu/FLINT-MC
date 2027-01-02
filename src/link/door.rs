//! The door's end of a link: for connections, the game behind it is like one in their own process.

use super::frames::{Frame, Pipe, messages};
use super::machines::Machines;
use super::wire::End;
use super::words::{Answer, Down, Home, Up, Ways};
use crate::cluster::Carried;
use crate::cluster::owners::Machine;
use crate::game::{EventTx, FrozenPlayer, GameHandle, JoinInfo, Refusal, ToGame, post};
use crate::plugin::server_menu::Menu;
use crate::text::Text;
use crate::world::mirror::{Ask, Facts, News, Packs};
use crate::world::{World, Worlds};
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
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
    Join(EventTx, oneshot::Sender<std::result::Result<JoinInfo, Refusal>>),
    Admit(oneshot::Sender<Option<Text>>),
    Menu(oneshot::Sender<Menu>),
}

/// What a `GameHandle` of a door has beside the others.
#[derive(Default)]
pub struct Desk {
    waits: Mutex<(u64, FxHashMap<u64, Waits>)>,
    /// What the door itself has to say, and that there is something.
    says: Mutex<Vec<Up>>,
    word: Notify,
    /// There is no machine.
    shut: AtomicBool,
    /// The link is to end: the door closes, and the machine has gone.
    close: Notify,
    hang_up: Notify,
}

/// What becomes of the server behind the door.
pub enum Sign {
    /// It is about to be replaced: the players have to stand still (`Line::parked`).
    Pause,
    /// What its game knew of them.
    Frozen(BTreeMap<i32, FrozenPlayer>),
    /// It was not replaced.
    GoOn,
    /// The helpers with their addresses.
    Machines(Ways),
    /// These players are on another machine now.
    Moved(Vec<Carried>, Machine),
    /// The link has ended. (The players' connections would take it for the game's end if these went.)
    Gone(FxHashMap<i32, EventTx>),
}

impl Desk {
    /// A player's "Allow Server Listings" option changed.
    pub fn listed(&self, id: i32, allows: bool) {
        self.says(Up::Listed(id, allows));
    }

    /// This door has lost the lead, or has it again.
    pub fn leadless(&self, is: bool) {
        self.says(Up::Leadless(is));
    }

    fn says(&self, u: Up) {
        self.says.lock().push(u);
        self.word.notify_one();
    }

    /// Nobody is behind the door: what players do is for nobody.
    pub fn is_shut(&self) -> bool {
        self.shut.load(Ordering::Acquire)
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

/// What is left of a link when it has ended: what players say, and what land they need.
type Ends = (post::Rx<ToGame>, mpsc::UnboundedReceiver<Ask>);

/// A door's way to its world, over one link after the other.
pub struct Line {
    pub game: GameHandle,
    pub home: Home,
    pub signs: mpsc::UnboundedReceiver<Sign>,
    sign: mpsc::UnboundedSender<Sign>,
    up: tokio::task::JoinHandle<Ends>,
}

impl Line {
    /// Over a link whose handshake is done. `settle`: what has to be done first with what the machine says
    /// of its world.
    pub async fn open(pipe: Pipe, packs: Packs, machines: Arc<Machines>, settle: impl FnOnce(&Home) -> Result<()>) -> Result<Line> {
        let mut new = New::hear(pipe).await?;
        settle(&new.home)?;
        let (ask, asks) = mpsc::unbounded_channel();
        let desk = Arc::new(Desk::default());
        let worlds = Worlds::new(World::mirror(&new.facts, packs, ask));
        let (tx, rx) = post::post();
        let game = GameHandle::at_door(tx, worlds, desk, machines);
        let (sign, signs) = mpsc::unbounded_channel();
        new.begin(&game)?;
        let home = new.home.clone();
        let up = new.start(&game, sign.clone(), (rx, asks))?;
        Ok(Line { game, home, signs, sign, up })
    }

    /// The same over another link, after the last has ended and all players stand still. `WouldBlock`: that
    /// machine only helps, so far.
    pub async fn again(&mut self, pipe: Pipe) -> Result<()> {
        let mut new = New::hear(pipe).await?;
        if !new.home.leads {
            return Err(ErrorKind::WouldBlock.into());
        }
        if !new.home.like(&self.home) {
            return Err(Error::new(ErrorKind::InvalidData, "its world is not made as it was: the door has to start again"));
        }
        new.home.settle_again();
        let (mut said, mut asks) = (&mut self.up).await.map_err(Error::other)?;
        // (That was for the one before.)
        while said.try_recv().is_ok() {}
        while asks.try_recv().is_ok() {}
        let desk = self.desk().clone();
        desk.says.lock().clear();
        self.game.worlds.open().iter().for_each(|w| w.start_over());
        self.game.worlds.hear(News::Facts(new.facts.clone())).map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
        new.begin(&self.game)?;
        desk.shut.store(false, Ordering::Release);
        self.home = new.home.clone();
        self.up = new.start(&self.game, self.sign.clone(), (said, asks))?;
        Ok(())
    }

    /// All players stand still, as the machine asked.
    pub fn parked(&self) {
        self.desk().says(Up::Parked);
    }

    /// The door closes.
    pub fn shut(&self) {
        self.desk().close.notify_one();
    }

    fn desk(&self) -> &Arc<Desk> {
        self.game.desk().expect("it is a door's")
    }
}

/// A link that has just begun.
struct New {
    out: mpsc::Sender<Vec<u8>>,
    frames: mpsc::UnboundedReceiver<Vec<u8>>,
    reads: End,
    home: Home,
    facts: Box<Facts>,
    /// The first frame says more than what world it is.
    first: Vec<u8>,
    door: Option<Door>,
}

impl New {
    async fn hear(pipe: Pipe) -> Result<New> {
        let Pipe { out, mut frames } = pipe;
        let first = frames.recv().await.ok_or(ErrorKind::UnexpectedEof)?;
        let mut reads = End::new(None);
        // (The world comes first, as soon as the machine knows where it begins.)
        let Down::Home(home, facts) = read(&mut reads, messages(&first).next().flatten())? else {
            return Err(Error::new(ErrorKind::InvalidData, "the machine does not say what world it has"));
        };
        Ok(New { out, frames, reads, home: *home, facts, first, door: None })
    }

    /// Takes in the rest of the first frame.
    fn begin(&mut self, game: &GameHandle) -> Result<()> {
        let mut reads = std::mem::take(&mut self.reads);
        reads.know(game.worlds.clone());
        let desk = game.desk().expect("it is a door's").clone();
        let mut door = Door { game: game.clone(), worlds: game.worlds.clone(), desk, reads, players: Default::default(), batch: Vec::new(), rung: Vec::new(), signs: Vec::new(), left: false };
        for m in messages(&self.first).skip(1) {
            door.read(m)?;
        }
        self.door = Some(door);
        Ok(())
    }

    fn start(self, game: &GameHandle, sign: mpsc::UnboundedSender<Sign>, (said, asks): Ends) -> Result<tokio::task::JoinHandle<Ends>> {
        let New { out, mut frames, door, .. } = self;
        let mut door = door.expect("it has begun");
        let desk = game.desk().expect("it is a door's").clone();
        let rt = tokio::runtime::Handle::current();
        std::thread::Builder::new().name("flint-door".into()).spawn(move || {
            let _ctx = rt.enter();
            if let Err(e) = rt.block_on(door.run(&mut frames, &sign)) {
                log::error!("What the machine says cannot be read: {e}");
            }
            door.desk.shuts();
            door.desk.hang_up.notify_one();
            let _ = sign.send(Sign::Gone(std::mem::take(&mut door.players)));
        })?;
        Ok(tokio::spawn(up(said, asks, desk, out)))
    }
}

/// Whether the machine at the other end has the world.
pub async fn leads(pipe: Pipe) -> Result<bool> {
    Ok(New::hear(pipe).await?.home.leads)
}

fn read(end: &mut End, m: Option<&[u8]>) -> Result<Down> {
    let m = m.ok_or_else(|| Error::new(ErrorKind::InvalidData, "a frame is cut off"))?;
    end.read(m).map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))
}

/// What the door's players do, and what land they need, on its way to the machine.
async fn up(mut said: post::Rx<ToGame>, mut asks: mpsc::UnboundedReceiver<Ask>, desk: Arc<Desk>, out: mpsc::Sender<Vec<u8>>) -> Ends {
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
                None => break,
            },
            Some(a) = asks.recv() => put(Up::Land(a)),
            _ = desk.word.notified() => {}
            _ = desk.hang_up.notified() => break,
        }
        tokio::time::sleep(TOGETHER).await;
        // (Where somebody looks before the land they need there, and both before what they do there.)
        while let Ok(a) = asks.try_recv() {
            put(Up::Land(a));
        }
        while let Ok(m) = said.try_recv() {
            put(desk.over(m));
        }
        std::mem::take(&mut *desk.says.lock()).into_iter().for_each(&mut put);
        // (If nobody takes it, the other half of the link has ended too and says so.)
        if !frame.is_empty() {
            let _ = out.send(frame.seal()).await;
        }
    }
    (said, asks)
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
    signs: Vec<Sign>,
    /// The machine has said that it goes.
    left: bool,
}

impl Door {
    async fn run(&mut self, frames: &mut mpsc::UnboundedReceiver<Vec<u8>>, sign: &mpsc::UnboundedSender<Sign>) -> Result<()> {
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
                // (And then, with all of it told, what becomes of the server.)
                for s in std::mem::take(&mut self.signs) {
                    let _ = sign.send(s);
                }
                if self.left {
                    return Ok(());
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
            Down::Pause => self.signs.push(Sign::Pause),
            Down::Frozen(all) => self.signs.push(Sign::Frozen(all)),
            Down::Machines(all) => self.signs.push(Sign::Machines(all)),
            Down::Moved(all, to) => self.signs.push(Sign::Moved(all, to)),
            Down::GoOn => self.signs.push(Sign::GoOn),
            Down::Leave => self.left = true,
            Down::Forget(all) => self.reads.forget(&all),
            Down::Gone(id) => _ = self.players.remove(&id),
        }
        Ok(())
    }
}
