//! How fast a mob goes, told only when a player's game does something with it.
//!
//! Vanilla sends the motion of nearly every mob (`SET_ENTITY_MOTION`) with each of its moves:
//! about a seventh of what a Java player in the middle of living land receives, chunks aside.
//! The game does not move mobs by it, it takes them from place to place as told. What it does
//! with a mob's motion (read in the 26.4.1 client; every use of `getDeltaMovement` there):
//!
//! - bubbles and drops fly along with who comes into water (`doWaterSplashEffect`);
//! - bubbles of who drowns, dust of who sprints, wings of who glides;
//! - whoever is mounted by the player goes on from it;
//! - some kinds are drawn or heard by it: [`by_kind`].
//!
//! Everything else goes without (`MobUpdate::Unfelt`). When a mob comes to one of the above,
//! the last motion vanilla would have told is told first, so the game always finds the same.
//! Older Java clients were not looked through: they are told all. Bedrock is another game, whose own
//! server never says how fast a mob goes: its clients are told nothing of it (`mobs::told_often`).

use super::data::flag;
use super::track::MobUpdate;
use super::types_gen::{id, meta};
use super::view::{BlockView, Worth};
use super::{Mob, MobType, fluid};
use crate::game::physics::Aabb;
use crate::game::place::full_cube;

/// For so many ticks after coming near the water's surface a client, which shows a mob a few
/// ticks late and draws straight lines between its places, may have it come into the water.
const LATE: u8 = 15;
/// This deep in the water, one that swims on does not leave it.
const DEEP: f64 = 0.3;
/// So far beside where a mob is (and as far again as it goes in a tick) a client may have it.
const ASIDE: f64 = 0.25;

#[derive(Clone, Debug, Default)]
pub struct Felt {
    /// Whether it is, and for how many ticks it has been, well in the water or well out of it.
    wet: bool,
    still: u8,
    /// Whether the motion matters now.
    now: bool,
    /// Java clients lack the last motion.
    unsaid: bool,
}

impl Felt {
    /// So many ticks have passed in which it was as wet or dry as before.
    pub fn stood(&mut self, ticks: u32) {
        self.still = self.still.saturating_add(ticks.min(255) as u8);
    }

    /// Mob `id` moves at `vel` from now on, for those who watch it.
    pub fn motion(&mut self, id: i32, vel: [f64; 3]) -> MobUpdate {
        self.unsaid = !self.now;
        if self.now { MobUpdate::Motion { id, vel } } else { MobUpdate::Unfelt { id, vel } }
    }
}

/// Kinds whose motion the game always needs, or that it moves by it. To be looked through again
/// for a new version of Minecraft; a kind that is not known here is always told.
fn by_kind(ty: u16) -> bool {
    // Left out, and why: squids turn by it, dolphins swim and leave a trail, bees hum and fold
    // their legs, guardians flop, wolves shake water off, pandas sneeze, rabbits and iron golems
    // kick up dust, breezes leave a trail, dragons flap and withers turn by it, and what looks
    // like a player has a cape. Armour stands are few and do not move.
    !matches!(
        ty,
        id::ALLAY | id::ARMADILLO | id::AXOLOTL | id::BAT | id::BLAZE | id::BOGGED | id::CAMEL | id::CAMEL_HUSK | id::CAT | id::CAVE_SPIDER
            | id::CHICKEN | id::COD | id::COPPER_GOLEM | id::COW | id::CREAKING | id::CREEPER | id::DONKEY | id::DROWNED | id::ENDERMAN
            | id::ENDERMITE | id::EVOKER | id::FOX | id::FROG | id::FROSTBITE | id::GHAST | id::GIANT | id::GOAT | id::HAPPY_GHAST | id::HOGLIN
            | id::HORSE | id::HUSK | id::ILLUSIONER | id::LLAMA | id::MAGMA_CUBE | id::MOOSHROOM | id::MULE | id::NAUTILUS | id::OCELOT
            | id::PARCHED | id::PARROT | id::PHANTOM | id::PIG | id::PIGLIN | id::PIGLIN_BRUTE | id::PILLAGER | id::POLAR_BEAR | id::PUFFERFISH
            | id::RAVAGER | id::SALMON | id::SHEEP | id::SHULKER | id::SILVERFISH | id::SKELETON | id::SKELETON_HORSE | id::SLIME | id::SNIFFER
            | id::SNOW_GOLEM | id::SPIDER | id::STRAY | id::STRIDER | id::SULFUR_CUBE | id::TADPOLE | id::TRADER_LLAMA | id::TROPICAL_FISH
            | id::TURTLE | id::VEX | id::VILLAGER | id::VINDICATOR | id::WANDERING_TRADER | id::WARDEN | id::WITCH | id::WITHER_SKELETON
            | id::ZOGLIN | id::ZOMBIE | id::ZOMBIE_HORSE | id::ZOMBIE_NAUTILUS | id::ZOMBIE_VILLAGER | id::ZOMBIFIED_PIGLIN
    )
}

