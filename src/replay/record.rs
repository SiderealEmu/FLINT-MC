//! The writing side: what the game tells its players goes to a thread of the recording's own,
//! once a tick, which picks out what is worth keeping and writes it down. The game does no more
//! than put a pointer to each event on a list.

use super::codec::Bytes;
use super::file::{End, Head, Kind, Land, Out, Play, put};
use super::pack::Writer;
use super::stage::{About, Body, Sky, Stage, about, only};
use crate::game::{Event, SectionChange};
use crate::game::mob::track::MobUpdate;
use crate::text::Text;
use crate::world::dim::Dim;
use crate::world::stow::AsIs;
use crate::world::{ChunkPos, World, ticks};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, mpsc};

/// A part is as long as this (ticks), or as it takes for this many bytes to come together.
const PART: u32 = 300;
const FULL: usize = 16 << 20;
/// Ticks that may wait to be written. Should the disk not keep up for as long as that, the
/// recording ends: the server is not to run out of memory over it.
const BEHIND: usize = 1200;
/// How far away something that has only a place may happen: as far as the loudest sounds carry.
const EARSHOT: f64 = 64.0;

/// Whom an event was told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To {
    /// Everyone in a dimension whom it concerns.
    Level(Dim),
    /// This player, who is in this dimension.
    Player(i32, Dim),
    /// Everyone.
    All,
}

/// What players are told, as it is told: the game writes it down here while there is anybody to
/// record. (Taken away as each tick ends.)
#[derive(Default)]
pub struct Tape(parking_lot::Mutex<Vec<(To, Arc<Event>)>>);

impl Tape {
    pub fn take(&self, to: To, ev: &Arc<Event>) {
        self.0.lock().push((to, ev.clone()));
    }

    /// One player is told: of that only counts who and what comes into view and goes.
    pub fn take_shown(&self, id: i32, dim: Dim, ev: &Arc<Event>) {
        if matches!(
            **ev,
            Event::PlayerShown(..)
                | Event::PlayersHidden(_)
                | Event::MobsShown(_)
                | Event::MobsHidden(_)
                | Event::EntitySpawned(_)
                | Event::EntitiesRemoved(_)
                | Event::MobUpdates(_)
                | Event::Riders { .. }
                | Event::Using { .. }
                | Event::SpinAttack { .. }
                | Event::Sleeping { .. }
        ) {
            self.take(To::Player(id, dim), ev);
        }
    }

    pub fn cut(&self) -> Vec<(To, Arc<Event>)> {
        std::mem::take(&mut self.0.lock())
    }
}

/// Somebody who may be recorded, as a tick ends.
pub struct Here {
    pub id: i32,
    pub name: Arc<str>,
    pub dim: Dim,
    pub pos: [f64; 3],
    /// Their own body, which nobody tells them of. None: it is gone, a second after they died.
    pub body: Option<Box<Body>>,
    /// Another one after each rebirth and each journey.
    pub life: (i32, u32),
}

/// What a tick brought.
#[derive(Default)]
pub struct Batch {
    pub told: Vec<(To, Arc<Event>)>,
    pub here: Vec<Here>,
}

/// A chunk that came into view, as it was when the tick was over. (Whoever writes it down may
/// be some ticks behind, and by then it has changed.)
struct Seen {
    dim: Dim,
    at: ChunkPos,
    chunk: AsIs,
}

enum Say {
    /// A tick of the recording, and the ids of those it is about.
    Tick(u32, Arc<Batch>, Arc<[i32]>, Vec<Seen>),
    Stop,
}

/// What the game sees of a recording being made.
pub struct Recorder {
    tx: mpsc::Sender<Say>,
    state: Arc<State>,
    thread: std::thread::JoinHandle<()>,
    view: View,
}

/// What has come into view of those recorded, on the game's side.
struct View {
    /// How many chunks around each player are kept.
    radius: i32,
    /// The chunks that were handed over, of the dimensions somebody is in.
    chunks: FxHashMap<Dim, FxHashSet<ChunkPos>>,
    who: FxHashMap<i32, Looks>,
}

