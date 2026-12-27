//! Scheduled block and fluid ticks (vanilla `LevelTicks` / `LevelChunkTicks`).
//!
//! Each loaded chunk has its own queue in vanilla drain order (trigger tick, priority, then
//! the order they were scheduled in); a position holds at most one pending tick of a type.
//! Whatever is scheduled for the same tick with the same priority comes in the order it is to
//! run in, so a queue is a few rows (`Row`) to which ticks are only ever added at the end.
//! Ticks are saved with their chunk (`block_ticks` / `fluid_ticks`, delays relative to the
//! game time) and come back when it loads again; their delays count from when the chunk ticks for the
//! first time. Ticks aimed at chunks that are not loaded are dropped, like vanilla.

use super::dim::Dim;
use super::{ChunkPos, written};
use crate::memory::slim;
use crate::nbt::{Compound, Tag};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, VecDeque};

/// A tick's target: a block (registry index) or a fluid (`behavior::WATER` / `LAVA`).
pub type TickType = u16;

/// The names under which chunks save them: block ticks and fluid ticks.
pub const SAVED: [&str; 2] = ["block_ticks", "fluid_ticks"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Scheduled {
    pub trigger: u64,
    pub priority: i8,
    pub sub: u64,
    pub pos: [i32; 3],
    pub ty: TickType,
}

/// From here on the trigger ticks of what waits for its chunk to tick count: less this they are what is
/// left of the delay (vanilla's `SavedTick.delay`).
const ASLEEP: u64 = 1 << 32;
/// The number of the first tick that is scheduled in a world. What chunks came with has lower ones.
const FIRST: u64 = 1 << 40;

/// What a chunk came with (vanilla `LevelChunkTicks.pendingTicks`), in order, in a tenth of the room: land that
/// players only see from afar never ticks, and new land has hundreds of these in each chunk (water that
/// will run, leaves that will look for their tree).
struct Waiting {
    chunk: ChunkPos,
    /// The trigger tick of the first.
    trigger: u64,
    len: u32,
    /// A `Waits` after the other, each by what sets it apart from the one before it (`put`).
    ticks: Box<[u8]>,
    /// All of them, if one does not fit in there.
    odd: Box<[Scheduled]>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Waits {
    after: u32,
    y: i16,
    ty: TickType,
    sub: u16,
    /// z << 4 | x
    xz: u8,
    priority: i8,
}

/// What the first one is compared with.
const NONE: Waits = Waits { after: 0, y: 0, ty: 0, sub: u16::MAX, xz: 0, priority: 0 };
/// Another type, trigger tick or priority than the one before it: they follow.
const TYPE: u8 = 1;
const AFTER: u8 = 2;
const PRIORITY: u8 = 4;
/// The bits above are by how much its number is higher than that of the one before it. This much: it
/// follows as a whole.
const FAR: u8 = 31;

impl Waits {
    /// Most take three bytes: they lie in the order in which the chunk was made.
    fn put(&self, before: &Waits, out: &mut Vec<u8>) {
        let step = self.sub.wrapping_sub(before.sub).min(FAR as u16) as u8;
        let other = |is: bool, bit: u8| if is { bit } else { 0 };
        out.extend([other(self.ty != before.ty, TYPE) | other(self.after != before.after, AFTER) | other(self.priority != before.priority, PRIORITY) | step << 3, self.xz]);
        let up = self.y.wrapping_sub(before.y);
        match i8::try_from(up) {
            Ok(up) if up != i8::MIN => out.push(up as u8),
            _ => {
                out.push(i8::MIN as u8);
                out.extend(self.y.to_le_bytes());
            }
        }
        if self.ty != before.ty {
            out.extend(self.ty.to_le_bytes());
        }
        if self.after != before.after {
            out.extend(self.after.to_le_bytes());
        }
        if self.priority != before.priority {
            out.push(self.priority as u8);
        }
        if step == FAR {
            out.extend(self.sub.to_le_bytes());
        }
    }

    /// The next one of what `put` wrote.
    fn take(before: &Waits, from: &mut &[u8]) -> Waits {
        fn next<const N: usize>(from: &mut &[u8]) -> [u8; N] {
            let (a, rest) = from.split_first_chunk().expect("it was written whole");
            *from = rest;
            *a
        }
        let [head, xz, up] = next(from);
        let mut t = Waits { xz, y: before.y.wrapping_add(up as i8 as i16), ..*before };
        if up as i8 == i8::MIN {
            t.y = i16::from_le_bytes(next(from));
        }
        if head & TYPE != 0 {
            t.ty = u16::from_le_bytes(next(from));
        }
        if head & AFTER != 0 {
            t.after = u32::from_le_bytes(next(from));
        }
        if head & PRIORITY != 0 {
            [t.priority] = next(from).map(|b| b as i8);
        }
        t.sub = if head >> 3 == FAR { u16::from_le_bytes(next(from)) } else { before.sub.wrapping_add((head >> 3) as u16) };
        t
    }
}

impl Waiting {
    /// `all`: in order, numbered from 0 on.
    fn new(chunk: ChunkPos, all: &[Scheduled]) -> Option<Waiting> {
        let trigger = all.first()?.trigger;
        let (len, few) = (all.len() as u32, Waiting::pack(chunk, trigger, all));
        let odd = if few.is_none() { all.into() } else { Box::default() };
        Some(Waiting { chunk, trigger, len, ticks: few.unwrap_or_default(), odd })
    }
    /// None if one of them does not fit in.
    fn pack(chunk: ChunkPos, trigger: u64, all: &[Scheduled]) -> Option<Box<[u8]>> {
        let small = |t: &Scheduled| {
            (ChunkPos::of_block(t.pos[0], t.pos[2]) == chunk).then_some(Waits {
                after: (t.trigger - trigger).try_into().ok()?,
                y: t.pos[1].try_into().ok()?,
                ty: t.ty,
                sub: t.sub.try_into().ok()?,
                xz: ((t.pos[2] & 15) << 4 | t.pos[0] & 15) as u8,
                priority: t.priority,
            })
        };
        let (mut out, mut before) = (Vec::with_capacity(all.len() * 4), NONE);
        for t in all {
            let t = small(t)?;
            t.put(&before, &mut out);
            before = t;
        }
        Some(out.into())
    }
    fn iter(&self) -> impl Iterator<Item = Scheduled> {
        let (mut from, mut before) = (&*self.ticks, NONE);
        let all = std::iter::from_fn(move || {
            before = (!from.is_empty()).then(|| Waits::take(&before, &mut from))?;
            Some(before)
        });
        all.map(|t| Scheduled {
            trigger: self.trigger + t.after as u64,
            priority: t.priority,
            sub: t.sub as u64,
            pos: [self.chunk.x * 16 + (t.xz & 15) as i32, t.y as i32, self.chunk.z * 16 + (t.xz >> 4) as i32],
            ty: t.ty,
        }).chain(self.odd.iter().copied())
    }
    /// `LevelChunkTicks.unpack`: the chunk ticks from now on, at `now`. They come before all others that are due
    /// in the same tick.
    fn awake(&self, now: u64) -> impl Iterator<Item = Scheduled> {
        let first = FIRST - self.len as u64;
        self.iter().map(move |t| Scheduled { trigger: (now + t.trigger).saturating_sub(ASLEEP), sub: first + t.sub, ..t })
    }
}

/// Room for so many ticks is kept in a chunk where none is waiting.
const FEW: usize = 28;
/// So many empty rows are kept for the next ones.
const SPARE: usize = 64;

/// A tick is waiting there.
const WAITS: u8 = 1;
/// One was collected and has not run yet (`willTickThisTick`).
const RUNS: u8 = 2;

/// A place in a chunk and a type in one number.
#[inline]
fn key(pos: [i32; 3], ty: TickType) -> u64 {
    (pos[1] as u32 as u64) << 24 | ((pos[2] & 15) << 4 | pos[0] & 15) as u64 | (ty as u64) << 8
}

#[inline]
fn unkey(chunk: ChunkPos, key: u64) -> ([i32; 3], TickType) {
    ([chunk.x * 16 + (key & 15) as i32, (key >> 24) as u32 as i32, chunk.z * 16 + (key >> 4 & 15) as i32], (key >> 8) as u16)
}

/// The ticks of a chunk for the same tick with the same priority: their numbers and keys.
type Row = VecDeque<(u64, u64)>;

/// The rows of a chunk by trigger tick and priority, in order. Nearly always there are one or two, so
/// they lie side by side in no more room than they need.
#[derive(Default)]
struct Rows(VecDeque<((u64, i8), Row)>);

impl Rows {
    #[inline]
    fn first(&self) -> Option<u64> {
        self.0.front().map(|r| r.0.0)
    }
    /// The first one, if it is due by `now`.
    fn take_due(&mut self, now: u64) -> Option<((u64, i8), Row)> {
        self.first().filter(|t| *t <= now)?;
        self.0.pop_front()
    }
    /// The one of a tick and a priority, `new` if there was none.
    #[inline]
    fn of(&mut self, at: (u64, i8), new: impl FnOnce() -> Row) -> &mut Row {
        // (Mostly it is the last one, or comes behind it.)
        let i = match self.0.back() {
            Some(b) if b.0 >= at => self.0.partition_point(|r| r.0 < at),
            _ => self.0.len(),
        };
        if self.0.get(i).is_none_or(|r| r.0 != at) {
            if self.0.len() == self.0.capacity() {
                self.0.reserve_exact((self.0.len() / 2).max(1));
            }
            self.0.insert(i, (at, new()));
        }
        &mut self.0[i].1
    }
}

/// The ticks of a chunk. (There are thousands of chunks where nothing ever was scheduled, or nothing
/// but what they came with.)
#[derive(Default)]
struct ChunkTicks {
    /// What the chunk came with, in order, as long as it does not tick: most chunks that players see are too
    /// far away for that.
    waiting: Option<Box<Waiting>>,
    live: Option<Box<Live>>,
}

#[derive(Default)]
struct Live {
    /// None of them is empty.
    rows: Rows,
    /// `WAITS` and `RUNS`.
    keys: FxHashMap<u64, u8>,
}

impl ChunkTicks {
    /// Those that are not `waiting`.
    fn iter(&self, chunk: ChunkPos) -> impl Iterator<Item = Scheduled> {
        self.live.iter().flat_map(|l| &l.rows.0).flat_map(move |&((trigger, priority), ref row)| {
            row.iter().map(move |&(sub, key)| {
                let (pos, ty) = unkey(chunk, key);
                Scheduled { trigger, priority, sub, pos, ty }
            })
        })
    }
    fn len(&self) -> usize {
        self.waiting.as_ref().map_or(0, |w| w.len as usize) + self.live.iter().flat_map(|l| &l.rows.0).map(|r| r.1.len()).sum::<usize>()
    }
    /// How many were collected and have not run yet.
    fn running(&self) -> usize {
        self.live.iter().flat_map(|l| l.keys.values()).filter(|&v| v & RUNS != 0).count()
    }
    /// Whether one of those it came with is `waiting` there.
    fn asleep(&self, pos: [i32; 3], ty: TickType) -> bool {
        self.waiting.as_ref().is_some_and(|w| w.iter().any(|t| t.pos == pos && t.ty == ty))
    }
    /// The chunk ticks, at `now`: it did so since the end of the tick before at least.
    #[inline]
    fn wake(&mut self, now: u64) -> &mut Live {
        let live = self.live.get_or_insert_default();
        if let Some(w) = self.waiting.take() {
            for t in w.awake(now.saturating_sub(1)) {
                *live.keys.entry(key(t.pos, t.ty)).or_default() |= WAITS;
                live.put(&t, &mut Vec::new());
            }
        }
        live
    }
}

impl Live {
    /// Into its row. (Its key says already that it waits.)
    #[inline]
    fn put(&mut self, t: &Scheduled, spare: &mut Vec<Row>) {
        let row = self.rows.of((t.trigger, t.priority), || spare.pop().unwrap_or_default());
        let entry = (t.sub, key(t.pos, t.ty));
        if row.back().is_none_or(|b| b.0 < t.sub) {
            row.push_back(entry);
        } else {
            // (One that is put back.)
            row.insert(row.partition_point(|e| e.0 < t.sub), entry);
        }
    }
    /// New land comes with hundreds of ticks, and most of it never has one again. (Where a few come
    /// and go all the time, as with redstone, the room for them stays.)
    fn make_room(&mut self) {
        if self.keys.is_empty() && self.keys.capacity() > FEW {
            self.keys = FxHashMap::default();
        }
    }
    /// The tick with this key has run, or will not.
    fn ran(&mut self, key: u64) -> bool {
        let std::collections::hash_map::Entry::Occupied(mut e) = self.keys.entry(key) else { return false };
        if *e.get() & RUNS == 0 {
            return false;
        }
        if *e.get() == RUNS {
            e.remove();
            self.make_room();
        } else {
            *e.get_mut() = WAITS;
        }
        true
    }
}

/// One kind of scheduled tick (blocks or fluids) over all loaded chunks.
#[derive(Default)]
pub struct LevelTicks {
    chunks: FxHashMap<ChunkPos, ChunkTicks>,
    /// The next trigger tick of each chunk with pending ticks, 0 where some wait for the chunk to tick.
    next: FxHashMap<ChunkPos, u64>,
    /// How many were collected this tick and have not run yet.
    to_run: usize,
    spare: Vec<Row>,
    /// Every type that has ever been scheduled here.
    types: FxHashSet<TickType>,
}

impl LevelTicks {
    /// What a chunk came with, in the order it was saved in: their trigger ticks count from `ASLEEP`.
    fn add_chunk(&mut self, pos: ChunkPos, ticks: Vec<Scheduled>) {
        self.types.extend(ticks.iter().map(|t| t.ty));
        let c = self.chunks.entry(pos).or_default();
        let mut seen: FxHashSet<u64> = c.live.iter().flat_map(|l| &l.keys).filter(|k| k.1 & WAITS != 0).map(|k| *k.0).collect();
        // (Vanilla leaves out those of other chunks too.)
        let own = |t: &Scheduled| ChunkPos::of_block(t.pos[0], t.pos[2]) == pos;
        let was: Vec<Scheduled> = c.waiting.take().iter().flat_map(|w| w.iter()).collect();
        let mut all: Vec<Scheduled> = was.into_iter().chain(ticks).filter(|t| own(t) && seen.insert(key(t.pos, t.ty))).collect();
        all.iter_mut().zip(0..).for_each(|(t, sub)| t.sub = sub);
        all.sort_unstable();
        c.waiting = Waiting::new(pos, &all).map(Box::new);
        if c.waiting.is_some() {
            self.next.insert(pos, 0);
        }
    }

    /// Take the chunks out for which `to` names somebody else.
    fn take_chunks(&mut self, to: &impl Fn(ChunkPos) -> Option<usize>, out: &mut BTreeMap<usize, Ticks>, kind: Kind) {
        let gone: Vec<(ChunkPos, usize)> = self.chunks.keys().filter_map(|&p| Some((p, to(p)?))).collect();
        for (p, to) in gone {
            let into = out.entry(to).or_default().level(kind);
            if into.chunks.is_empty() {
                into.types.clone_from(&self.types);
            }
            let c = self.chunks.remove(&p).expect("it is there");
            let run = c.running();
            self.to_run -= run;
            into.to_run += run;
            into.chunks.insert(p, c);
            if let Some(next) = self.next.remove(&p) {
                into.next.insert(p, next);
            }
        }
    }

    fn put_chunks(&mut self, from: LevelTicks) {
        self.types.extend(from.types);
        self.chunks.extend(from.chunks);
        self.next.extend(from.next);
        self.to_run += from.to_run;
    }

    fn remove_chunk(&mut self, pos: ChunkPos) {
        self.next.remove(&pos);
        slim(&mut self.next);
        if let Some(c) = self.chunks.remove(&pos) {
            slim(&mut self.chunks);
            self.to_run -= c.running();
        }
    }

    /// Schedule unless the same position already has a tick of this type. Returns false when
    /// the chunk is not loaded.
    fn schedule(&mut self, t: Scheduled) -> bool {
        let cp = ChunkPos::of_block(t.pos[0], t.pos[2]);
        let Some(c) = self.chunks.get_mut(&cp) else { return false };
        if c.asleep(t.pos, t.ty) {
            return true;
        }
        let asleep = c.waiting.is_some();
        let live = c.live.get_or_insert_default();
        self.types.insert(t.ty);
        let now = live.keys.entry(key(t.pos, t.ty)).or_default();
        if *now & WAITS == 0 {
            *now |= WAITS;
            if !asleep && live.rows.first().is_none_or(|n| t.trigger < n) {
                self.next.insert(cp, t.trigger);
            }
            live.put(&t, &mut self.spare);
        }
        true
    }

    fn state(&self, pos: [i32; 3], ty: TickType) -> u8 {
        self.chunks.get(&ChunkPos::of_block(pos[0], pos[2])).and_then(|c| c.live.as_ref()?.keys.get(&key(pos, ty)).copied()).unwrap_or(0)
    }

    pub fn has(&self, pos: [i32; 3], ty: TickType) -> bool {
        self.state(pos, ty) & WAITS != 0 || self.chunks.get(&ChunkPos::of_block(pos[0], pos[2])).is_some_and(|c| c.asleep(pos, ty))
    }

    /// Whether one was collected and has not run yet.
    fn runs(&self, pos: [i32; 3], ty: TickType) -> bool {
        self.to_run > 0 && self.state(pos, ty) & RUNS != 0
    }

    fn running(&mut self, pos: [i32; 3], ty: TickType) {
        if let Some(live) = self.chunks.get_mut(&ChunkPos::of_block(pos[0], pos[2])).and_then(|c| c.live.as_mut())
            && live.ran(key(pos, ty))
        {
            self.to_run -= 1;
        }
    }

    fn end_tick(&mut self) {
        if self.to_run == 0 {
            return;
        }
        for live in self.chunks.values_mut().filter_map(|c| c.live.as_mut()) {
            live.keys.retain(|_, v| {
                *v &= WAITS;
                *v != 0
            });
        }
        self.to_run = 0;
    }

    /// The chunks that may have a tick due at `now`, of those that are `near`. (Far from all players
    /// there may be thousands that wait for one to come.)
    fn due_chunks(&self, now: u64, near: &dyn Fn(ChunkPos) -> bool) -> Vec<ChunkPos> {
        self.next.iter().filter(|&(&cp, &next)| next <= now && near(cp)).map(|(&cp, _)| cp).collect()
    }

    /// A chunk ticks at `now`: what it came with counts down from here on.
    fn start(&mut self, cp: ChunkPos, now: u64) {
        if let Some(c) = self.chunks.get_mut(&cp).filter(|c| c.waiting.is_some())
            && let Some(first) = c.wake(now).rows.first()
        {
            self.next.insert(cp, first);
        }
    }

    /// Collect the ticks due at `now` in chunks that `ticking` accepts, in vanilla's run order: it
    /// goes on with the chunk whose first tick has the lowest (priority, number), whatever comes
    /// behind that one. So a tick with a lower one than its chunk's before it runs right after that:
    /// it has the same rank. Then all that is left to do is to sort them by rank.
    fn collect(&mut self, now: u64, max: usize, ticking: &mut dyn FnMut(ChunkPos) -> bool) -> Vec<Scheduled> {
        let mut due: Vec<(u64, Scheduled)> = Vec::new();
        let LevelTicks { chunks, next, to_run, spare, .. } = self;
        next.retain(|&cp, next| {
            if *next > now || !ticking(cp) {
                return true;
            }
            let Some(c) = chunks.get_mut(&cp) else { return false };
            let live = c.wake(now);
            let mut rank = 0;
            while let Some(((trigger, priority), mut row)) = live.rows.take_due(now) {
                due.reserve(row.len());
                for (sub, k) in row.drain(..) {
                    let (pos, ty) = unkey(cp, k);
                    rank = rank.max(((priority as i64 + 128) as u64) << 56 | sub);
                    due.push((rank, Scheduled { trigger, priority, sub, pos, ty }));
                    live.keys.insert(k, RUNS);
                }
                if spare.len() < SPARE {
                    spare.push(row);
                }
            }
            match live.rows.first() {
                Some(t) => *next = t,
                None => return false,
            }
            true
        });
        *to_run += due.len();
        // (Two chunks have the same number if they were in different areas when it was given: then
        // the place decides.)
        due.sort_by_key(|(rank, t)| (*rank, t.pos[0] >> 4, t.pos[2] >> 4));
        // What is too much waits on. (From the last to the first, as each goes to the front.)
        for (_, t) in due.drain(max.min(due.len())..).rev() {
            let cp = ChunkPos::of_block(t.pos[0], t.pos[2]);
            let live = chunks.get_mut(&cp).expect("it was there just now").wake(now);
            live.keys.insert(key(t.pos, t.ty), WAITS);
            live.put(&t, spare);
            next.insert(cp, t.trigger);
            *to_run -= 1;
        }
        due.into_iter().map(|t| t.1).collect()
    }

    /// The pending ticks of a chunk inside a box, both corners included, in no order. (Those that wait for the chunk
    /// to tick are left out, as in vanilla.)
    pub fn inside(&self, cp: ChunkPos, min: [i32; 3], max: [i32; 3]) -> Vec<Scheduled> {
        self.chunks.get(&cp).map_or_else(Vec::new, |c| c.iter(cp).filter(|t| (0..3).all(|i| t.pos[i] >= min[i] && t.pos[i] <= max[i])).collect())
    }

    pub fn count(&self) -> usize {
        self.chunks.values().map(|c| c.len()).sum()
    }

    /// Drop the pending ticks inside a box, both corners included (vanilla `clearArea`: those that wait for the
    /// chunk to tick stay).
    pub fn clear_area(&mut self, min: [i32; 3], max: [i32; 3]) {
        for cz in min[2] >> 4..=max[2] >> 4 {
            for cx in min[0] >> 4..=max[0] >> 4 {
                let cp = ChunkPos { x: cx, z: cz };
                let Some((live, asleep)) = self.chunks.get_mut(&cp).and_then(|c| Some((c.live.as_mut()?, c.waiting.is_some()))) else { continue };
                let inside = |k: u64| {
                    let (p, _) = unkey(cp, k);
                    (0..3).all(|i| p[i] >= min[i] && p[i] <= max[i])
                };
                live.rows.0.retain_mut(|(_, row)| {
                    row.retain(|e| !inside(e.1));
                    !row.is_empty()
                });
                live.keys.retain(|&k, v| {
                    self.to_run -= (inside(k) && *v & RUNS != 0) as usize;
                    !inside(k)
                });
                match live.rows.first() {
                    _ if asleep => {}
                    Some(t) => {
                        self.next.insert(cp, t);
                    }
                    None => {
                        self.next.remove(&cp);
                    }
                }
            }
        }
    }
}

/// The scheduled ticks a chunk was made with, block ticks and fluid ticks: they are due as soon
/// as the chunk ticks. (Written as they are saved they weighed more than the chunk itself.)
#[derive(Clone, Debug, PartialEq)]
pub struct Fresh([Box<[(u32, TickType)]>; 2]);

impl Fresh {
    /// `lists`: places (layer << 8 | z << 4 | x) and states in the order they were scheduled.
    /// `ty`: what of a state ticks. A place has one tick of a type.
    pub fn new(lists: [&[(u32, u16, i32)]; 2], ty: [&dyn Fn(u16) -> TickType; 2]) -> Fresh {
        Fresh(std::array::from_fn(|k| {
            let mut seen = FxHashSet::default();
            lists[k].iter().map(|&(i, s, _)| (i, ty[k](s))).filter(|t| seen.insert(*t)).collect()
        }))
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|l| l.is_empty())
    }

    /// The ticks of one kind.
    fn ticks(&self, k: Kind, chunk: ChunkPos, dim: Dim, trigger: u64) -> Vec<Scheduled> {
        let at = |i: u32| [chunk.x * 16 + (i & 15) as i32, dim.min_y() + (i >> 8) as i32, chunk.z * 16 + (i >> 4 & 15) as i32];
        self.0[k as usize].iter().zip(0..).map(|(&(i, ty), sub)| Scheduled { trigger, priority: 0, sub, pos: at(i), ty }).collect()
    }

    /// Written into `c` as they are saved.
    pub fn save(&self, cx: i32, cz: i32, dim: Dim, c: &mut Compound) {
        for (k, key) in [Kind::Block, Kind::Fluid].into_iter().zip(SAVED) {
            let list = self.ticks(k, ChunkPos { x: cx, z: cz }, dim, 0);
            if !list.is_empty() {
                c.insert(key, Tag::List(10, list.iter().map(|t| saved(k, t, 0)).collect()));
            }
        }
    }
}

/// A tick in vanilla's saved form.
fn saved(k: Kind, t: &Scheduled, now: u64) -> Tag {
    let mut e = Compound::new();
    e.insert("i", Tag::String(crate::data::start_files::full(type_name(k, t.ty))));
    e.insert("x", Tag::Int(t.pos[0]));
    e.insert("y", Tag::Int(t.pos[1]));
    e.insert("z", Tag::Int(t.pos[2]));
    e.insert("t", Tag::Int((t.trigger as i64 - now as i64) as i32));
    e.insert("p", Tag::Int(t.priority as i32));
    Tag::Compound(e)
}

/// Block and fluid ticks plus the shared sub-tick counter (vanilla `nextSubTickCount`).
pub struct Ticks {
    pub blocks: LevelTicks,
    pub fluids: LevelTicks,
    sub: u64,
    /// Where something was scheduled, or changed that is no block, since this was last emptied, while somebody wants to know.
    pub told: Option<Vec<[i32; 3]>>,
}

/// Which queue: blocks or fluids.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Block,
    Fluid,
}

