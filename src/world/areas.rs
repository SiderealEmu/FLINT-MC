//! A dimension in areas. Players far apart have nothing to do with each other, so the land
//! around them can have its turns at the same time (`game::sim::areas`). All areas share the one
//! `Land`: chunks, files, the generator, what players are sent. What the game itself keeps about
//! the land as it ticks is of one area alone (`Tracks`): which blocks changed last, what is
//! scheduled, whose turn it is, what pistons move.
//!
//! A `World` is the land seen from somewhere. The dimension's own one is there always, and as
//! long as nothing is split its tracks are the only ones. While it is split each area has a
//! `World` too, which only looks at its own tracks, and the dimension's own one finds those a
//! chunk belongs to (`at`): connections, plugins, commands and the threads that load and save
//! chunks need not know of any of this.

use super::*;
use rustc_hash::FxHashMap;
use std::ops::Deref;

/// What the game keeps about the land it ticks.
#[derive(Default)]
pub struct Tracks {
    /// Which blocks changed last (for `Near::keeping`).
    pub(super) recent: recent::Changes,
    /// Block entities that work on their own (furnaces, brewing stands...) in loaded chunks.
    /// Each with its turn: vanilla lets them tick in the order they came to be.
    pub(super) tickers: Mutex<HashMap<ChunkPos, Vec<(u64, [i32; 3])>>>,
    pub(super) next_turn: AtomicU64,
    /// Bumped whenever `tickers` changes.
    pub(super) tickers_version: AtomicU32,
    /// By `Ear`.
    pub(super) listeners: [Listener; 2],
    /// Boxes of blocks that reach out of their own block for now: open shulker boxes.
    pub lids: Lids,
    /// Blocks on their way with a piston.
    pub movers: movers::Movers,
    /// Scheduled block and fluid ticks of loaded chunks.
    pub ticks: Mutex<ticks::Ticks>,
    /// Loaded chunks with generation `PostProcessing` left to run (vanilla runs it when the
    /// chunk starts ticking: `LevelChunk.postProcessGeneration`).
    pub post_pending: Mutex<Vec<ChunkPos>>,
    /// Changed blocks that have not been lit yet.
    pub(super) due: due::Due,
    /// Rock that went, which clients have not been told of yet.
    pub(super) opened: buried::Opened,
}

/// Land goes to areas in squares of so many by so many chunks.
pub const TILE: i32 = 4;

/// The square a chunk is in.
#[inline]
pub fn tile_of(p: ChunkPos) -> ChunkPos {
    ChunkPos { x: p.x.div_euclid(TILE), z: p.z.div_euclid(TILE) }
}

/// Who has which land. Area 0 is what is left over: its tracks are the dimension's own.
#[derive(Default)]
pub struct Split {
    /// By tile. What is not in here belongs to area 0.
    pub tiles: FxHashMap<ChunkPos, u16>,
    /// Of all areas.
    tracks: Vec<Arc<Tracks>>,
}

impl Split {
    #[inline]
    pub fn area(&self, p: ChunkPos) -> usize {
        self.tiles.get(&tile_of(p)).map_or(0, |&a| a as usize)
    }
    pub fn areas(&self) -> usize {
        self.tracks.len()
    }
}

/// How a dimension is split at the moment.
#[derive(Default)]
pub(super) struct Division {
    /// It is (`now` is some). Only the thread that runs the game splits it, and only between
    /// two ticks: for that thread this is enough to know.
    any: AtomicBool,
    now: RwLock<Option<Arc<Split>>>,
    /// Held by the threads that load, save and drop chunks while they find a chunk's tracks and
    /// do something with them: held for writing, tracks change hands.
    forming: RwLock<()>,
    /// Numbers for the rounds of all `Listener`s, so that no two ever have the same.
    pub(super) rounds: AtomicU32,
}

/// A chunk's tracks.
pub enum At<'a> {
    Here(&'a Tracks),
    There(Arc<Tracks>),
}

impl Deref for At<'_> {
    type Target = Tracks;
    #[inline]
    fn deref(&self) -> &Tracks {
        match self {
            At::Here(t) => t,
            At::There(t) => t,
        }
    }
}

