//! The machine's end of a link: for the game behind it, the players of a door are like any others.
//!
//! One thread for each door finds out what it has to hear and writes it down. The game does no more for
//! them than for players of its own.

use super::frames::{Frame, Pipe, messages};
use super::wire::End;
use super::words::{Answer, Down, Home, State, Up};
use crate::game::{Event, GameHandle, ToGame, post};
use crate::world::mirror::{Feed, News};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, mpsc};

/// How often it looks for changes of the land when nobody is told anything.
const IDLE: Duration = Duration::from_millis(25);
/// The same while a door waits for chunks.
const SOON: Duration = Duration::from_millis(4);
/// How often it looks whether the server as a whole says something else.
const STATE: Duration = Duration::from_millis(200);
/// How often it looks for what nobody needs any more.
const TIDY: Duration = Duration::from_secs(5);
/// A frame gets no longer than this, give or take a message.
const LONG: usize = 1 << 20;

/// Worth a line in the log, for whoever looks for what takes long.
const LARGE: usize = 50_000;

/// What came of a question.
type Done = (u64, Answer, Option<post::Rx<Arc<Event>>>);

struct Machine {
    game: GameHandle,
    /// What was written, and what was read.
    writes: End,
    reads: End,
    out: mpsc::Sender<Vec<u8>>,
    frame: Frame,
    /// By the number of the dimension.
    feeds: BTreeMap<usize, Feed>,
    players: Vec<(i32, post::Rx<Arc<Event>>)>,
    /// Rings with each of theirs.
    bell: Arc<Notify>,
    done: mpsc::UnboundedSender<Done>,
    state: Option<State>,
    state_at: Instant,
    tidied: Instant,
    rt: tokio::runtime::Handle,
}

/// The other end is gone.
struct Closed;

/// Serve a door whose handshake is done, until it goes.
pub fn serve(pipe: Pipe, game: GameHandle, home: &Home, name: String) -> std::io::Result<()> {
    let home = home.now();
    let rt = tokio::runtime::Handle::current();
    std::thread::Builder::new().name("flint-link".into()).spawn(move || {
        let _ctx = rt.enter();
        let Pipe { out, mut frames } = pipe;
        let (done, mut dones) = mpsc::unbounded_channel();
        let now = Instant::now();
        let mut m = Machine {
            game,
            writes: End::new(None),
            reads: End::new(None),
            out,
            frame: Frame::default(),
            feeds: BTreeMap::new(),
            players: Vec::new(),
            bell: Arc::new(Notify::new()),
            done,
            state: None,
            state_at: now,
            tidied: now,
            rt: rt.clone(),
        };
        log::info!("The door {name} is open");
        if rt.block_on(m.run(home, &mut frames, &mut dones)).is_err() {
            log::info!("The door {name} is gone, and {} player(s) with it", m.players.len());
        }
        for (id, _) in &m.players {
            m.game.send(ToGame::Leave { id: *id });
        }
        // (Who was on their way in hears nothing any more, and the game has to know that.)
        drop(m.done);
        while let Some((_, answer, _)) = rt.block_on(dones.recv()) {
            if let Answer::Join(j) = answer
                && let Ok(info) = *j
            {
                m.game.send(ToGame::Leave { id: info.id });
            }
        }
    })?;
    Ok(())
}

impl Machine {
    async fn run(&mut self, home: Home, frames: &mut mpsc::UnboundedReceiver<Vec<u8>>, dones: &mut mpsc::UnboundedReceiver<Done>) -> Result<(), Closed> {
        let mut answers = Vec::new();
        let bell = self.bell.clone();
        // (The first thing a door hears is what world this is.)
        let facts = loop {
            match self.game.world.facts() {
                Some(f) => break f,
                None => tokio::time::sleep(IDLE).await,
            }
        };
        self.put(&Down::Home(home.into(), facts.into()));
        loop {
            let more = self.tell(&mut answers).await?;
            let wait = if more {
                Duration::ZERO
            } else if self.feeds.values().any(Feed::waits) {
                SOON
            } else {
                IDLE
            };
            tokio::select! {
                biased;
                f = frames.recv() => self.hear(&f.ok_or(Closed)?)?,
                Some(d) = dones.recv() => answers.push(d),
                _ = bell.notified() => {}
                _ = tokio::time::sleep(wait) => {}
            }
            while let Ok(f) = frames.try_recv() {
                self.hear(&f)?;
            }
            while let Ok(d) = dones.try_recv() {
                answers.push(d);
            }
        }
    }

    fn hear(&mut self, frame: &[u8]) -> Result<(), Closed> {
        for m in messages(frame) {
            let said = m.ok_or("it is cut off".to_string()).and_then(|m| self.reads.read(m).map_err(|e| e.to_string()));
            match said {
                Ok(Up::Say(m)) if from_players(&m) => self.game.send(m),
                Ok(Up::Ask(n, m)) => self.ask(n, m),
                Ok(Up::Land(a)) => {
                    let Some(w) = self.game.worlds.opened(a.dim()) else { continue };
                    self.feeds.entry(a.dim().index()).or_insert_with(|| Feed::new(w)).ask(a);
                }
                Ok(Up::Forget(all)) => self.reads.forget(&all),
                Ok(Up::Listed(id, allows)) => self.game.set_listing(id, allows),
                Ok(Up::Say(_)) => {
                    log::warn!("A door said something that no player can say, and is shut");
                    return Err(Closed);
                }
                Err(e) => {
                    log::warn!("What a door says cannot be read ({e}), and it is shut");
                    return Err(Closed);
                }
            }
        }
        Ok(())
    }

