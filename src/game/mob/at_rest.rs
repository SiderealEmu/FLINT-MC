//! Mobs with nothing to do: item frames, paintings, lead knots, displays, interactions, markers and
//! armor stands.
//! Their turns only count, and players are told nothing of them but, for some, once in three
//! seconds where they still are. So how many turns pass until there is more is known beforehand,
//! and the list of mobs leaves them out until then (`sim/at_rest.rs`).
//!
//! Those that a plugin shows to some players only (`Mob::seen_by`) are no different: the list knows who
//! these are, for what decides who sees what.
//!
//! An armor stand is alive, and has the whole turn of a living mob: it falls, burns, drowns and
//! freezes. But where it stands on a block, and nothing it touches does anything to it, all of that comes
//! to the same again and again until one of the few blocks around it changes (`cells`), which
//! the list of those at rest is told (`Rest::changed`).
//!
//! What a turn or `track::changes` does to one of these has to be known here, too: whoever is woken
//! is brought to where it would be now (`catch_up`). The test `those_at_rest_miss_nothing`
//! holds the two ways to each other.

use super::blocks::{self, Special};
use super::kinds::Kind;
use super::types_gen::{attr, base, id, meta};
use super::view::BlockView;
use super::{Mob, data, decor, fluid, motion, track};
use crate::game::collide::Who;
use crate::game::physics::{Aabb, Whole};
use std::sync::OnceLock;

/// What passed one by while it was left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Missed {
    /// Turns it would have had.
    pub turns: u32,
    /// Times that players would have been told of it (`track::changes`).
    pub rounds: u32,
}

/// Whether it may be of those at all.
#[inline]
pub fn may_rest(m: &Mob) -> bool {
    decor::display::is_inert(m.ty, m.t.base) || (m.t.base & base::BLOCKATTACHEDENTITY != 0 && m.ty != id::CUSHION) || by_blocks(m)
}

/// Whether it rests only as long as the blocks around it stay what they are (`blocks_let_rest`).
#[inline]
pub fn by_blocks(m: &Mob) -> bool {
    m.ty == id::ARMOR_STAND
}

/// How many turns of one that `may_rest` only count, from the next one on. (None: something is going
/// on.)
fn idle_turns(m: &Mob) -> Option<u32> {
    let still = m.old_pos == m.pos && m.old_yaw == m.yaw && m.old_look == [m.head_yaw, m.pitch] && m.spared <= 0;
    if !still || m.age < 2 || m.removed || m.dead || m.solid || m.vehicle.is_some() || !m.passengers.is_empty() || m.portal.inside.is_some() {
        return None;
    }
    match &m.kind {
        Kind::Hanging(h) if decor::is_frame(m.ty) && h.indexed != Some(h.pos) => None,
        // (With the 101st it looks at its wall.)
        Kind::Hanging(h) => Some((decor::LOOKS_EVERY - h.since_check).max(0) as u32),
        Kind::ArmorStand(s) => (s.wobble.0 == 0 && lives_in_peace(m)).then_some(u32::MAX),
        _ => Some(u32::MAX),
    }
}

/// How much of what comes one that `may_rest` can miss. `None`: nothing.
pub fn may_miss(m: &Mob) -> Option<Missed> {
    if m.effects_dirty || m.unheard || m.body.is_some() || decor::moving::lead(m).is_some() {
        return None;
    }
    let can = Missed { turns: idle_turns(m)?, rounds: track::silent_rounds(m)? };
    (can.turns > 1 && can.rounds > 1).then_some(can)
}

/// It is as if it had not been left out.
pub fn catch_up(m: &mut Mob, missed: Missed) {
    m.age = m.age.wrapping_add(missed.turns);
    match &mut m.kind {
        Kind::Hanging(h) => h.since_check += missed.turns as i32,
        Kind::ArmorStand(_) => m.extinguish_cooldown = m.extinguish_cooldown.saturating_sub_unsigned(missed.turns),
        _ => {}
    }
    track::rounds_missed(m, missed.rounds);
}

