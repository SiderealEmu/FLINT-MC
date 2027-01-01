//! Rock that nobody can see is sent to players as plain rock.
//!
//! Both games draw no side of a block that touches a solid one, so what lies in the rock with
//! nothing but rock around it is not on anybody's screen, wherever they look from. Yet ores, tuff,
//! gravel and the ragged border of deepslate are most of what a chunk packs into. So a chunk goes
//! out with the commonest of its hidden blocks in place of all of them, section by section.
//! (Paper's anti-xray does the same to hide ores, and found the smaller chunks on the way.)
//!
//! Three things see to it that nobody is ever shown a block that is not there:
//! - Hidden is only what has `DEEP` blocks of rock on every side: also what a dug block lays open
//!   is what it is before the server has heard of the digging.
//! - When rock goes anywhere (dug, blown up, pushed, replaced), what lies hidden no more is told of
//!   just before that (`World::bared`).
//! - Within some blocks of a player's eyes nothing is hidden (`Bared`), for those who dig faster than
//!   their line answers, or whose own game pushes blocks with a piston.
//!
//! The game itself knows nothing of this: only what is sent is another.

use super::areas::Tracks;
use super::bulk::KEEP;
use super::chunk::{BLOCK_MIN_BITS, Chunk, Inside, Section};
use super::{ChunkPos, World, min_y};
use crate::data::behavior::{analog_output, full_block_shape, signal_source, solid_render};
use crate::data::blocks::{flag, registry};
use crate::game::SectionChange;
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

/// How many blocks of rock lie between a hidden block and anything else, going from block to block.
pub const DEEP: usize = 2;
const D: i32 = DEEP as i32;

/// The natural blocks that fill a whole block and do nothing: no light, no data, no sparks, no sound
/// of their own on a client. Only they are hidden, and only they hide others: a block that is
/// something else to one of the two games, or that plugins give another look, does neither.
const ROCK: &[&str] = &[
    "stone", "granite", "diorite", "andesite", "deepslate", "tuff", "calcite", "dripstone_block", "cobblestone", "mossy_cobblestone",
    "dirt", "coarse_dirt", "rooted_dirt", "clay", "gravel", "sand", "red_sand", "sandstone", "red_sandstone", "bedrock", "obsidian",
    "coal_ore", "iron_ore", "copper_ore", "gold_ore", "redstone_ore", "emerald_ore", "lapis_ore", "diamond_ore",
    "deepslate_coal_ore", "deepslate_iron_ore", "deepslate_copper_ore", "deepslate_gold_ore", "deepslate_redstone_ore",
    "deepslate_emerald_ore", "deepslate_lapis_ore", "deepslate_diamond_ore", "raw_iron_block", "raw_copper_block",
    "infested_stone", "infested_deepslate", "amethyst_block", "smooth_basalt", "packed_ice", "blue_ice", "snow_block",
    "terracotta", "white_terracotta", "orange_terracotta", "yellow_terracotta", "brown_terracotta", "red_terracotta", "light_gray_terracotta",
    "netherrack", "nether_quartz_ore", "nether_gold_ore", "ancient_debris", "basalt", "blackstone", "soul_soil", "end_stone",
];

/// Whether a state is one of them.
#[inline]
pub fn rock(state: u16) -> bool {
    static TABLE: OnceLock<Box<[u64]>> = OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let r = registry();
        let mut t = vec![0u64; r.state_count().div_ceil(64)];
        for name in ROCK {
            let b = r.block(name).unwrap_or_else(|| panic!("no block {name}"));
            for s in b.base..b.base + b.state_count() {
                let still = solid_render(s) && full_block_shape(s) && super::light::emission(s) == 0 && super::light::opacity(s) == 15;
                if still && !signal_source(s) && !analog_output(s) && !r.info(s).has(flag::BLOCK_ENTITY) {
                    t[s as usize / 64] |= 1 << (s % 64);
                }
            }
        }
        t.into()
    });
    t.get(state as usize / 64).is_some_and(|w| w >> (state % 64) & 1 != 0)
}

const SIDE: usize = 16 + 2 * DEEP;
/// A layer: a row for each z, a bit for each x, with `DEEP` blocks of the chunks around.
type Layer = [u32; SIDE];
/// A row of 16 bits for each z.
type Rows = [u16; 16];

/// Where rock is in these sections of a chunk and at the edges of those around it. (Where there is
/// no chunk it is taken to be: see `Hiding::guess`.)
fn rocks<'a>(c: &'a Chunk, of: Range<usize>, near: impl Fn(i32, i32) -> Option<&'a Chunk>) -> Vec<Layer> {
    let mut all = vec![[0u32; SIDE]; of.len() * 16];
    let mut rows = [0; 256];
    for dz in -1..=1i32 {
        for dx in -1..=1i32 {
            // The part of it that is asked for, and where that lies.
            let ((xs, x_to), (zs, z_to)) = (part(dx), part(dz));
            let full = ((1u32 << xs.len()) - 1) << x_to;
            let Some(from) = (if (dx, dz) == (0, 0) { Some(c) } else { near(dx, dz) }) else {
                all.iter_mut().for_each(|l| l[z_to..][..zs.len()].iter_mut().for_each(|r| *r |= full));
                continue;
            };
            for (s, layers) in from.sections.range(of.clone()).zip(all.as_chunks_mut::<16>().0) {
                match s.blocks.which_beside(rock, [dx, dz], &mut rows) {
                    Some(false) => {}
                    Some(true) => layers.iter_mut().for_each(|l| l[z_to..][..zs.len()].iter_mut().for_each(|r| *r |= full)),
                    None => {
                        for (l, rows) in layers.iter_mut().zip(rows.as_chunks::<16>().0) {
                            l[z_to..].iter_mut().zip(&rows[zs.clone()]).for_each(|(r, &bits)| *r |= (bits as u32) >> xs.start << x_to & full);
                        }
                    }
                }
            }
        }
    }
    all
}

/// What has rock on all six sides, `DEEP` times over.
fn within(all: &mut [Layer]) {
    for _ in 0..DEEP {
        let mut below = [0; SIDE];
        for y in 0..all.len() {
            let above = all.get(y + 1).copied().unwrap_or([0; SIDE]);
            let was = all[y];
            for z in 1..SIDE - 1 {
                all[y][z] = was[z] & was[z] << 1 & was[z] >> 1 & was[z - 1] & was[z + 1] & below[z] & above[z];
            }
            (all[y][0], all[y][SIDE - 1]) = (0, 0);
            below = was;
        }
    }
}

