//! What conditions ask about an entity's state as vanilla's `Entity` answers it: its flags, how
//! it last moved, what it stands on and (for players) what they look at.

use crate::game::mob::blocks::{self, Special};
use crate::game::mob::{motion, types::MobType, view::Region};
use crate::game::physics::Aabb;
use crate::game::predicate::Flag;
use crate::game::sim::Sim;

const CROUCHING: i32 = crate::game::stance::pose::CROUCHING as i32;

impl Sim {
    /// Whether a condition's flag is as wanted (`EntityFlagsPredicate`). Only living entities
    /// are asked whether they glide or are babies: the others always pass.
    pub(super) fn flag_is(&self, id: i32, f: Flag, want: bool) -> bool {
        let has = if let Some(p) = self.players.get(&id) {
            match f {
                Flag::OnGround => p.snap.pos.on_ground,
                Flag::OnFire => p.env.fire > 0,
                Flag::Sneaking => p.stance.pose as i32 == CROUCHING,
                Flag::Sprinting => p.sprinting,
                Flag::Swimming => p.stance.swimming,
                Flag::Flying => p.fall_flying || p.is_flying(),
                Flag::InWater => p.env.in_water,
                Flag::FallFlying => p.fall_flying,
                Flag::Baby => false,
            }
        } else if let Some(m) = self.mobs.list.get(&id) {
            match f {
                Flag::Baby | Flag::FallFlying if !m.t.has(MobType::LIVING) => return true,
                Flag::OnGround => m.on_ground,
                Flag::OnFire => m.on_fire(),
                Flag::Sneaking => m.crouching || m.pose() == CROUCHING || crate::game::mob::kinds::fox::crouches(m),
                Flag::Sprinting => m.sprinting,
                Flag::Swimming => m.swimming,
                Flag::InWater => m.in_water(),
                Flag::Baby => m.is_baby() || m.ty == crate::game::mob::types_gen::id::ARMOR_STAND && crate::game::mob::decor::stand::is_small(m),
                Flag::Flying | Flag::FallFlying => false,
            }
        } else if let Some(e) = self.entities.get(&id) {
            match f {
                Flag::Baby | Flag::FallFlying => return true,
                Flag::OnGround => e.on_ground,
                Flag::OnFire => e.fire > 0 && !crate::game::sim::entity_fire::fire_immune(e),
                Flag::InWater => e.wet.in_water(),
                Flag::Sneaking | Flag::Sprinting | Flag::Swimming | Flag::Flying => false,
            }
        } else {
            false
        };
        has == want
    }

    /// `Entity.getKnownMovement`: how it moves in a tick. A player goes as its client last
    /// moved it or with what carries it, and what a player steers goes as the player does.
    pub(super) fn known_movement(&self, id: i32) -> [f64; 3] {
        let steering = |id: i32| self.mobs.list.get(&id).and_then(|m| m.controller);
        let known = |p: &crate::game::player::Player| if self.tick.saturating_sub(p.melee.known_tick) <= 1 { p.melee.known } else { [0.0; 3] };
        if let Some(p) = self.players.get(&id) {
            return match p.vehicle.filter(|v| steering(*v) != Some(id)) {
                Some(v) => self.known_movement(v),
                None => known(p),
            };
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return m.controller.filter(|_| m.alive()).and_then(|c| self.players.get(&c)).map_or(m.vel, known);
        }
        self.entities.get(&id).map_or([0.0; 3], |e| e.vel)
    }

    pub(super) fn fallen(&self, id: i32) -> f64 {
        let of_mob = || self.mobs.list.get(&id).map(|m| m.fall_distance);
        self.players.get(&id).map(|p| p.fall_distance).or_else(of_mob).or_else(|| self.entities.get(&id).map(|e| e.fall)).unwrap_or(0.0)
    }

    /// The block it stands on (`getOnPos`), if it stands on something.
    pub(super) fn stands_on(&self, id: i32) -> Option<[i32; 3]> {
        if let Some(p) = self.players.get(&id) {
            return p.snap.pos.on_ground.then(|| self.player_support(p.feet(), p.width(), true).0);
        }
        let view = Region::new(&self.world);
        if let Some(m) = self.mobs.list.get(&id) {
            return m.on_ground.then(|| motion::on_pos(m, &view, 1.0e-5));
        }
        self.entities.get(&id).filter(|e| e.on_ground).map(|e| e.on_pos(&view, 1.0e-5))
    }