impl Default for Ticks {
    fn default() -> Ticks {
        Ticks { blocks: Default::default(), fluids: Default::default(), sub: FIRST, told: None }
    }
}

impl Ticks {
    fn level(&mut self, k: Kind) -> &mut LevelTicks {
        match k {
            Kind::Block => &mut self.blocks,
            Kind::Fluid => &mut self.fluids,
        }
    }

    /// The number the next one gets.
    pub fn next_sub(&self) -> u64 {
        self.sub
    }

    pub fn start_from(&mut self, sub: u64) {
        self.sub = sub;
    }

    /// Take the chunks out for which `to` names somebody else, for each of those.
    pub fn take_chunks(&mut self, to: &impl Fn(ChunkPos) -> Option<usize>) -> BTreeMap<usize, Ticks> {
        let mut out = Default::default();
        self.blocks.take_chunks(to, &mut out, Kind::Block);
        self.fluids.take_chunks(to, &mut out, Kind::Fluid);
        out
    }

    pub fn put_chunks(&mut self, from: Ticks) {
        self.blocks.put_chunks(from.blocks);
        self.fluids.put_chunks(from.fluids);
    }

    pub fn schedule(&mut self, k: Kind, pos: [i32; 3], ty: TickType, trigger: u64, priority: i8) -> bool {
        let sub = self.sub;
        self.sub += 1;
        if let Some(told) = &mut self.told {
            told.push(pos);
        }
        self.level(k).schedule(Scheduled { trigger, priority, sub, pos, ty })
    }

