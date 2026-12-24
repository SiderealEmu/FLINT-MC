//! Redstone, water and lava thought ahead on every core.
//!
//! The scheduled ticks of a moment come one after another, in vanilla's order, and each may
//! change what the next one finds. But most of them belong to machines and streams that know
//! nothing of each other. So the ticks are shared out by the chunks they are in, and every core
//! takes some of these groups and runs its ticks in a thought (`world::over`): a simulation of
//! its own that holds nothing but a sheet laid over the world (`Sim::helper`) runs the very same
//! code, and what it would change, schedule and tell the players is written down, tick by tick.
//! Then all of it is done for real, on one thread and in vanilla's order. A thought remembers
//! where it has looked: when a tick changes something there that was not part of the thought, the
//! rest of the group is run as ever, there and then.
//!
//! So the outcome is the same with any number of cores, to the last bit, and no machine has to
//! keep to a region. Two groups that got in each other's way are thought as one from then on: a
//! machine that reaches over several chunks is soon known for what it is.
//!
//! What a thought cannot know spoils it (anything about entities, light, plugins, dice): that
//! tick and those after it in its group are run as ever.

use super::ahead::Worth;
use super::update::P;
use super::*;
use crate::data::behavior;
use crate::game::crew::crew;
use crate::game::kind::{self, Kind};
use crate::world::over;
use crate::world::ticks::{self, Scheduled};
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Fewer ticks than this are not worth waking anybody for. (Tests want to see it at work.)
const LEAST: usize = if cfg!(test) { 2 } else { 12 };
/// Nor are those that one core is through with in this time.
const LEAST_NS: u64 = 150_000;
/// For so many ticks, groups that got in each other's way are thought as one.
const REMEMBERED: u64 = 1200;

/// Something players are to be told.
pub(super) enum Tell {
    All(Event),
    Near([f64; 3], f64, Event),
}

/// What of the level a thought reads beside its blocks. It is lent to the thoughts while they
/// are made, and nothing in it changes then.
#[derive(Default)]
pub(super) struct Ground {
    pub comparators: FxHashMap<P, i32>,
    pub torches: update::Toggles,
    pub containers: Containers,
    pub openers: HashMap<P, u16>,
    /// Item frames by the block they hang in.
    pub frames: std::collections::BTreeMap<P, Vec<i32>>,
}

/// What a simulation has that only thinks.
#[derive(Default)]
pub(super) struct Helper {
    pub ground: Arc<Ground>,
    pub tells: RefCell<Vec<Tell>>,
    /// The comparators that got another output (`OutputSignal`).
    pub signals: Vec<(P, i32)>,
    /// Torches that went on or off, and when.
    pub toggles: Vec<(P, u64)>,
    /// It has looked at what containers hold.
    pub asked: Cell<bool>,
}

/// How far each list of an `Out` goes after one tick.
#[derive(Clone, Copy, Default)]
struct End {
    sets: usize,
    later: usize,
    marks: usize,
    water: usize,
    events: usize,
    tells: usize,
    signals: usize,
    toggles: usize,
}

/// What the ticks of a group come to, one after another.
#[derive(Default)]
struct Out {
    ends: Vec<End>,
    sets: Vec<(P, u16, u16)>,
    later: Vec<over::Later>,
    marks: Vec<P>,
    water: Vec<(P, u8)>,
    events: Vec<(P, u16, i32, i32)>,
    tells: Vec<Option<Tell>>,
    signals: Vec<(P, i32)>,
    toggles: Vec<(P, u64)>,
}

/// Ticks in chunks that may have to do with each other.
struct Group {
    chunk: ChunkPos,
    /// Their numbers among all that are due.
    items: Vec<u32>,
    out: Out,
    cubes: Vec<u64>,
    asked: bool,
    /// How many of them have been run for real.
    done: usize,
    /// What it rests on has changed.
    broken: bool,
}

/// Chunks whose ticks got in each other's way: each points at another one of its party, or is
/// the one all others lead to.
#[derive(Default)]
struct Parties {
    of: FxHashMap<ChunkPos, ChunkPos>,
    until: u64,
}

impl Parties {
    fn head(&self, mut c: ChunkPos) -> ChunkPos {
        while let Some(&n) = self.of.get(&c) {
            c = n;
        }
        c
    }

