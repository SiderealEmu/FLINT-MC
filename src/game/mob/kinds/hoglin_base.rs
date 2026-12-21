//! What hoglins and zoglins share (vanilla `HoglinBase`): a hit that does half to one and
//! a half times the attack damage and tosses the target.

use super::super::types_gen::attr;
use super::super::{Action, Cx, Damage, Mob, OnHit, Throw};
use crate::game::DamageKind;

/// `HoglinBase.hurtAndThrowTarget`. Babies hit for their plain attack damage and throw
/// nothing.
pub fn hurt_and_throw(m: &mut Mob, cx: &mut Cx, target: i32) {
    let dmg = m.attr(attr::ATTACK_DAMAGE) as f32;
    let adult = !m.is_baby();
    let amount = if adult && dmg as i32 > 0 { dmg / 2.0 + m.rng.int(dmg as i32) as f32 } else { dmg };
    let mut on_hit = OnHit::default();
    if adult {
        on_hit.throw = Some(Throw::roll(m));
    }
    cx.push(Action::Hurt {
        target,
        amount,
        damage: Damage { kind: DamageKind::MobAttack, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
        knockback: None,
        event_only: false,
        on_hit,
    });
}

#[cfg(test)]
mod tests {
    use super::Throw;

    #[test]
    fn a_throw_is_as_strong_as_the_target_is_light() {
        // Straight east, no turn: 0.2 to 0.7 along the ground, up to 0.5 upwards.
        let t = Throw { power: 1.0, from: [0.0, 0.0], angle: 0.0, h: 0.0, v: 0.0 };
        let p = t.push([3.0, 0.0, 0.0], 0.0).unwrap();
        assert!((p[0] - 0.2).abs() < 1e-6 && p[1] == 0.0 && p[2].abs() < 1e-6, "{p:?}");
        let t = Throw { power: 1.0, from: [0.0, 0.0], angle: 0.0, h: 1.0, v: 1.0 };
        let p = t.push([0.0, 0.0, -2.0], 0.0).unwrap();
        assert!(p[0].abs() < 1e-6 && (p[1] - 0.5).abs() < 1e-6 && (p[2] + 0.7).abs() < 1e-6, "{p:?}");
        // Knockback resistance takes its share (a zoglin's own 0.6), or all of it.
        let p = t.push([0.0, 0.0, -2.0], 0.6).unwrap();
        assert!((p[1] - 0.2).abs() < 1e-6 && (p[2] + 0.28).abs() < 1e-6, "{p:?}");
        assert!(t.push([0.0, 0.0, -2.0], 1.0).is_none());
        // Vanilla turns the push by the "angle" in radians: the length stays.
        let t = Throw { power: 1.0, from: [0.0, 0.0], angle: -7.0, h: 0.5, v: 0.5 };
        let p = t.push([1.0, 0.0, 1.0], 0.0).unwrap();
        assert!(((p[0] * p[0] + p[2] * p[2]).sqrt() - 0.45).abs() < 1e-3, "{p:?}");
    }
}