    /// A copy of a tick, number and all.
    pub fn schedule_copy(&mut self, k: Kind, t: Scheduled) -> bool {
        if let Some(told) = &mut self.told {
            told.push(t.pos);
        }
        self.level(k).schedule(t)
    }

    pub fn has(&self, k: Kind, pos: [i32; 3], ty: TickType) -> bool {
        match k {
            Kind::Block => self.blocks.has(pos, ty),
            Kind::Fluid => self.fluids.has(pos, ty),
        }
    }

    /// Collected for this tick and not run yet (vanilla `willTickThisTick`).
    pub fn will_tick_this_tick(&self, k: Kind, pos: [i32; 3], ty: TickType) -> bool {
        match k {
            Kind::Block => self.blocks.runs(pos, ty),
            Kind::Fluid => self.fluids.runs(pos, ty),
        }
    }

    /// A collected tick is about to run (it no longer counts for `will_tick_this_tick`).
    pub fn running(&mut self, k: Kind, t: &Scheduled) {
        self.level(k).running(t.pos, t.ty);
    }

    /// The chunks `near` that may have ticks due at `now`. Work out which of them tick (that reads the world's
    /// chunk locks) before `collect`, with the ticks lock released: World::insert takes a chunk
    /// lock and then the ticks lock, so asking the world inside `collect` can deadlock.
    pub fn due_chunks(&self, k: Kind, now: u64, near: &dyn Fn(ChunkPos) -> bool) -> Vec<ChunkPos> {
        match k {
            Kind::Block => self.blocks.due_chunks(now, near),
            Kind::Fluid => self.fluids.due_chunks(now, near),
        }
    }