/// Which blocks in these sections of a chunk are hidden: for each layer, from the lowest.
fn hidden<'a>(c: &'a Chunk, of: Range<usize>, near: impl Fn(i32, i32) -> Option<&'a Chunk>) -> Vec<Rows> {
    let wide = of.start.saturating_sub(1)..(of.end + 1).min(c.sections.len());
    let mut all = rocks(c, wide.clone(), near);
    within(&mut all);
    all[(of.start - wide.start) * 16..][..of.len() * 16].iter().map(|l| std::array::from_fn(|z| (l[z + DEEP] >> DEEP) as u16)).collect()
}

/// In place of a section's plain block: nothing is hidden there.
pub const NONE: u16 = u16::MAX;
/// What stands in a chunk's packet for all hidden blocks of each section.
pub type Plain = Arc<[u16]>;

/// What is left out of a chunk's packet.
#[derive(Clone, Default)]
pub struct Hiding {
    /// None: nothing.
    pub plain: Option<Plain>,
    /// The chunks around it that were not there yet and were taken to be all rock (`beside`): a
    /// client that has one of them as well is told of what lies open there (`Bared::meet`).
    pub guess: u16,
}

/// The bit in `Hiding::guess` for the chunk so many chunks away.
fn beside(dx: i32, dz: i32) -> u16 {
    1 << ((dz + 1) * 3 + dx + 1)
}

/// The chunks around one.
fn around(p: ChunkPos) -> impl Iterator<Item = (u16, ChunkPos)> {
    (0..9).filter(|i| *i != 4).map(|i| (i % 3 - 1, i / 3 - 1)).map(move |(dx, dz)| (beside(dx, dz), ChunkPos { x: p.x + dx, z: p.z + dz }))
}

/// A chunk as it goes out: all hidden blocks of a section are the commonest of them. None if that
/// is the same.
///
/// `hidden`: from section `first` on.
fn plain(c: &Chunk, first: usize, hidden: &[Rows]) -> Option<(Chunk, Plain)> {
    let mut out: Option<(Chunk, Vec<u16>)> = None;
    for (i, rows) in hidden.as_chunks::<16>().0.iter().enumerate().map(|(i, r)| (i + first, r.as_flattened())) {
        if rows.iter().all(|&r| r == 0) {
            continue;
        }
        let rows = rows.as_array().expect("sixteen layers");
        let Some((blocks, filler)) = c.sections[i].blocks.leave_out(rows, BLOCK_MIN_BITS) else { continue };
        let (out, plain) = out.get_or_insert_with(|| (c.clone(), vec![NONE; c.sections.len()]));
        plain[i] = filler;
        out.sections[i].blocks = blocks;
    }
    out.map(|(c, p)| (c, p.into()))
}

/// A chunk as it goes out, among those around it. None: as it is.
pub fn leave_out<'a>(c: &'a Chunk, near: impl Fn(i32, i32) -> Option<&'a Chunk>) -> Option<(Chunk, Plain)> {
    // (Where a section is all of one kind of rock there is nothing to leave out.)
    let of = |s: &Section| matches!(s.blocks.look(), Inside::Many(palette, _) if palette.iter().filter(|&&v| rock(v)).count() > 1);
    let first = c.sections.iter().position(of)?;
    let end = c.sections.len() - c.sections.iter().rev().position(of)?;
    plain(c, first, &hidden(c, first..end, near))
}

/// The rock that went since clients were last told (`World::bared`), of an area.
#[derive(Default)]
pub struct Opened(Mutex<Vec<[i32; 3]>>);

impl Opened {
    pub(super) fn take(&self) -> Vec<[i32; 3]> {
        std::mem::take(&mut *self.0.lock())
    }

    pub(super) fn add(&self, places: impl IntoIterator<Item = [i32; 3]>) {
        self.0.lock().extend(places);
    }
}

impl World {
    /// Leave rock that nobody sees out of what players are sent from now on, or no more.
    pub fn bury(&self, on: bool) {
        self.burying.store(on, Ordering::Relaxed);
    }

    pub fn buries(&self) -> bool {
        self.burying.load(Ordering::Relaxed)
    }

    /// A chunk as it goes out (None: as it is), and what is left out of it.
    pub fn buried(&self, pos: ChunkPos, c: &Chunk) -> (Option<Chunk>, Hiding) {
        if !self.buries() || self.debug {
            return Default::default();
        }
        let near = self.around(pos);
        match leave_out(c, |dx, dz| near[((dz + 1) * 3 + dx + 1) as usize].as_deref()) {
            Some((c, plain)) => {
                let guess = around(pos).zip([0, 1, 2, 3, 5, 6, 7, 8]).filter(|(_, i)| near[*i].is_none()).fold(0, |g, ((bit, _), _)| g | bit);
                (Some(c), Hiding { plain: Some(plain), guess })
            }
            None => Default::default(),
        }
    }

    /// Of these places in a section of a chunk, those that lie deep in the rock: who has the chunk as it is
    /// sees nothing of them, and need not be told of them (`Bared`). The second list are the others. None:
    /// nothing is left out here, or not all chunks around are there.
    pub fn deep(&self, pos: ChunkPos, c: &Chunk, si: usize, places: &[u16]) -> Option<(Vec<u16>, Vec<u16>)> {
        if !self.buries() || self.debug {
            return None;
        }
        let near = self.around(pos);
        if near.iter().filter(|c| c.is_some()).count() < 8 {
            return None;
        }
        let rows = hidden(c, si..si + 1, |dx, dz| near[((dz + 1) * 3 + dx + 1) as usize].as_deref());
        Some(places.iter().partition(|&&i| rows[i as usize >> 8][i as usize >> 4 & 15] >> (i & 15) & 1 != 0))
    }

    /// Whether a packet that was made before all chunks around it were there is better made anew.
    pub(super) fn guesses_too_much(&self, pos: ChunkPos, h: &Hiding) -> bool {
        h.guess != 0 && around(pos).all(|(_, p)| self.is_loaded(p))
    }

    /// The chunks around one, as far as they are loaded.
    fn around(&self, pos: ChunkPos) -> [Option<Arc<Chunk>>; 9] {
        std::array::from_fn(|i| {
            let (dx, dz) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
            if (dx, dz) == (0, 0) { None } else { self.real_chunk(ChunkPos { x: pos.x + dx, z: pos.z + dz }) }
        })
    }

