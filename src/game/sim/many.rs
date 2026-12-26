//! Many blocks put down one after the other, as `/fill` and plugins do it. Vanilla tells all six
//! neighbours of every block, twice, and in the middle of a wall of stone none of them does
//! anything with it. Here a box is read once, and a block that is known to leave everything around
//! it as it is only goes on a list; the listed ones go into the world by whole sections
//! (`World::set_section`). Before anything that does react has its turn, the list is written: it
//! finds the world just as it would be had they gone one by one, and what it changes itself is
//! read again. So the outcome is vanilla's, block for block, whatever there is in the box.

use super::update::{P, SHAPE_ORDER, hears, rel};
use super::*;
use crate::command::args::BlockInput;
use crate::data::blocks::flag;
use crate::game::kind::{self, Kind};
use crate::world::bulk::KEEP;

/// The block does nothing when it comes or goes, and nothing when one beside it does.
const SILENT: u8 = 1;
/// But for one thing: whether it is snowy follows the block above.
const GROUND: u8 = 2;
/// It is snowy.
const SNOWY: u8 = 4;

/// Boxes with more places than this (and those around them) are not read at once.
const MOST: usize = 1 << 25;
/// Fewer places than this are not worth reading a box.
const FEW: usize = 32;
/// Up to so many blocks of a section go in one by one: it takes as long to write it anew.
const SINGLE: usize = 24;

fn silent_table() -> &'static [u8] {
    static T: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let r = registry();
        let plain = plugin_areas::plain();
        let of = |s: u16| {
            let b = r.block_of(s);
            // (Vanilla keeps no cave air in an empty section: that is left to `set_block`.)
            if !plain[s as usize] || !matches!(kind::of(s), Kind::Air | Kind::Other) || hears(s) || r.info(s).has(flag::WHOLE) || matches!(b.name, "cave_air" | "void_air") {
                return 0;
            }
            match crate::data::items::block_extra(kind::block(s)).class {
                "AirBlock" | "Block" | "RotatedPillarBlock" | "HayBlock" | "TransparentBlock" | "HalfTransparentBlock" | "StainedGlassBlock" | "TintedGlassBlock" | "IceBlock" | "SlimeBlock" | "HoneyBlock"
                | "DropExperienceBlock" | "NetherrackBlock" | "NyliumBlock" | "MudBlock" | "CryingObsidianBlock" | "AmethystBlock" | "BuddingAmethystBlock" | "WeatheringCopperFullBlock" | "BarrierBlock"
                | "BonemealableFeaturePlacerBlock" | "CraftingTableBlock" | "GlazedTerracottaBlock" | "RootedDirtBlock" | "PowderSnowBlock" | "WaterloggedTransparentBlock" | "WeatheringCopperGrateBlock" | "SlabBlock"
                | "WeatheringCopperSlabBlock"
                    if crate::data::behavior::fluid(s).0 == 0 =>
                {
                    SILENT
                }
                "GrassBlock" | "MyceliumBlock" | "SnowyBlock" => SILENT | GROUND | if kind::get_bool(s, "snowy") { SNOWY } else { 0 },
                _ => 0,
            }
        };
        (0..r.state_count()).map(|s| of(s as u16)).collect()
    })
}

/// Whether the block does nothing when it comes or goes, nor when one beside it does.
#[cfg(test)]
pub(super) fn is_silent(state: u16) -> bool {
    silent_table()[state as usize] & SILENT != 0
}