    fn join(&mut self, a: ChunkPos, b: ChunkPos) {
        let (a, b) = (self.head(a), self.head(b));
        if a != b {
            self.of.insert(a, b);
        }
    }
}

/// What the block engine keeps for thinking ahead.
#[derive(Default)]
pub(super) struct Ahead {
    /// The simulations that think, one for each thread.
    helpers: Vec<Mutex<Option<Box<Sim>>>>,
    /// By dimension.
    parties: FxHashMap<crate::world::dim::Dim, Parties>,
    /// For block ticks and for fluid ticks.
    worth: [Option<Worth>; 2],
    /// Nothing is thought ahead (tests compare the two).
    pub never: bool,
    /// How many ticks were due where thinking was worth it, and how many thoughts were of use.
    pub due: u64,
    pub used: u64,
}

/// The groups of a moment, thought through.
struct Round {
    groups: Vec<Group>,
    /// The group of each tick.
    of: Vec<u32>,
    /// Which groups have looked into a cube: the last one, and in `more` the one before it.
    readers: FxHashMap<u64, u32>,
    more: Vec<(u32, u32)>,
}

const NONE: u32 = u32::MAX;

impl Round {
    /// All groups that have looked where something changed, but for the one that did it.
    fn changed(&mut self, p: P, by: u32, mut found: impl FnMut(ChunkPos)) {
        let mut at = self.readers.get(&over::cube(p)).copied().unwrap_or(NONE);
        while at != NONE {
            let (group, next) = self.more[at as usize];
            let g = &mut self.groups[group as usize];
            if group != by && !g.broken && g.done < g.out.ends.len() {
                g.broken = true;
                found(g.chunk);
            }
            at = next;
        }
    }
}

/// What a thought may be about, for each kind of block.
#[derive(Clone, Copy, Default)]
struct Known {
    /// Its scheduled tick.
    ticks: bool,
    /// What it does when a neighbour changes.
    hears: bool,
    /// What it does when it is put down and when it goes.
    acts: bool,
}

fn known(state: u16) -> Known {
    static T: std::sync::OnceLock<Vec<Known>> = std::sync::OnceLock::new();
    T.get_or_init(|| registry().blocks.iter().enumerate().map(|(i, b)| if registry().is_custom(b.default) { Known::default() } else { of_kind(i, b.default) }).collect())[kind::block(state) as usize]
}

fn of_kind(block: usize, state: u16) -> Known {
    use Kind::*;
    let plain = || matches!(crate::data::items::block_extra(block as u16).class, "Block" | "RotatedPillarBlock" | "IceBlock" | "HalfTransparentBlock" | "TransparentBlock" | "StainedGlassBlock");
    let (ticks, acts) = match kind::of(state) {
        Air | Wire | RedTorch | RedWallTorch | Repeater | Comparator | Lamp | Observer | Target | Liquid | BubbleColumn => (true, true),
        RedstoneBlock | CopperBulb | Hopper | Dispenser | Dropper | Piston => (false, true),
        Other => (false, interact::ib(state) == interact::Ib::None && plain()),
        _ => (false, false),
    };
    let hears = acts && kind::of(state) != Other || matches!(kind::of(state), PistonHead | MovingPiston) || kind::of(state) == Other && !super::update::hears(state);
    Known { ticks, hears, acts }
}

impl Sim {
    /// One that only thinks: it knows the worlds and the settings, and nothing of who and what
    /// is in them.
    fn helper(worlds: Arc<crate::world::Worlds>, settings: Settings) -> Sim {
        let cmd = commands::CmdState::blank(settings.cmd.clone(), settings.features);
        let sequences = Arc::new(crate::game::sequences::Sequences::new(0));
        let mut sim = Sim::bare(worlds, Default::default(), settings, Some(cmd), crate::game::rules::Rules::plain(), sequences, Default::default(), Some(crate::game::map::Maps::none()));
        sim.forced = commands::forceload::ForcedLevels::blank();
        sim.near = crate::world::Near::thinking();
        sim.helper = Some(Default::default());
        sim
    }

    /// Whether this is a thought, which is spoiled now: for what it cannot know.
    #[inline]
    pub(super) fn beyond_thought(&self) -> bool {
        self.helper.is_some() && {
            over::spoil();
            true
        }
    }

    /// The same if what this block does is not for thoughts.
    #[inline]
    pub(super) fn beyond_thought_of(&self, state: u16) -> bool {
        self.helper.is_some() && !known(state).acts && self.beyond_thought()
    }