    /// `ServerLevel.startTickingChunk`, for a chunk that may not have been one that `ticking` accepts in `collect`.
    pub fn start(&mut self, k: Kind, cp: ChunkPos, now: u64) {
        self.level(k).start(cp, now);
    }

    pub fn collect(&mut self, k: Kind, now: u64, max: usize, ticking: &mut dyn FnMut(ChunkPos) -> bool) -> Vec<Scheduled> {
        self.level(k).collect(now, max, ticking)
    }

    /// Whether a tick of one of these kinds of blocks is due (or will be once its chunk ticks).
    pub fn block_due(&self, now: u64, kind: impl Fn(u16) -> bool) -> bool {
        // (Far from all players there may be thousands of chunks with something due.)
        self.blocks.types.iter().any(|&t| kind(t)) && self.blocks.due_chunks(now, &|_| true).iter().filter_map(|&cp| Some((cp, self.blocks.chunks.get(&cp)?))).any(|(cp, c)| {
            let first = c.waiting.iter().flat_map(|w| w.awake(now.saturating_sub(1)));
            first.chain(c.iter(cp)).any(|t| t.trigger <= now && kind(t.ty))
        })
    }

    pub fn end_tick(&mut self) {
        self.blocks.end_tick();
        self.fluids.end_tick();
    }