struct Looks {
    dim: Dim,
    chunk: ChunkPos,
    /// The tick in which to look for more: chunks around them were not there yet.
    again: Option<u32>,
}

/// Ticks until chunks that are still being made are looked for again.
const AGAIN: u32 = 10;

impl View {
    /// The chunks around everyone that were not handed over yet.
    fn more(&mut self, n: u32, b: &Batch, of: &[i32], worlds: &[(Dim, Arc<World>)]) -> Vec<Seen> {
        for (to, ev) in &b.told {
            if let (To::Level(d), Event::ChunksAgain(list)) = (to, &**ev)
                && let Some(has) = self.chunks.get_mut(d)
                && list.iter().filter(|c| has.remove(c)).count() > 0
            {
                self.who.values_mut().filter(|w| w.dim == *d).for_each(|w| w.again = Some(n));
            }
        }
        let here = || b.here.iter().filter(|h| of.contains(&h.id));
        self.who.retain(|id, _| here().any(|h| h.id == *id));
        // (Nobody hears of what changes where nobody is.)
        self.chunks.retain(|d, _| here().any(|h| h.dim == *d));
        let mut out = Vec::new();
        let r = self.radius;
        for h in here() {
            let (dim, chunk) = (h.dim, ChunkPos::of_block(h.pos[0].floor() as i32, h.pos[2].floor() as i32));
            let w = self.who.entry(h.id).or_insert(Looks { dim, chunk, again: Some(n) });
            if (w.dim, w.chunk) != (dim, chunk) {
                *w = Looks { dim, chunk, again: Some(n) };
            }
            if w.again.is_none_or(|t| n < t) {
                continue;
            }
            let Some((_, world)) = worlds.iter().find(|w| w.0 == dim) else { continue };
            w.again = None;
            let has = self.chunks.entry(dim).or_default();
            // Those next to them first.
            let mut around: Vec<ChunkPos> = (-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))).map(|(x, z)| ChunkPos { x: chunk.x + x, z: chunk.z + z }).filter(|c| !has.contains(c)).collect();
            around.sort_by_key(|c| (c.x - chunk.x).pow(2) + (c.z - chunk.z).pow(2));
            for at in around {
                match world.chunk_as_is(at) {
                    Some(chunk) => {
                        has.insert(at);
                        out.push(Seen { dim, at, chunk });
                    }
                    None => w.again = Some(n + AGAIN),
                }
            }
        }
        out
    }
}

#[derive(Default)]
struct State {
    waiting: AtomicUsize,
    size: AtomicU64,
    done: AtomicBool,
    trouble: parking_lot::Mutex<Option<String>>,
    /// Tests hold the recorder up with this, as a slow disk would.
    #[cfg(test)]
    gate: Arc<parking_lot::Mutex<()>>,
}

impl Recorder {
    /// `radius`: how many chunks around each player are kept.
    pub fn start(path: &Path, head: Head, radius: i32) -> io::Result<Recorder> {
        let out = Out::create(path, &head)?;
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(State::default());
        state.size.store(out.size, Relaxed);
        let of = state.clone();
        let thread = std::thread::Builder::new().name("replay-recorder".into()).spawn(move || {
            let mut w = Work::new(out);
            if let Err(e) = w.run(&rx, &of) {
                *of.trouble.lock() = Some(e.to_string());
            }
            of.done.store(true, Relaxed);
        })?;
        Ok(Recorder { tx, state, thread, view: View { radius, chunks: Default::default(), who: Default::default() } })
    }

    /// A tick is over. `worlds`: those that somebody is in.
    pub fn tick(&mut self, n: u32, batch: Arc<Batch>, of: Arc<[i32]>, worlds: &[(Dim, Arc<World>)]) {
        if self.state.waiting.load(Relaxed) > BEHIND {
            self.state.trouble.lock().get_or_insert_with(|| "the disk is too slow to keep up".into());
            return;
        }
        self.state.waiting.fetch_add(1, Relaxed);
        let land = self.view.more(n, &batch, &of, worlds);
        let _ = self.tx.send(Say::Tick(n, batch, of, land));
    }

