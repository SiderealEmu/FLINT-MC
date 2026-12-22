//! The slots mobs, vehicles and projectiles have beyond what they wear (the `getSlot` of each
//! entity class): what `/item`, `/loot replace` and `execute if items` reach in them.

use crate::game::ItemStack;
use crate::game::mob::kinds::{Kind, horse, pillager, piglin, villager};
use crate::game::mob::types_gen::{base, id};
use crate::game::mob::{Mob, projectile, vehicle};

/// `mob.inventory.*`: villagers, traders, piglins and pillagers.
const INVENTORY: i32 = 300;
/// `horse.chest`: the chest on a donkey, a mule or a llama.
const HORSE_CHEST: i32 = 499;
/// `horse.*`: what is in that chest.
const HORSE: i32 = 500;

fn chested(m: &Mob) -> bool {
    m.t.is_a(base::ABSTRACTCHESTEDHORSE)
}

fn carries_item(m: &Mob) -> bool {
    matches!(projectile::class(m.ty), Some(projectile::Class::Arrow)) || matches!(m.ty, id::FIREBALL | id::SMALL_FIREBALL)
}

/// What is in slot `n`; None: no such slot here (it may still be one of what the mob wears).
pub(super) fn get(m: &Mob, n: i32) -> Option<ItemStack> {
    if let Some(c) = vehicle::chest(m) {
        return c.items.get(usize::try_from(n).ok()?).cloned();
    }
    if n == 0 && carries_item(m) {
        return projectile::proj(m).map(|p| p.item.clone());
    }
    if n == HORSE_CHEST && chested(m) {
        let chest = horse::chest(m).and_then(|_| crate::data::items::item_id("chest"));
        return Some(chest.map_or(ItemStack::EMPTY, |c| ItemStack::new(c, 1)));
    }
    if n >= HORSE {
        return horse::chest(m)?.items.get((n - HORSE) as usize).cloned();
    }
    let i = usize::try_from(n - INVENTORY).ok()?;
    match m.ty {
        id::VILLAGER | id::WANDERING_TRADER => (i < 8).then(|| villager::state(m).map_or(ItemStack::EMPTY, |s| s.inventory[i].clone())),
        id::PIGLIN => (i < 8).then(|| piglin::state(m).map_or(ItemStack::EMPTY, |s| s.inventory[i].clone())),
        id::PILLAGER => (i < pillager::INVENTORY).then(|| pillager::inventory(m).get(i).cloned().unwrap_or_default()),
        _ => None,
    }
}

/// Put a stack (no larger than it may be) into slot `n`: whether the slot takes it. None: no
/// such slot here.
pub(super) fn set(m: &mut Mob, n: i32, stack: ItemStack) -> Option<bool> {
    get(m, n)?;
    if let Some(c) = vehicle::chest_mut(m) {
        c.items[n as usize] = stack;
        c.version = c.version.wrapping_add(1);
        return Some(true);
    }
    if n == 0 {
        projectile::set_item(m, stack);
        return Some(true);
    }
    if n == HORSE_CHEST {
        let there = horse::chest(m).is_some();
        if stack.is_empty() {
            if there {
                horse::set_chest(m, None);
            }
            return Some(true);
        }
        let chest = stack.info().name == "chest";
        if chest && !there {
            horse::add_chest(m);
        }
        return Some(chest);
    }
    if n >= HORSE {
        let c = horse::chest_mut(m)?;
        c.items[(n - HORSE) as usize] = stack;
        c.version = c.version.wrapping_add(1);
        return Some(true);
    }
    let i = (n - INVENTORY) as usize;
    match m.ty {
        id::PIGLIN => piglin::st(m).inventory[i] = stack,
        id::PILLAGER => {
            let inv = pillager::inventory_mut(m);
            inv.resize(pillager::INVENTORY, ItemStack::EMPTY);
            inv[i] = stack;
        }
        _ if matches!(m.kind, Kind::Villager(_)) || matches!(m.ty, id::VILLAGER | id::WANDERING_TRADER) => villager::st(m).inventory[i] = stack,
        _ => return None,
    }
    Some(true)
}
