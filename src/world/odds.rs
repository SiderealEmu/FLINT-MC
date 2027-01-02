//! What a chunk's dice can come to at all.
//!
//! Every tick the game throws dice for every chunk around players: three for each section with
//! blocks that grow, one in 48 for the weather, and one for each kind of mob that may turn up.
//! Vanilla looks for each of them what is at the place they fall on, which is nearly always
//! something that does nothing: a block that does not grow, the inside of a rock. Here each chunk
//! knows how likely that is. One number says whether any of the dice comes upon something, and
//! only then the land is looked at, for a place that is as likely as it would be with all of them.
//!
//! The odds are kept while blocks change: they are whole numbers, to which a change adds or from
//! which it takes away. So are the numbers of such blocks in each layer, by which one of them is
//! found without trying places until one fits: the land around players is far more than what the
//! processor has at hand, and each look at another place of it takes long.

use super::chunk::{Chunk, HM_WORLD_SURFACE, Section, random_ticks};
use super::{LiveChunk, due, min_y};
use crate::data::blocks::{flag, registry};
use crate::game::kind::{self, Kind};
use crate::game::mob::Rng;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// They have to be worked out. (Also what they are after a change that is not followed.)
const UNKNOWN: u64 = u64::MAX;

pub(super) struct Odds {
    /// The speed of random ticks this is for (the upper 17 bits), and how likely it is that none
    /// comes upon anything in a tick (in parts of 2^47).
    quiet: AtomicU64,
    /// How likely a block between the bottom of a random column and the first air above it is not
    /// one of rock (`starts_in_rock`), in parts of 2^48.
    open: AtomicU64,
    /// The sections that have blocks that tick, a bit each. (The last bit is for all from there on,
    /// and may be set though none of them has any.)
    growing: AtomicU64,
    /// The sections that may have a comparator, a bit each in the same way: what containers hold changes all
    /// the time, and hardly any stands beside one that reads it.
    comparing: AtomicU64,
    /// Those that may have crops, which ask for light as soon as something beside them changes (`due`). One
    /// stays marked when its last crop is gone: fields are sown again.
    sown: AtomicU64,
    /// (Locked by who has the chunk to read or to write already.)
    layers: Mutex<Layers>,
}

impl Default for Odds {
    fn default() -> Odds {
        Odds { quiet: AtomicU64::new(UNKNOWN), open: AtomicU64::new(UNKNOWN), growing: AtomicU64::new(UNKNOWN), comparing: AtomicU64::new(UNKNOWN), sown: AtomicU64::new(UNKNOWN), layers: Default::default() }
    }
}

/// How many blocks of each layer there are to come upon.
#[derive(Default)]
struct Layers {
    /// Those a search may begin at, from the lowest layer to the highest that has any, as long as
    /// `Odds::open` is known.
    open: Vec<u16>,
    /// How high the lowest column is. (Exactly: dice are thrown by it, and the same land has to come to the same
    /// places however it came to be.)
    lowest: u16,
    /// Those that tick, of the sections that were asked for.
    ticking: Vec<(u32, [u16; 16])>,
}

/// Which of `many` the one after `skip` others is in.
fn nth(many: &[u16], mut skip: u32) -> Option<usize> {
    many.iter().position(|&n| {
        let here = skip < n as u32;
        skip = skip.wrapping_sub(n as u32);
        here
    })
}

/// The place of the one after `skip` others among 256 bits.
fn nth_bit(bits: &[u64; 4], mut skip: u32) -> Option<i32> {
    for (i, &word) in (0..).zip(bits) {
        let here = word.count_ones();
        if skip < here {
            let last = (0..skip).fold(word, |left, _| left & (left - 1));
            return Some(i * 64 + last.trailing_zeros() as i32);
        }
        skip -= here;
    }
    None
}

/// So many tries for a place in a layer with room at 32 or more of its 256: the whole of it lies
/// in many places of the memory.
const TRIES: i32 = 12;

/// `p` multiplied with itself so many times.
fn to_the(mut p: f64, mut times: i32) -> f64 {
    let mut all = 1.0;
    while times > 0 {
        if times & 1 != 0 {
            all *= p;
        }
        p *= p;
        times >>= 1;
    }
    all
}

const QUIET_BITS: u32 = 47;
const OPEN_BITS: u32 = 48;

/// Vanilla's search for a place for a mob ends where it begins in such a block.
fn starts_in_rock(state: u16) -> bool {
    registry().info(state).has(flag::CONDUCTOR)
}

/// The share of one block in the odds of a column with room for `many` to begin at.
fn share(many: i32) -> u64 {
    (1 << (OPEN_BITS - 8)) / many as u64
}