    /// The same for what it does when a neighbour changes.
    #[inline]
    pub(super) fn hears_beyond_thought(&self, state: u16) -> bool {
        self.helper.is_some() && !known(state).hears && self.beyond_thought()
    }

    /// In a thought: whether a block that takes another's place has to do with more than blocks.
    pub(super) fn replaces_beyond_thought(&self, prev: u16, state: u16) -> bool {
        if self.helper.is_none() {
            return false;
        }
        let r = registry();
        let more = |s: u16| r.info(s).has(flag::BLOCK_ENTITY) || r.is_custom(s) || interact::ib(s) != interact::Ib::None;
        let odd = kind::block(prev) != kind::block(state) && (more(prev) || more(state) || kind::of(state) == Kind::Piston) || crate::game::mob::poi::kind_of(prev) != crate::game::mob::poi::kind_of(state);
        odd && self.beyond_thought()
    }

    /// The containers as they are, for who looks into them; a thought remembers that it has.
    #[inline]
    pub(super) fn containers_now(&self) -> &Containers {
        match &self.helper {
            Some(h) => {
                h.asked.set(true);
                &h.ground.containers
            }
            None => &self.containers,
        }
    }

    /// Run the scheduled ticks that are due, in their order.
    pub(super) fn run_due(&mut self, k: ticks::Kind, due: &[Scheduled]) {
        let which = k as usize;
        let start = std::time::Instant::now();
        let groups = if due.len() < LEAST || self.blocks.never { Vec::new() } else { self.party_up(due) };
        if groups.len() < 2 || crew().helpers() == 0 || self.plugins.wants(crate::plugin::Ev::BlockChange) || self.debug.wants(debug_views::UPDATES) {
            due.iter().for_each(|t| self.run_one(k, t));
            return;
        }
        let worth = self.blocks.worth[which].get_or_insert_with(|| Worth::new(LEAST_NS));
        if worth.next(due.len()) || cfg!(test) {
            let mut round = self.think_due(k, due, groups);
            self.do_all(k, due, &mut round);
        } else {
            due.iter().for_each(|t| self.run_one(k, t));
        }
        if let Some(w) = &mut self.blocks.worth[which] {
            w.took(start.elapsed().as_nanos() as u64, due.len());
        }
    }

    fn run_one(&mut self, k: ticks::Kind, t: &Scheduled) {
        self.world.ticks.lock().running(k, t);
        self.tick_there(k, t);
    }

    #[inline]
    fn tick_there(&mut self, k: ticks::Kind, t: &Scheduled) {
        let state = self.bs(t.pos);
        self.turn_of_block(t.pos);
        match k {
            ticks::Kind::Block => {
                if kind::block(state) == t.ty && !(self.helper.is_some() && !known(state).ticks && self.beyond_thought()) {
                    self.tick_block(state, t.pos);
                }
            }
            ticks::Kind::Fluid => {
                if behavior::fluid(state).0 as u16 == t.ty {
                    self.tick_fluid(state, t.pos);
                }
            }
        }
    }