    /// The block whose friction and speed it feels
    /// (`getBlockPosBelowThatAffectsMyMovement`).
    pub(super) fn moves_on(&self, id: i32) -> Option<[i32; 3]> {
        let view = Region::new(&self.world);
        if let Some(p) = self.players.get(&id) {
            let (at, state) = self.player_support(p.feet(), p.width(), p.snap.pos.on_ground);
            let tall = p.snap.pos.on_ground && matches!(blocks::special(state), Special::Wall | Special::FenceGate);
            return Some(if tall { at } else { [at[0], (p.snap.pos.y - 0.500001_f32 as f64).floor() as i32, at[2]] });
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return Some(motion::pos_below(m, &view));
        }
        self.entities.get(&id).map(|e| e.pos_below(&view))
    }

    /// The entity a player looks at, up to 100 blocks away with nothing between their eyes
    /// (`PlayerPredicate`'s `looking_at`).
    pub(super) fn looked_at(&self, id: i32) -> Option<i32> {
        let p = self.players.get(&id)?;
        let from = p.eye();
        let look = motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw);
        let to: [f64; 3] = std::array::from_fn(|i| from[i] + look[i] * 100.0);
        let way = Aabb { min: std::array::from_fn(|i| from[i].min(to[i]) - 1.0), max: std::array::from_fn(|i| from[i].max(to[i]) + 1.0) };
        let mut best: Option<(f64, i32)> = None;
        let mut meet = |id: i32, bb: Aabb| {
            if !bb.intersects(&way) {
                return;
            }
            let Some(at) = crate::game::sim::projectile::clip_aabb(&bb, from, to) else { return };
            let d = (0..3).map(|i| (at[i] - from[i]).powi(2)).sum::<f64>();
            // (Equally near ones by id, whatever order they are looked at in.)
            if best.is_none_or(|b| (d, id) < b) {
                best = Some((d, id));
            }
        };
        for o in self.players.values().filter(|o| o.snap.id != id && o.gamemode != 3) {
            meet(o.snap.id, o.bb());
        }
        for m in self.mobs.list.values().filter(|m| !m.removed) {
            meet(m.id, m.bb());
        }
        for (&i, e) in &self.entities {
            meet(i, e.bb());
        }
        let (_, hit) = best?;
        // `LivingEntity.hasLineOfSight`.
        let seen = self.ent(hit)?;
        let eye = [seen.pos[0], seen.pos[1] + seen.eye, seen.pos[2]];
        let far = (0..3).map(|i| (eye[i] - from[i]).powi(2)).sum::<f64>() > 128.0 * 128.0;
        let who = crate::game::collide::Who::player(p);
        (!far && crate::game::sim::projectile::clip_blocks_for(&self.world, &who, from, eye).is_none()).then_some(hit)
    }

    /// Whether the keys a player holds are as wanted: forward, backward, left, right, jump,
    /// sneak and sprint by their number.
    pub(super) fn keys_are(&self, p: &crate::game::player::Player, want: &[(usize, bool)]) -> bool {
        use crate::game::mob::vehicle::boat::key;
        want.iter().all(|&(n, on)| {
            let held = match [key::UP, key::DOWN, key::LEFT, key::RIGHT, key::JUMP].get(n) {
                Some(k) => p.ride_keys & k != 0,
                None if n == 5 => p.env.sneaking,
                None => p.ride_keys & key::SPRINT != 0,
            };
            held == on
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::game::mob::vehicle::boat::key;
    use crate::game::sim::Sim;
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::sim;
    use crate::game::stats::{Stat, custom};

    fn holds(s: &mut Sim, who: &str, predicate: &str) -> bool {
        let line = format!("execute as {who} at @s if predicate {{type:entity_properties,entity:this,predicate:{{{predicate}}}}}");
        s.console_command(&line, false).concat() == "Test passed"
    }

    /// Statistics, keys, what is looked at and how it moves (the answers are vanilla's:
    /// tools/parity/player_conditions.py asks for many more).
    #[test]
    fn conditions_about_a_player() {
        let mut s = sim("player-conditions");
        s.console_command("fill -3 -60 -3 6 -56 12 air", false);
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let who = "@a";
        let me = "'type_specific/player'";
        {
            let p = s.players.get_mut(&id).unwrap();
            p.stats.set(Stat::custom(custom::OPEN_CHEST), 7);
            p.stats.set(Stat::parse("mined", "stone").unwrap(), 5);
            p.ride_keys = key::UP | key::JUMP;
            p.env.sneaking = true;
        }
        for (stats, want) in [("{type:mined,stat:stone,value:5}", true), ("{type:mined,stat:stone},{type:custom,stat:open_chest,value:{max:6}}", false), ("{type:killed,stat:pig,value:0}", true), ("{type:custom,stat:open_chest,value:{min:7}}", true)] {
            assert_eq!(holds(&mut s, who, &format!("{me}:{{stats:[{stats}]}}")), want, "{stats}");
        }
        for (keys, want) in [("forward:1b,jump:1b,sneak:1b", true), ("forward:1b,sprint:1b", false), ("left:0b,backward:0b", true), ("", true), ("sneak:0b", false)] {
            assert_eq!(holds(&mut s, who, &format!("{me}:{{input:{{{keys}}}}}")), want, "{keys}");
        }
        // Looking south at a pig, with a cow behind it; then a wall between.
        for c in ["summon pig 0.5 -59.2 4.5 {NoAI:1b,NoGravity:1b,Tags:[near]}", "summon cow 0.5 -60 8.5 {NoAI:1b,Tags:[far]}"] {
            s.console_command(c, false);
        }
        let looks = |s: &mut Sim, what: &str| holds(s, "@a", &format!("{me}:{{looking_at:{{{what}}}}}"));
        assert!(looks(&mut s, "entity_type:pig") && looks(&mut s, "distance:{absolute:{max:5}}") && !looks(&mut s, "entity_type:cow"));
        s.players.get_mut(&id).unwrap().snap.pos.yaw = 90.0;
        assert!(!looks(&mut s, ""), "nothing there");
        s.players.get_mut(&id).unwrap().snap.pos.yaw = 0.0;
        s.console_command("fill -1 -60 3 1 -57 3 stone", false);
        assert!(!looks(&mut s, ""), "a wall is in the way");
        // Movement counts in blocks a second.
        let now = s.tick;
        let p = s.players.get_mut(&id).unwrap();
        (p.melee.known, p.melee.known_tick) = ([0.2, 0.0, 0.0], now);
        assert!(holds(&mut s, who, "movement:{x:{min:3.99,max:4.01},speed:{min:3.99,max:4.01}}"));
        s.console_command("data merge entity @e[tag=near,limit=1] {Motion:[0d,-0.25d,0d]}", false);
        assert!(holds(&mut s, "@e[tag=near]", "movement:{vertical_speed:5,y:-5}"));
    }

    /// The block a player stands on is one that holds them up, even beside a lower one that
    /// is nearer.
    #[test]
    fn what_holds_a_player_up() {
        let mut s = sim("player-footing");
        for c in ["fill -3 -60 -3 6 -56 12 air", "setblock 1 -60 1 chest", "setblock 0 -60 1 stone"] {
            s.console_command(c, false);
        }
        let (_id, _rx) = join(&mut s, [1.2, -59.0, 1.5]);
        assert!(holds(&mut s, "@a", "stepping_on:{block:{blocks:stone}}"));
        // (Half a block below that, but in the stone's column.)
        assert!(holds(&mut s, "@a", "movement_affected_by:{block:{blocks:stone}}"));
    }

    /// Things that do not live have no opinion about gliding, and small armour stands are
    /// babies.
    #[test]
    fn flags_of_things() {
        let mut s = sim("entity-flags");
        for c in ["summon armor_stand 0 -60 0 {Small:1b,Tags:[a]}", "summon oak_boat 3 -60 3 {Tags:[b]}", "summon pig 5 -60 5 {Tags:[p],NoAI:1b}"] {
            s.console_command(c, false);
        }
        assert!(holds(&mut s, "@e[tag=a]", "flags:{is_baby:1b}"));
        assert!(holds(&mut s, "@e[tag=b]", "flags:{is_baby:1b,is_fall_flying:1b}") && holds(&mut s, "@e[tag=b]", "flags:{is_baby:0b}"));
        assert!(holds(&mut s, "@e[tag=p]", "flags:{is_baby:0b}") && !holds(&mut s, "@e[tag=p]", "flags:{is_fall_flying:1b}"));
    }
}
