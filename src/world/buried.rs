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
use super::chunk::{BLOCK_MIN_BITS, Blocks, Chunk, Inside, Section};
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
    for dz in -1..=1i32 {
        for dx in -1..=1i32 {
            // The part of it that is asked for, and where that lies.
            let ((xs, x_to), (zs, z_to)) = (part(dx), part(dz));
            let full = ((1u32 << xs.len()) - 1) << x_to;
            let Some(from) = (if (dx, dz) == (0, 0) { Some(c) } else { near(dx, dz) }) else {
                all.iter_mut().for_each(|l| l[z_to..][..zs.len()].iter_mut().for_each(|r| *r |= full));
                continue;
            };
            for (s, layers) in from.sections.range(of.clone()).zip(all.chunks_exact_mut(16)) {
                let (palette, idx) = match s.blocks.look() {
                    Inside::One(v) => (vec![rock(v)], None),
                    Inside::Many(palette, idx) => (palette.iter().map(|&v| rock(v)).collect::<Vec<_>>(), Some(idx)),
                };
                if !palette.contains(&true) {
                    continue;
                }
                if !palette.contains(&false) {
                    layers.iter_mut().for_each(|l| l[z_to..][..zs.len()].iter_mut().for_each(|r| *r |= full));
                    continue;
                }
                let idx = idx.unwrap();
                if dx == 0 && dz == 0 {
                    let mut v = [0; 4096];
                    idx.unpack(&mut v);
                    for (l, v) in layers.iter_mut().zip(v.chunks_exact(256)) {
                        for (r, v) in l[z_to..].iter_mut().zip(v.chunks_exact(16)) {
                            *r |= v.iter().enumerate().fold(0u32, |r, (x, &p)| r | (palette[p as usize] as u32) << x) << x_to;
                        }
                    }
                } else {
                    for (y, l) in layers.iter_mut().enumerate() {
                        for z in zs.clone() {
                            for x in xs.clone() {
                                l[z - zs.start + z_to] |= (palette[idx.get(y << 8 | z << 4 | x) as usize] as u32) << (x - xs.start + x_to);
                            }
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
    for (i, rows) in hidden.chunks_exact(16).enumerate().map(|(i, r)| (i + first, r)) {
        let s = &c.sections[i];
        let Inside::Many(palette, idx) = s.blocks.look() else { continue };
        if rows.iter().flatten().all(|&r| r == 0) {
            continue;
        }
        let mut at = [0; 4096];
        idx.unpack(&mut at);
        // How often each block is there: hidden, and where it can be seen.
        let (mut deep, mut seen) = (vec![0u32; palette.len()], vec![0u32; palette.len()]);
        for (row, at) in rows.iter().flatten().zip(at.chunks_exact(16)) {
            match row {
                0 => at.iter().for_each(|&p| seen[p as usize] += 1),
                &row => at.iter().enumerate().for_each(|(x, &p)| if row >> x & 1 != 0 { deep[p as usize] += 1 } else { seen[p as usize] += 1 }),
            }
        }
        if deep.iter().filter(|&&n| n > 0).count() < 2 {
            continue;
        }
        let most = (0..deep.len()).max_by_key(|&p| (deep[p], std::cmp::Reverse(p))).unwrap();
        // (What is not to be seen any more leaves the palette.)
        let (mut place, mut left) = (vec![0u16; palette.len()], Vec::new());
        for (p, &state) in palette.iter().enumerate() {
            if seen[p] > 0 || p == most {
                place[p] = left.len() as u16;
                left.push(state);
            }
        }
        for (row, at) in rows.iter().flatten().zip(at.chunks_exact_mut(16)) {
            for (x, p) in at.iter_mut().enumerate() {
                *p = place[if row >> x & 1 != 0 { most } else { *p as usize }];
            }
        }
        let filler = palette[most];
        let (out, plain) = out.get_or_insert_with(|| (c.clone(), vec![NONE; c.sections.len()]));
        plain[i] = filler;
        out.sections[i].blocks = if left.len() == 1 { Blocks::one(filler) } else { Blocks::from_compact(left, Some(at.to_vec()), BLOCK_MIN_BITS) };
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

    /// What would lie hidden no more if there were no rock at these places. `too`: with what is hidden there itself.
    pub fn bared_by(&self, opened: &[[i32; 3]], too: bool) -> Vec<SectionChange> {
        if !self.buries() {
            return Vec::new();
        }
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
        out.into_iter()
            .map(|(section, mut blocks)| {
                blocks.sort_unstable();
                blocks.dedup();
                SectionChange::new(section, blocks)
            })
            .collect()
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
    let ((xs, x_to), (zs, z_to)) = (part(n.x - p.x), part(n.z - p.z));
    let full = ((1u32 << xs.len()) - 1) << x_to;
    let inside = 0xffffu32 << DEEP;
    // Layers of a section, and those above and below that count.
    const HIGH: usize = 16 + 2 * DEEP;
    let high = c.sections.len() * 16;
    for (si, &filler) in plain.iter().enumerate().filter(|(_, p)| **p != NONE) {
        // What is no rock in the other chunk, ...
        let mut near = [[0u32; SIDE]; HIGH];
        for of in (si.saturating_sub(1)..=si + 1).filter(|i| *i < c.sections.len()) {
            let look = beside.map(|b| b.sections[of].blocks.look());
            let (open, idx) = match &look {
                None => (vec![true], None),
                Some(Inside::One(v)) => (vec![!rock(*v)], None),
                Some(Inside::Many(palette, idx)) => (palette.iter().map(|&v| !rock(v)).collect(), Some(idx)),
            };
            if !open.contains(&true) {
                continue;
            }
            for y in 0..16 {
                let Some(l) = (of * 16 + y + DEEP).checked_sub(si * 16).and_then(|l| near.get_mut(l)) else { continue };
                for z in zs.clone() {
                    l[z - zs.start + z_to] = match idx {
                        None => full,
                        Some(idx) => xs.clone().fold(0, |r, x| r | (open[idx.get(y << 8 | z << 4 | x) as usize] as u32) << (x - xs.start + x_to)),
                    };
                }
            }
        }
        if near.iter().flatten().all(|r| *r == 0) {
            continue;
        }
        // ... and what is as near to that as counts.
        for _ in 0..DEEP {
            let was = near;
            for (y, l) in near.iter_mut().enumerate() {
                for (z, r) in l.iter_mut().enumerate() {
                    let at = |y: usize, z: usize| was.get(y).and_then(|l| l.get(z)).copied().unwrap_or(0);
                    *r |= *r << 1 | *r >> 1 | at(y.wrapping_sub(1), z) | at(y + 1, z) | at(y, z.wrapping_sub(1)) | at(y, z + 1);
                }
            }
        }
        // (What can be seen from within the chunk itself went out as it is.)
        let seen = |[x, y, z]: [i32; 3]| (0..16).contains(&x) && (0..16).contains(&z) && (0..high as i32).contains(&y) && !rock(c.get(x, y, z));
        let mut blocks = Vec::new();
        for (l, z) in (0..16).flat_map(|l| (0..16).map(move |z| (l, z))) {
            let mut row = near[l + DEEP][z + DEEP] & inside;
            while row != 0 {
                let at = [row.trailing_zeros() as i32 - D, (si * 16 + l) as i32, z as i32];
                row &= row - 1;
                let state = c.get(at[0], at[1], at[2]);
                if state != filler && rock(state) && !STEPS.iter().any(|s| seen([at[0] + s[0], at[1] + s[1], at[2] + s[2]])) {
                    blocks.push((SectionChange::pack(at), state, false));
                }
            }
        }
        if !blocks.is_empty() {
            out.push(SectionChange::new([p.x, si as i32 + (min_y() >> 4), p.z], blocks));
        }
    }
}

/// How far around the eyes of a player nothing is hidden, in cubes of 4x4x4 blocks: at least 12
/// blocks. (Who digs a tunnel as fast as they run is 3 blocks on after half a second, and reaches
/// 5 blocks farther.)
const CLOSE: i32 = 3;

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
