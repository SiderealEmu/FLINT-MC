//! `/fillbiome` (vanilla `FillBiomeCommand`): biomes are per block in 26.x, so the count
//! is of blocks whose biome changed.

use super::*;
use crate::game::command_out::CmdEvent;

impl Sim {
    pub(super) fn cmd_fillbiome(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let from = self.arg_loaded_pos(a, "from", src)?;
        let to = self.arg_loaded_pos(a, "to", src)?;
        let r = registry();
        let biome = a.str("biome").and_then(|id| r.biome(id)).ok_or_else(|| CmdError::key("argument.id.invalid"))?;
        // `replace <filter>`: a biome or a biome tag.
        let filter: Option<Vec<u8>> = match a.get("filter") {
            Some(Arg::Id(id)) => Some(r.biome(id).into_iter().collect()),
            Some(Arg::TagId(t)) => Some(super::locate::tag_entries("worldgen/biome", t).unwrap_or_default().iter().filter_map(|n| r.biome(n)).collect()),
            _ => None,
        };
        let min = [from[0].min(to[0]), from[1].min(to[1]), from[2].min(to[2])];
        let max = [from[0].max(to[0]), from[1].max(to[1]), from[2].max(to[2])];
        let volume = (max[0] - min[0] + 1) as i64 * (max[1] - min[1] + 1) as i64 * (max[2] - min[2] + 1) as i64;
        let limit = self.rules.int("max_block_modifications") as i64;
        if volume > limit {
            return Err(CmdError::tr("commands.fillbiome.toobig", vec![t(&limit.to_string()), t(&volume.to_string())]));
        }
        let mut chunks = Vec::new();
        for cz in min[2] >> 4..=max[2] >> 4 {
            for cx in min[0] >> 4..=max[0] >> 4 {
                let p = ChunkPos { x: cx, z: cz };
                if !self.world.is_loaded(p) {
                    return Err(CmdError::key("argument.pos.unloaded"));
                }
                chunks.push(p);
            }
        }
        let mut total = 0usize;
        let mut changed = Vec::new();
        for p in chunks {
            let n = self
                .world
                .fill_biomes(p, |x, y, z, cur| {
                    let inside = (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&y) && (min[2]..=max[2]).contains(&z);
                    if inside && filter.as_ref().is_none_or(|f| f.contains(&cur)) { biome } else { cur }
                })
                .unwrap_or(0);
            if n > 0 {
                total += n;
                if let Some(data) = self.world.java_biomes(p) {
                    changed.push((p, data));
                }
            }
        }
        if total == 0 {
            return Err(CmdError::key("commands.fillbiome.no_changes"));
        }
        self.broadcast(Event::Cmd(Arc::new(CmdEvent::ChunkBiomes(changed))));
        let args = [total as i64, min[0] as i64, min[1] as i64, min[2] as i64, max[0] as i64, max[1] as i64, max[2] as i64].iter().map(|v| t(&v.to_string())).collect();
        self.ok(src, Text::tr("commands.fillbiome.success.count", args), true);
        Ok(total as i32)
    }
}
