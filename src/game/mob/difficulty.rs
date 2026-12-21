//! Local difficulty (vanilla `DifficultyInstance`, `ServerLevel.getCurrentDifficultyAt`) and the
//! spawn equipment it drives (`Mob.populateDefaultEquipmentSlots`, `populateDefaultEquipmentEnchantments`).

use super::{Cx, Difficulty, Mob, slot};
use crate::game::ItemStack;
use crate::game::enchant;

/// `DimensionType.MOON_BRIGHTNESS_PER_PHASE`.
const MOON_BRIGHTNESS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];

/// A `DifficultyInstance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local {
    pub base: Difficulty,
    pub effective: f32,
}

impl Local {
    /// `DifficultyInstance(base, overworld clock time, chunk inhabited time, moon brightness)`.
    pub fn new(base: Difficulty, clock: i64, inhabited: i64, moon: f32) -> Local {
        Local { base, effective: effective(base, clock, inhabited, moon) }
    }
    /// `getSpecialMultiplier`: 0 below 2, 1 above 4, linear between.
    pub fn special(&self) -> f32 {
        if self.effective < 2.0 {
            0.0
        } else if self.effective > 4.0 {
            1.0
        } else {
            (self.effective - 2.0) / 2.0
        }
    }
}

/// `DifficultyInstance.calculateDifficulty`.
fn effective(base: Difficulty, clock: i64, inhabited: i64, moon: f32) -> f32 {
    if base == Difficulty::Peaceful {
        return 0.0;
    }
    let hard = base == Difficulty::Hard;
    let mut scale = 0.75f32;
    let global = ((clock as f32 + -72000.0) / 1440000.0).clamp(0.0, 1.0) * 0.25;
    scale += global;
    let mut local = 0.0f32;
    local += (inhabited as f32 / 3600000.0).clamp(0.0, 1.0) * if hard { 1.0 } else { 0.75 };
    local += (moon * 0.25).clamp(0.0, global);
    if base == Difficulty::Easy {
        local *= 0.5;
    }
    scale += local;
    base as i32 as f32 * scale
}

/// `ServerLevel.getCurrentDifficultyAt`. Flint does not count chunk inhabited time yet, so it
/// is 0 (as in a fresh chunk); the moon phase follows the overworld clock where the moon
/// timeline runs (the default, a full moon, elsewhere).
pub fn at(cx: &Cx, _pos: [i32; 3]) -> Local {
    let moon = if cx.dim.day_cycle { MOON_BRIGHTNESS[(cx.day_time.rem_euclid(192000) / 24000) as usize] } else { MOON_BRIGHTNESS[0] };
    Local::new(cx.difficulty, cx.day_time, 0, moon)
}

/// `Mob.getEquipmentForSlot`: leather, copper, gold, chainmail, iron, diamond.
fn armor_for(slot: usize, tier: i32) -> Option<String> {
    const TIERS: [&str; 6] = ["leather", "copper", "golden", "chainmail", "iron", "diamond"];
    let piece = match slot {
        slot::HEAD => "helmet",
        slot::CHEST => "chestplate",
        slot::LEGS => "leggings",
        slot::FEET => "boots",
        _ => return None,
    };
    Some(format!("{}_{piece}", TIERS.get(tier as usize)?))
}

/// Put an item by name into a slot.
pub fn equip(m: &mut Mob, s: usize, item: &str) {
    if let Some(id) = crate::data::items::item_id(item) {
        m.equipment[s] = ItemStack::new(id, 1);
        m.equipment_dirty = true;
    }
}

/// `Mob.populateDefaultEquipmentSlots`: random armour, more often on harder local difficulty.
pub fn populate_armor(m: &mut Mob, cx: &Cx, local: &Local) {
    if m.rng.float() < 0.15 * local.special() {
        let mut tier = m.rng.int(3);
        for _ in 1..=3 {
            if m.rng.float() < 0.1087 {
                tier += 1;
            }
        }
        let partial = if cx.difficulty == Difficulty::Hard { 0.1 } else { 0.25 };
        let mut first = true;
        for s in [slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET] {
            if !first && m.rng.float() < partial {
                break;
            }
            first = false;
            if m.equipment[s].is_empty() {
                if let Some(item) = armor_for(s, tier) {
                    equip(m, s, &item);
                }
            }
        }
    }
}

/// `Mob.populateDefaultEquipmentEnchantments`: the weapon (1/4 of the special multiplier) and
/// each armour piece (1/2) may get `minecraft:mob_spawn_equipment` enchantments.
pub fn populate_enchantments(m: &mut Mob, local: &Local) {
    enchant_slot(m, slot::MAINHAND, 0.25, local);
    for s in [slot::FEET, slot::LEGS, slot::CHEST, slot::HEAD] {
        enchant_slot(m, s, 0.5, local);
    }
}

fn enchant_slot(m: &mut Mob, s: usize, chance: f32, local: &Local) {
    if m.equipment[s].is_empty() || m.rng.float() >= chance * local.special() {
        return;
    }
    enchant_item(m, s, local);
}

/// The enchantments a trap's skeletons carry: the item's own are taken off first
/// (`SkeletonTrapGoal.enchant`).
pub fn enchant_afresh(m: &mut Mob, s: usize, local: &Local) {
    if m.equipment[s].is_empty() {
        return;
    }
    let item = &mut m.equipment[s];
    let comp = enchant::component_of(item);
    enchant::write(item, comp, &[]);
    enchant_item(m, s, local);
}

fn enchant_item(m: &mut Mob, s: usize, local: &Local) {
    // EnchantmentsByCostWithDifficulty {min_cost 5, max_cost_span 17, #on_mob_spawn_equipment}.
    let (min, span) = (5, 17);
    let hi = min + (local.special() * span as f32) as i32;
    let cost = m.rng.range(min, hi);
    let mut rng = enchant::JavaRandom::new(m.rng.double().to_bits() as i64);
    let pool = enchant::tag("on_mob_spawn_equipment");
    let chosen = enchant::select(&mut rng, &m.equipment[s], cost, pool);
    let item = &mut m.equipment[s];
    let comp = enchant::component_of(item);
    let mut list = enchant::read(item, comp);
    for (id, lvl) in chosen {
        enchant::upgrade(&mut list, id, lvl);
    }
    enchant::write(item, comp, &list);
    m.equipment_dirty = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_difficulty() {
        // A new world on normal: 0.75 * 2; the special multiplier needs 2 or more.
        let l = Local::new(Difficulty::Normal, 0, 0, 1.0);
        assert_eq!((l.effective, l.special()), (1.5, 0.0));
        // Hard, 50 in-game days later, full moon, a chunk lived in for 50 hours.
        let l = Local::new(Difficulty::Hard, 24000 * 50, 3600000, 1.0);
        let global = ((1200000.0f32 - 72000.0) / 1440000.0) * 0.25;
        assert_eq!(l.effective, 3.0 * (0.75 + global + 1.0 + global.min(0.25)));
        assert_eq!(Local::new(Difficulty::Peaceful, 1 << 30, 1 << 30, 1.0).effective, 0.0);
        assert_eq!(Local::new(Difficulty::Hard, 1 << 30, 1 << 30, 1.0).special(), 1.0);
    }
}
