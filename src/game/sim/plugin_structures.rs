//! Moving structures in the world (plugin API 0.23): blocks are picked up from where they
//! stand, move and turn as one (`mob::decor::moving`), and are put down again with what
//! they hold. The plugin API's side is in `plugins`, what its blocks hold on the way in
//! `structure_contents`, and players' clicks on them in `structure_clicks`.

use super::commands::world::{Laid, Laying};
use super::update::fl;
use super::*;
use crate::data::behavior;
use crate::game::fluid;
use crate::game::kind::set_str;
use crate::game::mob::SpawnReason;
use crate::game::mob::decor::moving::{self, MAX_PARTS, Motion, Part};
use crate::game::mob::types_gen::id as ty;
use crate::game::turn::{NO_TURN, Quat};
use crate::plugin::Ev;
use std::collections::BTreeSet;

type P = [i32; 3];

/// A block's state with water in its place, or without.
fn soaked(state: u16, wet: bool) -> u16 {
    if registry().prop(state, "waterlogged").is_some() { set_str(state, "waterlogged", if wet { "true" } else { "false" }) } else { state }
}

fn chunk_of(p: [f64; 3]) -> ChunkPos {
    ChunkPos::of_block(p[0].floor() as i32, p[2].floor() as i32)
}

/// The light at a block for what is in it, as Java packs it.
fn light_at(world: &World, [x, y, z]: P) -> i32 {
    if !world.is_loaded(ChunkPos::of_block(x, z)) {
        return -1;
    }
    let at = |x, y, z| (world.block_light(x, y, z) as i32, world.sky_light(x, y, z) as i32);
    // Inside something solid: as bright as the brightest side of it.
    let (block, sky) = if behavior::solid_render(world.get_block(x, y, z)) {
        let sides = mob::decor::STEP
            .map(|s| (x + s[0], y + s[1], z + s[2]))
            .map(|(x, y, z)| if world.is_loaded(ChunkPos::of_block(x, z)) { at(x, y, z) } else { (0, 0) });
        (sides.iter().map(|l| l.0).max().unwrap_or(0), sides.iter().map(|l| l.1).max().unwrap_or(0))
    } else {
        at(x, y, z)
    };
    block << 4 | sky << 20
}

impl Sim {
    /// Move this level's structures a tick on. One waits where the world ahead of it is not
    /// loaded.
    pub(super) fn structures_tick(&mut self) {
        if self.mobs.moving.is_empty() {
            self.trail_structures();
            return;
        }
        self.settle_structures();
        let ids: Vec<i32> = self.mobs.moving.keys().copied().collect();
        let world = self.world.clone();
        for id in ids {
            let Some(m) = self.mobs.list.get_mut(&id).filter(|m| !m.removed) else { continue };
            let go = world.is_loaded(chunk_of(moving::next_pos(m)));
            let was = moving::of(m).map(|s| (m.pos, s.turn));
            let arrived = moving::tick(m, go);
            let now = moving::of(m).map(|s| (m.pos, s.turn));
            if moving::wants_light(m) {
                moving::relight(m, |p| light_at(&world, p));
            }
            if arrived && self.plugins.wants(Ev::StructureArrive) {
                let dim = self.dim();
                self.plugins.arrived.push((dim, id));
            }
            if was != now
                && let (Some(was), Some(now)) = (was, now)
            {
                self.take_along(id, was, now);
            }
        }
        self.carry_shots();
        self.trail_structures();
    }

    /// Structures whose blocks were changed: players see what they are now. Where other blocks
    /// can be seen than before, clients get new entities for all of them.
    pub(super) fn settle_structures(&mut self) {
        let world = self.world.clone();
        for id in self.mobs.moving.keys().copied().collect::<Vec<i32>>() {
            let Some(m) = self.mobs.list.get_mut(&id).filter(|m| !m.removed) else { continue };
            if !moving::settle(m) {
                continue;
            }
            moving::relight(m, |p| light_at(&world, p));
            let n = moving::parts(m);
            self.reach(None);
            let first = self.next_id;
            for _ in 0..n {
                self.alloc_id();
            }
            let was = self.mobs.moving.insert(id, first..first + n);
            let mut now = Vec::new();
            if let Some(m) = self.mobs.list.get_mut(&id) {
                moving::renumber(m, first);
                moving::show_parts(m, &mut now);
            }
            let gone: Vec<i32> = was.into_iter().flatten().collect();
            for p in self.players.values().filter(|p| self.mobs.seen.get(&p.snap.id).is_some_and(|s| s.binary_search(&id).is_ok())) {
                p.send(Event::MobsHidden(gone.clone()));
                p.send(Event::MobsShown(now.clone()));
            }
        }
    }