    /// Rock is something else at these places now.
    #[inline]
    pub(super) fn opened(&self, tracks: &Tracks, was: u16, is: u16, at: [i32; 3]) {
        if rock(was) && !rock(is) && self.buries() {
            tracks.opened.add([at]);
        }
    }

    /// What lies hidden no more since the last call, for all to be told of before they hear of
    /// anything else that changed.
    pub fn bared(&self) -> Vec<SectionChange> {
        let mut opened = Vec::new();
        self.each(|t| opened.append(&mut t.opened.take()));
        if opened.is_empty() { Vec::new() } else { self.bared_by(&opened, false) }
    }

    /// These places were rock until just now, and all have been told already what they hid (`bared_by`).
    pub fn bared_already(&self, places: &[[i32; 3]]) {
        for p in places {
            let tracks = self.at(ChunkPos::of_block(p[0], p[2]));
            tracks.opened.0.lock().retain(|o| o != p);
        }
    }

    /// What would lie hidden no more if there were no rock at these places, where there is some now or was until
    /// just now. `too`: with what is hidden there itself.
    pub fn bared_by(&self, opened: &[[i32; 3]], too: bool) -> Vec<SectionChange> {
        if opened.is_empty() || !self.buries() {
            return Vec::new();
        }
        let tidy = |mut out: BTreeMap<_, Vec<_>>| {
            for blocks in out.values_mut() {
                blocks.sort_unstable();
                blocks.dedup();
            }
            out
        };
        let out = tidy(self.laid_bare(opened, too));
        #[cfg(test)]
        assert_eq!(out, tidy(self.laid_bare_slowly(opened, too)), "without {opened:?}");
        // The packets made of these chunks so far say something else.
        let mut last = None;
        for s in out.keys() {
            let pos = ChunkPos { x: s[0], z: s[2] };
            if last.replace(pos) != Some(pos)
                && let Some(l) = self.loaded(pos)
            {
                l.forget_encoded();
            }
        }
        out.into_iter().map(|(section, blocks)| SectionChange::new(section, blocks)).collect()
    }

    /// What can have been hidden by the rock at `p`, told from as few blocks as will do. Whatever is hidden has
    /// `DEEP` blocks of rock above and below it, and is that near: most of what pistons push and players build
    /// with stands free, and has no such thing around it. `rock`: where there is rock, or was. `too`: maybe `p` itself.
    fn may_hide(p: [i32; 3], too: bool, mut rock: impl FnMut([i32; 3]) -> bool, mut what: impl FnMut([i32; 3])) {
        for (dx, dz) in (-D..=D).flat_map(|dx| (dx.abs() - D..=D - dx.abs()).map(move |dz| (dx, dz))) {
            // It is so far above or below at most.
            let far = D - dx.abs() - dz.abs();
            let at = |dy: i32| [p[0] + dx, p[1] + dy, p[2] + dz];
            if far < D && !rock(at(0)) {
                continue;
            }
            let above = (1..=far + D).take_while(|&dy| rock(at(dy))).count() as i32;
            if above + far < D {
                continue;
            }
            let below = (1..=far + D).take_while(|&dy| rock(at(-dy))).count() as i32;
            ((-far).max(D - below)..=far.min(above - D)).filter(|&dy| too || far < D || dy != 0).for_each(|dy| what(at(dy)));
        }
    }

    /// Where rock is in a box of at most 32 blocks along x: a row of bits for each y and z. (What is
    /// not loaded may be rock to a client that has it.)
    fn rock_in(&self, lo: [i32; 3], hi: [i32; 3]) -> Vec<u32> {
        let deep = (hi[2] - lo[2] + 1) as usize;
        let mut all = vec![0u32; (hi[1] - lo[1] + 1) as usize * deep];
        let mut rows = [0; 256];
        for (cx, cz) in (lo[0] >> 4..=hi[0] >> 4).flat_map(|x| (lo[2] >> 4..=hi[2] >> 4).map(move |z| (x, z))) {
            let live = self.loaded(ChunkPos { x: cx, z: cz });
            let chunk = live.as_ref().map(|l| l.chunk.read());
            // (Beyond the world is air.)
            for sy in (lo[1] >> 4..=hi[1] >> 4).filter(|sy| self.dim.contains_y(sy * 16)) {
                let section = [cx, sy, cz];
                let from: [i32; 3] = std::array::from_fn(|a| lo[a].max(section[a] * 16));
                let to: [i32; 3] = std::array::from_fn(|a| hi[a].min(section[a] * 16 + 15));
                let full = !0u32 >> (31 - (to[0] - from[0]));
                let there = match &chunk {
                    Some(c) => c.sections[(sy * 16 - min_y()) as usize >> 4].blocks.which_in(rock, from.map(|v| v & 15), to.map(|v| v & 15), &mut rows),
                    None => Some(true),
                };
                if there == Some(false) {
                    continue;
                }
                for y in from[1]..=to[1] {
                    for z in from[2]..=to[2] {
                        let bits = if there.is_some() { full } else { rows[((y & 15) << 4 | z & 15) as usize] as u32 >> (from[0] & 15) & full };
                        all[(y - lo[1]) as usize * deep + (z - lo[2]) as usize] |= bits << (from[0] - lo[0]);
                    }
                }
            }
        }
        all
    }