impl Deref for World {
    type Target = Land;
    #[inline]
    fn deref(&self) -> &Land {
        &self.land
    }
}

impl World {
    pub(super) fn whole(land: Land) -> World {
        World { land: Arc::new(land), here: Default::default(), mine: None }
    }

    /// The tracks this world looks at first: an area's own, or those of all land that belongs to
    /// none.
    #[inline]
    pub fn here(&self) -> &Tracks {
        &self.here
    }

    /// Which area this is the world of. None: it is the dimension's own.
    pub fn area(&self) -> Option<usize> {
        self.mine.as_ref().map(|m| m.1)
    }

    #[inline]
    fn is_split(&self) -> bool {
        self.mine.is_none() && self.division.any.load(Ordering::Acquire)
    }

    /// How this dimension is split.
    pub fn split(&self) -> Option<Arc<Split>> {
        if !self.division.any.load(Ordering::Acquire) {
            return None;
        }
        self.division.now.read().clone()
    }

    /// Whether a chunk is land of this area (of the dimension's own world: of none).
    pub fn is_ours(&self, pos: ChunkPos) -> bool {
        match &self.mine {
            Some(m) => m.0.area(pos) == m.1,
            None => self.split().is_none_or(|s| s.area(pos) == 0),
        }
    }

    /// The tracks of a chunk.
    #[inline]
    pub fn at(&self, pos: ChunkPos) -> At<'_> {
        match &self.mine {
            None if !self.division.any.load(Ordering::Acquire) => At::Here(&self.here),
            None => self.find(pos),
            Some(m) if m.0.area(pos) == m.1 => At::Here(&self.here),
            Some(m) => {
                // What an area does stays inside of it: between two of them is land in which
                // nothing goes on.
                debug_assert!(false, "area {} reaches for the chunk {} {}, which is area {}'s", m.1, pos.x, pos.z, m.0.area(pos));
                At::There(m.0.tracks[m.0.area(pos)].clone())
            }
        }
    }

    #[cold]
    fn find(&self, pos: ChunkPos) -> At<'_> {
        let now = self.division.now.read();
        match now.as_ref().map(|s| (s.area(pos), s)) {
            Some((a, s)) if a > 0 => At::There(s.tracks[a].clone()),
            _ => At::Here(&self.here),
        }
    }

    /// Calls `f` with all tracks there are: this area's, or those of the whole dimension.
    #[inline]
    pub(super) fn each(&self, mut f: impl FnMut(&Tracks)) {
        f(&self.here);
        if self.is_split() {
            self.split().iter().flat_map(|s| &s.tracks[1..]).for_each(|t| f(t));
        }
    }

    /// The first answer of all tracks there are.
    #[inline]
    pub(super) fn any<R>(&self, mut f: impl FnMut(&Tracks) -> Option<R>) -> Option<R> {
        let mine = f(&self.here);
        if mine.is_some() || !self.is_split() {
            return mine;
        }
        self.split()?.tracks[1..].iter().find_map(|t| f(t))
    }

    /// Nobody splits the land otherwise as long as this is held (for other threads than the one
    /// that runs the game).
    pub(super) fn stays_split(&self) -> parking_lot::RwLockReadGuard<'_, ()> {
        self.division.forming.read_recursive()
    }

    /// Calls `f` with the boxes of all open shulker boxes.
    #[inline]
    pub fn each_lid(&self, mut f: impl FnMut([f64; 3], [f64; 3])) {
        self.each(|t| t.lids.each(&mut f));
    }

    /// Calls `f` with what pistons move near a box (`Movers::near`).
    #[inline]
    pub fn moved_near(&self, min: [f64; 3], max: [f64; 3], mut f: impl FnMut([i32; 3], [f64; 3], [f64; 3])) {
        self.each(|t| t.movers.near(min, max, &mut f));
    }

    /// `Movers::holds`.
    #[inline]
    pub fn moved_holds(&self, p: [i32; 3]) -> Option<u16> {
        self.any(|t| t.movers.holds(p))
    }

    /// `Movers::boxes_at`.
    #[inline]
    pub fn moved_boxes(&self, p: [i32; 3]) -> Vec<[f32; 6]> {
        self.any(|t| Some(t.movers.boxes_at(p)).filter(|b| !b.is_empty())).unwrap_or_default()
    }

    /// `Movers::push`.
    pub fn piston_pushes(&self, way: Option<u8>) {
        self.each(|t| t.movers.push(way));
    }

    /// Another number after a shulker box has moved its lid.
    pub fn lids_version(&self) -> u64 {
        let mut n = 0;
        self.each(|t| n += t.lids.version.load(Ordering::Relaxed));
        n
    }

    /// Another number after a piston has moved anything.
    pub fn movers_version(&self) -> u64 {
        let mut n = 0;
        self.each(|t| n += t.movers.version.load(Ordering::Relaxed));
        n
    }

    /// `Ticks::block_due`.
    pub fn block_due(&self, now: u64, kind: impl Fn(u16) -> bool) -> bool {
        self.any(|t| t.ticks.lock().block_due(now, &kind).then_some(())).is_some()
    }

    /// `Ticks::running`.
    pub fn tick_runs(&self, kind: ticks::Kind, t: &ticks::Scheduled) {
        self.at(ChunkPos::of_block(t.pos[0], t.pos[2])).ticks.lock().running(kind, t);
    }

    /// From now on `ticks_told` tells of what is scheduled (`Ticks::told`), or no longer.
    pub fn listen_for_ticks(&self, on: bool) {
        self.each(|t| t.ticks.lock().told = on.then(Vec::new));
    }

    /// Where something was scheduled since this was asked last.
    pub fn ticks_told(&self) -> Vec<[i32; 3]> {
        let mut all = Vec::new();
        self.each(|t| all.append(t.ticks.lock().told.get_or_insert_default()));
        all
    }

    /// `ticks_told`, for nobody to hear.
    pub fn forget_ticks_told(&self) {
        self.each(|t| t.ticks.lock().told.iter_mut().for_each(|told| told.clear()));
    }

    /// Whoever has counted changes in one area and goes on in another, or in all of them, is told
    /// that there were too many to tell. (Only while nobody ticks an area.)
    pub fn count_anew(&self) {
        debug_assert!(self.mine.is_none());
        let mut most = (0, 0);
        self.each(|t| most = (most.0.max(t.recent.count()), most.1.max(t.recent.built())));
        self.each(|t| t.recent.count_from(most));
    }

    /// Split this dimension: `tiles` says which area (from 1 on) has a tile, none of them more
    /// than `areas`. Returns the worlds of all areas, that of the land in none first. Without any areas it is whole again. To
    /// be called between two ticks by the thread that runs the game, on the dimension's own world.
    pub fn divide(self: &Arc<Self>, tiles: FxHashMap<ChunkPos, u16>, areas: usize) -> Vec<Arc<World>> {
        assert!(self.mine.is_none(), "an area is not split");
        // (Nothing is due anywhere from here on: nobody else changes blocks.)
        self.light_up();
        let _all = self.division.forming.write();
        let before = self.division.now.write().take();
        let old = before.as_deref();
        let was = |p: ChunkPos| old.map_or(0, |s| s.area(p));
        let mut all: Vec<Arc<Tracks>> = old.map_or(Vec::new(), |s| s.tracks[1..].to_vec());
        // Tracks stay with their numbers, so that only land that changes hands has to be moved.
        all.resize_with(all.len().max(areas), Default::default);
        let of = |p: ChunkPos| tiles.get(&tile_of(p)).map_or(0, |&a| a as usize);
        debug_assert!(tiles.values().all(|&a| (1..=areas).contains(&(a as usize))));
        let get = |i: usize| if i == 0 { &*self.here } else { &*all[i - 1] };
        // New turns come after all there are, wherever they go.
        let turn = (0..=all.len()).map(|i| get(i).next_turn.load(Ordering::Relaxed)).max().unwrap_or(0);
        let sub = (0..=all.len()).map(|i| get(i).ticks.lock().next_sub()).max().unwrap_or(0);
        // (Before anything is handed over: land comes from the areas before as well.)
        debug_assert!((0..=all.len()).all(|i| get(i).tickers.lock().keys().all(|p| was(*p) == i)));
        for i in 0..=all.len() {
            let from = get(i);
            let moves = |p: ChunkPos| Some(of(p)).filter(|&to| to != i);
            let gone: Vec<_> = {
                let mut t = from.tickers.lock();
                let keys: Vec<ChunkPos> = t.keys().copied().filter(|p| moves(*p).is_some()).collect();
                keys.into_iter().map(|p| (p, t.remove(&p).expect("it is there"))).collect()
            };
            if !gone.is_empty() {
                from.tickers_version.fetch_add(1, Ordering::Relaxed);
            }
            for (p, list) in gone {
                let to = get(of(p));
                to.tickers.lock().insert(p, list);
                to.tickers_version.fetch_add(1, Ordering::Relaxed);
            }
            let gone = from.ticks.lock().take_chunks(&moves);
            for (to, part) in gone {
                get(to).ticks.lock().put_chunks(part);
            }
            from.movers.hand_over(|p| moves(ChunkPos::of_block(p[0], p[2])), |to, p, m| get(to).movers.put(p, m));
            let gone: Vec<ChunkPos> = {
                let mut list = from.post_pending.lock();
                let gone = list.iter().copied().filter(|p| moves(*p).is_some()).collect();
                list.retain(|p| moves(*p).is_none());
                gone
            };
            for p in gone {
                get(of(p)).post_pending.lock().push(p);
            }
            for p in from.opened.take() {
                get(of(ChunkPos::of_block(p[0], p[2]))).opened.add([p]);
            }
            // (The game sets them anew every tick.)
            from.lids.set(Vec::new(), Vec::new());
        }
        let mut most = (0, 0);
        for i in 0..=all.len() {
            let t = get(i);
            t.next_turn.store(turn, Ordering::Relaxed);
            t.ticks.lock().start_from(sub);
            most = (most.0.max(t.recent.count()), most.1.max(t.recent.built()));
        }
        (0..=all.len()).for_each(|i| get(i).recent.count_from(most));
        all.truncate(areas);
        all.insert(0, self.here.clone());
        if areas == 0 {
            self.division.any.store(false, Ordering::Release);
            return Vec::new();
        }
        let split = Arc::new(Split { tiles, tracks: all });
        *self.division.now.write() = Some(split.clone());
        self.division.any.store(true, Ordering::Release);
        split.tracks.iter().enumerate().map(|(a, t)| Arc::new(World { land: self.land.clone(), here: t.clone(), mine: Some((split.clone(), a)) })).collect()
    }
}