/// The heights (counted from `world::min_y()`) a search may begin at, but for the lowest, where it
/// ends at once.
fn heights(c: &Chunk, top: u16) -> std::ops::RangeInclusive<i32> {
    c.dim.min_y() - min_y() + 1..=top as i32
}

/// What a column with so many blocks that are not rock at these heights adds to the odds.
fn column(open: i32, heights: std::ops::RangeInclusive<i32>) -> u64 {
    if heights.is_empty() { 0 } else { open as u64 * share(heights.count() as i32 + 1) }
}

/// The odds, and how many such blocks each layer has.
fn count_open(c: &Chunk) -> (u64, Vec<u16>) {
    let tops = c.heightmaps.of(HM_WORLD_SURFACE);
    let highest = tops.iter().copied().max().unwrap_or(0) as i32;
    let lowest = *heights(c, 0).start();
    let mut layers = vec![0u16; highest as usize + 1];
    // For each column (a bit) how many layers have one there: the ones, the twos, the fours...
    let mut sums = [[0u64; 4]; 16];
    let mut take = |y: i32, bits: &[u64; 4]| {
        layers[y as usize] = bits.iter().map(|b| b.count_ones() as u16).sum();
        for (i, &word) in bits.iter().enumerate() {
            let mut more = word;
            for sum in &mut sums {
                (sum[i], more) = (sum[i] ^ more, sum[i] & more);
                if more == 0 {
                    break;
                }
            }
        }
    };
    let ceiling = c.sections.len() as i32 * 16;
    for s in lowest / 16..=highest.min(ceiling - 1) / 16 {
        let rows = lowest.max(s * 16) & 15..(highest + 1).min(s * 16 + 16) - s * 16;
        if let Some(bits) = c.sections[s as usize].blocks.which(|b| !starts_in_rock(b), rows.start as usize..rows.end as usize) {
            rows.for_each(|y| take(s * 16 + y, &bits[y as usize]));
        }
    }
    if highest >= ceiling {
        // (Above the highest section there is air, too.)
        take(highest, &[u64::MAX; 4]);
    }
    // What is above a column's first air does not count.
    let mut above = 0;
    let mut tops_at = vec![0u16; highest as usize + 1];
    tops.iter().for_each(|&top| tops_at[top as usize] += 1);
    for (y, n) in layers.iter_mut().enumerate() {
        if y as i32 >= lowest {
            *n -= above;
        }
        above += tops_at[y];
    }
    let odds = tops.iter().enumerate().map(|(i, &top)| {
        let all = sums.iter().rev().fold(0, |n, sum| n << 1 | (sum[i >> 6] >> (i & 63) & 1) as i32);
        column(all - (highest - (top as i32).max(lowest - 1)), heights(c, top))
    });
    (odds.sum(), layers)
}

/// How high the lowest column is.
fn lowest(c: &Chunk) -> u16 {
    c.heightmaps.of(HM_WORLD_SURFACE).into_iter().min().unwrap_or(0)
}

/// How likely each of the dice of a place comes upon something: the sky's (0), and those of each
/// section from the lowest one up. None: there are no more.
fn chance(c: &Chunk, place: usize) -> Option<f64> {
    match place.checked_sub(1) {
        None => Some(1.0 / 48.0),
        Some(s) => (s < c.sections.len()).then(|| c.sections[s].ticking as f64 / 4096.0),
    }
}

impl LiveChunk {
    /// How likely it is that no random tick, of a `speed`, comes upon anything.
    fn quiet(&self, speed: i32) -> u64 {
        let known = self.odds.quiet.load(Ordering::Acquire);
        if known >> QUIET_BITS == speed as u64 {
            return known & ((1 << QUIET_BITS) - 1);
        }
        let c = self.read();
        let mut left = 1.0;
        for p in (0..).map_while(|place| chance(&c, place)).filter(|p| *p > 0.0) {
            left *= to_the(1.0 - p, speed);
        }
        let quiet = ((left * (1u64 << QUIET_BITS) as f64) as u64).min((1 << QUIET_BITS) - 1);
        // (While it is read nobody writes to it.)
        self.odds.quiet.store((speed as u64) << QUIET_BITS | quiet, Ordering::Release);
        quiet
    }

    /// The sections with blocks that tick (`Odds::growing`). `c`: what is in it.
    fn growing(&self, c: &Chunk) -> u64 {
        let known = self.odds.growing.load(Ordering::Acquire);
        if known != UNKNOWN {
            return known;
        }
        let growing = c.sections.iter().enumerate().filter(|(_, s)| s.ticking > 0).fold(0, |all, (i, _)| all | 1 << i.min(63));
        self.odds.growing.store(growing, Ordering::Release);
        growing
    }

