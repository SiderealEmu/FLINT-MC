//! What other players see of how a player holds itself (game/stance.rs): vanilla's server
//! works out swimming and the pose itself each tick (`Entity.updateSwimming`,
//! `Player.updatePlayerPose`) and sends them, with the sneak and sprint flags, to everyone
//! who sees the player (the player too).

use super::*;
use crate::data::behavior::{LAVA, WATER};
use crate::game::mob::fluid::SWIMMABLE;
use super::player_moves::Walls;
use crate::game::physics::Aabb;
use crate::game::stance::{self, Stance, pose};

impl Player {
    /// What others are shown (`stance_shown`): the keys the client pressed since the player's
    /// last turn, with the swimming and the pose that turn came to. Vanilla's tracker sends
    /// them before the player's own tick.
    pub(super) fn show_stance(&mut self) {
        // Lying down in a bed and getting up set the pose at once (`startSleeping`,
        // `stopSleeping`), sent with the bed.
        let pose = if self.sleep.bed.is_some() {
            pose::SLEEPING
        } else if self.stance.pose == pose::SLEEPING && !self.stance.flat {
            pose::STANDING
        } else {
            self.stance.pose
        };
        let keys = if self.dead { (self.stance.crouching, self.stance.sprinting) } else { (self.env.sneaking, self.sprinting) };
        let shown = Stance { crouching: keys.0, sprinting: keys.1, pose, ..self.stance };
        if self.stance_shown != shown {
            self.stance_shown = shown;
            self.effects_dirty = true;
        }
    }
}

impl Sim {
    /// One tick of a player's stance; a change goes out with the player's look in the next.
    pub(in crate::game::sim) fn stance_tick(&mut self, id: i32) {
        let up = |p: &Player| p.is_flying() || p.vehicle.is_some() || p.sleep.bed.is_some() || p.fall_flying || p.gamemode == 3;
        if self.players.get(&id).is_some_and(|p| p.flat.is_some() && up(p)) {
            self.gets_up(id);
        }
        let Some(p) = self.players.get(&id) else { return };
        // (`hasClientLoaded`: the keys of someone on the death screen are not heard; the body
        // stays as it was, but gets up where a blast made room.)
        let (sneaking, sprinting) = if p.dead { (p.stance.crouching, p.stance.sprinting) } else { (p.env.sneaking, p.sprinting) };
        // Only a player that may fly flies (`Abilities.flying` needs `mayfly`).
        let flying = p.is_flying();
        let passenger = p.vehicle.is_some();
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        // Bedrock clients send single-precision positions, a float step or so off (a player
        // on the ground can be a millionth of a block into it): allow for that step.
        let slack = if p.snap.edition == crate::game::Edition::Bedrock {
            let m = at.iter().fold(1.0f32, |m, v| m.max(v.abs() as f32));
            (f32::from_bits(m.to_bits() + 1) - m) as f64
        } else {
            0.0
        };
        // `Player.updateSwimming`: never while flying; else `Entity.updateSwimming`.
        let swimming = !flying
            && sprinting
            && !passenger
            && if p.stance.swimming {
                (p.env.in_water && SWIMMABLE.has(WATER)) || (p.env.in_lava && SWIMMABLE.has(LAVA))
            } else {
                let feet = [at[0].floor() as i32, (at[1] + slack).floor() as i32, at[2].floor() as i32];
                SWIMMABLE.has(self.player_eye_in(p)) && SWIMMABLE.has(self.fluid_height_at(feet[0], feet[1], feet[2]).0.kind)
            };
        // (Who is in water with a plugin wanting them on their belly swims or crawls all the same.)
        let flat = p.flat.filter(|_| !p.dead);
        // `getDesiredPose`.
        let desired = if p.sleep.bed.is_some() {
            pose::SLEEPING
        } else if let Some(flat) = flat {
            flat.pose()
        } else if swimming {
            pose::SWIMMING
        } else if p.fall_flying {
            pose::FALL_FLYING
        } else if self.eng.spins.contains_key(&id) {
            pose::SPIN_ATTACK
        } else if sneaking && !flying {
            pose::CROUCHING
        } else {
            pose::STANDING
        };
        // `updatePlayerPose`: a pose the player doesn't fit in gives way to crouching, then
        // to crawling; with no room even to crawl the pose stays as it was.
        let walls = self.walls_for(p);
        let scale = p.attr(crate::game::attribute::SCALE);
        // (On Java's server that is asked where the server's own moving of the player took it in
        // this tick, before it goes back to where the client says it is.)
        let there = if p.snap.edition == crate::game::Edition::Java { std::array::from_fn(|i| at[i] + p.melee.slid[i]) } else { at };
        let fits = |p: u8| player_fits(&walls, there, p, scale, slack);
        let mut new_pose = p.stance.pose;
        if fits(pose::SWIMMING) {
            new_pose = if p.gamemode == 3 || passenger || fits(desired) {
                desired
            } else if fits(pose::CROUCHING) {
                pose::CROUCHING
            } else {
                pose::SWIMMING
            };
        }
        // Moving: a step of more than a hundredth of a block this tick or the last (a tick
        // without a step from the client doesn't count as stopping). A Bedrock client says
        // that it stands still, so silence from it is a slow connection, not a stop.
        let wait = if p.snap.edition == crate::game::Edition::Bedrock { 20 } else { 1 };
        let moving = p.move_tick != 0 && self.tick.saturating_sub(p.move_tick) <= wait;
        let now = Stance { crouching: sneaking, sprinting, swimming, pose: new_pose, moving, flat: flat.is_some() };
        if let Some(p) = self.players.get_mut(&id) {
            if p.stance.pose != now.pose {
                p.scale_now = scale;
            }
            p.stance = now;
        }
    }

}

