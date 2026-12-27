//! Land plugins put back as it was the first time (plugin API 0.121, `renew-land`). It is made anew
//! beside the world (`world/renew.rs`); some chunks of it are put into the world each tick.

use super::mobs::LandDice;
use super::plugin_areas::Put;
use super::*;
use crate::command::args::BlockInput;
use crate::game::command_out::CmdEvent;
use crate::nbt::Tag;
use crate::plugin as pl;
use crate::world::chunk::{Chunk, Inside};
use crate::world::renew::Renewal;

/// How many chunks a plugin can have made anew at a time.
const MOST: usize = 1024;
/// How many times it can ask before that is done.
const TIMES: usize = 8;
/// How many chunks are put back in one tick.
const A_TICK: usize = 4;

fn corners(chunk: ChunkPos, lo: [i32; 3], hi: [i32; 3]) -> ([i32; 3], [i32; 3]) {
    let (x, z) = (chunk.x * 16, chunk.z * 16);
    ([lo[0].max(x), lo[1], lo[2].max(z)], [hi[0].min(x + 15), hi[1], hi[2].min(z + 15)])
}

fn inside(p: [i32; 3], lo: [i32; 3], hi: [i32; 3]) -> bool {
    (0..3).all(|i| (lo[i]..=hi[i]).contains(&p[i]))
}