    /// The groups that ticks fall into.
    fn party_up(&mut self, due: &[Scheduled]) -> Vec<Group> {
        let now = self.game_time();
        let parties = self.blocks.parties.entry(self.players.dim).or_default();
        if now >= parties.until || parties.until > now + REMEMBERED {
            *parties = Parties { of: Default::default(), until: now + REMEMBERED };
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut at: FxHashMap<ChunkPos, u32> = FxHashMap::default();
        let mut last = None;
        for (i, t) in due.iter().enumerate() {
            let c = ChunkPos::of_block(t.pos[0], t.pos[2]);
            let g = match last {
                Some((of, g)) if of == c => g,
                _ => *at.entry(c).or_insert_with(|| u32::MAX),
            };
            let g = if g != NONE {
                g
            } else {
                let head = parties.head(c);
                let g = match at.get(&head) {
                    Some(&g) if g != NONE => g,
                    _ => {
                        groups.push(Group { chunk: head, items: Vec::new(), out: Out::default(), cubes: Vec::new(), asked: false, done: 0, broken: false });
                        groups.len() as u32 - 1
                    }
                };
                at.insert(head, g);
                at.insert(c, g);
                g
            };
            last = Some((c, g));
            groups[g as usize].items.push(i as u32);
        }
        groups
    }

    /// Think all groups through, on all cores.
    fn think_due(&mut self, k: ticks::Kind, due: &[Scheduled], groups: Vec<Group>) -> Round {
        let ground = Arc::new(Ground {
            comparators: std::mem::take(&mut self.eng.comparators),
            torches: std::mem::take(&mut self.eng.torches),
            containers: std::mem::take(&mut self.containers),
            openers: std::mem::take(&mut self.openers),
            frames: std::mem::take(&mut self.mobs.frames),
        });
        let crew = crew();
        self.blocks.helpers.resize_with(crew.helpers() + 1, Default::default);
        let mut order: Vec<u32> = (0..groups.len() as u32).collect();
        order.sort_by_key(|&g| std::cmp::Reverse(groups[g as usize].items.len()));
        let cells: Vec<Mutex<Group>> = groups.into_iter().map(Mutex::new).collect();
        let next = AtomicUsize::new(0);
        {
            // (Only what helpers may look at while this one waits.)
            let (helpers, cells, order, next) = (&self.blocks.helpers, &cells, &order, &next);
            let (world, worlds, settings, rules, dim, tick) = (&self.world, &self.worlds, &self.s, &self.rules, self.players.dim, self.tick);
            let chained = self.knows().map_or_else(|| self.cmd.admin.settings.max_chained_neighbor_updates, |s| s.chain_limit);
            let ground = &ground;
            crew.run(&|me| {
                let dice = fastrand::get_seed();
                let mut helper = None;
                while let Some(&g) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let h = helper.get_or_insert_with(|| {
                        let mut h = helpers[me].lock();
                        let s = h.get_or_insert_with(|| Box::new(Sim::helper(worlds.clone(), settings.clone())));
                        s.world = world.clone();
                        s.players.dim = dim;
                        s.tick = tick;
                        s.rules.follow(rules);
                        s.cmd.admin.settings.max_chained_neighbor_updates = chained;
                        if let Some(h) = &mut s.helper {
                            h.ground = ground.clone();
                        }
                        h
                    });
                    if let Some(s) = h.as_mut() {
                        s.think_group(k, due, &mut cells[g as usize].lock());
                    }
                }
                if let Some(h) = helper.as_mut().and_then(|h| h.as_mut()).and_then(|s| s.helper.as_mut()) {
                    h.ground = Default::default();
                    over::rest();
                }
                fastrand::seed(dice);
            });
        }
        let Ok(ground) = Arc::try_unwrap(ground) else { unreachable!("all helpers have given it back") };
        (self.eng.comparators, self.eng.torches, self.containers, self.openers, self.mobs.frames) = (ground.comparators, ground.torches, ground.containers, ground.openers, ground.frames);
        let groups: Vec<Group> = cells.into_iter().map(Mutex::into_inner).collect();
        let mut of = vec![0; due.len()];
        let mut readers = FxHashMap::with_capacity_and_hasher(groups.iter().map(|g| g.cubes.len()).sum(), Default::default());
        let mut more = Vec::new();
        for (i, g) in groups.iter().enumerate() {
            g.items.iter().for_each(|&t| of[t as usize] = i as u32);
            for &c in &g.cubes {
                let before = readers.insert(c, more.len() as u32).unwrap_or(NONE);
                more.push((i as u32, before));
            }
        }
        Round { groups, of, readers, more }
    }

    /// In a helper: run a group's ticks in a thought.
    fn think_group(&mut self, k: ticks::Kind, due: &[Scheduled], g: &mut Group) {
        let dice = fastrand::get_seed();
        let mine: rustc_hash::FxHashSet<ChunkPos> = g.items.iter().map(|&i| due[i as usize].pos).map(|p| ChunkPos::of_block(p[0], p[2])).collect();
        let thought = over::begin(mine.into_iter());
        self.eng.comparators.clear();
        self.eng.torches.clear();
        self.dust_thinks_anew();
        for &i in &g.items {
            let t = &due[i as usize];
            over::runs(k, t.pos, t.ty);
            self.tick_there(k, t);
            if over::spoiled() || fastrand::get_seed() != dice {
                break;
            }
            self.write_down(&mut g.out);
        }
        over::cubes(&mut g.cubes);
        drop(thought);
        fastrand::seed(dice);
        // What a spoiled tick has left behind.
        self.eng.pending.clear();
        self.eng.pending_set.clear();
        self.eng.pending_water.clear();
        self.eng.block_events.clear();
        if let Some(h) = &mut self.helper {
            g.asked = h.asked.replace(false);
            h.tells.get_mut().clear();
            h.signals.clear();
            h.toggles.clear();
        }
    }