/// Whether the turn of one that lives and never thinks (`tick::tick`) would leave it as it is, as far
/// as that can be told without a look at the blocks: nothing about it is under way, and it is as fast
/// as whatever stands on something always is.
fn lives_in_peace(m: &Mob) -> bool {
    let well = m.health > 0.0 && m.health <= m.max_health() && m.air >= m.b.max_air(m) && m.absorption <= 0.0 && m.effects.is_empty();
    let unharmed = m.hurt_time <= 0 && m.invulnerable_time <= 0 && m.death_time == 0 && m.impulse.0 <= 0 && m.frozen_ticks == 0;
    let cold = m.fire_ticks == 0 && !m.visual_fire && !m.data.flag(meta::ENTITY_SHARED_FLAGS, data::flag::ON_FIRE);
    let dry = [&m.water, &m.lava].iter().all(|f| !(f.height > 0.0 || f.eyes || f.was_in || f.touched || f.near)) && !m.swimming;
    let free = !m.in_powder_snow && !m.was_in_powder_snow && m.stuck == [0.0; 3] && m.moves.is_empty();
    let unblamed = m.last_hurt_by_mob.is_none() && m.last_hurt_by_uuid.is_none() && m.last_hurt_by_player.is_none() && m.last_hurt_mob.is_none();
    let idle = m.swing.is_none() && m.using.is_none() && m.steer.is_none() && m.leash.is_none() && !m.jumping && [m.xxa, m.yya, m.zza] == [0.0; 3];
    let unused = m.portal.cooldown <= 0 && m.boarding_cooldown <= 0 && m.glided == 0 && !m.data.flag(meta::ENTITY_SHARED_FLAGS, data::flag::FALL_FLYING);
    let whole = m.data.int(meta::LIVING_ENTITY_ARROW_COUNT) == 0 && m.data.int(meta::LIVING_ENTITY_STINGER_COUNT) == 0;
    // Enchantments of data packs do something of their own accord, and plugins have their mobs do things.
    let plain = m.own.is_none() && m.errand.is_none() && m.duty.is_none() && m.hunt.is_none() && m.fx.is_none() && m.vibration.is_none();
    let plain = plain && !(crate::game::enchant_fx::any() && m.equipment.iter().any(crate::game::enchant_fx::has_any));
    let known = m.last_known_pos == Some(m.pos) && m.known_speed == [0.0; 3] && m.fitted == [m.width() as f32, m.height() as f32];
    let settled = !m.equipment_dirty && (m.equipment[super::slot::FEET].is_empty() || m.boots_at == Some(m.pos.map(|v| v.below())));
    // (Players may have it on their locator bar: those who tell them go through whoever is awake.)
    let unmarked = m.attrs.get(attr::WAYPOINT_TRANSMIT_RANGE) <= 0.0;
    let calm = well && unharmed && cold && dry && free && unblamed && idle && unused && whole && plain && known && settled && unmarked;
    calm && !m.no_ai && !m.no_physics && m.fall_distance == 0.0 && keeps_its_speed(m)
}

/// Whether it falls: a marker or one without gravity stays where it is put.
fn falls(m: &Mob) -> bool {
    !(decor::stand::is_marker(m) || m.no_gravity)
}

fn keeps_its_speed(m: &Mob) -> bool {
    // (`aiStep` takes away what is slower.)
    let lasts = m.vel.iter().all(|v| *v == 0.0 || v.abs() >= 0.003);
    if !falls(m) {
        return lasts;
    }
    let drag = motion::modified_friction(0.98, m.attr(attr::AIR_DRAG_MODIFIER) as f32) as f64;
    let stands = m.on_ground && m.v_collision_below && m.support.is_some() && m.attr(attr::BOUNCINESS) == 0.0;
    lasts && stands && m.vel[1] < 0.0 && m.vel == [0.0, (0.0 - motion::effective_gravity(m)) * drag, 0.0]
}

/// The blocks that matter to one that stands still: all it is in or touches, and what it stands on (which
/// may be higher than a block, as fences are).
pub fn cells(m: &Mob) -> [[i32; 3]; 2] {
    let bb = m.bb();
    let aside = 1.0e-3;
    [[(bb.min[0] - aside).below(), (bb.min[1] - 0.6).below(), (bb.min[2] - aside).below()], [(bb.max[0] + aside).below(), (bb.max[1] + aside).below(), (bb.max[2] + aside).below()]]
}

/// Whether a block does something to whoever is in or on it, or has not the same shape all the time.
fn restless(state: u16) -> bool {
    static T: OnceLock<Vec<bool>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let reg = crate::data::blocks::registry();
        let of = |s: u16| {
            let name = reg.blocks[reg.block_index(s) as usize].name;
            let felt = matches!(blocks::special(s), Special::Magma | Special::TurtleEgg | Special::Sculk | Special::BrittleIce);
            felt || blocks::minds_mobs(s) || !fluid::of(s).is_empty() || name.ends_with("redstone_ore") || name.ends_with("shulker_box") || name == "moving_piston"
        };
        (0..reg.info.len() as u32).map(|s| of(s as u16)).collect()
    });
    t[state as usize]
}

/// Whether the blocks around one that `may_miss` its turns leave it alone and hold it, now.
pub fn blocks_let_rest(m: &Mob, v: &dyn BlockView) -> bool {
    let [lo, hi] = cells(m);
    if !v.loaded(lo[0], lo[2]) || !v.loaded(hi[0], hi[2]) || !v.loaded(lo[0], hi[2]) || !v.loaded(hi[0], lo[2]) {
        return false;
    }
    for y in lo[1]..=hi[1] {
        for z in lo[2]..=hi[2] {
            for x in lo[0]..=hi[0] {
                if restless(v.block(x, y, z)) {
                    return false;
                }
            }
        }
    }
    if motion::in_wall(m, v) {
        return false;
    }
    if !falls(m) {
        return true;
    }
    let bb = m.bb();
    let under = Aabb { min: [bb.min[0], bb.min[1] - 1.0e-6, bb.min[2]], max: [bb.max[0], bb.min[1], bb.max[2]] };
    motion::find_support(v, &Who::mob(m), m.pos, &under) == m.support && motion::collide(m, v, m.vel) == [0.0; 3]
}
