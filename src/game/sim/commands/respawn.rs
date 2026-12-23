//! Where players appear around the world spawn (vanilla `PlayerSpawnFinder`): a random dry
//! spot within the game rule `respawn_radius`, for new players and for players who die with
//! no bed or anchor of their own.

use super::super::update::P;
use super::super::Sim;
use crate::data::blocks::{flag, registry};
use crate::game::mob::view;
use crate::game::physics::Aabb;
use crate::world::{ChunkPos, SpawnPoint};

/// A player's box (`EntityTypes.PLAYER.getDimensions()`).
const PLAYER: (f64, f64) = (0.6, 1.8);
/// `PlayerSpawnFinder.ABSOLUTE_MAX_ATTEMPTS`.
const MAX_ATTEMPTS: i64 = 1024;

impl Sim {
    /// `PlayerSpawnFinder.findSpawn` on a world spawn: the bottom centre of the block of its
    /// dimension a player with no spawn point of their own appears in.
    pub(in crate::game::sim) fn shared_spawn_pos(&mut self, spawn: SpawnPoint) -> [f64; 3] {
        let here = self.dim();
        self.enter(spawn.dim);
        let at = self.find_spawn(spawn.pos);
        self.land.roll_dice();
        self.enter(here);
        [at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5]
    }

    /// `MinecraftServer.updateEffectiveRespawnData`, each tick: a world spawn outside its
    /// dimension's border is on top of the border's middle.
    pub(in crate::game::sim) fn adjust_world_spawn(&mut self) {
        let set = self.world.spawn_as_set();
        let mut now = set;
        let border = self.world.border_of(set.dim);
        if !border.contains_block(set.pos) {
            let [x, z] = border.center().map(|c| c.floor() as i32);
            let top = self.worlds.get(set.dim).with_loaded_chunk(ChunkPos::of_block(x, z), |c| {
                c.top(crate::world::chunk::HM_MOTION_BLOCKING, x, z)
            });
            now.pos = [x, top.unwrap_or(set.dim.min_y()), z];
        }
        if now != self.world.spawn_point() {
            self.world.adjust_spawn(now);
        }
    }

    /// The search itself, in the active level. Spectator servers use the spawn block as it
    /// is, adventure servers the first free spot of its column, the rest try the columns of
    /// a square around it in a scattered order.
    pub(in crate::game::sim) fn find_spawn(&self, spawn: P) -> P {
        match self.s.gamemode {
            3 => return spawn,
            2 => return self.fixup_spawn_height(spawn),
            _ => {}
        }
        self.spawn_columns(spawn).find_map(|(x, z)| self.world.respawn_pos_at(x, z).map(|(x, y, z)| [x, y, z]).filter(|&p| self.spawn_spot_free(p))).unwrap_or_else(|| self.fixup_spawn_height(spawn))
    }

    /// The column `find_spawn` looks at first.
    pub(in crate::game::sim) fn first_spawn_column(&self, spawn: P) -> (i32, i32) {
        match self.s.gamemode {
            2 | 3 => (spawn[0], spawn[2]),
            _ => self.spawn_columns(spawn).next().unwrap_or((spawn[0], spawn[2])),
        }
    }

    /// The columns of the square around a spawn block, in the order they are tried.
    fn spawn_columns(&self, spawn: P) -> impl Iterator<Item = (i32, i32)> + use<> {
        let mut radius = self.rules.int("respawn_radius").max(0);
        let to_border = self.world.border().distance(spawn[0] as f64, spawn[2] as f64).floor().clamp(i32::MIN as f64, i32::MAX as f64) as i32;
        if to_border < radius {
            radius = to_border;
        }
        if to_border <= 1 {
            radius = 1;
        }
        let side = radius as i64 * 2 + 1;
        let count = (side * side).min(MAX_ATTEMPTS);
        let coprime = if count <= 16 { count - 1 } else { 17 };
        let offset = self.land.dice() % count;
        (0..count).map(move |i| {
            let value = (offset + coprime * i) % count;
            (spawn[0] + (value % side) as i32 - radius, spawn[2] + (value / side) as i32 - radius)
        })
    }