    /// In a helper: what the tick just run comes to.
    fn write_down(&mut self, out: &mut Out) {
        over::step(&mut out.sets, &mut out.later);
        out.marks.append(&mut self.eng.pending);
        self.eng.pending_set.clear();
        out.water.extend(self.eng.pending_water.drain());
        out.events.extend(self.eng.block_events.drain(..));
        if let Some(h) = &mut self.helper {
            out.tells.extend(h.tells.get_mut().drain(..).map(Some));
            out.signals.append(&mut h.signals);
            out.toggles.append(&mut h.toggles);
        }
        out.ends.push(End { sets: out.sets.len(), later: out.later.len(), marks: out.marks.len(), water: out.water.len(), events: out.events.len(), tells: out.tells.len(), signals: out.signals.len(), toggles: out.toggles.len() });
    }

    /// All ticks in their order: what the thoughts came to, or the tick itself where a thought
    /// was spoiled or no longer holds.
    fn do_all(&mut self, k: ticks::Kind, due: &[Scheduled], round: &mut Round) {
        let dim = self.players.dim;
        self.world.ticks.lock().told = Some(Vec::new());
        self.blocks.due += due.len() as u64;
        for (i, t) in due.iter().enumerate() {
            self.world.ticks.lock().running(k, t);
            let by = round.of[i];
            let g = &mut round.groups[by as usize];
            let at = g.done;
            g.done += 1;
            if at < g.out.ends.len() && !g.broken {
                self.blocks.used += 1;
                let from = if at == 0 { End::default() } else { g.out.ends[at - 1] };
                let to = g.out.ends[at];
                #[cfg(test)]
                let real = tests::run_for_real(self, i, k, t, &g.out, from, to);
                #[cfg(not(test))]
                let real = false;
                if !real {
                    self.do_for_real(&mut g.out, from, to);
                }
                // Whoever has looked there has to look again.
                let chunk = g.chunk;
                for n in from.sets..to.sets {
                    let p = round.groups[by as usize].out.sets[n].0;
                    round.changed(p, by, |c| self.blocks.parties.entry(dim).or_default().join(chunk, c));
                }
                for n in from.signals..to.signals {
                    let p = round.groups[by as usize].out.signals[n].0;
                    round.changed(p, by, |c| self.blocks.parties.entry(dim).or_default().join(chunk, c));
                }
                for n in from.later..to.later {
                    let p = round.groups[by as usize].out.later[n].1;
                    round.changed(p, by, |c| self.blocks.parties.entry(dim).or_default().join(chunk, c));
                }
                if let Some(told) = &mut self.world.ticks.lock().told {
                    told.clear();
                }
                continue;
            }
            g.broken = true;
            let before = (self.world.block_changes(), self.world.lids.version.load(Ordering::Relaxed), self.world.movers.version.load(Ordering::Relaxed));
            self.tick_there(k, t);
            let told = self.world.ticks.lock().told.replace(Vec::new()).unwrap_or_default();
            told.into_iter().for_each(|p| round.changed(p, by, |_| ()));
            let same = (self.world.lids.version.load(Ordering::Relaxed), self.world.movers.version.load(Ordering::Relaxed)) == (before.1, before.2);
            match self.world.blocks_changed_since(before.0).filter(|_| same) {
                Some(changed) => changed.for_each(|p| round.changed(p, by, |_| ())),
                None => round.groups.iter_mut().for_each(|g| g.broken = true),
            }
            if k == ticks::Kind::Block && !registry().blocks.get(t.ty as usize).is_some_and(|b| known(b.default).ticks) {
                // (A dispenser, perhaps.)
                round.groups.iter_mut().filter(|g| g.asked).for_each(|g| g.broken = true);
            }
        }
        self.world.ticks.lock().told = None;
    }

