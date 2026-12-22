//! Armor stands for Bedrock players who have the pack with Java's look (`looks::bedrock`): held
//! exactly as Java holds them, not in the nearest of Bedrock's thirteen poses.
//!
//! The pack's animation `animation.flint.armor_stand` takes the turn and the shift of each limb
//! from variables, and the packet that plays it (AnimateEntity) sets those. Java's limbs each
//! turn on their own; Bedrock's hang on the body, armour included, and would turn along with
//! it. So a limb is given the turn that is left once the body has turned (`relative`), and is
//! shifted to where Java has it.

use super::display::{M3, mul, rot_x, rot_y};
use super::held::{animate, num, rot_z};
use crate::game::mob::data::{Synced, Value};
use crate::game::mob::types_gen::{id as ty, meta as m};
use std::fmt::Write;

const PLAY: (&str, &str) = ("animation.flint.armor_stand", "flint.stand");

/// The limbs after the body: where Bedrock's model has their joints from the body's, and where
/// Java's (`ArmorStandModel`). In pixels: to the stand's left, down and back.
const LIMBS: [(u8, [f64; 3], [f64; 3]); 5] = [
    (m::ARMOR_STAND_HEAD_POSE, [0.0; 3], [0.0, 1.0, 0.0]),
    (m::ARMOR_STAND_LEFT_ARM_POSE, [5.0, 2.0, 0.0], [5.0, 2.0, 0.0]),
    (m::ARMOR_STAND_RIGHT_ARM_POSE, [-5.0, 2.0, 0.0], [-5.0, 2.0, 0.0]),
    (m::ARMOR_STAND_LEFT_LEG_POSE, [1.9, 12.0, 0.0], [1.9, 12.0, 0.0]),
    (m::ARMOR_STAND_RIGHT_LEG_POSE, [-1.9, 12.0, 0.0], [-1.9, 12.0, 0.0]),
];

/// What the animation is told of a stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    /// The turn and the shift of the body, the head, the arms and the legs (left before right).
    limbs: [([f64; 3], [f64; 3]); 6],
    armless: bool,
    plateless: bool,
}

/// Java's turn of a part (`ModelPart`: about z after y after x).
fn turn(r: [f64; 3]) -> M3 {
    mul(&mul(&rot_z(r[2]), &rot_y(r[1])), &rot_x(r[0]))
}

/// The angles of a turn, in degrees.
fn angles(a: &M3) -> [f64; 3] {
    let y = (-a[2][0]).clamp(-1.0, 1.0);
    let (x, z) = if y.abs() > 1.0 - 1e-9 {
        // Straight up or down: the other two turn about the same axis.
        (0.0, (-a[0][1]).atan2(a[1][1]))
    } else {
        (a[2][1].atan2(a[2][2]), a[1][0].atan2(a[0][0]))
    };
    [x, y.asin(), z].map(f64::to_degrees)
}

/// `v` turned back.
fn back(a: &M3, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|c| (0..3).map(|r| a[r][c] * v[r]).sum())
}

/// How a limb turns and shifts on a body turned by `body`, so that it ends up turned by `limb`
/// with its joint at `java`, not `bedrock`.
fn relative(body: &M3, limb: [f64; 3], bedrock: [f64; 3], java: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let l = turn(limb);
    let left: M3 = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| body[k][r] * l[k][c]).sum()));
    let at = back(body, java);
    let [x, y, z] = std::array::from_fn(|i| at[i] - bedrock[i]);
    // (Bedrock counts upwards.)
    (angles(&left), [x, -y, z])
}