    /// A chunk loaded, with its saved ticks.
    pub fn load_chunk(&mut self, pos: ChunkPos, saved: &Compound) {
        for (k, key) in [Kind::Block, Kind::Fluid].into_iter().zip(SAVED) {
            let mut list = Vec::new();
            for t in saved.list(key).unwrap_or(&[]) {
                let Some(t) = t.as_compound() else { continue };
                let Some(ty) = t.str("i").and_then(|n| type_id(k, n)) else { continue };
                let (Some(x), Some(y), Some(z)) = (t.int("x"), t.int("y"), t.int("z")) else { continue };
                let delay = t.int("t").unwrap_or(0) as i32;
                let priority = t.int("p").unwrap_or(0).clamp(-3, 3) as i8;
                list.push(Scheduled { trigger: ASLEEP.wrapping_add_signed(delay as i64), priority, sub: 0, pos: [x as i32, y as i32, z as i32], ty });
            }
            self.level(k).add_chunk(pos, list);
        }
    }

    /// The ticks a new chunk was made with.
    pub fn add_fresh(&mut self, pos: ChunkPos, fresh: &Fresh, dim: Dim) {
        for k in [Kind::Block, Kind::Fluid] {
            self.level(k).add_chunk(pos, fresh.ticks(k, pos, dim, ASLEEP));
        }
    }

