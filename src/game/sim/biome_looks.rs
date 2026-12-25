//! Biomes that put on another look (`data::biome_looks`), as plugins say. What players have on
//! their screens follows bit by bit, what is nearest to somebody first: a Bedrock client is sent
//! the chunks again, and drawing one anew is work for either edition.

use super::*;
use crate::data::biome_looks::{self, Look};
use crate::game::command_out::CmdEvent;
use crate::plugin as pl;
use crate::plugin::deeds::Deed;

/// Chunks whose biomes players are to see anew.
#[derive(Default)]
pub(super) struct Repaint {
    /// The next ones last.
    left: Vec<(Dim, ChunkPos)>,
    each_tick: usize,
    /// The biomes that have changed.
    biomes: Vec<u8>,
}

/// No tick shows fewer.
const LEAST: usize = 16;
/// However many there are, they are done after so many ticks.
const MOST_TICKS: usize = 200;

impl Sim {
    pub(super) fn plug_wear_looks(&mut self, what: &[(u8, u16)]) {
        let mut changed = biome_looks::wear(what);
        if changed.is_empty() {
            return;
        }
        let r = &mut self.repaint;
        // (What was not shown yet of the last time is looked at again as well.)
        changed.append(&mut r.biomes);
        changed.sort_unstable();
        changed.dedup();
        r.biomes = changed;
        r.left.clear();
        for d in Dim::all().filter(|d| d.there()) {
            let near: Vec<ChunkPos> = self.players.all().filter(|p| p.snap.dim == d).map(|p| ChunkPos::of_block(p.snap.pos.x.floor() as i32, p.snap.pos.z.floor() as i32)).collect();
            let chunks = self.worlds.get(d).looks_changed();
            let far = |c: &ChunkPos| near.iter().map(|p| (p.x - c.x).abs().max((p.z - c.z).abs())).min().filter(|n| *n <= crate::world::far::MAX_VIEW as i32 + 2);
            let mut seen: Vec<(i32, ChunkPos)> = chunks.into_iter().filter_map(|c| Some((far(&c)?, c))).collect();
            seen.sort_unstable_by_key(|(far, c)| (std::cmp::Reverse(*far), c.x, c.z));
            seen.dedup();
            r.left.extend(seen.into_iter().map(|(_, c)| (d, c)));
        }
        r.each_tick = r.left.len().div_ceil(MOST_TICKS).max(LEAST);
    }

    pub(super) fn tick_repaint(&mut self) {
        let r = &mut self.repaint;
        if r.left.is_empty() {
            r.biomes.clear();
            return;
        }
        let now = r.left.split_off(r.left.len().saturating_sub(r.each_tick));
        for d in Dim::all() {
            let world = self.worlds.get(d);
            let here = now.iter().rev().filter(|(of, _)| *of == d);
            let list: Vec<(ChunkPos, Vec<u8>)> = here.filter_map(|(_, p)| Some((*p, world.biomes_with(*p, |b| self.repaint.biomes.contains(&b))?))).collect();
            if list.is_empty() {
                continue;
            }
            let ev = Arc::new(Event::Cmd(Arc::new(CmdEvent::ChunkBiomes(list))));
            for p in self.players.all().filter(|p| p.snap.dim == d) {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    pub(super) fn plug_biome_looks(&self) -> Vec<pl::BiomeLook> {
        let full = crate::data::start_files::full;
        let one = |l: &'static Look| pl::BiomeLook { name: l.file.id.clone(), biome: full(&l.file.of), worn: biome_looks::worn(l.of).is_some_and(|w| std::ptr::eq(w, l)) };
        biome_looks::all().map(one).collect()
    }

    pub(super) fn undo_look(&mut self, deed: Deed) {
        if let Deed::BiomeLook(b) = deed {
            self.plug_wear_looks(&[(b, 0)]);
        }
    }
}