#[cfg(test)]
thread_local! {
    /// Every block goes the long way.
    pub(super) static ONE_BY_ONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// (Which blocks are snow is for the data packs to say.)
fn is_snow(state: u16) -> bool {
    crate::game::place::in_tag("snow", state)
}

/// Blocks of a box that are put down one after the other.
pub(super) struct Many {
    /// The lowest corner of what was read: the box and one block around it.
    lo: P,
    size: [usize; 3],
    /// What is there now, those on the list included (`KEEP`: not known). Empty: nothing was read,
    /// every block goes the long way.
    now: Vec<u16>,
    /// Nobody around is told, and no block looks around when it is put down.
    strict: bool,
    /// On the list: put down here and not yet in the world, with where it is in `now` and what was
    /// there.
    listed: Vec<(P, u32, u16)>,
    /// All that were put down.
    put: Vec<(P, u16)>,
    /// Up to this change of the world's `now` is right.
    known: u64,
    /// Some of them were not silent.
    loud: bool,
}

impl Many {
    /// For the blocks from `lo` to `hi`. `may`: nothing speaks against putting them down together
    /// (who reads or changes the world in between has to call `write` first).
    pub(super) fn new(sim: &Sim, lo: P, hi: P, strict: bool, may: bool) -> Many {
        let size = [0, 1, 2].map(|i| (hi[i] - lo[i]) as usize + 3);
        let lo = lo.map(|v| v - 1);
        let mut m = Many { lo, size, now: Vec::new(), strict, listed: Vec::new(), put: Vec::new(), known: 0, loud: false };
        let places = size.iter().try_fold(1usize, |n, &s| n.checked_mul(s)).unwrap_or(usize::MAX);
        let few = size.iter().map(|s| s - 2).fold(1, usize::saturating_mul) < FEW;
        let may = may && !few && places <= MOST && sim.helper.is_none() && !sim.world.is_debug() && !sim.plugins.wants(crate::plugin::Ev::BlockChange) && !sim.debug.wants(debug_views::UPDATES);
        #[cfg(test)]
        let may = may && !ONE_BY_ONE.get();
        if may {
            m.read(sim);
        }
        m
    }

    fn read(&mut self, sim: &Sim) {
        let hi = [0, 1, 2].map(|i| self.lo[i] + self.size[i] as i32 - 1);
        self.now.resize(self.size.iter().product(), KEEP);
        self.known = sim.world.block_changes();
        sim.world.read_box(self.lo, hi, &mut self.now);
    }

    /// x runs fastest, then z, then y.
    #[inline]
    fn at(&self, p: P) -> Option<usize> {
        let (x, y, z) = (p[0].wrapping_sub(self.lo[0]) as usize, p[1].wrapping_sub(self.lo[1]) as usize, p[2].wrapping_sub(self.lo[2]) as usize);
        (x < self.size[0] && y < self.size[1] && z < self.size[2]).then(|| (y * self.size[2] + z) * self.size[0] + x)
    }

    /// The block there, with those that are on the list.
    #[inline]
    pub(super) fn block(&self, sim: &Sim, p: P) -> u16 {
        match self.at(p).and_then(|i| self.now.get(i)) {
            Some(&s) if s != KEEP => s,
            _ => sim.world.get_block(p[0], p[1], p[2]),
        }
    }

    /// Whether putting `new` there in the place of `old` leaves everything around as it is, and
    /// itself as well.
    #[inline]
    fn nobody_reacts(&self, i: usize, old: u16, new: u16) -> bool {
        let t = silent_table();
        let what = |s: u16| if s == KEEP { 0 } else { t[s as usize] };
        let kind = what(new);
        if what(old) & kind & SILENT == 0 {
            return false;
        }
        if self.strict {
            return true;
        }
        let layer = self.size[0] * self.size[2];
        let (below, above) = (self.now[i - layer], self.now[i + layer]);
        let sides = [i - 1, i + 1, i - self.size[0], i + self.size[0]].iter().fold(SILENT, |k, &n| k & what(self.now[n]));
        if sides & what(below) & what(above) & SILENT == 0 {
            return false;
        }
        (what(below) & GROUND == 0 || (what(below) & SNOWY != 0) == is_snow(new)) && (kind & GROUND == 0 || (kind & SNOWY != 0) == is_snow(above))
    }

    /// `Sim::place_input`. False if nothing changed.
    pub(super) fn place(&mut self, sim: &mut Sim, b: &BlockInput, p: P) -> bool {
        let at = if self.now.is_empty() || b.nbt.is_some() { None } else { self.at(p) };
        if let Some(i) = at
            && self.now[i] != KEEP
            && self.nobody_reacts(i, self.now[i], b.state)
        {
            let old = std::mem::replace(&mut self.now[i], b.state);
            if old != b.state {
                self.listed.push((p, i as u32, old));
                self.put.push((p, old));
            }
            return old != b.state;
        }
        self.write(sim);
        let old = sim.world.get_block(p[0], p[1], p[2]);
        let done = sim.place_input(b, p, self.strict);
        self.loud = true;
        self.catch_up(sim);
        if done {
            self.put.push((p, old));
        }
        done
    }

    /// The last one took the place of `old`, which was broken just before: what `old` tells the
    /// blocks around it when it goes, it tells them once more at the end.
    pub(super) fn after(&mut self, old: u16) {
        if let Some(last) = self.put.last_mut() {
            last.1 = old;
        }
    }

    /// Whether these can go into the world together, as `Sim::lay_blocks` lays them: each place
    /// is a barrier until its block has its turn, and then nobody around does anything. If so,
    /// they are put on the list.
    fn lay(&mut self, cells: &[(P, u16)]) -> bool {
        let t = silent_table();
        let silent = |s: u16| s != KEEP && t[s as usize] & SILENT != 0;
        let barrier = kind::default_state("barrier");
        self.listed.reserve(cells.len());
        for &(p, state) in cells {
            let Some(i) = self.at(p) else { return false };
            let old = std::mem::replace(&mut self.now[i], barrier);
            // (A barrier: a real one, or the place is among them twice.)
            if !silent(old) || !silent(state) || old == barrier || state == barrier {
                return false;
            }
            self.listed.push((p, i as u32, old));
        }
        let layer = self.size[0] * self.size[2];
        for &(p, state) in cells {
            let i = self.at(p).expect("it was there just now");
            let around = [i - 1, i + 1, i - self.size[0], i + self.size[0], i - layer, i + layer];
            let below = self.now[i - layer];
            if !self.strict && (!around.iter().all(|&n| silent(self.now[n])) || t[below as usize] & GROUND != 0 && (t[below as usize] & SNOWY != 0) != is_snow(state)) {
                return false;
            }
            self.now[i] = state;
        }
        true
    }

    /// What is on the list goes into the world.
    pub(super) fn write(&mut self, sim: &mut Sim) {
        if self.listed.is_empty() {
            return;
        }
        let listed = std::mem::take(&mut self.listed);
        // By section, each with the places in it.
        let mut sections: Vec<(P, Vec<(u16, u16)>)> = Vec::new();
        let mut index: rustc_hash::FxHashMap<P, usize> = Default::default();
        let mut last = (P::default(), usize::MAX);
        for &(p, i, old) in &listed {
            let section = p.map(|v| v >> 4);
            if last.1 == usize::MAX || last.0 != section {
                let n = *index.entry(section).or_insert_with(|| {
                    sections.push((section, Vec::new()));
                    sections.len() - 1
                });
                last = (section, n);
            }
            let place = (p[1] as u16 & 15) << 8 | (p[2] as u16 & 15) << 4 | p[0] as u16 & 15;
            let new = self.now[i as usize];
            if new != old {
                sections[last.1].1.push((place, new));
            }
        }
        for (at, blocks) in sections {
            if blocks.len() <= SINGLE {
                for (i, s) in blocks {
                    sim.world.set_block(at[0] * 16 + (i as i32 & 15), at[1] * 16 + (i as i32 >> 8), at[2] * 16 + (i as i32 >> 4 & 15), s);
                }
                continue;
            }
            let mut new = [KEEP; 4096];
            blocks.iter().for_each(|&(i, s)| new[i as usize] = s);
            let done = sim.world.set_section(ChunkPos { x: at[0], z: at[2] }, at[1], &new, plugin_areas::plain());
            debug_assert!(done.left.is_empty() && done.was.len() == blocks.len(), "not all of them are plain");
        }
        sim.eng.pending.reserve(listed.len());
        for &(p, i, old) in &listed {
            sim.noted_as_changed(p, old, self.now[i as usize]);
            sim.mark_changed(p);
        }
        self.known = sim.world.block_changes();
        // (Room for the next ones.)
        self.listed = listed;
        self.listed.clear();
    }

    /// Something else changed blocks: read those again.
    fn catch_up(&mut self, sim: &Sim) {
        if self.now.is_empty() || sim.world.block_changes() == self.known {
            return;
        }
        match sim.world.blocks_changed_since(self.known) {
            Some(changed) => {
                for p in changed {
                    if let Some(i) = self.at(p) {
                        self.now[i] = sim.world.get_block(p[0], p[1], p[2]);
                    }
                }
                self.known = sim.world.block_changes();
            }
            None => self.read(sim),
        }
    }

    /// All are in place: the blocks around them hear of it, unless there is nobody who would do
    /// anything (`Sim::update_neighbours_on_block_set`).
    pub(super) fn finish(mut self, sim: &mut Sim) {
        self.write(sim);
        if self.strict || !self.loud && !self.now.is_empty() {
            return;
        }
        let t = silent_table();
        for (p, old) in std::mem::take(&mut self.put) {
            if !self.now.is_empty() && t[old as usize] & SILENT != 0 {
                let silent = |p: P| self.at(p).map(|i| self.now[i]).is_some_and(|s| s != KEEP && t[s as usize] & SILENT != 0);
                if silent(p) && SHAPE_ORDER.iter().all(|&d| silent(rel(p, d))) {
                    continue;
                }
            }
            sim.update_neighbours_on_block_set(p, old);
            self.catch_up(sim);
        }
    }
}

impl Sim {
    /// `lay_blocks` for blocks nobody around does anything about, in the order they are laid.
    /// False: there are others among them, and nothing was done.
    pub(super) fn lay_silently(&mut self, cells: &[(P, u16)], strict: bool) -> bool {
        // (The history has two notes of each block laid the long way.)
        if cells.len() < FEW || self.keeps_history() {
            return false;
        }
        let (lo, hi) = cells.iter().fold(([i32::MAX; 3], [i32::MIN; 3]), |(lo, hi), (p, _)| ([0, 1, 2].map(|i| lo[i].min(p[i])), [0, 1, 2].map(|i| hi[i].max(p[i]))));
        // (Not to read a large box for a few blocks here and there in it.)
        if [0, 1, 2].iter().map(|&i| hi[i].abs_diff(lo[i]) as usize + 1).fold(1, usize::saturating_mul) > cells.len() * 8 {
            return false;
        }
        let mut many = Many::new(self, lo, hi, strict, true);
        if many.now.is_empty() || !many.lay(cells) {
            return false;
        }
        // (The barriers come first, from the last to the first, and are what is told.)
        many.listed.reverse();
        many.write(self);
        true
    }
}
