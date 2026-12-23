//! Snow golems (vanilla `SnowGolem`): goals, not a brain. They throw snowballs at monsters,
//! leave a trail of snow where they walk (with the `mob_griefing` rule on), melt in hot
//! places, hurt in water and rain, and lose their pumpkin to shears. Players build them
//! from two snow blocks and a carved pumpkin (sim/golems.rs).

use crate::game::mob::scene::Kinds;
use crate::game::mob::drops::{self, About};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::monster::RangedAttack;
use super::super::goals::target::NearestAttackableTarget;
use super::super::projectile as pj;
use super::super::scene::Ent;
use super::super::types_gen::{base, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, combat, types};
use super::{Behavior, Interact, own_sound};
use crate::game::damage::DamageKind;
use crate::game::envattr::Attr;
use crate::game::item::ItemStack;
use crate::nbt::{Compound, Tag};

/// `DATA_PUMPKIN_ID` bit 16: still wearing its pumpkin (the default).
const PUMPKIN: u8 = 16;

pub fn has_pumpkin(m: &Mob) -> bool {
    m.data.flag(meta::SNOW_GOLEM_PUMPKIN, PUMPKIN)
}

pub fn set_pumpkin(m: &mut Mob, on: bool) {
    m.data.set_flag(meta::SNOW_GOLEM_PUMPKIN, PUMPKIN, on);
}

/// The target goal's selector: any `Enemy` mob.
fn enemy(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    types::get(e.ty).is_a(base::ENEMY)
}

pub struct SnowGolem;
pub static SNOW_GOLEM: SnowGolem = SnowGolem;

impl Behavior for SnowGolem {
    fn create(&self, m: &mut Mob) {
        set_pumpkin(m, true);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(1, RangedAttack::new(1.25, 20, 20, 10.0));
        m.ai.goals.add(2, RandomStroll::avoiding_water_with(1.0, 1.0000001E-5));
        m.ai.goals.add(3, LookAtPlayer::new(LookTarget::Player, 6.0));
        m.ai.goals.add(4, RandomLookAround::new());
        m.ai.targets.add(1, NearestAttackableTarget::of(enemy, true).only(Kinds::Is(base::ENEMY)).interval(10));
    }
    /// Java's idle sound; BDS 1.26.71 plays none for a snow golem.
    fn ambient_sound(&self, _m: &mut Mob) -> (&'static str, &'static str) {
        ("entity.snow_golem.ambient", "")
    }
    /// `AbstractGolem.removeWhenFarAway`.
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    fn sensitive_to_water(&self, _m: &Mob) -> bool {
        true
    }
    /// `SnowGolem.aiStep`: it melts where it is too hot, and leaves snow behind.
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if cx.env(Attr::SNOW_GOLEM_MELTS, m.pos).as_bool() {
            combat::hurt(m, cx, Damage::of(DamageKind::OnFire), 1.0);
        }
        if !cx.mob_griefing {
            return;
        }
        for i in 0..4 {
            let x = (m.pos[0] + ((i % 2 * 2 - 1) as f32 * 0.25) as f64).floor() as i32;
            let y = m.pos[1].floor() as i32;
            let z = (m.pos[2] + ((i / 2 % 2 * 2 - 1) as f32 * 0.25) as f64).floor() as i32;
            cx.push(Action::PlaceSnow { pos: [x, y, z], by: m.id });
        }
    }
    /// `performRangedAttack`: a snowball aimed a little above the target's eyes.
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, _power: f32) {
        let Some(t) = cx.scene.get(target).cloned() else { return };
        let xd = t.pos[0] - m.pos[0];
        let yd = t.eye()[1] - 1.1_f32 as f64;
        let zd = t.pos[2] - m.pos[2];
        let yo = (xd * xd + zd * zd).sqrt() * 0.2_f32 as f64;
        let mut ball = pj::from_shooter(ty::SNOWBALL, &pj::Shooter::of_mob(m), pj::default_item(ty::SNOWBALL), None);
        let dy = yd + yo - ball.pos[1];
        pj::shoot(&mut ball, [xd, dy, zd], 1.6, 12.0);
        cx.push(Action::Spawn(super::super::Spawned(Box::new(ball))));
        let pitch = 0.4 / (m.rng.float() * 0.4 + 0.8);
        // BDS 1.26.71 plays "shoot" by the golem.
        cx.push(own_sound(m, "entity.snow_golem.shoot", "shoot", 1.0, pitch));
    }
    fn shear(&self, m: &mut Mob, cx: &mut Cx, source: u8, tool: &ItemStack) -> bool {
        let ready = has_pumpkin(m);
        if ready {
            shear(m, cx, source, tool);
        }
        ready
    }
    /// `mobInteract`: shears take the pumpkin off.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if super::animal::is_shears(item.id) && self.shear(m, cx, 7, item) {
            super::animal::shorn(m, cx, player);
            return Interact::Damage(1);
        }
        Interact::Pass
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("Pumpkin", Tag::Byte(has_pumpkin(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        set_pumpkin(m, c.get("Pumpkin").and_then(|t| t.as_i64()).is_none_or(|v| v != 0));
    }
}

/// `SnowGolem.shear`: the pumpkin pops off from its eyes (`source` is the sound source:
/// players 7, blocks 4).
pub fn shear(m: &mut Mob, cx: &mut Cx, source: u8, tool: &ItemStack) {
    // BDS 1.26.71 plays "shear" by the golem.
    cx.push(Action::SoundFrom {
        id: m.id,
        java: "entity.snow_golem.shear",
        bedrock: "shear",
        pos: m.pos,
        volume: 1.0,
        pitch: 1.0,
        source,
        mob: Some((m.ty, false)),
        except: None,
    });
    set_pumpkin(m, false);
    drops::roll(m, cx, "shearing/snow_golem", About::Shearing(tool.clone()), |m, cx, got| {
        let y = m.pos[1] + m.eye_height();
        for stack in got {
            cx.push(Action::DropItem { pos: [m.pos[0], y, m.pos[2]], stack, vel: None });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::envattr::Now;

    fn biome(name: &str) -> u8 {
        crate::data::blocks::registry().biomes.iter().position(|(n, _)| *n == name).unwrap() as u8
    }

    #[test]
    fn hot_biomes_and_the_nether_melt_snow_golems() {
        use crate::world::dim::Dim;
        let melts = |d: Dim, b: &str| Now::on_day(d, 6000).at(Attr::SNOW_GOLEM_MELTS, || biome(b)).as_bool();
        for hot in ["desert", "badlands", "eroded_badlands", "wooded_badlands", "savanna", "savanna_plateau", "windswept_savanna"] {
            assert!(melts(Dim::Overworld, hot), "{hot}");
        }
        for cold in ["plains", "snowy_plains", "jungle", "the_end"] {
            assert!(!melts(Dim::Overworld, cold), "{cold}");
        }
        // The Nether's biomes say nothing: the dimension melts them.
        assert!(melts(Dim::Nether, "nether_wastes"));
    }
}