    /// Whether a comparator may stand in a section. This is known without unpacking the chunk (`stow`).
    pub(super) fn may_compare(&self, section: usize) -> bool {
        let mut known = self.odds.comparing.load(Ordering::Acquire);
        if known == UNKNOWN {
            let c = self.read();
            let is = |b| kind::of(b) == Kind::Comparator;
            // (The palette may still name one that is gone.)
            let compares = |s: &Section| s.blocks.may_have(is) && s.blocks.which(is, 0..16).is_some_and(|rows| rows.iter().flatten().any(|&r| r != 0));
            known = c.sections.iter().enumerate().filter(|(_, s)| compares(s)).fold(0, |all, (i, _)| all | 1 << i.min(63));
            self.odds.comparing.store(known, Ordering::Release);
        }
        known >> section.min(63) & 1 != 0
    }

    /// Whether there may be crops in any of these sections. (Bits as in `Odds::growing`.)
    pub(super) fn may_be_sown(&self, sections: u64) -> bool {
        let mut known = self.odds.sown.load(Ordering::Acquire);
        if known == UNKNOWN {
            let c = self.read();
            known = c.sections.iter().enumerate().filter(|(_, s)| s.blocks.may_have(due::needs_light_to_stay)).fold(0, |all, (i, _)| all | 1 << i.min(63));
            self.odds.sown.store(known, Ordering::Release);
        }
        known & sections != 0
    }

    fn open(&self) -> u64 {
        let known = self.odds.open.load(Ordering::Acquire);
        if known != UNKNOWN {
            #[cfg(test)]
            {
                static ASKED: AtomicU64 = AtomicU64::new(0);
                if ASKED.fetch_add(1, Ordering::Relaxed) % 61 == 0 {
                    let c = self.read();
                    let now = self.odds.open.load(Ordering::Acquire);
                    assert!(now == UNKNOWN || now == count_open(&c).0, "a change was not followed");
                }
            }
            return known;
        }
        let c = self.read();
        let mut layers = self.odds.layers.lock();
        let open;
        (open, layers.open) = count_open(&c);
        layers.lowest = lowest(&c);
        self.odds.open.store(open, Ordering::Release);
        open
    }

    /// Where a search for a place for mobs begins (`NaturalSpawner.getRandomPosWithin`; x and z in
    /// the chunk), unless it is one of those that end there: inside of rock, or at the very bottom.
    /// `luck` decides over that, and `dice` over the place. (No dice: nobody wants one.)
    pub fn search_begins(&self, luck: u64, dice: impl FnOnce() -> Option<Rng>) -> Option<([i32; 3], Rng)> {
        self.chunk.look();
        if luck >> (64 - OPEN_BITS) >= self.open() {
            return None;
        }
        let mut dice = dice()?;
        let c = self.read();
        let floor = c.dim.min_y();
        let upto = |x: i32, z: i32| c.top(HM_WORLD_SURFACE, x, z);
        // (Room in a low column is likelier than in a high one, for there is less to choose from.)
        let layers = self.odds.layers.lock();
        let all: i32 = layers.open.iter().map(|&n| n as i32).sum();
        let lowest = (layers.lowest as i32 + min_y() - floor + 1).max(2);
        for _ in 0..16 {
            let Some(layer) = nth(&layers.open, dice.int(all) as u32) else { break };
            let y = layer as i32 + min_y();
            let tries = if layers.open[layer] >= 32 { TRIES } else { 0 };
            let tried = (0..tries).map(|_| dice.int(256)).find(|i| !c.tell(i & 15, y, i >> 4, starts_in_rock) && y <= upto(i & 15, i >> 4));
            let i = match tried {
                Some(i) => i,
                None => {
                    let bits = match c.sections.get(layer / 16) {
                        Some(s) => s.blocks.which(|b| !starts_in_rock(b), layer % 16..layer % 16 + 1),
                        None => Some([[u64::MAX; 4]; 16]),
                    };
                    let Some(bits) = bits.map(|b| b[layer % 16]) else { break };
                    let all = bits.iter().map(|b| b.count_ones()).sum::<u32>() as i32;
                    // (Above the first air of a column is more of it.)
                    let Some(i) = (0..64).filter_map(|_| nth_bit(&bits, dice.int(all) as u32)).find(|i| y <= upto(i & 15, i >> 4)) else { break };
                    i
                }
            };
            let (x, z) = (i & 15, i >> 4);
            if dice.int(upto(x, z) - floor + 1) < lowest {
                return Some(([x, y, z], dice));
            }
        }
        drop(layers);
        // Where a column goes far down it is as well to try places. (There is one.)
        for _ in 0..1 << 22 {
            let (x, z) = (dice.int(16), dice.int(16));
            let y = dice.int(upto(x, z) - floor + 1) + floor;
            if y > floor && !c.tell(x, y, z, starts_in_rock) {
                return Some(([x, y, z], dice));
            }
        }
        None
    }