impl Tracks {
    /// Blocks or biomes of a chunk have changed, or it has come or gone.
    #[inline]
    pub(super) fn touch(&self, pos: ChunkPos, live: &LiveChunk) {
        for (l, mine) in self.listeners.iter().zip(&live.touched) {
            let round = l.round.load(Ordering::Acquire);
            if mine.load(Ordering::Relaxed) != round && mine.swap(round, Ordering::AcqRel) != round {
                let mut heard = l.heard.lock();
                heard.push(pos);
                l.many.store(heard.len(), Ordering::Release);
            }
        }
    }
}

impl World {
    /// A block has changed: `built` if it is more than power that has come or gone.
    #[inline]
    pub(super) fn has_changed(&self, tracks: &At, x: i32, y: i32, z: i32, built: bool) {
        tracks.recent.add(x, y, z, built);
        // (Who reads through the dimension's own world only looks at its own tracks.)
        if let At::There(_) = tracks {
            self.here.recent.add(x, y, z, built);
        }
    }

    /// Many have.
    pub(super) fn have_changed(&self, tracks: &At, blocks: impl Iterator<Item = [i32; 3]>) {
        tracks.recent.many(blocks);
        if let At::There(_) = tracks {
            self.here.recent.many(std::iter::empty());
        }
    }
}
