//! Mobs sleeping in beds (vanilla `LivingEntity.startSleeping`, `stopSleeping` and the
//! checks around them). Lying down and getting up change the bed block, so the sim does
//! both (`Action::StartSleeping` and `Action::StopSleeping`, applied in sim/bed.rs once
//! every mob has ticked); this side reads beds and asks for a sleeper to be woken.

use super::data::{Value, pose};
use super::types_gen::meta;
use super::view::BlockView;
use super::{Action, Cx, Mob, MobType};
use crate::data::blocks::registry;
use crate::data::items::block_extra;
use crate::game::{kind, place};

fn class(state: u16) -> &'static str {
    block_extra(registry().block_index(state)).class
}

/// `instanceof AbstractBedBlock`: a bed or a straw bed.
pub fn is_bed(state: u16) -> bool {
    matches!(class(state), "BedBlock" | "StrawBedBlock")
}

/// `AbstractBedBlock.getSleepHeight`: the top of the bed's shape. A straw bed's head is
/// laid on its foot, which must be there.
pub fn sleep_height(v: &dyn BlockView, bed: [i32; 3]) -> Option<f64> {
    let mut s = v.block(bed[0], bed[1], bed[2]);
    if !is_bed(s) {
        return None;
    }
    if class(s) == "StrawBedBlock" && kind::value(s, "part") == Some("head") {
        let (dx, _, dz) = place::DIRS[(kind::get_dir(s, "facing")? ^ 1) as usize];
        let foot = v.block(bed[0] + dx, bed[1], bed[2] + dz);
        if kind::block(foot) != kind::block(s) || kind::value(foot, "part") != Some("foot") {
            return None;
        }
        s = foot;
    }
    let reg = registry();
    let shape = &reg.shapes[reg.info(s).shape as usize];
    (!shape.is_empty()).then(|| shape.iter().map(|b| b[4] as f64).fold(f64::NEG_INFINITY, f64::max))
}

/// `getSleepingPos`: the bed it lies in. Only living entities sleep.
pub fn bed(m: &Mob) -> Option<[i32; 3]> {
    if !m.t.has(MobType::LIVING) {
        return None;
    }
    match m.data.get(meta::LIVING_ENTITY_SLEEPING_POS) {
        Value::Pos(p) => *p,
        _ => None,
    }
}

/// `isSleeping`.
pub fn sleeping(m: &Mob) -> bool {
    bed(m).is_some()
}

/// Lie in the bed at `bed` (what the sim does once the bed is taken, and what loading a
/// sleeper does): the sleeping pose, `bed` as the sleeping position and the bed's facing
/// for Bedrock.
pub fn lie_down(m: &mut Mob, bed: [i32; 3], facing: Option<u8>) {
    m.set_pose(pose::SLEEPING);
    m.data.set(meta::LIVING_ENTITY_SLEEPING_POS, Value::Pos(Some(bed)));
    m.data.set_bed_facing(facing);
}

/// Which way the bed that a sleeper lies in faces, from the blocks: saved data does not say it. Asked
/// before anybody is shown a sleeper that was just read, since its first tick may be long in coming
/// (mobs far from every player do not tick).
pub fn face(m: &mut Mob, v: &dyn BlockView) {
    if let Some(at) = bed(m) {
        m.data.set_bed_facing(kind::get_dir(v.block(at[0], at[1], at[2]), "facing"));
    }
}

/// The end of `stopSleeping`: standing, with no bed. (Whoever gets up is larger than who sleeps, but stays where
/// they are.)
pub fn get_up(m: &mut Mob) {
    m.set_pose(pose::STANDING);
    m.fits();
    m.data.set(meta::LIVING_ENTITY_SLEEPING_POS, Value::Pos(None));
    m.data.set_bed_facing(None);
}

/// `LivingEntity.stopSleeping` from mob code (hurt, dying, a villager's `WakeUp`): the sim
/// frees the bed and stands the sleeper beside it.
pub fn wake(m: &Mob, cx: &mut Cx) {
    if sleeping(m) {
        cx.push(Action::StopSleeping { id: m.id });
    }
}

/// The sleeping parts of `LivingEntity.baseTick` and `LivingEntity.tick`: on its first tick
/// a sleeper (one just loaded) is put back on its bed; one whose bed is gone, or that died,
/// wakes up. The bed's facing is kept for Bedrock, which turns sleepers by it.
pub fn tick(m: &mut Mob, cx: &mut Cx) {
    let Some(at) = bed(m) else { return };
    let height = sleep_height(cx.view, at);
    if m.age <= 1 {
        match height {
            Some(h) => m.pos = [at[0] as f64 + 0.5, at[1] as f64 + h + 0.125, at[2] as f64 + 0.5],
            None => {
                wake(m, cx);
                return;
            }
        }
    }
    if !m.alive() || height.is_none() {
        wake(m, cx);
        return;
    }
    face(m, cx.view);
}