    /// A block was put into it, where `column` was so high before. (Who calls has the chunk to
    /// itself: `c` is what is in it now.)
    pub(super) fn odds_after(&self, c: &Chunk, [x, y, z]: [i32; 3], prev: u16, state: u16, before: u16) {
        if kind::of(state) == Kind::Comparator {
            // (All bits, if they are not known.)
            self.odds.comparing.fetch_or(1 << (y as usize / 16).min(63), Ordering::AcqRel);
        } else if kind::of(prev) == Kind::Comparator {
            // (It may have been the last one.)
            self.odds.comparing.store(UNKNOWN, Ordering::Release);
        }
        if due::needs_light_to_stay(state) {
            self.odds.sown.fetch_or(1 << (y as usize / 16).min(63), Ordering::AcqRel);
        }
        let (ticked, ticks) = (random_ticks(prev), random_ticks(state));
        if ticked != ticks {
            self.odds.quiet.store(UNKNOWN, Ordering::Release);
            let (section, growing) = (y as usize / 16, self.odds.growing.load(Ordering::Acquire));
            if growing != UNKNOWN {
                let bit = 1 << section.min(63);
                let none = section < 63 && c.sections[section].ticking == 0;
                self.odds.growing.store(if none { growing & !bit } else { growing | bit }, Ordering::Release);
            }
            if let Some((_, many)) = self.odds.layers.lock().ticking.iter_mut().find(|(s, _)| *s == y as u32 / 16) {
                let n = &mut many[y as usize % 16];
                *n = if ticks { *n + 1 } else { *n - 1 };
            }
        }
        let known = self.odds.open.load(Ordering::Acquire);
        if known == UNKNOWN {
            return;
        }
        let (was, is) = (!starts_in_rock(prev) as i32, !starts_in_rock(state) as i32);
        let now = c.heightmaps.get(HM_WORLD_SURFACE, (z * 16 + x) as usize);
        let (old, new) = (heights(c, before), heights(c, now));
        if before == now && (was == is || !new.contains(&y)) {
            return;
        }
        let mut layers = self.odds.layers.lock();
        let known = if before == now {
            let n = &mut layers.open[y as usize];
            if is > was {
                *n += 1;
                known + column(1, new)
            } else {
                *n -= 1;
                known - column(1, new)
            }
        } else {
            let ceiling = c.sections.len() as i32 * 16;
            let open = |at: i32| at >= ceiling || !starts_in_rock(c.get(x, at, z));
            if layers.open.len() <= now as usize {
                layers.open.resize(now as usize + 1, 0);
            }
            if before == layers.lowest && now > before {
                layers.lowest = lowest(c);
            } else {
                layers.lowest = layers.lowest.min(now);
            }
            let (mut had, mut has) = (0, 0);
            for at in *new.start()..=before.max(now) as i32 {
                let is_open = open(at);
                let one = (old.contains(&at) && if at == y { was == 1 } else { is_open }, new.contains(&at) && is_open);
                had += one.0 as i32;
                has += one.1 as i32;
                let n = &mut layers.open[at as usize];
                *n = *n + one.1 as u16 - one.0 as u16;
            }
            known - column(had, old) + column(has, new)
        };
        self.odds.open.store(known, Ordering::Release);
    }

    /// Something else has changed its blocks.
    pub(super) fn odds_unknown(&self) {
        self.odds.quiet.store(UNKNOWN, Ordering::Release);
        self.odds.open.store(UNKNOWN, Ordering::Release);
        self.odds.growing.store(UNKNOWN, Ordering::Release);
        self.odds.comparing.store(UNKNOWN, Ordering::Release);
        self.odds.sown.store(UNKNOWN, Ordering::Release);
        *self.odds.layers.lock() = Layers::default();
    }

    /// Any of a section's blocks that tick, each as likely as the others. (`int`: from 0 to less
    /// than a number.)
    fn ticking_block(&self, c: &Chunk, section: usize, mut int: impl FnMut(u32) -> u32) -> Option<(usize, u16)> {
        let blocks = &c.sections[section].blocks;
        let layer = {
            let mut layers = self.odds.layers.lock();
            let known = layers.ticking.iter().position(|(s, _)| *s == section as u32);
            let i = known.unwrap_or_else(|| {
                let all = blocks.which(random_ticks, 0..16).unwrap_or_default();
                layers.ticking.push((section as u32, all.map(|l| l.iter().map(|b| b.count_ones() as u16).sum())));
                layers.ticking.len() - 1
            });
            let many = &layers.ticking[i].1;
            let layer = nth(many, int(c.sections[section].ticking as u32))?;
            for _ in 0..if many[layer] >= 32 { TRIES } else { 0 } {
                let i = layer << 8 | int(256) as usize;
                let state = blocks.get(i);
                if random_ticks(state) {
                    return Some((i, state));
                }
            }
            layer
        };
        let bits = blocks.which(random_ticks, layer..layer + 1)?[layer];
        let i = nth_bit(&bits, int(bits.iter().map(|b| b.count_ones()).sum()))? as usize | layer << 8;
        Some((i, blocks.get(i)))
    }
}