    /// `bared_by`, by chunk section.
    fn laid_bare(&self, opened: &[[i32; 3]], too: bool) -> BTreeMap<[i32; 3], Vec<(u16, u16, bool)>> {
        /// So few places are looked at one by one before anything else, and so few blocks that may be hidden by them.
        const FEW: usize = 16;
        const SOME: usize = 8;
        // The chunk read last.
        let mut last: Option<(ChunkPos, Option<Arc<super::LiveChunk>>)> = None;
        // The block at a place, `KEEP` where none is loaded.
        let mut block = |[x, y, z]: [i32; 3]| {
            if !self.dim.contains_y(y) {
                return crate::data::generated::AIR;
            }
            let pos = ChunkPos::of_block(x, z);
            if last.as_ref().is_none_or(|l| l.0 != pos) {
                last = Some((pos, self.loaded(pos)));
            }
            let live = last.as_ref().and_then(|l| l.1.as_ref());
            live.map_or(KEEP, |l| l.chunk.read().get(x & 15, y - min_y(), z & 15))
        };
        let mut by: BTreeMap<[i32; 3], Vec<[i32; 3]>> = BTreeMap::new();
        for &p in opened {
            by.entry(SectionChange::section_of(p)).or_default().push(p);
        }
        let mut out: BTreeMap<[i32; 3], Vec<(u16, u16, bool)>> = BTreeMap::new();
        for (&section, list) in &by {
            let mut rock_at = |q| {
                let s = block(q);
                s == KEEP || rock(s) || opened.contains(&q)
            };
            if opened.len() <= FEW {
                let mut some = Vec::new();
                for &p in list {
                    if some.len() <= SOME {
                        Self::may_hide(p, too, &mut rock_at, |q| some.push(q));
                    }
                }
                if some.len() <= SOME {
                    some.retain(|q| {
                        // (What is in another chunk does not matter, for the same reason as below.)
                        let beside = |r: &[i32; 3]| ChunkPos::of_block(r[0], r[2]) != ChunkPos::of_block(q[0], q[2]);
                        (too || !list.contains(q)) && STEPS.iter().map(|s| [q[0] + s[0], q[1] + s[1], q[2] + s[2]]).all(|r| beside(&r) || rock_at(r))
                    });
                    for q in some {
                        let state = block(q);
                        if rock(state) {
                            out.entry(SectionChange::section_of(q)).or_default().push((SectionChange::pack(q), state, false));
                        }
                    }
                    continue;
                }
            }
            // The box around these places in which something may be bared, and what that depends on.
            let lo: [i32; 3] = std::array::from_fn(|a| list.iter().map(|p| p[a]).min().unwrap() - 2 * D);
            let hi: [i32; 3] = std::array::from_fn(|a| list.iter().map(|p| p[a]).max().unwrap() + 2 * D);
            let [h, d] = [1, 2].map(|a| (hi[a] - lo[a] + 1) as usize);
            let is = self.rock_in(lo, hi);
            let (mut was, mut gone) = (is.clone(), vec![0u32; h * d]);
            // (Also those of the sections beside: together they may bare what none does alone.)
            for beside in (0..27).map(|i| [section[0] + i % 3 - 1, section[1] + i / 3 % 3 - 1, section[2] + i / 9 - 1]) {
                for p in by.get(&beside).into_iter().flatten().filter(|p| (0..3).all(|a| (lo[a]..=hi[a]).contains(&p[a]))) {
                    let r = (p[1] - lo[1]) as usize * d + (p[2] - lo[2]) as usize;
                    was[r] |= 1 << (p[0] - lo[0]);
                    if beside == section {
                        gone[r] |= 1 << (p[0] - lo[0]);
                    }
                }
            }
            // What had rock all around then, and what is near a place that opened.
            let rock_then = was.clone();
            let mut near = gone.clone();
            for _ in 0..DEEP {
                let (deep, wide) = (was.clone(), near.clone());
                for y in 0..h {
                    for z in 0..d {
                        let at = |v: &[u32], y: usize, z: usize| if y < h && z < d { v[y * d + z] } else { 0 };
                        let r = y * d + z;
                        let sides = |v: &[u32]| [at(v, y.wrapping_sub(1), z), at(v, y + 1, z), at(v, y, z.wrapping_sub(1)), at(v, y, z + 1)];
                        was[r] = sides(&deep).iter().fold(deep[r] & deep[r] << 1 & deep[r] >> 1, |a, b| a & b);
                        near[r] = sides(&wide).iter().fold(wide[r] | wide[r] << 1 | wide[r] >> 1, |a, b| a | b);
                    }
                }
            }
            for y in 0..h {
                for z in 0..d {
                    let r = y * d + z;
                    let mut may = near[r] & is[r] & if too { !0 } else { !gone[r] };
                    let mut bare = may & was[r];
                    // (What only a chunk beside laid open is still hidden for a client that lacks that one: `Hiding::guess`.)
                    may &= !was[r];
                    while may != 0 {
                        let x = may.trailing_zeros();
                        may &= may - 1;
                        let at = [x as i32, y as i32, z as i32];
                        let hidden = STEPS.iter().all(|s| {
                            let [bx, by, bz]: [i32; 3] = std::array::from_fn(|a| at[a] + s[a]);
                            let beside = (lo[0] + bx) >> 4 != (lo[0] + at[0]) >> 4 || (lo[2] + bz) >> 4 != (lo[2] + at[2]) >> 4;
                            beside || rock_then[by as usize * d + bz as usize] >> bx & 1 != 0
                        });
                        bare |= (hidden as u32) << x;
                    }
                    while bare != 0 {
                        let x = bare.trailing_zeros() as usize;
                        bare &= bare - 1;
                        let p = [lo[0] + x as i32, lo[1] + y as i32, lo[2] + z as i32];
                        let state = block(p);
                        if state != KEEP {
                            out.entry(SectionChange::section_of(p)).or_default().push((SectionChange::pack(p), state, false));
                        }
                    }
                }
            }
        }
        out
    }
}