    /// No more of it. (It is finished a moment later: `done`.)
    pub fn stop(&self) {
        let _ = self.tx.send(Say::Stop);
    }

    /// The same, and wait until all of it is written.
    pub fn finish(self) {
        self.stop();
        let _ = self.thread.join();
    }

    pub fn done(&self) -> bool {
        self.state.done.load(Relaxed)
    }

    /// How large the file is by now.
    pub fn size(&self) -> u64 {
        self.state.size.load(Relaxed)
    }

    #[cfg(test)]
    pub fn gate(&self) -> Arc<parking_lot::Mutex<()>> {
        self.state.gate.clone()
    }

    /// What went wrong, if the recording cannot go on.
    pub fn trouble(&self) -> Option<String> {
        self.state.trouble.lock().clone()
    }
}

/// One dimension with somebody recorded in it.
struct Place {
    dim: Dim,
    stage: Stage,
    /// Which of those recorded have each entity.
    seen: FxHashMap<i32, Vec<i32>>,
    /// The chunks that are written down as they were at some point, and all changes since.
    chunks: FxHashSet<ChunkPos>,
}

struct Who {
    /// The number of the dimension in the file.
    dim: u8,
    pos: [f64; 3],
    /// Whose body it is that is shown (`Here::life`).
    life: Option<(i32, u32)>,
}

struct Work {
    out: Out,
    land: Writer,
    play: Writer,
    /// The tick the part began with, and the one it is.
    began: Option<u32>,
    now: u32,
    /// The tick and dimension last written into the play.
    at: (Option<u32>, Option<u8>),
    places: Vec<Place>,
    who: BTreeMap<i32, Who>,
    names: BTreeSet<String>,
    sky: Sky,
}

impl Work {
    fn new(out: Out) -> Work {
        Work { out, land: Writer::default(), play: Writer::default(), began: None, now: 0, at: (None, None), places: Vec::new(), who: BTreeMap::new(), names: BTreeSet::new(), sky: Sky::default() }
    }

    fn run(&mut self, rx: &mpsc::Receiver<Say>, state: &State) -> io::Result<()> {
        while let Ok(Say::Tick(n, batch, of, land)) = rx.recv() {
            #[cfg(test)]
            drop(state.gate.lock());
            self.tick(n, &batch, &of, land)?;
            drop(batch);
            state.waiting.fetch_sub(1, Relaxed);
            state.size.store(self.out.size + (self.land.out.len() + self.play.out.len()) as u64 / 8, Relaxed);
        }
        // (The last tick is over as well.)
        self.now += 1;
        self.finish_part()?;
        let end = End { ticks: self.now, players: self.names.iter().cloned().collect() };
        self.out.end(&end)?;
        state.size.store(self.out.size, Relaxed);
        Ok(())
    }

