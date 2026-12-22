//! Turtle eggs, ported from vanilla 26.4.1 `TurtleEggBlock`: they crack and hatch on sand
//! (almost only at dawn, by the overworld's `turtle_egg_hatch_chance`), and break when
//! walked or landed on and when a player mines them (one egg at a time).

use super::update::*;
use super::*;

fn is_egg(state: u16) -> bool {
    registry().block_of(state).name == "turtle_egg"
}

/// The overworld timeline's `gameplay/turtle_egg_hatch_chance` (timeline/day.json: constant
/// ease, 1.0 from tick 21062 of the day, 0.002 from 21905).
pub(super) fn hatch_chance(day_time: i64) -> f32 {
    if (21062..21905).contains(&day_time.rem_euclid(24000)) { 1.0 } else { 0.002 }
}

impl Sim {
    fn on_sand(&self, p: P) -> bool {
        crate::data::items::tags().block("sand").is_some_and(|t| t.contains(registry().block_index(self.bs(rel(p, DOWN)))))
    }

    fn egg_sound(&self, p: P, java: &'static str, bedrock: &'static str) {
        self.play(p, java, bedrock, 0.7, 0.9 + fastrand::f32() * 0.2);
    }

    /// `TurtleEggBlock.randomTick`: crack, then hatch into baby turtles.
    pub(super) fn turtle_egg_random_tick(&mut self, state: u16, p: P) -> bool {
        if !is_egg(state) {
            return false;
        }
        let chance = hatch_chance(self.time.day_time());
        if !(chance > 0.0 && fastrand::f32() < chance) || !self.on_sand(p) {
            return true;
        }
        let hatch: u8 = registry().prop(state, "hatch").and_then(|v| v.parse().ok()).unwrap_or(0);
        if hatch < 2 {
            self.egg_sound(p, "entity.turtle.egg_crack", "block.turtle_egg.crack");
            self.set_block_flags(p, kind::set_str(state, "hatch", &(hatch + 1).to_string()), fl::CLIENTS);
            return true;
        }
        self.egg_sound(p, "entity.turtle.egg_hatch", "block.turtle_egg.hatch");
        self.set_block_flags(p, ids::AIR, fl::ALL);
        let eggs: u8 = registry().prop(state, "eggs").and_then(|v| v.parse().ok()).unwrap_or(1);
        let Some(ty) = crate::game::mob::types::by_name("turtle") else { return true };
        for i in 0..eggs {
            self.broadcast(Event::BlockBroken { by: 0, x: p[0], y: p[1], z: p[2], state });
            // `EntityTypes.TURTLE.create` + setAge(-24000): no finalizeSpawn. It comes back to
            // this beach.
            let id = self.alloc_id();
            let pos = [p[0] as f64 + 0.3 + i as f64 * 0.2, p[1] as f64, p[2] as f64 + 0.3];
            let mut m = crate::game::mob::Mob::new(ty, id, pos, crate::game::mob::SpawnReason::Breeding);
            m.set_baby_age(-24000);
            crate::game::mob::kinds::turtle::set_home(&mut m, p);
            self.add_mob(m);
        }
        self.send_block_changes();
        true
    }

    /// `TurtleEggBlock.onPlace`: eggs on sand show the placement particles.
    pub(super) fn turtle_egg_on_place(&mut self, state: u16, p: P, old: u16) {
        if is_egg(state) && !is_egg(old) && self.on_sand(p) {
            self.broadcast_near(pos_center(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 2012, bedrock: 0, data: 15 });
        }
    }

    /// `TurtleEggBlock.destroyEgg` for a player: walking on eggs (1 in 100 each step, not
    /// when sneaking) or landing on them (1 in 3).
    pub(super) fn turtle_egg_trample(&mut self, p: P, randomness: u32) {
        let state = self.bs(p);
        if is_egg(state) && fastrand::u32(0..randomness) == 0 {
            self.decrease_eggs(p, state);
        }
    }

    /// `TurtleEggBlock.decreaseEggs`: one egg goes; the last takes the block with it.
    fn decrease_eggs(&mut self, p: P, state: u16) {
        self.egg_sound(p, "entity.turtle.egg_break", "block.turtle_egg.break");
        let eggs: u8 = registry().prop(state, "eggs").and_then(|v| v.parse().ok()).unwrap_or(1);
        if eggs <= 1 {
            self.destroy_block_world(p, false, 512);
        } else {
            self.set_block_flags(p, kind::set_str(state, "eggs", &(eggs - 1).to_string()), fl::CLIENTS);
            self.broadcast(Event::BlockBroken { by: 0, x: p[0], y: p[1], z: p[2], state });
        }
        self.send_block_changes();
    }

    /// `TurtleEggBlock.playerDestroy`: after a player mines eggs, the rest stay (one fewer).
    pub(super) fn turtle_egg_player_destroyed(&mut self, p: P, state: u16) {
        if is_egg(state) {
            self.decrease_eggs(p, state);
        }
    }
}

fn pos_center(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}