impl World {
    /// `laid_bare` from the blocks one by one, for the tests to hold it to.
    #[cfg(test)]
    fn laid_bare_slowly(&self, opened: &[[i32; 3]], too: bool) -> BTreeMap<[i32; 3], Vec<(u16, u16, bool)>> {
        let mut by: BTreeMap<[i32; 3], Vec<[i32; 3]>> = BTreeMap::new();
        for &p in opened {
            by.entry(SectionChange::section_of(p)).or_default().push(p);
        }
        let mut out: BTreeMap<[i32; 3], Vec<(u16, u16, bool)>> = BTreeMap::new();
        let mut blocks = Vec::new();
        for (&section, list) in &by {
            // The box around these places in which something may be bared, and what that depends on.
            let lo: [i32; 3] = std::array::from_fn(|a| list.iter().map(|p| p[a]).min().unwrap() - 2 * D);
            let hi: [i32; 3] = std::array::from_fn(|a| list.iter().map(|p| p[a]).max().unwrap() + 2 * D);
            let [w, h, d] = std::array::from_fn(|a| (hi[a] - lo[a] + 1) as usize);
            blocks.clear();
            blocks.resize(w * h * d, 0);
            self.read_box(lo, hi, &mut blocks);
            let place = |y: usize, z: usize| (y * d + z) * w;
            // A row of bits for each y and z. (What is not loaded may be rock to a client that has it.)
            let mut is = vec![0u32; h * d];
            for (r, b) in is.iter_mut().zip(blocks.chunks_exact(w)) {
                *r = b.iter().enumerate().fold(0, |r, (x, &s)| r | ((s == KEEP || rock(s)) as u32) << x);
            }
            let (mut was, mut gone) = (is.clone(), vec![0u32; h * d]);
            // (Also those of the sections beside: together they may bare what none does alone.)
            for beside in (0..27).map(|i| [section[0] + i % 3 - 1, section[1] + i / 3 % 3 - 1, section[2] + i / 9 - 1]) {
                for p in by.get(&beside).into_iter().flatten().filter(|p| (0..3).all(|a| (lo[a]..=hi[a]).contains(&p[a]))) {
                    let r = (p[1] - lo[1]) as usize * d + (p[2] - lo[2]) as usize;
                    was[r] |= 1 << (p[0] - lo[0]);
                    if beside == section {
                        gone[r] |= 1 << (p[0] - lo[0]);
                    }
                }
            }
            // What had rock all around then, and what is near a place that opened.
            let rock_then = was.clone();
            let mut near = gone.clone();
            for _ in 0..DEEP {
                let (deep, wide) = (was.clone(), near.clone());
                for y in 0..h {
                    for z in 0..d {
                        let at = |v: &[u32], y: usize, z: usize| if y < h && z < d { v[y * d + z] } else { 0 };
                        let r = y * d + z;
                        let sides = |v: &[u32]| [at(v, y.wrapping_sub(1), z), at(v, y + 1, z), at(v, y, z.wrapping_sub(1)), at(v, y, z + 1)];
                        was[r] = sides(&deep).iter().fold(deep[r] & deep[r] << 1 & deep[r] >> 1, |a, b| a & b);
                        near[r] = sides(&wide).iter().fold(wide[r] | wide[r] << 1 | wide[r] >> 1, |a, b| a | b);
                    }
                }
            }
            for y in 0..h {
                for z in 0..d {
                    let r = y * d + z;
                    let mut may = near[r] & is[r] & if too { !0 } else { !gone[r] };
                    let mut bare = may & was[r];
                    // (What only a chunk beside laid open is still hidden for a client that lacks that one: `Hiding::guess`.)
                    may &= !was[r];
                    while may != 0 {
                        let x = may.trailing_zeros();
                        may &= may - 1;
                        let at = [x as i32, y as i32, z as i32];
                        let hidden = STEPS.iter().all(|s| {
                            let [bx, by, bz]: [i32; 3] = std::array::from_fn(|a| at[a] + s[a]);
                            let beside = (lo[0] + bx) >> 4 != (lo[0] + at[0]) >> 4 || (lo[2] + bz) >> 4 != (lo[2] + at[2]) >> 4;
                            beside || rock_then[by as usize * d + bz as usize] >> bx & 1 != 0
                        });
                        bare |= (hidden as u32) << x;
                    }
                    while bare != 0 {
                        let x = bare.trailing_zeros() as usize;
                        bare &= bare - 1;
                        let state = blocks[place(y, z) + x];
                        if state != KEEP {
                            let p = [lo[0] + x as i32, lo[1] + y as i32, lo[2] + z as i32];
                            out.entry(SectionChange::section_of(p)).or_default().push((SectionChange::pack(p), state, false));
                        }
                    }
                }
            }
        }
        out
    }
}

/// The part of a chunk so far away that lies at the edge of one, along x or z, and where that is in a `Layer`.
fn part(d: i32) -> (Range<usize>, usize) {
    match d {
        -1 => (16 - DEEP..16, 0),
        0 => (0..16, DEEP),
        _ => (0..DEEP, 16 + DEEP),
    }
}

/// The steps to the places a block is hidden by.
static STEPS: std::sync::LazyLock<Vec<[i32; 3]>> = std::sync::LazyLock::new(|| {
    let all = (-D..=D).flat_map(|x| (-D..=D).flat_map(move |y| (-D..=D).map(move |z| [x, y, z])));
    all.filter(|s| s.iter().map(|v| v.abs()).sum::<i32>() <= D).collect()
});