    fn tick(&mut self, n: u32, b: &Batch, of: &[i32], land: Vec<Seen>) -> io::Result<()> {
        self.now = n;
        let whole = self.began.is_some_and(|t| n - t >= PART) || self.land.out.len() + self.play.out.len() > FULL;
        if whole {
            self.finish_part()?;
        }
        // Who is where now, before what they were told there.
        let here: Vec<&Here> = b.here.iter().filter(|h| of.contains(&h.id)).collect();
        let mut left: Vec<(i32, u8)> = Vec::new();
        self.who.retain(|&id, w| {
            let stays = here.iter().any(|h| h.id == id);
            if !stays {
                left.push((id, w.dim));
            }
            stays
        });
        for h in &here {
            let dim = self.number(h.dim);
            let w = self.who.entry(h.id).or_insert(Who { dim, pos: h.pos, life: None });
            if w.dim != dim {
                left.push((h.id, w.dim));
            }
            (w.dim, w.pos) = (dim, h.pos);
            if !self.names.contains(&*h.name) {
                self.names.insert(h.name.to_string());
            }
        }
        let fresh = self.began.is_none();
        if fresh {
            self.sky.at_begin(b, n);
            self.begin(n);
        }
        for (to, ev) in &b.told {
            match *to {
                To::All => {
                    let said = match &**ev {
                        Event::Message { text, overlay: false } => Some((**text).clone()),
                        Event::ChatLine(l) => Some(l.text()),
                        Event::Chat(l) => Some(Text::plain(l.to_string())),
                        _ => None,
                    };
                    if let Some(text) = said {
                        self.tell_time(None);
                        put(&mut self.play, &Play::Said(text));
                    } else if about(ev) == About::All {
                        self.sky.take(n, ev);
                        self.note(None, ev);
                    } else if let Event::PlayerSkin { player: p, .. } = &**ev {
                        for d in 0..self.places.len() {
                            if self.places[d].stage.bodies.contains_key(&p.id) {
                                self.places[d].stage.take(ev);
                                self.note(Some(d as u8), ev);
                            }
                        }
                    }
                }
                To::Player(id, d) => {
                    if self.who.contains_key(&id) {
                        let dim = self.number(d);
                        self.shown(id, dim, ev);
                    }
                }
                To::Level(d) => {
                    if let Some(i) = self.places.iter().position(|p| p.dim == d)
                        && self.who.values().any(|w| w.dim == i as u8)
                    {
                        self.happened(i as u8, ev);
                    }
                }
            }
        }
        // Those themselves: a body as it is now, once it is told what happened to the last one.
        for h in &here {
            self.own_body(h);
        }
        // What only those see who went is out of sight now.
        for (id, dim) in left {
            let p = &mut self.places[dim as usize];
            let mut lost = Vec::new();
            p.seen.retain(|&e, by| {
                by.retain(|v| *v != id);
                if by.is_empty() {
                    lost.push(e);
                }
                !by.is_empty()
            });
            lost.sort_unstable();
            self.gone(dim, &lost);
            if !self.who.values().any(|w| w.dim == dim) {
                // (Nobody hears of what changes there from now on.)
                self.places[dim as usize].chunks.clear();
            }
        }
        for seen in land {
            self.take_land(n, seen);
        }
        Ok(())
    }

    /// Somebody recorded is there or not, like everyone else.
    fn own_body(&mut self, h: &Here) {
        let dim = self.number(h.dim);
        let now = h.body.as_ref().map(|_| h.life);
        let Some(w) = self.who.get_mut(&h.id) else { return };
        if w.life == now {
            return;
        }
        w.life = now;
        // (The last one is gone for all who saw it.)
        if self.places[dim as usize].seen.remove(&h.id).is_some() {
            self.gone(dim, &[h.id]);
        }
        let Some(body) = &h.body else { return };
        self.places[dim as usize].seen.insert(h.id, vec![h.id]);
        let mut alone = Stage::default();
        alone.bodies.insert(h.id, (**body).clone());
        for ev in alone.show() {
            self.write(dim, ev);
        }
        // What they sit on may have been there first.
        let mount = self.places[dim as usize].stage.mobs.values().find(|m| m.passengers.contains(&h.id));
        if let Some(m) = mount {
            let sits = MobUpdate::Passengers { id: m.id, list: m.passengers.clone(), seats: m.seats.clone() };
            self.write(dim, Event::MobUpdates(vec![sits].into()));
        }
    }

    /// The number of a dimension in the file.
    fn number(&mut self, d: Dim) -> u8 {
        if let Some(i) = self.places.iter().position(|p| p.dim == d) {
            return i as u8;
        }
        put(&mut self.land, &Land::Dim { key: d.key().into(), kind: d.type_id().into() });
        self.places.push(Place { dim: d, stage: Stage::default(), seen: Default::default(), chunks: Default::default() });
        (self.places.len() - 1) as u8
    }

    // ---------- parts ----------

    /// A part begins with all there is.
    fn begin(&mut self, n: u32) {
        self.began = Some(n);
        self.at = (None, None);
        self.tell_time(None);
        put(&mut self.play, &Play::Of(self.who.keys().copied().collect()));
        for ev in self.sky.show(n) {
            put(&mut self.play, &Play::Event(ev));
        }
        for d in 0..self.places.len() {
            let all = self.places[d].stage.show();
            if !all.is_empty() {
                self.tell_time(Some(d as u8));
                all.into_iter().for_each(|ev| put(&mut self.play, &Play::Event(ev)));
            }
        }
        put(&mut self.play, &Play::Begun);
    }