    /// `PlayerSpawnFinder.fixupSpawnHeight`: up out of anything solid or wet, then down to
    /// the ground.
    fn fixup_spawn_height(&self, spawn: P) -> P {
        let (min, max) = (self.dim().min_y(), self.dim().max_y() - 1);
        let mut p = spawn;
        while !self.spawn_spot_free(p) && p[1] < max {
            p[1] += 1;
        }
        p[1] -= 1;
        while self.spawn_spot_free(p) && p[1] > min {
            p[1] -= 1;
        }
        p[1] += 1;
        p
    }

    /// `noCollisionNoLiquid`: a player standing in this block touches no block and no fluid.
    fn spawn_spot_free(&self, p: P) -> bool {
        let area = Aabb::at([p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5], PLAYER.0, PLAYER.1);
        let region = view::Region::new(&self.world);
        if view::has_collision(&region, &area) {
            return false;
        }
        let reg = registry();
        let top = (area.max[1].ceil() as i32) - 1;
        (p[1]..=top).all(|y| !reg.info(self.world.get_block(p[0], y, p[2])).has(flag::HAS_FLUID))
    }
}

#[cfg(test)]
mod tests {
    use crate::game::sim::redstone_tests::{sim, st};

    fn spot(t: &mut crate::game::sim::Sim) -> [f64; 3] {
        let at = t.world.spawn_point();
        t.shared_spawn_pos(at)
    }

    #[test]
    fn players_spread_around_the_world_spawn() {
        let mut t = sim("respawn-radius");
        let (sx, _, sz) = t.worlds.overworld.spawn();
        let (sx, sz) = (sx.floor() as i32, sz.floor() as i32);
        // The default radius is 10: every spot is on the ground, inside the square, and
        // more than one spot comes up.
        t.rules.set("respawn_radius", 10);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            let at = spot(&mut t);
            assert_eq!(at[1], -60.0);
            assert!((at[0] - 0.5 - sx as f64).abs() <= 10.0 && (at[2] - 0.5 - sz as f64).abs() <= 10.0, "{at:?}");
            seen.insert((at[0] as i32, at[2] as i32));
        }
        assert!(seen.len() > 20, "{}", seen.len());
        // Radius 0 is the spawn column itself, on top of whatever stands there.
        t.console_command("gamerule respawn_radius 0", false);
        assert_eq!(spot(&mut t), [sx as f64 + 0.5, -60.0, sz as f64 + 0.5]);
        t.set_block(sx, -60, sz, st("stone", &[]), false);
        assert_eq!(spot(&mut t), [sx as f64 + 0.5, -59.0, sz as f64 + 0.5]);
        // Water on top is no place to stand: the fallback lifts the player out of it.
        t.set_block(sx, -59, sz, st("water", &[]), false);
        assert_eq!(spot(&mut t), [sx as f64 + 0.5, -58.0, sz as f64 + 0.5]);
        // Wet and blocked spots are skipped while dry ones are left.
        t.console_command("gamerule respawn_radius 1", false);
        for _ in 0..50 {
            let at = spot(&mut t);
            assert!(at[1] == -60.0 && (at[0], at[2]) != (sx as f64 + 0.5, sz as f64 + 0.5), "{at:?}");
        }
        // Spectator servers use the spawn block itself, adventure servers its column.
        t.s.gamemode = 3;
        let (_, sy, _) = t.worlds.overworld.spawn();
        assert_eq!(spot(&mut t), [sx as f64 + 0.5, sy.floor(), sz as f64 + 0.5]);
        t.s.gamemode = 2;
        assert_eq!(spot(&mut t), [sx as f64 + 0.5, -58.0, sz as f64 + 0.5]);
    }
}