/// The rock of chunk `p` that is not hidden with chunk `n` beside it (None: it may be anything), where it is not what
/// went out for it.
fn laid_open(p: ChunkPos, c: &Chunk, plain: &Plain, n: ChunkPos, beside: Option<&Chunk>, out: &mut Vec<SectionChange>) {
    let to = [n.x - p.x, n.z - p.z];
    let ((xs, x_to), (zs, z_to)) = (part(to[0]), part(to[1]));
    let full = ((1u32 << xs.len()) - 1) << x_to;
    // What is no rock in the other chunk, ...
    let mut open: Vec<Layer> = vec![[0; SIDE]; c.sections.len() * 16];
    let mut rows = [0; 256];
    for (s, layers) in open.as_chunks_mut::<16>().0.iter_mut().enumerate() {
        if !(s.saturating_sub(1)..=s + 1).any(|s| plain.get(s).is_some_and(|&p| p != NONE)) {
            continue;
        }
        match beside.map_or(Some(true), |b| b.sections[s].blocks.which_beside(|v| !rock(v), to, &mut rows)) {
            Some(false) => {}
            Some(true) => layers.iter_mut().for_each(|l| l[z_to..][..zs.len()].fill(full)),
            None => {
                for (l, rows) in layers.iter_mut().zip(rows.as_chunks::<16>().0) {
                    l[z_to..].iter_mut().zip(&rows[zs.clone()]).for_each(|(r, &bits)| *r = (bits as u32) >> xs.start << x_to & full);
                }
            }
        }
    }
    // Layers of a section, and those above and below that count.
    const HIGH: usize = 16 + 2 * DEEP;
    /// Those of section `si` of a chunk's.
    fn layers(of: &[Layer], si: usize) -> [Layer; HIGH] {
        std::array::from_fn(|l| (si * 16 + l).checked_sub(DEEP).and_then(|l| of.get(l)).copied().unwrap_or_default())
    }
    // Rock at this side of the chunk itself, as far as it was asked for. What is around it counts as
    // rock.
    let mut own: Vec<Layer> = Vec::new();
    let mut asked = vec![false; c.sections.len()];
    for (si, &filler) in plain.iter().enumerate().filter(|(_, p)| **p != NONE) {
        let open = layers(&open, si);
        if open.iter().flatten().all(|r| *r == 0) {
            continue;
        }
        // ... and what is as near to that as counts. (With a rim, so as not to ask where it ends.)
        let mut near = [[0u32; SIDE + 2]; HIGH + 2];
        near[1..].iter_mut().zip(&open).for_each(|(n, l)| n[1..=SIDE].copy_from_slice(l));
        for _ in 0..DEEP {
            let was = near;
            for (y, l) in near[1..=HIGH].iter_mut().enumerate() {
                let (below, here, above) = (&was[y], &was[y + 1], &was[y + 2]);
                for z in 1..=SIDE {
                    l[z] = here[z] | here[z] << 1 | here[z] >> 1 | here[z - 1] | here[z + 1] | below[z] | above[z];
                }
            }
        }
        if !near[1 + DEEP..][..16].iter().any(|l| l[1 + DEEP..][..16].iter().any(|r| r >> DEEP & 0xffff != 0)) {
            continue;
        }
        // Of these the blocks that are another than what was sent. What can be seen from within the
        // chunk itself went out as it is.
        let blocks = &c.sections[si].blocks;
        let another = blocks.which_at(|v| v != filler && rock(v), to, &mut rows);
        if another == Some(false) {
            continue;
        }
        if own.is_empty() {
            own.resize(c.sections.len() * 16, [!0; SIDE]);
        }
        let mut rock_there = [0; 256];
        for s in (si.saturating_sub(1)..=si + 1).filter(|&s| s < c.sections.len()) {
            if std::mem::replace(&mut asked[s], true) {
                continue;
            }
            let is = c.sections[s].blocks.which_at(rock, to, &mut rock_there);
            for (l, rows) in own[s * 16..][..16].iter_mut().zip(rock_there.as_chunks::<16>().0) {
                l[DEEP..].iter_mut().zip(rows).for_each(|(r, &bits)| {
                    let bits = is.map_or(bits, |all| if all { !0 } else { 0 });
                    *r = !(0xffff << DEEP) | (bits as u32) << DEEP;
                });
            }
        }
        let mut hidden = layers(&own, si);
        within(&mut hidden);
        let mut told = Vec::new();
        for (l, z) in (0..16).flat_map(|l| (0..16).map(move |z| (l, z))) {
            let mut row = ((near[1 + l + DEEP][1 + z + DEEP] & hidden[l + DEEP][z + DEEP]) >> DEEP) as u16 & if another.is_none() { rows[l << 4 | z] } else { !0 };
            while row != 0 {
                let x = row.trailing_zeros() as usize;
                row &= row - 1;
                told.push((SectionChange::pack([x as i32, (si * 16 + l) as i32, z as i32]), blocks.get(l << 8 | z << 4 | x), false));
            }
        }
        if !told.is_empty() {
            out.push(SectionChange::new([p.x, si as i32 + (min_y() >> 4), p.z], told));
        }
    }
}

/// How far around the eyes of a player nothing is hidden, in cubes of 4x4x4 blocks: at least 12
/// blocks. (Who digs a tunnel as fast as they run is 3 blocks on after half a second, and reaches
/// 5 blocks farther.)
pub const CLOSE: i32 = 3;

/// What a client was told of that is hidden in its chunks.
#[derive(Default)]
pub struct Bared {
    /// The chunks it has in which something is, and which chunks beside them it does not have yet that
    /// were taken to be rock.
    plain: FxHashMap<ChunkPos, (Plain, u16)>,
    /// The cubes in them that it knows as they are: 16 of each layer.
    told: FxHashMap<ChunkPos, Box<[u16]>>,
    /// The cube its player's eyes were in at the last look around.
    at: Option<[i32; 3]>,
}

impl Bared {
    /// The client gets this chunk.
    pub fn sent(&mut self, pos: ChunkPos, hiding: &Hiding) {
        self.told.remove(&pos);
        match &hiding.plain {
            Some(p) => {
                self.plain.insert(pos, (p.clone(), hiding.guess));
                // (Near the player it is to be looked at.)
                if self.at.is_some_and(|a| ((a[0] >> 2) - pos.x).abs() <= 1 && ((a[2] >> 2) - pos.z).abs() <= 1) {
                    self.at = None;
                }
            }
            None => _ = self.plain.remove(&pos),
        }
    }

    /// The client has the chunk no more.
    pub fn gone(&mut self, pos: ChunkPos) {
        self.plain.remove(&pos);
        self.told.remove(&pos);
    }

    /// The client has got the chunk at `pos`, and has those beside it that `has` says: what it is to be
    /// told of as they meet, where one was taken to be rock. The second list is of chunks it must get
    /// again, as nobody has them at hand.
    pub fn meet(&mut self, world: &World, pos: ChunkPos, has: impl Fn(&ChunkPos) -> bool) -> (Vec<SectionChange>, Vec<ChunkPos>) {
        let (mut out, mut again) = Default::default();
        if self.plain.is_empty() {
            return (out, again);
        }
        for (bit, beside) in around(pos).filter(|(_, p)| has(p)) {
            // (The bit for the way back is the one opposite.)
            for (p, bit, n) in [(pos, bit, beside), (beside, 1 << (8 - bit.trailing_zeros()), pos)] {
                let Some((plain, guess)) = self.plain.get_mut(&p).filter(|(_, g)| g & bit != 0) else { continue };
                *guess &= !bit;
                match world.real_chunk(p) {
                    Some(c) => laid_open(p, &c, plain, n, world.glance(n).as_deref(), &mut out),
                    None if !again.contains(&p) => again.push(p),
                    None => {}
                }
            }
        }
        (out, again)
    }

    /// The client has these chunks no more.
    pub fn retain(&mut self, keep: impl Fn(&ChunkPos) -> bool) {
        self.plain.retain(|p, _| keep(p));
        self.told.retain(|p, _| keep(p));
    }

    pub fn clear(&mut self) {
        *self = Bared::default();
    }

    /// What the client is to be told of around its player's eyes.
    pub fn around(&mut self, world: &World, eyes: [f64; 3]) -> Vec<SectionChange> {
        if self.plain.is_empty() {
            return Vec::new();
        }
        let at = eyes.map(|v| v.floor() as i32 >> 2);
        if self.at.replace(at) == Some(at) {
            return Vec::new();
        }
        let near = |v: i32| v - CLOSE..=v + CLOSE;
        // (Those far from the player will be told of again if they come back: chunks are not kept for long.)
        self.tell(world, near(at[1]).flat_map(|y| near(at[2]).flat_map(move |z| near(at[0]).map(move |x| [x, y, z]))))
    }