    /// Put a structure into this level; `pos` is the middle of the block it turns round.
    pub(super) fn add_structure(&mut self, parts: Vec<Part>, pos: [f64; 3]) -> i32 {
        let id = self.alloc_id();
        let mut m = mob::Mob::new(ty::BLOCK_DISPLAY, id, pos, SpawnReason::Command);
        moving::become_structure(&mut m, parts, NO_TURN, Motion::Still);
        self.add_mob(m)
    }

    /// Pick blocks up from this level, with what they hold, as a structure that turns round
    /// the block at `middle`. Water that stood in them stays where it is.
    pub(super) fn lift_blocks(&mut self, blocks: &BTreeSet<P>, middle: P) -> Result<i32, String> {
        let (mut lay, mut parts, mut wet) = (Laying::default(), Vec::new(), Vec::new());
        for &p in blocks {
            let state = self.bs(p);
            if behavior::air(state) || registry().prop(state, "level").is_some() && fluid::of(state).source {
                continue; // nothing there, or nothing but water or lava
            }
            self.store_container(p, false);
            let be = self.world.block_entity(p[0], p[1], p[2]);
            if fluid::of(state).source && fluid::of(state).kind == behavior::WATER {
                wet.push(p);
            }
            let data = be.clone().map(|mut c| {
                for k in ["x", "y", "z", "id"] {
                    c.remove(k);
                }
                Box::new(c)
            });
            parts.push(Part { data, ..Part::new([p[0] - middle[0], p[1] - middle[1], p[2] - middle[2]], soaked(state, false)) });
            lay.add(p, Laid { pos: p, state, be, before: state });
        }
        if parts.is_empty() {
            return Err("there are no blocks there".into());
        }
        if parts.len() > MAX_PARTS {
            return Err(format!("{} blocks are too many for a structure: {MAX_PARTS} at most", parts.len()));
        }
        self.clear_laid(&lay, fl::CLIENTS, fl::ALL);
        for p in wet {
            self.set_block_flags(p, ids::WATER, fl::ALL);
        }
        self.send_block_changes();
        Ok(self.add_structure(parts, middle.map(|v| v as f64 + 0.5)))
    }

    /// Put a structure's blocks down where it is, each on the nearest place of the grid and
    /// standing the nearest way. Nothing happens, and the block in the way is told, when
    /// there is no room for all of them.
    pub(super) fn land_structure(&mut self, id: i32) -> Result<(), String> {
        let Some(m) = self.mobs.list.get(&id) else { return Err(format!("entity {id} is not a moving structure")) };
        let Some(s) = moving::of(m) else { return Err(format!("entity {id} is not a moving structure")) };
        let middle = m.pos.map(|v| v.floor() as i32);
        let dim = self.dim();
        let mut lay = Laying::default();
        for (part, (at, state)) in s.parts.iter().zip(s.on_grid()) {
            let p = [middle[0] + at[0], middle[1] + at[1], middle[2] + at[2]];
            if !(dim.min_y()..dim.max_y()).contains(&p[1]) {
                return Err(format!("{} {} {} is outside the world", p[0], p[1], p[2]));
            }
            if !self.world.is_loaded(ChunkPos::of_block(p[0], p[2])) {
                return Err(format!("{} {} {} is not loaded", p[0], p[1], p[2]));
            }
            let before = self.bs(p);
            if !behavior::replaceable(before) {
                return Err(format!("{} is in the way at {} {} {}", registry().block_of(before).id(), p[0], p[1], p[2]));
            }
            let there = fluid::of(before);
            let state = soaked(state, there.source && there.kind == behavior::WATER);
            lay.add(p, Laid { pos: p, state, be: part.data.as_deref().cloned(), before });
        }
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.removed = true;
        }
        self.lay_blocks(lay, fl::CLIENTS, false);
        self.send_block_changes();
        self.landed(id);
        Ok(())
    }

    /// A structure of this level, to change its motion.
    pub(super) fn structure_mut(&mut self, id: i32) -> Result<&mut mob::Mob, String> {
        self.mobs
            .list
            .get_mut(&id)
            .map(|m| &mut **m)
            .filter(|m| !m.removed && moving::of(m).is_some())
            .ok_or_else(|| format!("entity {id} is not a moving structure"))
    }

    /// Send a structure to a place and a turn, there in `ticks` ticks (0: at once).
    pub(super) fn send_structure(&mut self, id: i32, to: [f64; 3], turn: Quat, ticks: u32) -> Result<(), String> {
        let loaded = self.world.is_loaded(chunk_of(to));
        let m = self.structure_mut(id)?;
        if ticks > 0 {
            moving::set_motion(m, Motion::Glide { to, turn, left: ticks });
        } else if loaded {
            moving::put(m, to, turn);
        } else {
            return Err("that position is not loaded".into());
        }
        Ok(())
    }
}