    /// Those that are `inside`, for a chunk that is there already.
    pub fn add_some_fresh(&mut self, pos: ChunkPos, fresh: &Fresh, dim: Dim, now: u64, inside: impl Fn([i32; 3]) -> bool) {
        for k in [Kind::Block, Kind::Fluid] {
            for t in fresh.ticks(k, pos, dim, now).into_iter().filter(|t| inside(t.pos)) {
                self.schedule(k, t.pos, t.ty, t.trigger, t.priority);
            }
        }
    }

    /// A chunk unloaded.
    pub fn unload_chunk(&mut self, pos: ChunkPos) {
        self.blocks.remove_chunk(pos);
        self.fluids.remove_chunk(pos);
    }

    /// The chunk's pending ticks in vanilla's saved form, as entries of the chunk.
    pub fn write_chunk(&self, pos: ChunkPos, out: &mut Vec<u8>, now: u64) {
        for (k, key, level) in [(Kind::Block, SAVED[0], &self.blocks), (Kind::Fluid, SAVED[1], &self.fluids)] {
            let ticks = level.chunks.get(&pos);
            written::tick_list(out, key, ticks.map_or(0, |c| c.len()));
            let asleep = ticks.iter().flat_map(|c| &c.waiting).flat_map(|w| w.iter()).map(|t| (t, ASLEEP));
            for (t, from) in asleep.chain(ticks.iter().flat_map(|c| c.iter(pos)).map(|t| (t, now))) {
                let [x, y, z] = t.pos;
                let due = (t.trigger as i64 - from as i64) as i32;
                written::one_tick(out, type_name(k, t.ty), [("x", x), ("y", y), ("z", z), ("t", due), ("p", t.priority as i32)]);
            }
        }
    }

    /// The same as tags, into a chunk.
    #[cfg(test)]
    pub fn save_chunk(&self, pos: ChunkPos, c: &mut Compound, now: u64) {
        let mut out = vec![10, 0, 0];
        self.write_chunk(pos, &mut out, now);
        out.push(0);
        crate::nbt::read_root(&out).unwrap().0.into_iter().for_each(|(k, v)| drop(c.insert(k, v)));
    }
}

fn type_id(k: Kind, name: &str) -> Option<TickType> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    match k {
        Kind::Block => crate::data::blocks::registry().block(name).map(|b| crate::data::blocks::registry().block_index(b.default)),
        Kind::Fluid => match name {
            "water" | "flowing_water" => Some(crate::data::behavior::WATER as u16),
            "lava" | "flowing_lava" => Some(crate::data::behavior::LAVA as u16),
            _ => crate::game::fluid::kind_of(name).map(u16::from),
        },
    }
}