    fn finish_part(&mut self) -> io::Result<()> {
        let Some(first) = self.began.take() else { return Ok(()) };
        let ticks = self.now.max(first + 1) - first;
        // (Numbers of names and shapes go by the part.)
        let (land, play) = (std::mem::take(&mut self.land), std::mem::take(&mut self.play));
        if !land.out.is_empty() {
            self.out.put(Kind::Land, first, ticks, &land.out)?;
        }
        self.out.put(Kind::Play, first, ticks, &play.out)
    }

    /// Say in which tick, and in which dimension, what comes next happened.
    fn tell_time(&mut self, dim: Option<u8>) {
        if self.at.0 != Some(self.now) {
            self.at.0 = Some(self.now);
            put(&mut self.play, &Play::Tick(self.now));
        }
        if let Some(d) = dim
            && self.at.1 != dim
        {
            self.at.1 = dim;
            put(&mut self.play, &Play::In(d));
        }
    }

    fn note(&mut self, dim: Option<u8>, ev: &Event) {
        self.tell_time(dim);
        put(&mut self.play, &Event::play(ev));
    }

    fn write(&mut self, dim: u8, ev: Event) {
        self.places[dim as usize].stage.take(&ev);
        self.note(Some(dim), &ev);
    }

    // ---------- the play ----------

    /// A player was shown something, or lost sight of it.
    fn shown(&mut self, viewer: i32, dim: u8, ev: &Event) {
        let p = &mut self.places[dim as usize];
        // Whether nobody had it yet.
        let mut new = |id: i32| {
            let by = p.seen.entry(id).or_default();
            if !by.contains(&viewer) {
                by.push(viewer);
            }
            by.len() == 1 && by[0] == viewer
        };
        match ev {
            Event::PlayerShown(s, _) => {
                if new(s.id) || !p.stage.bodies.contains_key(&s.id) {
                    self.places[dim as usize].stage.take(ev);
                    self.note(Some(dim), ev);
                }
            }
            Event::EntitySpawned(e) => {
                if new(e.id) || !p.stage.things.contains_key(&e.id) {
                    self.places[dim as usize].stage.take(ev);
                    self.note(Some(dim), ev);
                }
            }
            Event::MobsShown(l) => {
                let fresh: Vec<i32> = l.iter().map(|m| m.id).filter(|&id| new(id)).collect();
                if let Some(Event::MobsShown(mut l)) = only(ev, |id| fresh.contains(&id)) {
                    crate::game::mob::track::say_once(&mut l);
                    self.write(dim, Event::MobsShown(l));
                }
            }
            Event::PlayersHidden(l) | Event::MobsHidden(l) | Event::EntitiesRemoved(l) => {
                let mut lost = Vec::new();
                for id in l {
                    if let Some(by) = p.seen.get_mut(id) {
                        by.retain(|v| *v != viewer);
                        if by.is_empty() {
                            p.seen.remove(id);
                            lost.push(*id);
                        }
                    }
                }
                self.gone(dim, &lost);
            }
            // (Told with a body or an entity that came into view.)
            Event::Using { .. } | Event::SpinAttack { .. } | Event::Sleeping { .. } | Event::MobUpdates(_) | Event::Riders { .. } => self.happened(dim, ev),
            _ => {}
        }
    }

    /// Nobody recorded has these any more.
    fn gone(&mut self, dim: u8, list: &[i32]) {
        let s = &self.places[dim as usize].stage;
        let of = |f: &dyn Fn(i32) -> bool| -> Vec<i32> { list.iter().copied().filter(|&id| f(id)).collect() };
        let (bodies, mobs, things) = (of(&|id| s.bodies.contains_key(&id)), of(&|id| s.mobs.contains_key(&id)), of(&|id| s.things.contains_key(&id)));
        for (list, ev) in [(mobs, Event::MobsHidden as fn(Vec<i32>) -> Event), (things, Event::EntitiesRemoved), (bodies, Event::PlayersHidden)] {
            if !list.is_empty() {
                self.write(dim, ev(list));
            }
        }
    }

