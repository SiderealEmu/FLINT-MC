//! Lightning bolts (vanilla 26.4.1 `LightningBolt`): the state a bolt carries while it
//! flashes. The sim ticks bolts (`sim/lightning.rs`), because a strike reaches blocks,
//! players and mobs alike. Bolts are never saved (`EntityType.LIGHTNING_BOLT` is `noSave`).

use super::kinds::{Behavior, Kind};
use super::types_gen::id;
use super::{Cx, Damage, Mob, SpawnReason};

#[derive(Clone, Debug)]
pub struct Bolt {
    /// Ticks left in this flash (starts at 2; the strike happens at 2).
    pub life: i32,
    /// Extra flashes left (1 to 3 at first).
    pub flashes: i32,
    /// Only a flash: no fire and no hurting (skeleton trap strikes).
    pub visual_only: bool,
    /// The player whose channeling trident called it down.
    pub cause: Option<i32>,
    /// Entities it has struck so far.
    pub hit: Vec<i32>,
    pub blocks_set_on_fire: i32,
}

impl Default for Bolt {
    fn default() -> Self {
        Bolt { life: 2, flashes: fastrand::i32(0..3) + 1, visual_only: false, cause: None, hit: Vec::new(), blocks_set_on_fire: 0 }
    }
}

pub fn bolt(m: &Mob) -> Option<&Bolt> {
    match &m.kind {
        Kind::Lightning(b) => Some(b),
        _ => None,
    }
}

pub fn bolt_mut(m: &mut Mob) -> Option<&mut Bolt> {
    match &mut m.kind {
        Kind::Lightning(b) => Some(b),
        _ => None,
    }
}

/// A bolt at `pos`, called down by `cause` (a player's channeling trident) or by nothing.
pub fn lightning(pos: [f64; 3], cause: Option<i32>, visual_only: bool) -> Mob {
    let mut m = Mob::new(id::LIGHTNING_BOLT, 0, pos, SpawnReason::Triggered);
    if let Some(b) = bolt_mut(&mut m) {
        b.cause = cause;
        b.visual_only = visual_only;
    }
    m
}

pub struct LightningBehavior;
pub static LIGHTNING: LightningBehavior = LightningBehavior;

impl Behavior for LightningBehavior {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Lightning(Box::default());
        m.no_physics = true;
        m.no_gravity = true;
    }

    fn dimensions(&self, _m: &Mob) -> (f32, f32, f32) {
        (0.0, 0.0, 0.0)
    }

    /// `hurtServer` is always false.
    fn hurt_non_living(&self, _m: &mut Mob, _cx: &mut Cx, _d: Damage, _amount: f32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_bolt_strikes_once_then_flashes_one_to_three_times() {
        for _ in 0..50 {
            let m = lightning([0.5, 64.0, 0.5], Some(7), false);
            let b = bolt(&m).unwrap();
            assert_eq!((b.life, b.cause, b.visual_only), (2, Some(7), false));
            assert!((1..=3).contains(&b.flashes));
        }
        assert!(!super::super::types::get(id::LIGHTNING_BOLT).has(super::super::MobType::SAVE));
    }
}