impl Sim {
    pub(super) fn plug_renew_land(&mut self, plugin: &str, from: pl::BlockPos, to: pl::BlockPos, entities: bool) -> Result<u32, String> {
        if from.dimension != to.dimension {
            return Err("the corners are in two dimensions".into());
        }
        let dim = plugins::game_dim(from.dimension);
        if !dim.there() || self.plugins.doomed.contains(&dim) {
            return Err(format!("this world has no {}", dim.key()));
        }
        let (a, b) = ([from.x, from.y, from.z], [to.x, to.y, to.z]);
        let (lo, hi) = ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])));
        if lo[1] < dim.min_y() || hi[1] >= dim.max_y() || [lo[0], lo[2], hi[0], hi[2]].iter().any(|v| v.unsigned_abs() >= 30_000_000) {
            return Err("outside the world".into());
        }
        let world = self.worlds.get(dim).clone();
        let wide = |i: usize| ((hi[i] >> 4) - (lo[i] >> 4)) as usize + 1;
        let many = wide(0).saturating_mul(wide(2));
        if many > MOST {
            return Err(format!("{many} chunks are too many at a time: at most {MOST}"));
        }
        if self.plugins.renewals.iter().filter(|r| r.plugin == plugin).count() >= TIMES {
            return Err(format!("{TIMES} pieces of land are being made anew for this plugin already"));
        }
        // What nobody has been to yet is as it will be anyway.
        let mut saved: HashMap<(i32, i32), HashSet<ChunkPos>> = HashMap::new();
        let mut chunks = Vec::new();
        for z in lo[2] >> 4..=hi[2] >> 4 {
            for x in lo[0] >> 4..=hi[0] >> 4 {
                let pos = ChunkPos { x, z };
                let region = (x >> 5, z >> 5);
                if world.is_loaded(pos) || saved.entry(region).or_insert_with(|| world.saved_chunks(region.0, region.1).into_iter().collect()).contains(&pos) {
                    chunks.push(pos);
                }
            }
        }
        self.plugins.next_renewal += 1;
        let number = self.plugins.next_renewal;
        let land = Renewal::start(&world, chunks.clone());
        self.plugins.renewals.push(pl::Renewing { plugin: plugin.to_string(), number, dim, lo, hi, entities, land, left: chunks.into(), changed: 0 });
        Ok(number)
    }

    /// Put back what is made by now.
    pub(super) fn plugin_renew_tick(&mut self) {
        let back = self.place();
        let (mut room, mut over) = (A_TICK, Vec::new());
        for mut r in std::mem::take(&mut self.plugins.renewals) {
            let gone = !r.dim.there() || self.plugins.doomed.contains(&r.dim);
            while !gone && room > 0 && r.land.failed().is_none() {
                let Some(&pos) = r.left.front().filter(|p| r.land.has(**p)) else { break };
                let corner = [pos.x as f64 * 16.0, pos.z as f64 * 16.0];
                if !self.goes_between(r.dim, corner, corner.map(|v| v + 15.0)) || self.dim() != r.dim {
                    self.enter(r.dim);
                }
                if !self.world.load_if_ready(pos) || r.entities && !self.entities_loaded((pos.x, pos.z)) {
                    break;
                }
                r.left.pop_front();
                room -= 1;
                if let Some(new) = r.land.take(pos) {
                    r.changed += self.renew_chunk(&r, pos, &new);
                }
            }
            match r.land.failed() {
                _ if gone => over.push((r.plugin, r.number, Err("the world is gone".to_string()))),
                Some(e) => over.push((r.plugin, r.number, Err(e.to_string()))),
                None if r.left.is_empty() => over.push((r.plugin, r.number, Ok(r.changed))),
                None => self.plugins.renewals.push(r),
            }
        }
        self.go_back(back);
        for (plugin, number, how) in over {
            self.with_plugins(|rt, h| rt.on_land_renewed(h, &plugin, number, how.as_ref().map(|n| *n).map_err(String::as_str)));
        }
    }

    fn renew_chunk(&mut self, r: &pl::Renewing, pos: ChunkPos, new: &Chunk) -> u32 {
        let (lo, hi) = corners(pos, r.lo, r.hi);
        let bottom = crate::world::min_y();
        let mut put = Put::default();
        self.put_into_chunk(pos, lo, hi, &mut put, |a, b, blocks| {
            let mut all = [0; 4096];
            match new.sections[((a[1] - bottom) >> 4) as usize].blocks.look() {
                Inside::One(v) => all.fill(v),
                Inside::Many(palette, idx) => {
                    idx.unpack(&mut all);
                    all.iter_mut().for_each(|v| *v = palette[*v as usize]);
                }
            }
            for y in a[1]..=b[1] {
                for z in a[2]..=b[2] {
                    let row = (y as usize & 15) << 8 | (z as usize & 15) << 4;
                    let xs = row | a[0] as usize & 15..=row | b[0] as usize & 15;
                    blocks[xs.clone()].copy_from_slice(&all[xs]);
                }
            }
        });
        // What is in the chests, what a spawner calls, what a sign says.
        for (&key, data) in &new.block_entities {
            let p = [pos.x * 16 + (key & 15) as i32, bottom + (key >> 8) as i32, pos.z * 16 + (key >> 4 & 15) as i32];
            if inside(p, lo, hi) {
                let state = new.get(p[0] & 15, p[1] - bottom, p[2] & 15);
                self.place_input(&BlockInput { state, props: Vec::new(), nbt: Some(data.clone()) }, p, true);
            }
        }
        self.world.renew_ticks(pos, new, lo, hi);
        let biomes = self.world.fill_biomes(pos, |x, y, z, now| if inside([x, y, z], lo, hi) { new.biome(x, y, z) } else { now });
        if biomes.is_some_and(|n| n > 0)
            && let Some(data) = self.world.java_biomes(pos)
        {
            self.broadcast(Event::Cmd(Arc::new(CmdEvent::ChunkBiomes(vec![(pos, data)]))));
        }
        if r.entities
            && let Some(Tag::List(_, came)) = new.extra.see().get("entities")
        {
            let mut dice = LandDice::default();
            for c in came.iter().filter_map(Tag::as_compound) {
                let at = c.list("Pos").and_then(|p| Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?, p.get(2)?.as_f64()?]));
                if at.is_some_and(|p| inside(p.map(|v| v.floor() as i32), lo, hi)) {
                    self.add_with_land(c, &mut dice);
                }
            }
        }
        self.all_is_put(put)
    }
}