    /// What a tick came to is done.
    fn do_for_real(&mut self, out: &mut Out, from: End, to: End) {
        for &(p, v) in &out.signals[from.signals..to.signals] {
            self.set_comparator_output(p, v);
        }
        for &(p, t) in &out.toggles[from.toggles..to.toggles] {
            self.eng.torches.add(p, t);
        }
        for &([x, y, z], was, is) in &out.sets[from.sets..to.sets] {
            let prev = self.world.set_block(x, y, z, is);
            debug_assert_eq!(prev, Some(was), "at {x} {y} {z}");
        }
        for &p in &out.marks[from.marks..to.marks] {
            self.mark_changed(p);
        }
        for &(p, was) in &out.water[from.water..to.water] {
            *self.eng.pending_water.entry(p).or_default() |= was;
        }
        for &(kind, p, ty, delay, priority) in &out.later[from.later..to.later] {
            self.world.schedule_tick(kind, p, ty, delay, priority);
        }
        for &(p, block, a, b) in &out.events[from.events..to.events] {
            self.block_event(p, block, a, b);
        }
        for t in &mut out.tells[from.tells..to.tells] {
            match t.take() {
                Some(Tell::All(ev)) => self.broadcast(ev),
                Some(Tell::Near(pos, range, ev)) => self.broadcast_near(pos, range, ev),
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every other tick that was thought ahead is run as ever all the same: it has to come to
    /// what was thought. Whether it was.
    pub fn run_for_real(s: &mut Sim, i: usize, k: ticks::Kind, t: &Scheduled, out: &Out, from: End, to: End) -> bool {
        if (s.tick + i as u64) % 2 == 0 {
            return false;
        }
        let known: Vec<P> = out.marks[from.marks..to.marks].iter().copied().filter(|p| !s.eng.pending_set.contains(p)).collect();
        let events: Vec<_> = out.events[from.events..to.events].iter().copied().filter(|e| !s.eng.block_events.contains(e)).collect();
        let (marks, had) = (s.eng.pending.len(), s.eng.block_events.len());
        let before = s.world.block_changes();
        let what = format!("{k:?} tick of {} at {:?}", registry().block_of(s.bs(t.pos)).name, t.pos);
        s.world.ticks.lock().told = Some(Vec::new());
        s.tick_there(k, t);
        let told = s.world.ticks.lock().told.replace(Vec::new()).unwrap_or_default();
        // (Comparators with another output are told of as well.)
        let thought: Vec<P> = out.later[from.later..to.later].iter().map(|l| l.1).collect();
        let signal = |p: &P| out.signals[from.signals..to.signals].iter().any(|s| s.0 == *p);
        assert!(told.len() >= thought.len(), "{what}: scheduled {told:?}, thought {thought:?}");
        let mut left = told.len() - thought.len();
        let mut told = told.iter();
        for t in &thought {
            while let Some(r) = told.next().filter(|r| *r != t) {
                assert!(signal(r) && left > 0, "{what}: scheduled at {r:?}, thought at {t:?}");
                left -= 1;
            }
        }
        assert!(told.all(signal), "{what}: scheduled more than was thought");
        assert_eq!(s.eng.pending[marks..], known[..], "{what}: changes to send");
        assert!(s.eng.block_events.iter().skip(had).eq(&events), "{what}: block events");
        for &(p, was, is) in &out.sets[from.sets..to.sets] {
            assert_eq!((s.world.get_block(p[0], p[1], p[2]), was != is), (is, true), "{what}: {p:?} was {was}");
        }
        for p in s.world.blocks_changed_since(before).into_iter().flatten() {
            let thought = out.sets[from.sets..to.sets].iter().any(|o| o.0 == p) || out.marks[from.marks..to.marks].contains(&p);
            assert!(thought, "{what}: {p:?} changed as well");
        }
        for &(p, v) in &out.signals[from.signals..to.signals] {
            let last = out.signals[from.signals..to.signals].iter().rev().find(|s| s.0 == p).map(|s| s.1);
            assert_eq!(Some(s.comparator_output(p)), last, "{what}: {p:?} gives {v}");
        }
        true
    }

    /// Heaps of redstone, pistons and water in and across many chunks, disturbed at random: what
    /// there is, waits and is told after every tick.
    fn works(name: &str, seed: u64, never: bool) -> (Vec<String>, u64, u64) {
        use super::super::redstone_tests::{sim, st};
        const PARTS: [(&str, i32); 26] = [
            ("redstone_wire", 30), ("repeater", 10), ("comparator", 5), ("observer", 8), ("redstone_torch", 5), ("redstone_wall_torch", 3),
            ("redstone_lamp", 4), ("piston", 3), ("sticky_piston", 3), ("slime_block", 2), ("redstone_block", 1), ("lever", 2), ("stone", 14),
            ("glass", 3), ("water", 2), ("lava", 1), ("hopper", 2), ("dropper", 1), ("note_block", 2), ("copper_bulb", 2), ("target", 1),
            ("oak_trapdoor", 1), ("chest", 1), ("composter", 1), ("oak_slab", 2), ("cauldron", 1),
        ];
        let all: i32 = PARTS.iter().map(|p| p.1).sum();
        let mut rng = mob::Rng::seeded(seed as i64 as _);
        let mut s = sim(name);
        s.blocks.never = never;
        s.rules.set("spawn_mobs", 0);
        let (id, mut rx) = super::super::environment_tests::join(&mut s, [0.5, -30.0, 0.5]);
        s.players.get_mut(&id).unwrap().all_ears = true;
        let pick = |rng: &mut mob::Rng| {
            let mut n = rng.int(all);
            let name = PARTS.iter().find(|p| {
                n -= p.1;
                n < 0
            });
            let b = registry().block(name.unwrap().0).unwrap();
            // Any state of it, as it might be put down.
            let state = b.base + rng.int(b.state_count() as i32) as u16;
            if b.name == "redstone_wire" { b.default } else { state }
        };
        let heaps: Vec<P> = (0..22).map(|_| [rng.int(62) - 31, -60, rng.int(62) - 31]).collect();
        for h in &heaps {
            for x in 0..6 {
                for z in 0..6 {
                    s.world.set_block(h[0] + x, -60, h[2] + z, st("stone", &[]));
                    for y in 1..3 {
                        if rng.int(3) > 0 {
                            let state = pick(&mut rng);
                            s.put([h[0] + x, -60 + y, h[2] + z], state);
                        }
                    }
                }
            }
        }
        let mut seen = Vec::new();
        for tick in 0..160 {
            for _ in 0..4 {
                let h = heaps[rng.int(heaps.len() as i32) as usize];
                let p = [h[0] + rng.int(6), -59 + rng.int(2), h[2] + rng.int(6)];
                let state = if rng.int(3) == 0 { crate::data::generated::AIR } else { pick(&mut rng) };
                s.put(p, state);
            }
            s.run(1);
            let mut blocks = 0u64;
            for x in -34..42 {
                for y in -62..-54 {
                    for z in -34..42 {
                        blocks = (blocks.rotate_left(5) ^ s.world.get_block(x, y, z) as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
                    }
                }
            }
            let now = s.game_time();
            let mut waits = String::new();
            for c in (-3..=3).flat_map(|x| (-3..=3).map(move |z| ChunkPos { x, z })) {
                let mut saved = crate::nbt::Compound::new();
                s.world.ticks.lock().save_chunk(c, &mut saved, now);
                waits += &format!("{saved:?}");
            }
            let mut told = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                told.push(format!("{ev:?}"));
            }
            let mut outputs: Vec<_> = s.eng.comparators.iter().map(|(p, v)| (*p, *v)).collect();
            outputs.sort_unstable();
            seen.push(format!("tick {tick} dice {} blocks {blocks:x}\n{outputs:?}\n{waits}\n{}", fastrand::get_seed(), told.join("\n")));
        }
        (seen, s.blocks.due, s.blocks.used)
    }

    /// Redstone and fluids do the same on one thread and on many, and are told in the same order.
    #[test]
    fn many_threads_come_to_the_same_works_as_one() {
        let (mut due, mut used) = (0, 0);
        for seed in std::env::var("WORKS").map_or(1..4, |s| s.parse::<u64>().map_or(1..4, |n| n..n + 40)) {
            fastrand::seed(seed);
            let (one, none, _) = works("works-one", seed, true);
            fastrand::seed(seed);
            let (many, d, u) = works("works-many", seed, false);
            assert_eq!(none, 0);
            for (a, b) in one.iter().zip(&many) {
                if a != b {
                    let (x, y) = a.lines().zip(b.lines()).find(|(x, y)| x != y).unwrap_or(("more", "less"));
                    let cut = |s: &str| s.chars().take(1500).collect::<String>();
                    panic!("seed {seed}, {}:\none thread:   {}\nmany threads: {}", a.lines().next().unwrap(), cut(x), cut(y));
                }
            }
            (due, used) = (due + d, used + u);
        }
        eprintln!("{used} of {due} ticks were thought ahead");
        assert!(used * 3 > due, "{used} of {due}");
    }
}