/// Whether it is told of its motion whatever it does.
fn always(m: &Mob) -> bool {
    !m.t.has(MobType::LIVING) || by_kind(m.shown_type())
}

/// Whether one with the box `bb` that is out of the water has some beside or below it, or one
/// that is in it a hole without: a client may have it there. (What stands still on land does not
/// come into water.)
pub fn by_the_edge(m: &Mob, bb: &Aabb, v: &dyn BlockView) -> bool {
    if always(m) {
        return false;
    }
    let speed = m.vel.map(|c| c.abs().min(1.0));
    let wet = m.water.height > 0.0;
    if !wet && m.on_ground && speed[0].max(speed[2]) <= 0.001 {
        return false;
    }
    let lo: [i32; 3] = std::array::from_fn(|k| (bb.min[k] - ASIDE - speed[k]).floor() as i32);
    let mut hi: [i32; 3] = std::array::from_fn(|k| (bb.max[k] + ASIDE + speed[k]).floor() as i32);
    if wet {
        // Water at its feet is enough to be in it.
        hi[1] = (bb.min[1] + ASIDE).floor() as i32;
    }
    if !wet && !v.may_have(lo, hi, &|b| fluid::of(b).is_water()) {
        return false;
    }
    let counts = |b: u16| fluid::of(b).is_water() != wet && !(wet && full_cube(b));
    let worth = Worth::of(v, lo, hi, &counts);
    (lo[1]..=hi[1]).any(|y| {
        (lo[0]..=hi[0]).any(|x| {
            let mut z = lo[2];
            while z <= hi[2] {
                match worth.as_ref().map_or(0, |w| w.idle([x, y, z], 2, true)) {
                    0 if counts(v.block(x, y, z)) => return true,
                    idle => z += idle.max(1),
                }
            }
            false
        })
    })
}

/// Once a tick, before anything else is told of it: whether its motion matters now.
pub fn tick(m: &mut Mob, out: &mut Vec<MobUpdate>) {
    let f = &mut m.tracker.felt;
    let (wet, height) = (m.water.height > 0.0, m.water.height);
    f.still = if wet != f.wet || (wet && height < DEEP) || m.water.near { 0 } else { f.still.saturating_add(1) };
    f.wet = wet;
    let at_the_surface = f.still < LATE;
    let does = |what| m.data.flag(meta::ENTITY_SHARED_FLAGS, what);
    // (Who carries nobody is told of before who mounts it is.)
    let now = at_the_surface || !m.passengers.is_empty() || m.air <= 0 || does(flag::SPRINTING) || does(flag::FALL_FLYING);
    let now = now || always(m);
    let f = &mut m.tracker.felt;
    f.now = now;
    if now && std::mem::take(&mut f.unsaid) {
        out.push(MobUpdate::Motion { id: m.id, vel: m.tracker.vel });
    }
}
