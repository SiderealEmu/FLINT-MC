//! The end of a player's own turn (`LivingEntity.pushEntities`, `Player.aiStep`): it shoves the
//! mobs and players it touches and is shoved back, and touches what minds that (cubes and
//! pufferfish hurt it, sulfur cubes roll away). By then every mob has had its turn.

use super::sections::turn;
use super::*;
use crate::game::mob::scene::{Ent, Teams};
use crate::game::mob::{self, motion, view::Region};

/// The players of a level from west to east, so that each finds those near it without a look at
/// everybody.
pub(super) struct ByX {
    pub all: Vec<Stands>,
    /// Half the width of the widest, and the height of the tallest.
    pub half: f64,
    pub tall: f64,
    /// They shove others: not while the game is frozen.
    shove: bool,
}

/// A player and where they are.
pub(super) struct Stands {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub id: i32,
}

impl Sim {
    pub(super) fn players_by_x(&self, shove: bool) -> ByX {
        let (mut all, mut half, mut tall) = (Vec::with_capacity(self.players.len()), 0.0f64, 0.0f64);
        for p in self.players.values() {
            all.push(Stands { x: p.snap.pos.x, y: p.snap.pos.y, z: p.snap.pos.z, id: p.snap.id });
            (half, tall) = (half.max(p.width() / 2.0), tall.max(p.height()));
        }
        all.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.id.cmp(&b.id)));
        ByX { all, half, tall, shove }
    }

    #[cfg(test)]
    pub(super) fn players_meet_others(&mut self) {
        let by_x = self.players_by_x(true);
        for id in self.players.keys().copied().collect::<Vec<i32>>() {
            self.player_meets(id, &by_x);
        }
    }

    pub(super) fn player_meets(&mut self, id: i32, by_x: &ByX) {
        let Some(p) = self.players.get(&id).filter(|p| !p.body_gone() && p.gamemode != 3) else { return };
        let dead = p.dead;
        // From where the server's copy of the player got to (`Player::slid`): somebody shoved
        // hard enough no longer touches what shoves them.
        let at = [0, 1, 2].map(|a| p.feet()[a] + p.melee.slid[a]);
        let bb = Aabb::at(at, p.width(), p.height());
        let reach = bb.inflate(1.0, 0.5, 1.0);
        let (from, to) = (bb.min[0] - by_x.half - 1.0, bb.max[0] + by_x.half + 1.0);
        let first = by_x.all.partition_point(|e| e.x < from);
        let others = by_x.all[first..].iter().take_while(|e| e.x <= to).filter(|e| e.id != id);
        let players: Vec<i32> = others.map(|e| e.id).filter(|o| self.players.get(o).is_some_and(|o| o.bb().intersects(&bb))).collect();
        let mobs: Vec<i32> = self.mobs.list.near(&reach).into_iter().filter(|m| !m.removed && m.bb().intersects(&reach)).map(|m| m.id).collect();
        if by_x.shove && !(players.is_empty() && mobs.is_empty()) {
            self.player_shoves(id, at, &bb, players, &mobs);
        }
        if !dead {
            self.player_touches(id, &mobs);
        }
    }

    /// `ServerPlayer.pushEntities`.
    fn player_shoves(&mut self, id: i32, at: [f64; 3], bb: &Aabb, players: Vec<i32>, mobs: &[i32]) {
        let now = self.world.game_time();
        let touched = mobs.iter().filter_map(|m| self.mobs.list.get(m)).filter(|m| m.bb().intersects(bb));
        let mut touched: Vec<_> = touched.map(|m| (turn(&m.listed, m.pos), self.ent_of(m))).collect();
        touched.extend(players.iter().filter_map(|o| self.players.get(o)).map(|p| (turn(&p.listed, p.feet()), mobs::player_ent(p, now))));
        touched.sort_by_key(|e| e.0);
        let Some(p) = self.players.get(&id).filter(|_| !touched.is_empty()) else { return };
        let (me, mount, root) = (mobs::player_ent(p, now), p.vehicle, self.root_vehicle(id));
        let teams = if self.no_teams() { Teams::default() } else { self.scene_teams() };
        let world = self.world.clone();
        let region = Region::new(&world);
        // (The dead shove, but are not shoved.)
        let dead = p.dead;
        let moves = !dead && (p.is_flying() || !motion::climbs_at(&region, at.map(|v| v.floor() as i32), p.fall_flying));
        let (mut pushed, mut back) = ([0.0; 3], [0.0; 3]);
        // How many there are, and how many of them ride nothing.
        let (mut count, mut free) = (0, 0);
        for (_, e) in &touched {
            if !e.pushable() || motion::climbing(e, e.pos, &region) || !teams.may_push(&me.team, &e.team) {
                continue;
            }
            count += 1;
            free += e.vehicle.is_none() as i64;
            // `AbstractMinecart.push`.
            if mob::vehicle::minecart::is_minecart(e.ty) {
                if mount != Some(e.id)
                    && let Some(m) = self.mobs.list.get_mut(&e.id)
                    && let Some([x, z]) = mob::vehicle::minecart::pushed_by(m, at)
                {
                    back = [back[0] + x, 0.0, back[2] + z];
                }
                continue;
            }
            // `AbstractBoat.push`: a boat only minds who is not above its bottom.
            if !e.living() && !(mob::vehicle::boat::is_boat(e.ty) && bb.min[1] <= e.bb.min[1]) {
                continue;
            }
            // `Shulker.push`, and sleepers: nothing comes of it.
            if self.root_vehicle(e.id) == root || e.ty == mob::types_gen::id::SHULKER || e.has(Ent::SLEEPING) {
                continue;
            }
            let Some([x, z]) = motion::shove(e.pos, at) else { continue };
            if !e.has(Ent::RIDDEN) {
                if let Some(m) = self.mobs.list.get_mut(&e.id) {
                    motion::nudge(m, [x, z]);
                } else if let Some(o) = self.players.get_mut(&e.id) {
                    o.pushed([x, 0.0, z]);
                }
            }
            pushed = [pushed[0] - x, 0.0, pushed[2] - z];
        }
        if let Some(p) = self.players.get_mut(&id) {
            if moves {
                p.pushed(pushed);
            }
            p.pushed(back);
        }
        // Too many in one place.
        let most = self.rules.int("max_entity_cramming") as i64;
        if !dead && most > 0 && count > most - 1 && fastrand::i32(0..4) == 0 && free > most - 1 {
            self.hurt(id, 6.0, DamageKind::Cramming, None, 0.0);
        }
    }

    /// `playerTouch` of mobs. (Items, orbs and arrows: `pickups`, `projectile_pickups`.)
    fn player_touches(&mut self, id: i32, mobs: &[i32]) {
        for &at in mobs {
            if self.mobs.list.get(&at).is_none_or(|m| !m.b.touched_by_players()) {
                continue;
            }
            self.with_mob(at, |m, cx| {
                if let Some(p) = cx.scene.get(id).cloned() {
                    m.b.player_touch(m, cx, &p);
                }
            });
        }
    }
}