    /// What it is to be told of as it is shown these blocks (by plugins) that are not there.
    pub fn beside(&mut self, world: &World, shown: impl IntoIterator<Item = ([i32; 3], u16)>) -> Vec<SectionChange> {
        if self.plain.is_empty() {
            return Vec::new();
        }
        let cubes = shown.into_iter().filter(|s| !rock(s.1)).flat_map(|(p, _)| {
            super::reveal::SIDES.iter().map(move |s| std::array::from_fn(|a| (p[a] + s[a]) >> 2))
        });
        self.tell(world, cubes)
    }

    fn tell(&mut self, world: &World, cubes: impl Iterator<Item = [i32; 3]>) -> Vec<SectionChange> {
        let low = min_y() >> 2;
        // By chunk: which cubes.
        let mut new: BTreeMap<(i32, i32), BTreeMap<usize, u16>> = BTreeMap::new();
        for [x, y, z] in cubes {
            let pos = ChunkPos { x: x >> 2, z: z >> 2 };
            let layer = (y - low) as usize;
            let Some((plain, _)) = self.plain.get(&pos) else { continue };
            if y < low || plain.get(layer / 4).is_none_or(|&p| p == NONE) {
                continue;
            }
            let told = self.told.entry(pos).or_insert_with(|| vec![0; plain.len() * 4].into());
            let bit = 1 << ((z & 3) << 2 | x & 3);
            if told[layer] & bit == 0 {
                told[layer] |= bit;
                *new.entry((pos.z, pos.x)).or_default().entry(layer).or_default() |= bit;
            }
        }
        let mut out = Vec::new();
        for ((z, x), layers) in new {
            let pos = ChunkPos { x, z };
            let Some(c) = world.real_chunk(pos) else {
                // (It is told when it is there again.)
                let told = self.told.get_mut(&pos).unwrap();
                layers.iter().for_each(|(&l, bits)| told[l] &= !bits);
                self.at = None;
                continue;
            };
            let (first, last) = (layers.keys().next().unwrap() / 4, layers.keys().next_back().unwrap() / 4);
            let around = world.around(pos);
            let rows = hidden(&c, first..last + 1, |dx, dz| around[((dz + 1) * 3 + dx + 1) as usize].as_deref());
            let plain = &self.plain[&pos].0;
            for section in first..=last {
                let mut blocks = Vec::new();
                for (&l, bits) in layers.range(section * 4..section * 4 + 4) {
                    for (cube, y) in (0..16).filter(|c| bits >> c & 1 != 0).flat_map(|c| (0..4).map(move |y| (c, l * 4 + y))) {
                        for z in (cube >> 2) * 4..(cube >> 2) * 4 + 4 {
                            let x0 = (cube & 3) * 4;
                            let mut row = rows[y - first * 16][z] >> x0 & 15;
                            while row != 0 {
                                let x = x0 + row.trailing_zeros() as usize;
                                row &= row - 1;
                                let state = c.get(x as i32, y as i32, z as i32);
                                if state != plain[section] {
                                    blocks.push((SectionChange::pack([x as i32, y as i32, z as i32]), state, false));
                                }
                            }
                        }
                    }
                }
                if !blocks.is_empty() {
                    out.push(SectionChange::new([pos.x, section as i32 + (min_y() >> 4), pos.z], blocks));
                }
            }
        }
        out
    }
}

/// `leave_out` by looking at every block and all around it, to hold it to.
#[cfg(test)]
pub(super) fn leave_out_slowly<'a>(c: &Chunk, near: impl Fn(i32, i32) -> Option<&'a Chunk>) -> Option<(Chunk, Plain)> {
    let high = c.sections.len() as i32 * 16;
    let is = |[x, y, z]: [i32; 3]| {
        let of = if (x >> 4, z >> 4) == (0, 0) { Some(c) } else { near(x >> 4, z >> 4) };
        (0..high).contains(&y) && of.is_none_or(|c| rock(c.get(x & 15, y, z & 15)))
    };
    let (mut out, mut plain) = (c.clone(), vec![NONE; c.sections.len()]);
    for s in 0..c.sections.len() {
        let hidden = |x: i32, r: i32| STEPS.iter().all(|d| is([x + d[0], s as i32 * 16 + (r >> 4) + d[1], (r & 15) + d[2]]));
        let rows = std::array::from_fn(|r| (0..16).fold(0, |row, x| row | (hidden(x, r as i32) as u16) << x));
        if let Some((blocks, filler)) = c.sections[s].blocks.leave_out_slowly(&rows, BLOCK_MIN_BITS) {
            (out.sections[s].blocks, plain[s]) = (blocks, filler);
        }
    }
    plain.iter().any(|&p| p != NONE).then(|| (out, plain.into()))
}

#[cfg(test)]
mod tests {
    use super::super::chunk::Packed;
    use super::*;
    use crate::data::generated as ids;

    /// A chunk of rock with ores and caves, some of it laid out in cubes.
    fn land(rng: &mut fastrand::Rng) -> Chunk {
        let r = registry();
        let state = |name: &str| r.block(name).unwrap().default;
        let rocks: Vec<u16> = ["stone", "tuff", "deepslate", "granite", "iron_ore", "gravel", "dirt", "andesite", "coal_ore"].iter().map(|n| state(n)).collect();
        let many: Vec<u16> = (0..40).map(|i| ids::STONE + 200 + i * 7).collect();
        let mut c = Chunk::empty(0);
        for s in 0..c.sections.len() {
            let mut palette: Vec<u16> = rocks[..rng.usize(1..=rocks.len())].to_vec();
            let solid = palette.len();
            palette.push(0);
            match rng.u8(..8) {
                0 => c.sections[s].blocks = Blocks::one(palette[0]),
                1 => {}
                kind => {
                    if kind == 2 {
                        palette.extend(&many[..rng.usize(1..40)]);
                    }
                    let open = [0, 0, 1, 6][rng.usize(..4)];
                    let lumps: Vec<u16> = (0..97).map(|_| if rng.u32(..40) < open { rng.usize(solid..palette.len()) } else { rng.usize(..solid) } as u16).collect();
                    let one: Vec<u16> = (0..4096usize)
                        .map(|i| if rng.u32(..2000) < open { solid as u16 } else { lumps[((i & 15) / 4 * 7 + (i >> 8) / 3 * 13 + (i >> 4 & 15) / 5 * 29) % 97] })
                        .collect();
                    c.sections[s].blocks = Blocks::many(palette.clone(), Packed::pack(super::super::chunk::bits_for(palette.len()).max(4), &one));
                }
            }
        }
        if rng.bool() {
            c.settle(None);
        }
        c
    }

