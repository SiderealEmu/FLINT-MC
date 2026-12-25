//! What an effect does when its owner is hurt or dies: silverfish out of the infested, slimes
//! out of the oozing, cobwebs around the weaving, a gust from the wind charged.

use super::explosion::Interaction;
use super::update::P;
use super::*;
use crate::game::effect::{self, Effect};
use crate::game::mob::kinds::cube;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{Mob, SpawnReason};

/// Who dies with effects on: where it stood and how big it was.
#[derive(Clone, Copy, Debug)]
pub struct Fallen {
    pub id: i32,
    pub pos: [f64; 3],
    pub size: [f32; 2],
    pub player: bool,
}

/// `InfestedMobEffect.onMobHurt`: a tenth of the hits bring out a silverfish or two, thrown
/// about where the owner looks. `rand` gives numbers from 0 to 1.
pub fn infested(effects: &[Effect], pos: [f64; 3], height: f32, yaw: f32, pitch: f32, rand: &mut impl FnMut() -> f32) -> Vec<Mob> {
    if !effects.iter().any(|e| e.id == effect::INFESTED) || rand() > 0.1 {
        return Vec::new();
    }
    let count = 1 + (rand() * 2.0) as i32;
    let at = [pos[0], pos[1] + height as f64 / 2.0, pos[2]];
    (0..count)
        .map(|_| {
            let (yr, pr) = ((-yaw).to_radians(), pitch.to_radians());
            let look = [yr.sin() * pr.cos() * 0.3, -pr.sin() * 0.45, yr.cos() * pr.cos() * 0.3];
            let (s, c) = ((rand() - 0.5) * std::f32::consts::PI).sin_cos();
            let mut m = Mob::new(ty::SILVERFISH, 0, at, SpawnReason::Triggered);
            turn(&mut m, rand() * 360.0);
            m.vel = [(look[0] * c + look[2] * s) as f64, look[1] as f64, (look[2] * c - look[0] * s) as f64];
            m
        })
        .collect()
}

fn turn(m: &mut Mob, yaw: f32) {
    (m.yaw, m.old_yaw, m.head_yaw, m.body_yaw) = (yaw, yaw, yaw, yaw);
}

impl Sim {
    /// Silverfish that came out of someone, with their squeak (`playSound(SILVERFISH_HURT)`).
    pub(super) fn infested_out(&mut self, list: Vec<Mob>) {
        for m in list {
            let pos = m.pos;
            let id = self.add_mob(m);
            self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.silverfish.hurt", bedrock: "", pos, volume: 1.0, pitch: 1.0 });
            self.broadcast_near(pos, 16.0, Event::ActorSound { id, pos, name: "hurt", entity: "minecraft:silverfish" });
        }
    }

    /// A player was hurt.
    pub(super) fn player_infested(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let s = &p.snap.pos;
        let out = infested(&p.effects, [s.x, s.y, s.z], p.height() as f32, s.yaw, s.pitch, &mut fastrand::f32);
        self.infested_out(out);
    }

    /// A dead player's body goes (20 ticks after, or on respawning before): its effects end.
    pub(super) fn player_effects_end(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let effects = std::mem::take(&mut p.effects);
        if effects.is_empty() {
            return;
        }
        p.effects_dirty = true;
        // (A Java client's next body begins without any; a Bedrock client keeps what it knows.)
        if p.snap.edition == Edition::Bedrock {
            for e in &effects {
                p.send(Event::EffectRemoved { effect: e.id });
            }
        }
        let who = Fallen { id, pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], size: [p.width() as f32, p.height() as f32], player: true };
        self.effects_end(who, &effects.iter().map(|e| e.id).collect::<Vec<_>>());
    }

    /// `MobEffect.onMobRemoved` of each effect of someone killed.
    pub(super) fn effects_end(&mut self, who: Fallen, effects: &[u8]) {
        for &e in effects {
            match e {
                effect::OOZING => self.ooze(who),
                effect::WEAVING if who.player || self.rules.bool("mob_griefing") => self.weave(who.pos),
                effect::WIND_CHARGED => {
                    let at = [who.pos[0], who.pos[1] + (who.size[1] / 2.0) as f64, who.pos[2]];
                    let power = 3.0 + fastrand::f32() * 2.0;
                    self.explode_as(at, power, false, Interaction::Trigger, Some(who.id), None, Blast::WindCharged);
                }
                _ => {}
            }
        }
    }

    /// `OozingMobEffect`: two medium slimes, fewer where the cramming limit is near.
    fn ooze(&mut self, who: Fallen) {
        let limit = self.rules.int("max_entity_cramming") as i64;
        let mut count = 2i64;
        if limit >= 1 {
            let w = who.size[0] as f64 / 2.0 + 2.0;
            let near = Aabb {
                min: [who.pos[0] - w, who.pos[1] - 2.0, who.pos[2] - w],
                max: [who.pos[0] + w, who.pos[1] + who.size[1] as f64 + 2.0, who.pos[2] + w],
            };
            let slimes = self.mobs.list.near(&near).into_iter().filter(|m| m.ty == ty::SLIME && m.id != who.id).count();
            count = count.min((limit - slimes as i64).max(0));
        }
        for _ in 0..count {
            let mut m = Mob::new(ty::SLIME, 0, [who.pos[0], who.pos[1] + 0.5, who.pos[2]], SpawnReason::Triggered);
            cube::set_size(&mut m, 2, true);
            turn(&mut m, fastrand::f32() * 360.0);
            self.add_mob(m);
        }
    }

    /// `WeavingMobEffect`: two or three cobwebs on floors within a block, in 15 tries.
    fn weave(&mut self, pos: [f64; 3]) {
        let c = pos.map(|v| v.floor() as i32);
        let want = 2 + fastrand::usize(0..2);
        let mut spots: Vec<P> = Vec::new();
        for _ in 0..15 {
            let p = c.map(|v| v - 1 + fastrand::i32(0..3));
            if !spots.contains(&p) && registry().info(self.bs(p)).has(flag::REPLACEABLE) && update::sturdy(self.bs([p[0], p[1] - 1, p[2]]), 1) {
                spots.push(p);
                if spots.len() >= want {
                    break;
                }
            }
        }
        let web = registry().block("cobweb").unwrap().default;
        for p in spots {
            self.set_block_flags(p, web, update::fl::ALL);
            let [x, y, z] = p;
            self.broadcast_near(p.map(|v| v as f64 + 0.5), 64.0, Event::LevelEvent { x, y, z, java: 3018, bedrock: 9814, data: 0 });
        }
    }
}