/// What a random tick comes upon.
pub enum Hit {
    /// A column (x and z in the chunk) where the weather has a turn.
    Sky([i32; 2]),
    /// A block that ticks: its state and place (x and z in the chunk).
    Block(u16, [i32; 3]),
}

/// The random draws of a chunk in one tick (`ServerLevel.tickChunk`): `speed` for the weather, one
/// in 48 of which has a turn, and as many in each section that has blocks that tick. Those that
/// come upon nothing are never made: it is drawn how many of them there are until the next that does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draws {
    dice: u64,
    speed: i32,
    /// 0 for the sky, then the sections; and how many draws are left there.
    place: usize,
    left: i32,
    /// The next one comes upon something as soon as it was less likely than this that none has.
    luck: f64,
    none: f64,
}

impl Draws {
    /// (`dice`: 64 random bits.)
    pub fn new(speed: i32, dice: u64) -> Draws {
        let mut draws = Draws { dice, speed, place: 0, left: speed, luck: 0.0, none: 1.0 };
        draws.luck = draws.part();
        draws
    }

    /// 64 random bits (SplitMix64).
    fn throw(&mut self) -> u64 {
        self.dice = self.dice.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let h = self.dice;
        let h = (h ^ h >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let h = (h ^ h >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^ h >> 31
    }

    /// From 0 to less than 1.
    fn part(&mut self) -> f64 {
        (self.throw() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// From 0 to less than `n`.
    fn int(&mut self, n: u32) -> u32 {
        ((self.throw() >> 32) * n as u64 >> 32) as u32
    }

    /// A number that is another one for each block that was drawn.
    pub fn mark(&self) -> i32 {
        self.dice as i32
    }

    /// Whether nothing at all comes of a chunk's draws, at their begin. (False: something may.)
    #[inline]
    pub fn all_in_vain(&self, chunk: &LiveChunk) -> bool {
        chunk.chunk.look();
        self.luck * ((1u64 << QUIET_BITS) as f64) < chunk.quiet(self.speed) as f64
    }

    /// The next that comes upon something. The chunk may have changed since the last one.
    pub fn next(&mut self, chunk: &LiveChunk) -> Option<Hit> {
        let c = chunk.read();
        let growing = chunk.growing(&c);
        loop {
            if self.left == 0 {
                // The next section that has any.
                let more = growing.checked_shr(self.place as u32).unwrap_or(0);
                self.place += if self.place < 63 && more != 0 { more.trailing_zeros() as usize + 1 } else if self.place < 63 { 64 - self.place } else { 1 };
                self.left = self.speed;
            }
            let p = chance(&c, self.place)?;
            while p > 0.0 && self.left > 0 && self.none > self.luck {
                self.left -= 1;
                self.none *= 1.0 - p;
            }
            if self.none > self.luck {
                self.left = 0;
                continue;
            }
            (self.luck, self.none) = (self.part(), 1.0);
            let Some(s) = self.place.checked_sub(1) else {
                return Some(Hit::Sky([self.int(16) as i32, self.int(16) as i32]));
            };
            if let Some((i, state)) = chunk.ticking_block(&c, s, |n| self.int(n)) {
                let (x, y, z) = (i as i32 & 15, i as i32 >> 8, i as i32 >> 4 & 15);
                return Some(Hit::Block(state, [x, min_y() + s as i32 * 16 + y, z]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{ChunkPos, Ear, Near, World, ids};
    use std::collections::HashMap;
    use std::sync::Arc;

    fn world(name: &str) -> (Arc<World>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("flint-odds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (World::open(&dir, 1, 256).unwrap(), dir)
    }

    fn state(name: &str) -> u16 {
        registry().state(name, |_| None).unwrap()
    }

    /// How high the lowest column is, is known exactly, also once it is no longer as low as it was.
    #[test]
    fn a_column_that_was_the_lowest_is_forgotten() {
        let (w, dir) = world("lowest");
        let live = w.live(ChunkPos { x: 0, z: 0 });
        let (stone, mut lows) = (state("stone"), Vec::new());
        let dug = [-61, -62, -63, -64].map(|y| (y, ids::AIR));
        for (y, to) in dug.into_iter().chain([-64, -63, -62, -61, -60, -59].map(|y| (y, stone))) {
            live.open();
            w.set_block(8, y, 8, to);
            assert_ne!(live.odds.open.load(Ordering::Relaxed), UNKNOWN);
            let low = live.odds.layers.lock().lowest;
            assert_eq!(low, lowest(&live.read()), "{y}");
            lows.push(low);
        }
        // (Then the others are the lowest.)
        assert_eq!(lows, [3, 2, 1, 0, 1, 2, 3, 4, 4, 4]);
        drop(live);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Whatever is built, the odds are those that counting all blocks anew gives.
    #[test]
    fn odds_follow_every_change() {
        let (w, dir) = world("follow");
        let at = ChunkPos { x: 0, z: 0 };
        let live = w.live(at);
        let kinds = [ids::AIR, ids::AIR, state("stone"), state("glass"), state("grass_block"), state("water"), state("oak_leaves"), state("lava"), state("dirt")];
        let plain: Vec<bool> = (0..registry().state_count()).map(|s| kinds.contains(&(s as u16))).collect();
        for seed in 0..12 {
            let mut rng = fastrand::Rng::with_seed(seed);
            for step in 0..1500 {
                // (Low and high ones, few columns, so that the top of a column often comes and goes.)
                let y = if rng.u8(..8) == 0 { rng.i32(-64..320) } else { rng.i32(-64..-40) };
                w.set_block(rng.i32(0..4), y, rng.i32(0..4), kinds[rng.usize(..kinds.len())]);
                if step % 500 == 499 {
                    let mut new = [super::super::bulk::KEEP; 4096];
                    new.iter_mut().for_each(|s| if rng.bool() { *s = kinds[rng.usize(..kinds.len())] });
                    w.set_section(at, rng.i32(-4..3), &new, &plain);
                }
                let known = live.odds.open.load(Ordering::Relaxed);
                assert!(step % 500 == 499 || step == 0 || known != UNKNOWN, "it is not to be counted anew each time");
                let (open, mut layers) = count_open(&live.read());
                assert_eq!(live.open(), open, "seed {seed}, step {step}");
                let known = live.odds.layers.lock();
                layers.resize(known.open.len(), 0);
                assert_eq!(known.open, layers, "seed {seed}, step {step}");
                assert_eq!(known.lowest, lowest(&live.read()), "seed {seed}, step {step}");
                drop(known);
                let c = live.read();
                assert_eq!(live.growing(&c), c.sections.iter().enumerate().filter(|(_, s)| s.ticking > 0).fold(0, |all, (i, _)| all | 1 << i));
                drop(c);
                for (s, section) in live.read().sections.iter().enumerate().filter(|(_, s)| s.ticking > 0) {
                    // (The last of them all is there, and no other after it.)
                    let mut asked = 0;
                    let last = live.ticking_block(&live.read(), s, |n| { asked += 1; if asked == 1 { n - 1 } else { rng.u32(..n) } });
                    assert!(last.is_some_and(|b| random_ticks(b.1) && ((b.0 | 255) + 1..4096).all(|i| !random_ticks(section.blocks.get(i)))));
                }
                let c = live.read();
                let plainly: f64 = (0..256).map(|i| {
                    let (x, z) = (i & 15, i >> 4);
                    let top = c.top(HM_WORLD_SURFACE, x, z);
                    (-63..=top).filter(|&y| !starts_in_rock(c.at(x, y, z))).count() as f64 / (top + 65) as f64 / 256.0
                }).sum();
                assert!((live.open() as f64 / (1u64 << OPEN_BITS) as f64 - plainly).abs() < 1e-9);
                let quiet = |speed| live.quiet(speed) as f64 / (1u64 << QUIET_BITS) as f64;
                let none = c.sections.iter().map(|s| {
                    let n = (0..4096).filter(|&i| random_ticks(s.blocks.get(i))).count();
                    1.0 - n as f64 / 4096.0
                }).product::<f64>() * 47.0 / 48.0;
                assert!((quiet(1) - none).abs() < 1e-9 && (quiet(3) - none.powi(3)).abs() < 1e-9);
            }
        }
        drop((live, w));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A chunk that leaves memory and comes back is counted anew, and searches begin where they did. But who
    /// looked ahead may have found nothing there just then, and is told.
    #[test]
    fn who_listens_hears_of_chunks_that_go_and_come() {
        let (w, dir) = world("come");
        let at = ChunkPos { x: 0, z: 0 };
        (0..256).for_each(|i| _ = w.set_block(i & 15, -40, i >> 4, state("stone")));
        let begins = |w: &World| -> Vec<_> {
            let live = w.live(at);
            (0..500).map(|t| live.search_begins(0, || Some(Rng::of(80, [t, 0, 0]))).map(|b| b.0)).collect()
        };
        begins(&w);
        // (For a moment one column has nothing at all.)
        let column: Vec<u16> = (-64..320).map(|y| w.get_block(6, y, 6)).collect();
        (-64..320).rev().for_each(|y| _ = w.set_block(6, y, 6, ids::AIR));
        (-64..320).zip(column).for_each(|(y, b)| _ = w.set_block(6, y, 6, b));
        let before = begins(&w);
        w.listen(Ear::Spawning);
        assert!(w.heard(Ear::Spawning, &mut 0).is_empty());
        w.unload_idle(0);
        assert!(w.in_memory(at).is_none());
        assert!(w.heard(Ear::Spawning, &mut 0).contains(&at), "it has gone");
        w.listen(Ear::Spawning);
        assert!(begins(&w) == before, "the same land, and other places");
        assert_eq!(w.heard(Ear::Spawning, &mut 0), [at], "it has come");
        drop(w);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Counts of the same things from two ways to draw them: how far apart they are, by the chi
    /// squared of their difference, for each degree of freedom (1 is what chance does).
    fn apart<K: std::hash::Hash + Eq + Copy>(a: &HashMap<K, u32>, b: &HashMap<K, u32>) -> f64 {
        let keys: std::collections::HashSet<K> = a.keys().chain(b.keys()).copied().collect();
        let n = |m: &HashMap<K, u32>, k: &K| m.get(k).copied().unwrap_or(0) as f64;
        keys.iter().map(|k| (n(a, k) - n(b, k)).powi(2) / (n(a, k) + n(b, k))).sum::<f64>() / keys.len() as f64
    }

    /// The draws come upon the same blocks as vanilla's, which looks at each place: as often, and as
    /// often two of them in one tick.
    #[test]
    fn draws_fall_like_vanillas() {
        let (w, dir) = world("draws");
        let live = w.live(ChunkPos { x: 0, z: 0 });
        let mut rng = fastrand::Rng::with_seed(5);
        // A few in one section, very many in another, a single one in a third.
        for i in 0..400 {
            w.set_block(rng.i32(0..16), rng.i32(-60..-48), rng.i32(0..16), state(if i % 3 == 0 { "wheat" } else { "glass" }));
        }
        (0..4096).for_each(|i| _ = w.set_block(i & 15, 16 + (i >> 8), i >> 4 & 15, state("grass_block")));
        w.set_block(3, 100, 9, state("lava"));
        const TICKS: u64 = 150_000;
        for speed in [1, 3, 20] {
            let ticks = TICKS / speed as u64;
            let (mut ours, mut theirs) = ([HashMap::new(), HashMap::new()], [HashMap::new(), HashMap::new()]);
            let mut vain = 0;
            for t in 0..ticks {
                let mut draws = Draws::new(speed, Rng::of(77, [t as i32, speed, 0]).u64());
                let (none, mut all) = (draws.all_in_vain(&live), Vec::new());
                while let Some(hit) = draws.next(&live) {
                    all.push(match hit {
                        Hit::Sky([x, z]) => (999, x / 4, z / 4),
                        Hit::Block(b, [x, y, z]) => {
                            assert_eq!(b, live.read().at(x, y, z));
                            (y, x, z)
                        }
                    });
                }
                assert!(!none || all.is_empty(), "what was in vain comes upon something");
                vain += none as u32;
                // Sections come in order.
                assert!(all.windows(2).all(|p| p[0].0 == 999 || p[1].0 != 999 && p[0].0 >> 4 <= p[1].0 >> 4));
                *ours[1].entry((all.len() as i32, 0, 0)).or_insert(0) += 1;
                all.into_iter().for_each(|k| *ours[0].entry(k).or_insert(0) += 1);
                let c = live.read();
                let mut n = 0;
                for _ in 0..speed {
                    if rng.u8(..48) == 0 {
                        n += 1;
                        *theirs[0].entry((999, rng.i32(0..4), rng.i32(0..4))).or_insert(0) += 1;
                    }
                }
                for (s, section) in c.sections.iter().enumerate().filter(|(_, s)| s.ticking > 0) {
                    for _ in 0..speed {
                        let i = rng.usize(..4096);
                        if random_ticks(section.blocks.get(i)) {
                            n += 1;
                            *theirs[0].entry((min_y() + (s * 16 + (i >> 8)) as i32, i as i32 & 15, i as i32 >> 4 & 15)).or_insert(0) += 1;
                        }
                    }
                }
                *theirs[1].entry((n, 0, 0)).or_insert(0) += 1;
            }
            let (places, many) = (apart(&ours[0], &theirs[0]), apart(&ours[1], &theirs[1]));
            // (Some 4,300 places: 1.1 is 4.6 times as far as chance goes as a rule. A dozen counts: 3.)
            assert!(places < 1.1 && many < 3.0, "speed {speed}: {places} {many}");
            assert!(speed != 1 || vain == 0, "with a section of grass every tick has something");
        }
        // With little that grows, most ticks have nothing.
        (0..4096).for_each(|i| _ = w.set_block(i & 15, 16 + (i >> 8), i >> 4 & 15, ids::AIR));
        let vain = (0..10_000).filter(|&t| Draws::new(3, Rng::of(78, [t, 0, 0]).u64()).all_in_vain(&live)).count();
        assert!((6700..7200).contains(&vain), "{vain}");
        drop((live, w));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Searches for a place for mobs begin where vanilla's do that do not end at once.
    #[test]
    fn searches_begin_like_vanillas() {
        let (w, dir) = world("begin");
        let live = w.live(ChunkPos { x: 0, z: 0 });
        let mut rng = fastrand::Rng::with_seed(6);
        // Hills of stone with holes in them, one column very high, one with nothing at all.
        for i in 0..256 {
            for y in -64..-50 + (i % 7) {
                w.set_block(i & 15, y, i >> 4, if rng.u8(..5) == 0 { ids::AIR } else { state("stone") });
            }
        }
        w.set_block(5, 319, 5, state("stone"));
        (-64..320).for_each(|y| _ = w.set_block(6, y, 6, ids::AIR));
        let (mut ours, mut theirs) = ((HashMap::new(), HashMap::new()), (HashMap::new(), HashMap::new()));
        for t in 0..400_000 {
            let begin = live.search_begins(rng.u64(..), || Some(Rng::of(79, [t, 0, 0]))).map(|b| b.0);
            let c = live.read();
            let (x, z) = (rng.i32(0..16), rng.i32(0..16));
            let top = c.top(HM_WORLD_SURFACE, x, z);
            let y = rng.i32(-64..=top);
            let theirs_begin = (y > -64 && !starts_in_rock(c.at(x, y, z))).then_some([x, y, z]);
            for (m, b) in [(&mut ours, begin), (&mut theirs, theirs_begin)] {
                *m.1.entry(b.is_some()).or_insert(0) += 1;
                // (The high column by tens.)
                b.map(|[x, y, z]| *m.0.entry([x, if y > -40 { y / 10 * 10 } else { y }, z]).or_insert(0) += 1);
            }
        }
        let (places, many) = (apart(&ours.0, &theirs.0), apart(&ours.1, &theirs.1));
        assert!(places < 1.15 && many < 8.0, "{places} {many}, {} places", ours.0.len());
        drop((live, w));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A block that has a comparator to one of its sides, or behind another block there, is told so, whichever
    /// way that came into the world. The others mostly are told that there is none.
    #[test]
    fn comparators_are_known_to_what_they_read() {
        let (w, dir) = world("compare");
        let (comparator, stone) = (state("comparator"), state("stone"));
        let mut rng = fastrand::Rng::with_seed(5);
        for x in -2..3 {
            for z in -2..3 {
                w.live(ChunkPos { x, z });
            }
        }
        let mut stand: Vec<[i32; 3]> = Vec::new();
        let (mut none, mut asked) = (0, 0);
        for round in 0..60 {
            let p = [rng.i32(-24..24), rng.i32(-60..100), rng.i32(-24..24)];
            match round % 4 {
                0 | 1 => {
                    w.set_block(p[0], p[1], p[2], comparator);
                    stand.push(p);
                }
                2 => {
                    // (A whole section at once.)
                    let mut new = [super::super::bulk::KEEP; 4096];
                    let plain = vec![true; registry().state_count()];
                    new[((p[1] & 15) << 8 | (p[2] & 15) << 4 | p[0] & 15) as usize] = comparator;
                    w.set_section(ChunkPos::of_block(p[0], p[2]), p[1] >> 4, &new, &plain);
                    assert_eq!(w.get_block(p[0], p[1], p[2]), comparator);
                    stand.push(p);
                }
                _ => {
                    let [x, y, z] = stand.swap_remove(rng.usize(..stand.len()));
                    w.set_block(x, y, z, stone);
                    stand.retain(|o| *o != [x, y, z]);
                }
            }
            let near = Near::default();
            for &[x, y, z] in &stand {
                for by in [-2, -1, 1, 2] {
                    assert!(w.comparator_near(&near, [x + by, y, z]) && w.comparator_near(&near, [x, y, z + by]), "round {round}: {x} {y} {z}, {by}");
                }
            }
            for _ in 0..50 {
                asked += 1;
                none += !w.comparator_near(&near, [rng.i32(-24..24), rng.i32(-60..100), rng.i32(-24..24)]) as u32;
            }
        }
        assert!(none * 2 > asked, "{none} of {asked}");
        // Once they are gone nobody looks for them any more.
        let all = stand.clone();
        for [x, y, z] in stand {
            w.set_block(x, y, z, stone);
        }
        let near = Near::default();
        assert!(all.iter().all(|&p| !w.comparator_near(&near, p)));
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