/// `canPlayerFitWithinBlocksAndEntitiesWhen`: the box of `pose` at `at` (shrunk by 1.0E-7, and
/// by `slack` more) touches no block, no boat or the like, and not the world border.
fn player_fits(walls: &Walls, at: [f64; 3], p: u8, scale: f64, slack: f64) -> bool {
    let e = 1.0e-7 + slack;
    let b = Aabb::at(at, stance::width(p) * scale, stance::height(p) * scale);
    walls.free(&Aabb { min: b.min.map(|v| v + e), max: b.max.map(|v| v - e) })
}

#[cfg(test)]
mod tests {
    use crate::game::Event;
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::{sim, st};
    use crate::game::sim::update::fl;
    use crate::game::stance::pose;

    /// A player whose connection stalls for a moment is still shown as moving on Bedrock; one
    /// that says it stands still is not.
    #[test]
    fn a_stalled_connection_is_no_stop() {
        let mut s = sim("stance_moving");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.players.get_mut(&id).unwrap().snap.edition = crate::game::Edition::Bedrock;
        s.tick = 100;
        let from = s.players[&id].snap.pos;
        let to = crate::game::Pos { z: from.z + 0.2, ..from };
        s.moved(id, to);
        let mut moving = |s: &mut crate::game::sim::Sim, ticks: u64| {
            s.tick += ticks;
            s.stance_tick(id);
            s.players[&id].stance.moving
        };
        assert!(moving(&mut s, 0));
        assert!(moving(&mut s, 5), "five ticks without a word");
        s.moved(id, to);
        assert!(!moving(&mut s, 0), "it says it stands still");
        s.moved(id, from);
        assert!(moving(&mut s, 0));
        assert!(!moving(&mut s, 30), "gone quiet for good");
    }

    /// Sneaking, sprinting in water and crawling under a slab: what the player's look says,
    /// and what everyone is told.
    #[test]
    fn others_see_players_sneak_swim_and_crawl() {
        let mut s = sim("stance");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let (_other, mut seen) = join(&mut s, [3.5, -60.0, 0.5]);
        // Two ticks: the keys show at once, swimming and the pose a tick later.
        let mut step = |s: &mut crate::game::sim::Sim| {
            let mut seen_now = Vec::new();
            for _ in 0..2 {
                s.tell_of_players();
                s.stance_tick(id);
                while let Ok(e) = seen.try_recv() {
                    if let Event::Look { id: i, look } = &*e {
                        if *i == id {
                            seen_now.push((look.stance.java_flags(), look.stance.pose));
                        }
                    }
                }
            }
            seen_now
        };
        s.players.get_mut(&id).unwrap().env.sneaking = true;
        assert_eq!(step(&mut s), [(0x02, pose::STANDING), (0x02, pose::CROUCHING)]);
        assert_eq!(step(&mut s), [], "nothing new to tell");
        // Flying in creative: the sneak flag stays, the pose doesn't crouch.
        s.players.get_mut(&id).unwrap().gamemode = 1;
        s.players.get_mut(&id).unwrap().flying = true;
        assert_eq!(step(&mut s), [(0x02, pose::STANDING)]);
        {
            let p = s.players.get_mut(&id).unwrap();
            p.flying = false;
            p.env.sneaking = false;
            p.sprinting = true;
        }
        assert_eq!(step(&mut s), [(0x08, pose::STANDING)]);
        // Sprinting with the eyes under water: swimming.
        for y in -60..=-58 {
            s.set_block_flags([0, y, 0], st("water", &[("level", "0")]), fl::CLIENTS);
        }
        s.players.get_mut(&id).unwrap().env.in_water = true;
        assert_eq!(step(&mut s), [(0x18, pose::SWIMMING)]);
        // Out of the water under a slab a block up: no room to stand or crouch.
        for y in -60..=-58 {
            s.set_block_flags([0, y, 0], st("air", &[]), fl::CLIENTS);
        }
        s.set_block_flags([0, -59, 0], st("smooth_stone_slab", &[("type", "bottom")]), fl::CLIENTS);
        s.players.get_mut(&id).unwrap().sprinting = false;
        s.players.get_mut(&id).unwrap().env.in_water = false;
        assert_eq!(step(&mut s), [(0x10, pose::SWIMMING), (0x00, pose::SWIMMING)], "crawling");
        s.set_block_flags([0, -59, 0], st("air", &[]), fl::CLIENTS);
        assert_eq!(step(&mut s), [(0x00, pose::STANDING)]);
    }

    /// Someone dead gets up where a blast made room, and stays as low as they were whatever
    /// the keys say on the death screen.
    #[test]
    fn the_dead_get_up_where_there_is_room() {
        let mut s = sim("stance_dead");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.set_block(0, -59, 0, st("stone", &[]), true);
        s.stance_tick(id);
        assert_eq!(s.players[&id].stance.pose, pose::SWIMMING);
        s.players.get_mut(&id).unwrap().dead = true;
        s.set_block(0, -59, 0, 0, true);
        s.stance_tick(id);
        assert_eq!(s.players[&id].stance.pose, pose::STANDING);
        let p = s.players.get_mut(&id).unwrap();
        (p.dead, p.env.sneaking) = (false, true);
        s.stance_tick(id);
        let p = s.players.get_mut(&id).unwrap();
        (p.dead, p.env.sneaking) = (true, false);
        s.stance_tick(id);
        assert_eq!(s.players[&id].stance.pose, pose::CROUCHING);
    }
}