fn type_name(k: Kind, ty: TickType) -> &'static str {
    match k {
        Kind::Block => crate::data::blocks::registry().blocks[ty as usize].name,
        Kind::Fluid => crate::game::fluid::id_of(ty as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_order_and_uniqueness() {
        let mut t = Ticks::default();
        let a = ChunkPos { x: 0, z: 0 };
        let b = ChunkPos { x: 1, z: 0 };
        t.load_chunk(a, &Compound::new());
        t.load_chunk(b, &Compound::new());
        assert!(t.schedule(Kind::Block, [1, 0, 1], 5, 2, 0));
        assert!(t.schedule(Kind::Block, [17, 0, 1], 5, 2, -1));
        assert!(t.schedule(Kind::Block, [2, 0, 1], 5, 2, 0));
        // Same position and type: ignored.
        assert!(t.schedule(Kind::Block, [1, 0, 1], 5, 1, -3));
        assert!(t.schedule(Kind::Block, [3, 0, 1], 5, 3, 0));
        // Not loaded: dropped.
        assert!(!t.schedule(Kind::Block, [100, 0, 1], 5, 1, 0));
        assert!(t.collect(Kind::Block, 1, 100, &mut |_| true).is_empty());
        let got: Vec<[i32; 3]> = t.collect(Kind::Block, 2, 100, &mut |_| true).iter().map(|s| s.pos).collect();
        assert_eq!(got, vec![[17, 0, 1], [1, 0, 1], [2, 0, 1]]);
        assert!(t.will_tick_this_tick(Kind::Block, [2, 0, 1], 5));
        t.end_tick();
        // Saved and loaded again with the remaining delay.
        let mut c = Compound::new();
        t.save_chunk(a, &mut c, 2);
        t.unload_chunk(a);
        assert!(!t.has(Kind::Block, [3, 0, 1], 5));
        t.load_chunk(a, &c);
        assert!(t.has(Kind::Block, [3, 0, 1], 5));
        assert_eq!(t.collect(Kind::Block, 10, 100, &mut |_| true).len(), 1);
    }

    /// The delays of what a chunk came with stand still until it ticks (vanilla `ServerLevel.startTickingChunk`), and
    /// then those go before all others of the same tick.
    #[test]
    fn delays_count_from_when_the_chunk_ticks() {
        let (mut t, a) = (Ticks::default(), ChunkPos { x: 0, z: 0 });
        t.load_chunk(a, &Compound::new());
        for (x, at) in [(1, 105), (2, 103), (3, 90)] {
            t.schedule(Kind::Block, [x, 0, 1], 5, at, 0);
        }
        let saved = |t: &Ticks, now: u64| {
            let mut c = Compound::new();
            t.save_chunk(a, &mut c, now);
            c.list(SAVED[0]).unwrap().iter().map(|t| t.as_compound().unwrap()).map(|t| (t.int("x").unwrap(), t.int("t").unwrap())).collect::<Vec<_>>()
        };
        let mut c = Compound::new();
        t.save_chunk(a, &mut c, 100);
        t.unload_chunk(a);
        t.load_chunk(a, &c);
        let some = |t: &mut Ticks, now: u64, ticks: bool| t.collect(Kind::Block, now, 100, &mut |_| ticks).iter().map(|s| s.pos[0]).collect::<Vec<_>>();
        assert!(some(&mut t, 150, false).is_empty());
        assert_eq!(t.due_chunks(Kind::Block, 150, &|_| true), [a]);
        // What is scheduled meanwhile has its time as ever, and nothing is scheduled twice.
        t.schedule(Kind::Block, [4, 0, 1], 5, 203, 0);
        t.schedule(Kind::Block, [2, 0, 1], 5, 151, 0);
        assert_eq!(saved(&t, 160), [(3, -10), (2, 3), (1, 5), (4, 43)]);
        // (Vanilla only clears and copies what does not wait for the chunk.)
        t.blocks.clear_area([0, 0, 0], [2, 9, 9]);
        assert_eq!(t.blocks.inside(a, [0; 3], [9; 3]).len(), 1);
        assert!(!t.block_due(199, |ty| ty == 6) && t.block_due(199, |ty| ty == 5));
        // (The chunk ticks, and its entities are not there yet.)
        t.start(Kind::Block, a, 200);
        assert!(some(&mut t, 200, false).is_empty());
        t.start(Kind::Block, a, 201);
        assert_eq!(some(&mut t, 201, true), [3]);
        t.end_tick();
        assert_eq!(saved(&t, 201), [(2, 1), (4, 2), (1, 3)]);
        assert_eq!(some(&mut t, 202, true), [2]);
        assert_eq!(some(&mut t, 203, true), [4]);
        t.end_tick();
        assert_eq!(some(&mut t, 204, true), [1]);
    }

    /// Ticks that wait in little room come out as they went in, also those that do not fit.
    #[test]
    fn waiting_ticks_come_out_the_same() {
        let mut rng = fastrand::Rng::with_seed(5);
        for i in 0..200 {
            let cp = ChunkPos { x: rng.i32(-1_875_000..1_875_000), z: rng.i32(-9..9) };
            let (mut t, mut seen) = (Ticks::default(), FxHashSet::default());
            let mut want: Vec<Scheduled> = Vec::new();
            for _ in 0..rng.usize(2..300) {
                let pos = [cp.x * 16 + rng.i32(0..16), rng.i32(-64..320), cp.z * 16 + rng.i32(0..16)];
                let (trigger, priority, ty) = (ASLEEP - 100 + rng.u64(..500), rng.i8(-3..4), rng.u16(..900));
                if seen.insert((pos, ty)) {
                    want.push(Scheduled { trigger, priority, sub: want.len() as u64, pos, ty });
                }
            }
            if i % 4 == 0 {
                // One too late or too high.
                match i % 8 {
                    0 => want[0].trigger += 1 << 33,
                    _ => want[0].pos[1] = 40_000,
                }
            }
            t.blocks.add_chunk(cp, want.clone());
            want.sort_unstable();
            let w = t.blocks.chunks[&cp].waiting.as_ref().unwrap();
            assert_eq!(w.odd.is_empty(), i % 4 != 0, "round {i}");
            assert_eq!(w.iter().collect::<Vec<_>>(), want);
            assert!(want.iter().all(|w| t.blocks.has(w.pos, w.ty)) && t.blocks.count() == want.len());
            let from = rng.u64(1 << 20..1 << 40);
            t.blocks.chunks.get_mut(&cp).unwrap().wake(from + 1);
            want.iter_mut().for_each(|t| (t.trigger, t.sub) = (t.trigger + from - ASLEEP, FIRST - seen.len() as u64 + t.sub));
            assert_eq!(t.blocks.chunks[&cp].iter(cp).collect::<Vec<_>>(), want);
        }
    }

    /// As new land has them: water that will run and leaves, all in the order they were placed in.
    #[test]
    fn waiting_ticks_are_small() {
        let mut rng = fastrand::Rng::with_seed(8);
        let of = |i: u64, rng: &mut fastrand::Rng| Scheduled { trigger: 50, priority: 0, sub: i, pos: [rng.i32(0..16), 60 + (i / 40) as i32 + rng.i32(-9..9), rng.i32(16..32)], ty: 7 + (i / 100) as u16 };
        let all: Vec<Scheduled> = (0..400).map(|i| of(i, &mut rng)).collect();
        let w = Waiting::new(ChunkPos { x: 0, z: 1 }, &all).unwrap();
        assert!(w.iter().eq(all) && w.len == 400);
        assert!(w.ticks.len() < 400 * 3 + 20, "{}", w.ticks.len());
    }

    /// Ticks are collected in the order in which vanilla takes them from the chunks' queues
    /// (`LevelTicks.drainContainers`), also late ones and when there are too many.
    #[test]
    fn collected_as_vanilla_drains_its_queues() {
        type Queues = BTreeMap<(i32, i32), std::collections::BTreeSet<Scheduled>>;
        /// One queue after another: the one whose first tick is ahead, as long as it is.
        fn drain(queues: &mut Queues, now: u64, max: usize, ticking: &dyn Fn(ChunkPos) -> bool) -> Vec<Scheduled> {
            let mut out = Vec::new();
            while out.len() < max {
                let heads = queues.iter().filter(|(c, _)| ticking(ChunkPos { x: c.0, z: c.1 })).filter_map(|(c, q)| Some((*c, *q.first()?)));
                let Some((c, _)) = heads.filter(|h| h.1.trigger <= now).min_by_key(|h| (h.1.priority, h.1.sub)) else { break };
                out.push(queues.get_mut(&c).unwrap().pop_first().unwrap());
            }
            out
        }
        let mut rng = fastrand::Rng::with_seed(11);
        for round in 0..60 {
            let (mut t, mut queues) = (Ticks::default(), Queues::new());
            let mut asleep: BTreeMap<(i32, i32), Vec<Scheduled>> = BTreeMap::new();
            for (x, z) in [(0, 0), (-1, 0), (3, -7), (3, 8)] {
                t.load_chunk(ChunkPos { x, z }, &Compound::new());
                queues.insert((x, z), std::collections::BTreeSet::new());
            }
            for now in 1..60u64 {
                for _ in 0..rng.usize(0..80) {
                    let (&(x, z), q) = queues.iter_mut().nth(rng.usize(0..4)).unwrap();
                    let (pos, ty) = ([x * 16 + rng.i32(0..16), rng.i32(-2..2), z * 16 + rng.i32(0..4)], rng.u16(0..3));
                    let (trigger, priority) = (now + rng.u64(0..6), rng.i8(-3..4));
                    let there = q.iter().chain(asleep.get(&(x, z)).into_iter().flatten()).any(|s| s.pos == pos && s.ty == ty);
                    assert_eq!(t.has(Kind::Block, pos, ty), there);
                    if !there {
                        q.insert(Scheduled { trigger, priority, sub: t.sub, pos, ty });
                    }
                    assert!(t.schedule(Kind::Block, pos, ty, trigger, priority));
                }
                if rng.u8(0..20) == 0 {
                    // Gone and back again.
                    let (&(x, z), q) = queues.iter_mut().nth(rng.usize(0..4)).unwrap();
                    let mut c = Compound::new();
                    t.save_chunk(ChunkPos { x, z }, &mut c, now);
                    t.unload_chunk(ChunkPos { x, z });
                    t.load_chunk(ChunkPos { x, z }, &c);
                    let list = asleep.entry((x, z)).or_default();
                    list.extend(std::mem::take(q).into_iter().map(|t| Scheduled { trigger: t.trigger + ASLEEP - now, ..t }));
                    list.iter_mut().zip(0..).for_each(|(t, sub)| t.sub = sub);
                    list.sort_unstable();
                }
                if rng.u8(0..20) == 0 {
                    let (min, max) = ([-9, -1, -100], [5, 1, 100]);
                    t.blocks.clear_area(min, max);
                    queues.values_mut().for_each(|q| q.retain(|t| (0..3).any(|i| t.pos[i] < min[i] || t.pos[i] > max[i])));
                }
                // (A chunk that does not tick for a while has late ones.)
                let (still, max) = (rng.i32(-1..6), if round % 3 == 0 { rng.usize(1..30) } else { 1000 });
                let ticking = |c: ChunkPos| c.x != still;
                for (&(x, z), q) in queues.iter_mut().filter(|(c, _)| c.0 != still) {
                    let list = asleep.remove(&(x, z)).unwrap_or_default();
                    let first = FIRST - list.len() as u64;
                    q.extend(list.into_iter().map(|t| Scheduled { trigger: t.trigger + now - 1 - ASLEEP, sub: first + t.sub, ..t }));
                }
                let got = t.collect(Kind::Block, now, max, &mut |c| ticking(c));
                assert_eq!(got, drain(&mut queues, now, max, &ticking), "round {round}, tick {now}");
                for (i, s) in got.iter().enumerate() {
                    assert!(got[i..].iter().all(|s| t.will_tick_this_tick(Kind::Block, s.pos, s.ty)));
                    t.running(Kind::Block, s);
                    assert!(!t.will_tick_this_tick(Kind::Block, s.pos, s.ty));
                    if rng.u8(0..50) == 0 {
                        break;
                    }
                }
                t.end_tick();
                assert!(got.iter().all(|s| !t.will_tick_this_tick(Kind::Block, s.pos, s.ty)));
                assert_eq!(t.blocks.count(), queues.values().map(|q| q.len()).chain(asleep.values().map(|l| l.len())).sum::<usize>());
            }
        }
    }

    /// What new land is to do is the same whether it comes from the generator or, saved in
    /// between, from the files.
    #[test]
    fn new_lands_ticks_are_the_saved_ones() {
        let r = crate::data::blocks::registry();
        let block = |s: u16| r.block_index(s);
        let water = |_: u16| crate::data::behavior::WATER as TickType;
        let mut rng = fastrand::Rng::with_seed(6);
        let mut some = |n: usize| -> Vec<(u32, u16, i32)> { (0..n).map(|_| (rng.u32(..24 << 8), rng.u16(1..2000), 0)).collect() };
        let (blocks, fluids) = (some(300), [some(400), some(0)].concat());
        let twice = [&blocks[..], &blocks[..50]].concat();
        let fresh = Fresh::new([&twice, &fluids], [&block, &water]);
        for (cp, dim) in [(ChunkPos { x: -3, z: 7 }, Dim::Overworld), (ChunkPos { x: 5, z: -1 }, Dim::Nether)] {
            let (mut a, mut b, mut c) = (Ticks::default(), Ticks::default(), Compound::new());
            a.add_fresh(cp, &fresh, dim);
            fresh.save(cp.x, cp.z, dim, &mut c);
            b.load_chunk(cp, &c);
            for k in [Kind::Block, Kind::Fluid] {
                let [a, b] = [&mut a, &mut b].map(|t| t.collect(k, 70, usize::MAX, &mut |_| true));
                assert!(a.len() > 250 && a == b);
            }
        }
    }

    /// A plugin's liquid flows on after a restart: it is saved by its id.
    #[test]
    fn plugins_liquids_are_saved_by_name() {
        let _content = crate::plugin::content::tests::with_test_blocks();
        let own = crate::game::fluid::kind_of(crate::data::blocks::TEST_BRINE).unwrap() as TickType;
        assert_eq!(type_name(Kind::Fluid, own), crate::data::blocks::TEST_BRINE);
        for kind in [own, crate::data::behavior::WATER as TickType, crate::data::behavior::LAVA as TickType] {
            assert_eq!(type_id(Kind::Fluid, type_name(Kind::Fluid, kind).trim_start_matches("minecraft:")), Some(kind));
        }
        assert_eq!(type_id(Kind::Fluid, "vats:gone"), None);
    }
}