    /// A question to the game, which takes a moment to answer.
    fn ask(&mut self, n: u64, m: ToGame) {
        let (game, done, bell) = (self.game.clone(), self.done.clone(), self.bell.clone());
        self.rt.spawn(async move {
            let (answer, rx) = match m {
                ToGame::Join { uuid, name, edition, properties, bedrock, skin, ip, resume, .. } => {
                    let (tx, rx) = post::post_to(bell);
                    let joined = game.join_as(uuid, name, edition, properties, bedrock, skin, ip, resume, tx).await;
                    (Answer::Join(joined.into()), Some(rx))
                }
                ToGame::Admit { uuid, name, ip, .. } => (game.admit(uuid, name, ip).await.map_or(Answer::None, Answer::Admit), None),
                ToGame::MenuFor { uuid, name, language, .. } => {
                    let (reply, rx) = tokio::sync::oneshot::channel();
                    game.send(ToGame::MenuFor { uuid, name, language, reply });
                    (rx.await.map_or(Answer::None, Answer::Menu), None)
                }
                _ => (Answer::None, None),
            };
            let _ = done.send((n, answer, rx));
        });
    }

    fn put(&mut self, d: &Down) {
        match self.writes.write(d) {
            Ok(b) => {
                if b.len() >= LARGE {
                    log::debug!("{} bytes for a door: {}", b.len(), d.name());
                }
                self.frame.put(&b)
            }
            // (Everything that is told can be written: the tests see to that.)
            Err(e) => log::error!("something cannot be told to a door: {e}"),
        }
    }

    async fn flush(&mut self) -> Result<(), Closed> {
        if self.frame.is_empty() {
            return Ok(());
        }
        let f = std::mem::take(&mut self.frame).seal();
        self.out.send(f).await.map_err(|_| Closed)
    }

    /// Everything the door does not know yet. True: there is more of it already.
    async fn tell(&mut self, answers: &mut Vec<Done>) -> Result<bool, Closed> {
        // First what players were told, then the land as it is by now, which goes before it.
        let mut cx = Context::from_waker(Waker::noop());
        let (mut told, mut gone) = (Vec::new(), Vec::new());
        self.players.retain_mut(|(id, rx)| {
            let mut all = Vec::new();
            let there = loop {
                match std::pin::pin!(rx.recv()).poll(&mut cx) {
                    Poll::Ready(Some(e)) => all.push(e),
                    Poll::Ready(None) => break false,
                    Poll::Pending => break true,
                }
            };
            if !all.is_empty() {
                told.push((*id, all));
            }
            if !there {
                gone.push(*id);
            }
            there
        });
        for w in self.game.worlds.open() {
            self.feeds.entry(w.dim().index()).or_insert_with(|| Feed::new(w));
        }
        let (mut news, mut more) = (Vec::<News>::new(), false);
        for f in self.feeds.values_mut() {
            more |= f.news(&mut news);
        }
        for n in news {
            self.put(&Down::Land(n));
            if self.frame.len() > LONG {
                self.flush().await?;
            }
        }
        if self.state.is_none() || self.state_at.elapsed() >= STATE {
            self.state_at = Instant::now();
            let now = State::of(&self.game);
            if self.state.as_ref() != Some(&now) {
                self.state = Some(now.clone());
                self.put(&Down::State(now.into()));
            }
        }
        for (n, answer, rx) in answers.drain(..) {
            if let (Answer::Join(j), Some(rx)) = (&answer, rx)
                && let Ok(info) = &**j
            {
                self.players.push((info.id, rx));
                more = true;
            }
            self.put(&Down::Answer(n, answer));
        }
        // Many are told the same: it goes over once.
        let mut known: FxHashMap<*const Event, u32> = FxHashMap::default();
        let mut to = Vec::with_capacity(told.len());
        for (id, all) in &told {
            let mut list = Vec::with_capacity(all.len());
            for e in all {
                let next = known.len() as u32;
                let n = *known.entry(Arc::as_ptr(e)).or_insert(next);
                if n == next {
                    self.put(&Down::Event(e.clone()));
                }
                list.push(n);
            }
            to.push((*id, list));
        }
        if !to.is_empty() {
            self.put(&Down::To(to));
        }
        for id in gone {
            self.put(&Down::Gone(id));
        }
        drop(told);
        if self.tidied.elapsed() >= TIDY {
            self.tidied = Instant::now();
            let gone = self.writes.outlived();
            if !gone.is_empty() {
                self.put(&Down::Forget(gone));
            }
        }
        self.flush().await?;
        Ok(more)
    }
}

/// Whether a player's connection says such things. (The rest is the owner's.)
fn from_players(m: &ToGame) -> bool {
    m.player().is_some() || matches!(m, ToGame::SetSkin { .. } | ToGame::Speaks { .. } | ToGame::PlaysOn { .. } | ToGame::ExpectBack { .. } | ToGame::NotBack { .. })
}