    use super::super::chunk::Blocks;

    /// A block that stands free is told from a few looks to hide nothing, one in the rock not to.
    #[test]
    fn what_stands_free_hides_nothing() {
        let mut looks = 0;
        let mut hides = |too, rock: &dyn Fn(i32, i32, i32) -> bool| {
            let mut all = Vec::new();
            looks = 0;
            World::may_hide([5, 0, 0], too, |[x, y, z]| (looks += 1, rock(x - 5, y, z)).1, |q| all.push([q[0] - 5, q[1], q[2]]));
            (all, looks)
        };
        // A row of stones on a floor two blocks thick, as pistons push them.
        let (all, looks) = hides(true, &|_, y, z| (-2..0).contains(&y) || y == 0 && z == 0);
        assert!(all.is_empty() && looks <= 24, "{all:?} after {looks} looks");
        // The same on rock that goes deeper, and beside a wall.
        assert_eq!(hides(false, &|_, y, z| y < 0 || y == 0 && z == 0).0, [[0, -2, 0]]);
        assert!(hides(false, &|_, y, z| (-3..0).contains(&y) || y == 0 && z == 0).0.is_empty());
        assert_eq!(hides(false, &|_, y, z| z >= 2 && (-2..=2).contains(&y) || [y, z] == [0, 0]).0, [[0, 0, 2]]);
        assert!(hides(false, &|_, y, z| z >= 2 && (-2..=1).contains(&y) || [y, z] == [0, 0]).0.is_empty());
        // In a pillar only itself is hidden, as far as can be told from what is above and below.
        let pillar = |x, y, z| [x, z] == [0, 0] && (-2..=2i32).contains(&y);
        assert_eq!(hides(true, &pillar).0, [[0, 0, 0]]);
        assert!(hides(false, &pillar).0.is_empty());
        // In the rock it is all that is near.
        assert_eq!(hides(true, &|_, _, _| true).0.len(), STEPS.len());
    }

    /// What is found many blocks at a time is what one finds looking at each.
    #[test]
    fn hidden_rock_is_what_has_rock_all_around() {
        let mut rng = fastrand::Rng::with_seed(21);
        let (mut buried, mut told) = (0, 0);
        for round in 0..40 {
            let around: [Option<Chunk>; 9] = std::array::from_fn(|i| (i == 4 || rng.u8(..5) > 0).then(|| land(&mut rng)));
            let c = around[4].as_ref().unwrap();
            let near = |dx: i32, dz: i32| around[((dz + 1) * 3 + dx + 1) as usize].as_ref();
            let high = c.sections.len() as i32 * 16;
            // `may`: what one takes for rock besides.
            let is = |[x, y, z]: [i32; 3], may: &dyn Fn(i32, i32) -> bool| {
                (0..high).contains(&y) && (may(x >> 4, z >> 4) || near(x >> 4, z >> 4).is_none_or(|c| rock(c.get(x & 15, y, z & 15))))
            };
            let deep = |at: [i32; 3], may: &dyn Fn(i32, i32) -> bool| STEPS.iter().all(|s| is([at[0] + s[0], at[1] + s[1], at[2] + s[2]], may));
            let first = rng.usize(..c.sections.len());
            let of = first..rng.usize(first..c.sections.len()) + 1;
            let found = hidden(c, of.clone(), near);
            for (l, z) in (0..of.len() * 16).flat_map(|l| (0..16).map(move |z| (l, z))) {
                let row = (0..16).fold(0, |r, x| r | (deep([x, (of.start * 16 + l) as i32, z], &|_, _| false) as u16) << x);
                assert_eq!(found[l][z as usize], row, "round {round}, layer {l}, row {z}");
                buried += row.count_ones();
            }
            let (whole, slowly) = (leave_out(c, near), leave_out_slowly(c, near));
            assert_eq!(whole.is_some(), slowly.is_some());
            if let (Some((a, p)), Some((b, q))) = (whole, slowly) {
                assert!(p == q && a.sections.iter().zip(b.sections.iter()).all(|(a, b)| format!("{:?}", a.blocks) == format!("{:?}", b.blocks)));
            }
            // What a chunk beside it lays open that was taken to be rock.
            let Some((_, plain)) = leave_out(c, |_, _| None) else { continue };
            for (dx, dz) in (0..9).filter(|i| *i != 4).map(|i| (i % 3 - 1, i / 3 - 1)) {
                let (p, n) = (ChunkPos { x: 7, z: -3 }, ChunkPos { x: 7 + dx, z: -3 + dz });
                let mut out = Vec::new();
                laid_open(p, c, &plain, n, near(dx, dz), &mut out);
                let mut want = Vec::new();
                for (si, &filler) in plain.iter().enumerate().filter(|(_, p)| **p != NONE) {
                    let mut blocks = Vec::new();
                    for at in (0..4096).map(|i| [i & 15, si as i32 * 16 + (i >> 8), i >> 4 & 15]) {
                        let state = c.get(at[0], at[1], at[2]);
                        // (A chunk that is not there may be anything.)
                        let reached = |s: &[i32; 3]| {
                            let [x, y, z] = [at[0] + s[0], at[1] + s[1], at[2] + s[2]];
                            (x >> 4, z >> 4) == (dx, dz) && (0..high).contains(&y) && near(dx, dz).is_none_or(|c| !rock(c.get(x & 15, y, z & 15)))
                        };
                        if state != filler && deep(at, &|x, z| (x, z) != (0, 0)) && STEPS.iter().any(reached) {
                            blocks.push((SectionChange::pack(at), state, false));
                        }
                    }
                    if !blocks.is_empty() {
                        told += blocks.len();
                        want.push(SectionChange::new([p.x, si as i32 + (min_y() >> 4), p.z], blocks));
                    }
                }
                assert_eq!(format!("{out:?}"), format!("{want:?}"), "round {round}, beside {dx} {dz}");
            }
        }
        assert!(buried > 100_000 && told > 1_000, "{buried} {told}");
    }
}
