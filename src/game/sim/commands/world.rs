//! Commands that change blocks: setblock, fill, clone, setworldspawn.

use super::*;
use crate::command::args::{BlockInput, BlockPredicate};
use crate::nbt::{Compound, Tag};

/// Clone and fill limits work on boxes given by two corners.
fn bounds(a: [i32; 3], b: [i32; 3]) -> ([i32; 3], [i32; 3]) {
    ([a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])], [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])])
}

fn volume(lo: [i32; 3], hi: [i32; 3]) -> i64 {
    (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product()
}

impl Sim {
    /// Whether the block at a position matches a block predicate (block or tag, states, data).
    pub(in crate::game::sim) fn block_matches(&self, p: &BlockPredicate, pos: [i32; 3]) -> bool {
        let r = registry();
        let state = self.world.get_block(pos[0], pos[1], pos[2]);
        let name = r.block_of(state).name;
        let hit = if p.tag {
            tags().block(crate::command::reader::short_id(&p.id)).is_some_and(|b| b.contains(r.block_index(state)))
        } else {
            crate::command::reader::short_id(&p.id) == name
        };
        if !hit {
            return false;
        }
        if !p.props.iter().all(|(k, v)| r.prop(state, k) == Some(v.as_str())) {
            return false;
        }
        if let Some(nbt) = &p.nbt {
            let be = self.world.block_entity(pos[0], pos[1], pos[2]);
            return be.is_some_and(|c| select::nbt_matches(&Tag::Compound(nbt.clone()), &Tag::Compound(c)));
        }
        true
    }

    /// Break a block as `destroyBlock(pos, true)` does: particles, sound and drops.
    fn destroy_for_command(&mut self, pos: [i32; 3]) -> bool {
        let old = self.world.get_block(pos[0], pos[1], pos[2]);
        if registry().info(old).has(flag::AIR) {
            return false;
        }
        let be = self.take_block_entity(pos);
        self.set_block(pos[0], pos[1], pos[2], ids::AIR, false);
        self.broadcast(Event::BlockBroken { by: 0, x: pos[0], y: pos[1], z: pos[2], state: old });
        for d in super::loot::block_drops(place::loot_half(old), None) {
            self.pop_resource(pos[0], pos[1], pos[2], d);
        }
        if let Some(c) = be {
            let size = c.str("id").and_then(|id| crate::data::block_entities::of_block(id.strip_prefix("minecraft:").unwrap_or(id))).map_or(54, super::container::size_of);
            let items: Vec<ItemStack> = super::container::read_items(c.list("Items"), size).into_iter().filter(|s| !s.is_empty()).collect();
            if !items.is_empty() {
                self.drop_contents(pos, items);
            }
        }
        true
    }

    /// Place a block from a `block_state` argument (vanilla `BlockInput.place`). False if
    /// nothing changed.
    fn place_input(&mut self, b: &BlockInput, pos: [i32; 3], update: bool) -> bool {
        let old = self.world.get_block(pos[0], pos[1], pos[2]);
        let changed_state = old != b.state;
        if changed_state {
            if registry().block_of(old).name != registry().block_of(b.state).name {
                self.containers.remove(&pos);
            }
            self.set_block(pos[0], pos[1], pos[2], b.state, update);
        }
        if let Some(nbt) = &b.nbt {
            if let Some(ty) = crate::data::block_entities::of_block(registry().block_of(b.state).name) {
                let mut c: Compound = self.world.block_entity(pos[0], pos[1], pos[2]).unwrap_or_default();
                for (k, v) in nbt.0.iter() {
                    if !matches!(k.as_str(), "x" | "y" | "z" | "id") {
                        c.insert(k.clone(), v.clone());
                    }
                }
                self.containers.remove(&pos);
                self.world.set_block_entity(pos[0], pos[1], pos[2], ty, c.clone());
                self.broadcast(Event::BlockEntityData { x: pos[0], y: pos[1], z: pos[2], state: b.state, ty, data: Arc::new(c) });
                return true;
            }
        }
        changed_state
    }

    pub(super) fn cmd_setblock(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let pos = self.arg_loaded_pos(a, "pos", src)?;
        let Some(Arg::Block(b)) = a.get("block") else { return Err(CmdError::key("argument.block.id.invalid")) };
        let b = b.clone();
        let strict = a.has("strict");
        if a.has("keep") && !registry().info(self.world.get_block(pos[0], pos[1], pos[2])).has(flag::AIR) {
            return Err(CmdError::key("commands.setblock.failed"));
        }
        let mut place = true;
        if a.has("destroy") {
            self.destroy_for_command(pos);
            place = !registry().info(b.state).has(flag::AIR) || !registry().info(self.world.get_block(pos[0], pos[1], pos[2])).has(flag::AIR);
        }
        if place && !self.place_input(&b, pos, !strict) {
            return Err(CmdError::key("commands.setblock.failed"));
        }
        self.ok(src, Text::tr("commands.setblock.success", vec![t(pos[0]), t(pos[1]), t(pos[2])]), true);
        Ok(1)
    }

    pub(super) fn cmd_fill(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let from = self.arg_loaded_pos(a, "from", src)?;
        let to = self.arg_loaded_pos(a, "to", src)?;
        let (lo, hi) = bounds(from, to);
        let area = volume(lo, hi);
        let limit = self.rules.int("max_block_modifications") as i64;
        if area > limit {
            return Err(CmdError::tr("commands.fill.toobig", vec![t(limit), t(area)]));
        }
        for x in [lo[0], hi[0]] {
            for z in [lo[2], hi[2]] {
                if !self.world.is_loaded(ChunkPos::of_block(x, z)) {
                    return Err(CmdError::key("argument.pos.unloaded"));
                }
            }
        }
        let Some(Arg::Block(b)) = a.get("block") else { return Err(CmdError::key("argument.block.id.invalid")) };
        let b = b.clone();
        let filter = match a.get("filter") {
            Some(Arg::BlockPred(p)) => Some(p.clone()),
            _ => None,
        };
        let path = a.path();
        let mode = path.last().copied().unwrap_or("replace");
        let keep = mode == "keep";
        let strict = mode == "strict";
        let air = BlockInput { state: ids::AIR, props: Vec::new(), nbt: None };
        let mut count = 0;
        let mut updates = Vec::new();
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let pos = [x, y, z];
                    if let Some(f) = &filter {
                        if !self.block_matches(f, pos) {
                            continue;
                        }
                    }
                    if keep && !registry().info(self.world.get_block(x, y, z)).has(flag::AIR) {
                        continue;
                    }
                    let edge = x == lo[0] || x == hi[0] || y == lo[1] || y == hi[1] || z == lo[2] || z == hi[2];
                    let affected = mode == "destroy" && self.destroy_for_command(pos);
                    let input = match mode {
                        "outline" if !edge => None,
                        "hollow" if !edge => Some(&air),
                        _ => Some(&b),
                    };
                    match input {
                        Some(i) if self.place_input(i, pos, false) => {
                            if !strict {
                                updates.push(pos);
                            }
                            count += 1;
                        }
                        _ => {
                            if affected {
                                count += 1;
                            }
                        }
                    }
                }
            }
        }
        for p in updates {
            self.update_neighbours(p[0], p[1], p[2]);
        }
        if count == 0 {
            return Err(CmdError::key("commands.fill.failed"));
        }
        self.ok(src, Text::tr("commands.fill.success", vec![t(count)]), true);
        Ok(count)
    }

    pub(super) fn cmd_clone(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let begin = self.arg_loaded_pos(a, "begin", src)?;
        let end = self.arg_loaded_pos(a, "end", src)?;
        let dest = self.arg_loaded_pos(a, "destination", src)?;
        let (lo, hi) = bounds(begin, end);
        let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let dlo = dest;
        let dhi = [dest[0] + size[0], dest[1] + size[1], dest[2] + size[2]];
        let path = a.path();
        let force = path.contains(&"force");
        let moving = path.contains(&"move");
        let overlap = (0..3).all(|i| lo[i] <= dhi[i] && dlo[i] <= hi[i]);
        if !force && overlap {
            return Err(CmdError::key("commands.clone.overlap"));
        }
        let area = volume(lo, hi);
        let limit = self.rules.int("max_block_modifications") as i64;
        if area > limit {
            return Err(CmdError::tr("commands.clone.toobig", vec![t(limit), t(area)]));
        }
        if !(MIN_Y..MIN_Y + crate::world::HEIGHT).contains(&dhi[1]) {
            return Err(CmdError::key("argument.pos.outofworld"));
        }
        let masked = path.contains(&"masked");
        let filter = match a.get("filter") {
            Some(Arg::BlockPred(p)) => Some(p.clone()),
            _ => None,
        };
        let strict = path.contains(&"strict");
        // Read the source first (overlapping copies must see the original).
        let mut blocks: Vec<([i32; 3], u16, Option<Compound>)> = Vec::new();
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let pos = [x, y, z];
                    let state = self.world.get_block(x, y, z);
                    if masked && registry().info(state).has(flag::AIR) {
                        continue;
                    }
                    if let Some(f) = &filter {
                        if !self.block_matches(f, pos) {
                            continue;
                        }
                    }
                    self.store_container(pos, false);
                    let be = self.world.block_entity(x, y, z);
                    blocks.push(([x - lo[0], y - lo[1], z - lo[2]], state, be));
                }
            }
        }
        if moving {
            for (off, _, _) in &blocks {
                let p = [lo[0] + off[0], lo[1] + off[1], lo[2] + off[2]];
                self.containers.remove(&p);
                self.set_block(p[0], p[1], p[2], registry().block("barrier").map_or(ids::AIR, |b| b.default), false);
            }
            for (off, _, _) in &blocks {
                let p = [lo[0] + off[0], lo[1] + off[1], lo[2] + off[2]];
                self.set_block(p[0], p[1], p[2], ids::AIR, false);
            }
        }
        let mut count = 0;
        let mut placed = Vec::new();
        for (off, state, be) in &blocks {
            let p = [dlo[0] + off[0], dlo[1] + off[1], dlo[2] + off[2]];
            let before = self.world.get_block(p[0], p[1], p[2]);
            self.containers.remove(&p);
            if before != *state {
                self.set_block(p[0], p[1], p[2], *state, false);
                count += 1;
            }
            if let Some(c) = be {
                if let Some(ty) = crate::data::block_entities::of_block(registry().block_of(*state).name) {
                    let mut c = c.clone();
                    for k in ["x", "y", "z", "id"] {
                        c.remove(k);
                    }
                    self.world.set_block_entity(p[0], p[1], p[2], ty, c.clone());
                    self.broadcast(Event::BlockEntityData { x: p[0], y: p[1], z: p[2], state: *state, ty, data: Arc::new(c) });
                    if before == *state {
                        count += 1;
                    }
                }
            }
            placed.push(p);
        }
        if !strict {
            for p in placed {
                self.update_neighbours(p[0], p[1], p[2]);
            }
        }
        if count == 0 {
            return Err(CmdError::key("commands.clone.failed"));
        }
        self.ok(src, Text::tr("commands.clone.success", vec![t(count)]), true);
        Ok(count)
    }

    pub(super) fn cmd_setworldspawn(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let pos = if a.has("pos") { self.arg_block_pos(a, "pos", src)? } else { [src.pos[0].floor() as i32, src.pos[1].floor() as i32, src.pos[2].floor() as i32] };
        let rot = self.arg_rot(a, "rotation", src).unwrap_or([0.0, 0.0]);
        let (yaw, pitch) = (wrap_degrees(rot[0]), rot[1].clamp(-90.0, 90.0));
        self.world.set_spawn(pos, yaw, pitch);
        self.broadcast(Event::Cmd(Arc::new(command_out::CmdEvent::WorldSpawn { pos, yaw, pitch })));
        self.ok(src, Text::tr("commands.setworldspawn.success", vec![t(pos[0]), t(pos[1]), t(pos[2]), t(yaw), t(pitch), t("minecraft:overworld")]), true);
        Ok(1)
    }
}