impl Held {
    pub fn of(d: &Synced) -> Option<Held> {
        if d.ty != ty::ARMOR_STAND {
            return None;
        }
        let part = |id: u8| match d.get(id) {
            Value::Rotations(r) => r.map(|v| v as f64),
            _ => [0.0; 3],
        };
        let own = part(m::ARMOR_STAND_BODY_POSE);
        let body = turn(own);
        let mut limbs = [(own, [0.0; 3]); 6];
        for (l, (id, bedrock, java)) in limbs[1..].iter_mut().zip(LIMBS) {
            *l = relative(&body, part(id), bedrock, java);
        }
        let flags = d.get(m::ARMOR_STAND_CLIENT_FLAGS).as_byte();
        Some(Held { limbs, armless: flags & 4 == 0, plateless: flags & 8 != 0 })
    }

    /// The packet that has the stand held so.
    pub fn play(&self, id: i32) -> (u32, Vec<u8>) {
        let mut set = String::with_capacity(700);
        for (i, (turn, shift)) in self.limbs.iter().enumerate() {
            for (kind, v) in [('r', turn), ('p', shift)] {
                for (axis, v) in ["x", "y", "z"].into_iter().zip(v) {
                    let _ = write!(set, "v.flint_{kind}{i}{axis}={};", num(*v));
                }
            }
        }
        let _ = write!(set, "v.flint_armless={};v.flint_plateless={};", self.armless as u8, self.plateless as u8);
        animate(id, PLAY, &set)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand(poses: [[f32; 3]; 6], flags: u8) -> Synced {
        let mut d = Synced::new(ty::ARMOR_STAND);
        d.vals[m::ARMOR_STAND_CLIENT_FLAGS as usize] = Value::Byte(flags as _);
        for (id, r) in std::iter::once(m::ARMOR_STAND_BODY_POSE).chain(LIMBS.map(|l| l.0)).zip(poses) {
            d.vals[id as usize] = Value::Rotations(r);
        }
        d
    }

    fn apply(a: &M3, v: [f64; 3]) -> [f64; 3] {
        a.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
    }

    #[test]
    fn limbs_end_up_where_java_has_them() {
        let poses = [[20.0, -35.0, 50.0], [0.0, 45.0, -10.0], [-90.0, 10.0, 0.0], [170.0, 80.0, -120.0], [-1.0, 90.0, -1.0], [33.0, 0.0, 0.0]];
        let held = Held::of(&stand(poses, 4 | 8)).unwrap();
        assert!(!held.armless && held.plateless);
        let body = turn(held.limbs[0].0);
        for (i, (_, bedrock, java)) in LIMBS.into_iter().enumerate() {
            let (r, p) = held.limbs[i + 1];
            let wants = turn(poses[i + 1].map(|v| v as f64));
            // As Bedrock draws it: about its joint, shifted, then along with the body.
            for point in [[0.0; 3], [1.0, 12.0, -3.0]] {
                let local = apply(&turn(r), point);
                let drawn = apply(&body, [local[0] + bedrock[0] + p[0], local[1] + bedrock[1] - p[1], local[2] + bedrock[2] + p[2]]);
                let turned = apply(&wants, point);
                for a in 0..3 {
                    assert!((drawn[a] - turned[a] - java[a]).abs() < 1e-9, "limb {i}: {drawn:?} {turned:?}");
                }
            }
        }
    }

    #[test]
    fn a_plain_stand_keeps_its_angles_and_has_no_arms() {
        let held = Held::of(&stand([[0.0; 3], [0.0; 3], [-10.0, 0.0, -10.0], [-15.0, 0.0, 10.0], [-1.0, 0.0, -1.0], [1.0, 0.0, 1.0]], 0)).unwrap();
        assert!(held.armless && !held.plateless);
        assert!(held.limbs[2].0.iter().zip([-10.0, 0.0, -10.0]).all(|(a, b)| (a - b).abs() < 1e-9), "{held:?}");
        let body = String::from_utf8_lossy(&held.play(3).1).into_owned();
        assert!(body.contains("animation.flint.armor_stand") && body.contains("v.flint_r2x=-10;") && body.contains("v.flint_p1y=-1;") && body.contains("v.flint_armless=1;"), "{body}");
        assert_eq!(Held::of(&Synced::new(ty::PIG)), None);
    }
}