    /// Something happened that everyone in a dimension was told of whom it concerns.
    fn happened(&mut self, dim: u8, ev: &Event) {
        if self.changed(dim, ev) {
            return;
        }
        let p = &self.places[dim as usize];
        let keep = match about(ev) {
            About::Entity(id) => p.stage.has(id),
            About::Place(at) => self.who.values().any(|w| {
                let d: f64 = (0..3).map(|k| (w.pos[k] - at[k]).powi(2)).sum();
                w.dim == dim && (d < EARSHOT * EARSHOT || p.chunks.contains(&ChunkPos::of_block(at[0].floor() as i32, at[2].floor() as i32)) && !matches!(ev, Event::Sound { .. } | Event::MobSound { .. } | Event::LevelSound { .. }))
            }),
            About::Many => {
                if let Some(ev) = only(ev, |id| p.stage.has(id)) {
                    // (An item that is gone is gone for all.)
                    if let Event::EntitiesRemoved(l) = &ev {
                        l.iter().for_each(|id| drop(self.places[dim as usize].seen.remove(id)));
                    }
                    self.write(dim, ev);
                }
                return;
            }
            About::All | About::Private => false,
        };
        if keep {
            self.places[dim as usize].stage.take(ev);
            self.note(Some(dim), ev);
        }
    }

    // ---------- the land ----------

    /// Whether the event is about blocks: those of chunks that are written down are kept.
    fn changed(&mut self, dim: u8, ev: &Event) -> bool {
        let t = self.now;
        let p = &mut self.places[dim as usize];
        let there = |[x, _, z]: [i32; 3]| p.chunks.contains(&ChunkPos::of_block(x, z));
        let section = |land: &mut _, s: &SectionChange| {
            if there(s.pos(0)) {
                for &(at, state, layer) in &s.blocks {
                    put(land, &Land::Block { t, dim, at: s.pos(at), state, layer });
                }
            }
        };
        match ev {
            Event::BlockChanged { x, y, z, state, layer } => {
                if there([*x, *y, *z]) {
                    put(&mut self.land, &Land::Block { t, dim, at: [*x, *y, *z], state: *state, layer: *layer });
                }
            }
            Event::BlocksChanged(s) => section(&mut self.land, s),
            Event::ManyBlocks(m) => m.sections.iter().for_each(|s| section(&mut self.land, s)),
            Event::BlockEntityData { x, y, z, state, ty, data } => {
                if there([*x, *y, *z]) {
                    put(&mut self.land, &Land::BlockEntity { t, dim, at: [*x, *y, *z], state: *state, ty: ty.to_string(), data: (**data).clone() });
                }
            }
            // (They come again as they are now.)
            Event::ChunksAgain(list) => list.iter().for_each(|c| _ = p.chunks.remove(c)),
            _ => return false,
        }
        true
    }

    /// A chunk came into view.
    fn take_land(&mut self, t: u32, seen: Seen) {
        let Seen { dim, at: c, chunk } = seen;
        let dim = self.number(dim);
        let chunk = chunk.open();
        let mut frame = chunk.frame_nbt(c.x, c.z);
        ticks::SAVED.iter().chain(&["structures", "PostProcessing", "entities"]).for_each(|k| drop(frame.remove(k)));
        let mut nbt = Vec::with_capacity(64 << 10);
        chunk.write_nbt(&frame, &mut nbt, |_| {});
        put(&mut self.land, &Land::Chunk { t, dim, x: c.x, z: c.z, nbt: Bytes(nbt) });
        self.places[dim as usize].chunks.insert(c);
    }
}

impl Sky {
    /// The first part begins with the time and weather its first tick was told.
    fn at_begin(&mut self, b: &Batch, n: u32) {
        b.told.iter().filter(|t| t.0 == To::All).for_each(|(_, ev)| self.take(n, ev));
    }
}

/// `Play::Event` around an event that is somebody else's.
#[derive(serde::Serialize)]
#[serde(rename = "Play")]
enum Played<'a> {
    Event(&'a Event),
}

impl Event {
    fn play(&self) -> Played<'_> {
        Played::Event(self)
    }
}
