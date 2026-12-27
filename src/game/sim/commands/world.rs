//! Commands that change blocks: setblock, fill, clone, setworldspawn.

use super::super::many::Many;
use super::*;
use crate::command::args::{BlockInput, BlockPredicate};
use crate::nbt::Compound;
use crate::world::ChunkPos;
use crate::world::dim::Dim;

/// Clone and fill limits work on boxes given by two corners.
fn bounds(a: [i32; 3], b: [i32; 3]) -> ([i32; 3], [i32; 3]) {
    ([a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])], [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])])
}

fn volume(lo: [i32; 3], hi: [i32; 3]) -> i64 {
    (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product()
}

/// A block on its way to a new place (`/clone`, and plugins' moving structures).
pub(in crate::game::sim) struct Laid {
    pub pos: [i32; 3],
    pub state: u16,
    pub be: Option<Compound>,
    /// What is in that place now.
    pub before: u16,
}

/// Blocks to lay in vanilla's order: solid ones, then those with a block entity, then the
/// rest, which may need the others to hold on to. They are taken up the other way round.
#[derive(Default)]
pub(in crate::game::sim) struct Laying {
    solid: Vec<Laid>,
    with_be: Vec<Laid>,
    other: Vec<Laid>,
    clear: std::collections::VecDeque<[i32; 3]>,
}

impl Laying {
    pub(in crate::game::sim) fn add(&mut self, from: [i32; 3], block: Laid) {
        use crate::data::behavior::{full_block_shape, solid_render};
        if block.be.is_some() {
            self.with_be.push(block);
            self.clear.push_back(from);
        } else if !solid_render(block.state) && !full_block_shape(block.state) {
            self.other.push(block);
            self.clear.push_front(from);
        } else {
            self.solid.push(block);
            self.clear.push_back(from);
        }
    }
}

impl Sim {
    /// Whether the block at a position matches a block predicate (block or tag, states, data).
    pub(in crate::game::sim) fn block_matches(&mut self, p: &BlockPredicate, pos: [i32; 3]) -> bool {
        let state = self.bs(pos);
        if !p.matches(state) {
            return false;
        }
        if let Some(nbt) = &p.nbt {
            return self.block_entity_has(pos, nbt);
        }
        true
    }

    /// Break a block as `destroyBlock(pos, true)` does: particles, sound and drops.
    fn destroy_for_command(&mut self, pos: [i32; 3]) -> bool {
        // A live container writes its items back first so they drop.
        self.store_container(pos, true);
        self.destroy_block_world(pos, true, 512)
    }

    /// Place a block from a `block_state` argument: vanilla `BlockInput.place` with the
    /// command flags `2 | (strict ? 816 : 256)`. False if nothing changed.
    pub(in crate::game::sim) fn place_input(&mut self, b: &BlockInput, pos: [i32; 3], strict: bool) -> bool {
        use super::update::fl;
        let flags = fl::CLIENTS | if strict { 816 } else { fl::SKIP_BE_SIDE_EFFECTS };
        let mut state = if strict { b.state } else { self.update_from_neighbour_shapes(b.state, pos) };
        if crate::data::behavior::air(state) {
            state = b.state;
        }
        // overwriteWithDefinedProperties: the properties written in the argument win.
        for (k, _) in &b.props {
            if let Some(v) = registry().prop(b.state, k) {
                state = crate::game::kind::set_str(state, k, v);
            }
        }
        let old = self.world.get_block(pos[0], pos[1], pos[2]);
        if registry().block_of(old).name != registry().block_of(state).name {
            self.containers.remove(&pos);
        }
        let was_auto = self.command_block_auto(pos, state);
        let mut affected = self.set_block_flags(pos, state, flags);
        if let Some(nbt) = &b.nbt {
            let now = self.world.get_block(pos[0], pos[1], pos[2]);
            if let Some(ty) = crate::data::block_entities::of_block(registry().block_of(now).name) {
                // Vanilla loads the block entity from the tag alone: what is missing takes its
                // default (a vault only reads the parts that are there).
                let heard = self.data_put_heard(pos, ty);
                let before = (heard || !affected).then(|| self.block_entity_data(pos));
                if crate::game::be_data::keeps_unread(ty) {
                    self.store_live_block(pos);
                }
                let mut c = Compound::new();
                for (k, v) in nbt.0.iter() {
                    if !matches!(k.as_str(), "x" | "y" | "z" | "id") {
                        c.insert(k.clone(), v.clone());
                    }
                }
                crate::game::be_data::keep_unread(ty, || self.world.block_entity(pos[0], pos[1], pos[2]), &mut c);
                crate::game::container::settle_items(ty, &mut c);
                match ty {
                    "jukebox" => self.jukebox_read(pos, &mut c),
                    "lectern" => self.lectern_loaded(pos, &mut c),
                    "sign" | "hanging_sign" => self.sign_loaded(pos, &mut c),
                    _ => {}
                }
                self.containers.remove(&pos);
                self.world.set_block_entity(pos[0], pos[1], pos[2], ty, c);
                self.listener_loaded(pos);
                self.creaking_heart_loaded(pos);
                if ty == "command_block" {
                    self.command_block_loaded(pos, was_auto);
                }
                if matches!(ty, "structure_block" | "jigsaw") {
                    // Stores what vanilla's `loadAdditional` makes of it and tells clients.
                    self.game_master_block_loaded(pos);
                } else {
                    // (With the block, at the end of the tick: a function may put another there by then.)
                    self.mark_data(pos);
                }
                // (The same data again changes nothing.)
                if before.is_some_and(|had| had != self.block_entity_data(pos)) {
                    affected = true;
                    self.data_put(pos);
                }
            }
        }
        affected
    }

    /// Vanilla `Level.updateNeighboursOnBlockSet`, run after a non-strict command placement.
    pub(in crate::game::sim) fn update_neighbours_on_block_set(&mut self, pos: [i32; 3], old: u16) {
        use crate::game::kind;
        let now = self.bs(pos);
        if kind::block(old) != kind::block(now) {
            self.affect_neighbors_after_removal(old, pos, false);
        }
        self.update_neighbors_at(pos, kind::block(now));
        if crate::data::behavior::analog_output(now) {
            self.update_neighbour_for_output_signal(pos, kind::block(now));
        }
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
        let old = self.world.get_block(pos[0], pos[1], pos[2]);
        // (A plugin block that takes several places is put down whole.)
        let whole = if place && !strict { self.whole_changes(pos, b.state) } else { None };
        let put = whole.is_some_and(|all| all.iter().any(|&(p, s)| self.bs(p) != s) && self.put_whole(&all, super::update::fl::CLIENTS));
        if place && !self.place_input(&b, pos, strict) && !put {
            return Err(CmdError::key("commands.setblock.failed"));
        }
        if !strict {
            self.update_neighbours_on_block_set(pos, old);
        }
        ok!(self, src, Text::tr("commands.setblock.success", vec![t(pos[0]), t(pos[1]), t(pos[2])]), true);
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
                if !self.chunk_there(ChunkPos::of_block(x, z)) {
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
        let (keep, destroy, outline, hollow) = (mode == "keep", mode == "destroy", mode == "outline", mode == "hollow");
        let air = BlockInput { state: ids::AIR, props: Vec::new(), nbt: None };
        let mut count = 0;
        // (Who breaks blocks or looks at what they hold needs them all in the world.)
        let together = !destroy && filter.as_ref().is_none_or(|f| f.nbt.is_none());
        let mut blocks = Many::new(self, lo, hi, mode == "strict", together);
        self.eng.fill_ends = Some(hi);
        // What the filter said of the last block: mostly there are few kinds.
        let mut said = None;
        // (`BlockPos.betweenClosed`: x runs fastest, then y, then z. It shows in what needs support.)
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    let pos = [x, y, z];
                    if let Some(f) = &filter {
                        let state = blocks.block(self, pos);
                        let fits = match said {
                            Some((s, fits)) if s == state => fits,
                            _ => f.matches(state),
                        };
                        said = Some((state, fits));
                        if !fits || f.nbt.as_ref().is_some_and(|nbt| !self.block_entity_has(pos, nbt)) {
                            continue;
                        }
                    }
                    if keep && !registry().info(blocks.block(self, pos)).has(flag::AIR) {
                        continue;
                    }
                    let edge = x == lo[0] || x == hi[0] || y == lo[1] || y == hi[1] || z == lo[2] || z == hi[2];
                    let old = if destroy { self.bs(pos) } else { ids::AIR };
                    let affected = destroy && self.destroy_for_command(pos);
                    let input = match edge {
                        false if outline => None,
                        false if hollow => Some(&air),
                        _ => Some(&b),
                    };
                    let placed = input.is_some_and(|i| blocks.place(self, i, pos));
                    if placed && destroy {
                        blocks.after(old);
                    }
                    if placed || affected {
                        count += 1;
                    }
                }
            }
        }
        self.eng.fill_ends = None;
        blocks.finish(self);
        if count == 0 {
            return Err(CmdError::key("commands.fill.failed"));
        }
        ok!(self, src, Text::tr("commands.fill.success", vec![t(count)]), true);
        Ok(count)
    }

    pub(super) fn cmd_clone(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let level = |name: &str| match a.str(name) {
            Some(key) => Dim::from_key(key).ok_or_else(|| CmdError::tr("argument.dimension.invalid", vec![t(key)])),
            None => Ok(src.dim),
        };
        let from = level("sourceDimension")?;
        let begin = self.in_dim(from, |s| s.arg_loaded_pos(a, "begin", src))?;
        let end = self.in_dim(from, |s| s.arg_loaded_pos(a, "end", src))?;
        let into = level("targetDimension")?;
        let dest = self.in_dim(into, |s| s.arg_loaded_pos(a, "destination", src))?;
        let (lo, hi) = bounds(begin, end);
        let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let dlo = dest;
        let dhi = [dest[0] + size[0], dest[1] + size[1], dest[2] + size[2]];
        let path = a.path();
        let force = path.contains(&"force");
        let moving = path.contains(&"move");
        let overlap = (0..3).all(|i| lo[i] <= dhi[i] && dlo[i] <= hi[i]);
        if !force && !moving && from == into && overlap {
            return Err(CmdError::key("commands.clone.overlap"));
        }
        let area = volume(lo, hi);
        let limit = self.rules.int("max_block_modifications") as i64;
        if area > limit {
            return Err(CmdError::tr("commands.clone.toobig", vec![t(limit), t(area)]));
        }
        let loaded = |s: &mut Sim, lo: [i32; 3], hi: [i32; 3]| {
            let mut chunks = (lo[0] >> 4..=hi[0] >> 4).flat_map(|x| (lo[2] >> 4..=hi[2] >> 4).map(move |z| ChunkPos { x, z }));
            chunks.all(|c| s.chunk_there(c))
        };
        // (As vanilla asks: nothing when the first corner is beyond the second.)
        if !self.in_dim(from, |s| loaded(s, begin, end)) || !self.in_dim(into, |s| loaded(s, dlo, dhi)) {
            return Err(CmdError::key("argument.pos.unloaded"));
        }
        let masked = path.contains(&"masked");
        let filter = match a.get("filter") {
            Some(Arg::BlockPred(p)) => Some(p.clone()),
            _ => None,
        };
        let strict = path.contains(&"strict");
        use super::update::fl;
        // Read the source first (overlapping copies must see the original), sorted like
        // vanilla: solid blocks, then block entities, then the rest (which need support).
        let mut lay = Laying::default();
        self.enter(from);
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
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
                    let to = [dlo[0] + x - lo[0], dlo[1] + y - lo[1], dlo[2] + z - lo[2]];
                    let before = self.in_dim(into, |s| s.world.get_block(to[0], to[1], to[2]));
                    let be = if registry().info(state).has(flag::BLOCK_ENTITY) {
                        self.store_live_block(pos);
                        self.world.block_entity(x, y, z)
                    } else {
                        None
                    };
                    lay.add(pos, Laid { pos: to, state, be, before });
                }
            }
        }
        let flags = fl::CLIENTS | if strict { 816 } else { 0 };
        if moving {
            self.clear_laid(&lay, flags, if strict { flags } else { fl::ALL });
        }
        self.enter(into);
        let count = self.lay_blocks(lay, flags, strict);
        // What waits for its tick there waits here too, also where nothing was laid.
        let ticks = self.in_dim(from, |s| {
            let inside = |p: [i32; 3]| (0..3).all(|i| (lo[i]..=hi[i]).contains(&p[i]));
            let mut ticks: Vec<_> = s.eng.due.iter().filter(|t| inside(t.pos)).copied().collect();
            ticks.append(&mut s.world.block_ticks_inside(lo, hi));
            ticks
        });
        self.world.copy_block_ticks(&ticks, [0, 1, 2].map(|i| dlo[i] - lo[i]));
        self.enter(src.dim);
        if count == 0 {
            return Err(CmdError::key("commands.clone.failed"));
        }
        ok!(self, src, Text::tr("commands.clone.success", vec![t(count)]), true);
        Ok(count)
    }

    /// The first half of moving blocks: take them from where they are, without drops and
    /// without anything around them noticing before all are gone (`flags` for the change to
    /// barriers that makes sure of it, `standard` for the one that leaves the place empty).
    pub(in crate::game::sim) fn clear_laid(&mut self, lay: &Laying, flags: u32, standard: u32) {
        let barrier = registry().block("barrier").map_or(ids::AIR, |b| b.default);
        for &p in &lay.clear {
            self.containers.remove(&p);
            self.set_block_flags(p, barrier, flags | 816);
        }
        for &p in &lay.clear {
            self.set_block_flags(p, ids::AIR, standard);
        }
    }

    /// The second half: put them where they go, with what they hold. Returns how many blocks
    /// changed.
    pub(in crate::game::sim) fn lay_blocks(&mut self, lay: Laying, flags: u32, strict: bool) -> i32 {
        let barrier = registry().block("barrier").map_or(ids::AIR, |b| b.default);
        let Laying { solid, mut with_be, mut other, .. } = lay;
        if with_be.is_empty() && flags & !816 == super::update::fl::CLIENTS {
            let cells: Vec<_> = solid.iter().chain(&other).map(|i| (i.pos, i.state)).collect();
            if self.lay_silently(&cells, strict) {
                return cells.len() as i32;
            }
        }
        let n_solid = solid.len();
        let n_be = with_be.len();
        let mut list = solid;
        list.append(&mut with_be);
        list.append(&mut other);
        for i in list.iter().rev() {
            self.containers.remove(&i.pos);
            self.set_block_flags(i.pos, barrier, flags | 816);
        }
        let mut count = 0;
        for i in &list {
            if self.set_block_flags(i.pos, i.state, flags) {
                count += 1;
            }
        }
        for i in &list[n_solid..n_solid + n_be] {
            let now = self.world.get_block(i.pos[0], i.pos[1], i.pos[2]);
            if let (Some(c), Some(ty)) = (&i.be, crate::data::block_entities::of_block(registry().block_of(now).name)) {
                let mut c = c.clone();
                for k in ["x", "y", "z", "id"] {
                    c.remove(k);
                }
                self.world.set_block_entity(i.pos[0], i.pos[1], i.pos[2], ty, c);
                self.listener_loaded(i.pos);
                self.creaking_heart_loaded(i.pos);
                if ty == "command_block" {
                    self.command_block_loaded(i.pos, None);
                }
                if matches!(ty, "structure_block" | "jigsaw") {
                    self.game_master_block_loaded(i.pos);
                } else {
                    self.mark_data(i.pos);
                }
                self.data_put(i.pos);
            }
            self.set_block_flags(i.pos, i.state, flags);
        }
        if !strict {
            for i in list.iter().rev() {
                self.update_neighbours_on_block_set(i.pos, i.before);
            }
        }
        count
    }

    /// The world spawn is `to` from now on.
    pub(in crate::game::sim) fn move_world_spawn(&mut self, to: crate::world::SpawnPoint) {
        if to != self.world.spawn_as_set() {
            self.world.set_spawn(to);
            self.broadcast(Event::Cmd(Arc::new(command_out::CmdEvent::WorldSpawn(to))));
            self.adjust_world_spawn();
        }
    }

    pub(super) fn cmd_setworldspawn(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let pos = if a.has("pos") { self.arg_spawnable_pos(a, "pos", src)? } else { [src.pos[0].floor() as i32, src.pos[1].floor() as i32, src.pos[2].floor() as i32] };
        let rot = self.arg_rot(a, "rotation", src).unwrap_or([0.0, 0.0]);
        let (yaw, pitch) = (wrap_degrees(rot[0]), rot[1].clamp(-90.0, 90.0));
        let to = crate::world::SpawnPoint { dim: self.dim(), pos, yaw, pitch };
        self.move_world_spawn(to);
        ok!(self, src, Text::tr("commands.setworldspawn.success", vec![t(pos[0]), t(pos[1]), t(pos[2]), jf(yaw), jf(pitch), t(self.dim().key())]), true);
        Ok(1)
    }
}
