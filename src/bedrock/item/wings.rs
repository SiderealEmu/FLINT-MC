//! What lets its wearer glide, for Bedrock players.
//!
//! On Java anything may have wings (the `glider` component): a chestplate of a data pack or a plugin,
//! an elytron with a look of its own. Bedrock's game glides with its own elytra on the chest and
//! nothing else, and it is the client that decides to. So the place on a player's chest shows them an
//! elytron instead, with the thing's own name, lines and wear, for as long as it is there. Everybody
//! else sees what is worn (`MobArmourEquipment`), and in any other place it is itself.

use super::*;
use crate::game::inventory;
use crate::game::sim::elytra::glider_slot;

/// What Bedrock's elytra take, and with how much wear they no longer glide.
const LASTS: u32 = 432;
const BROKEN: u32 = LASTS - 1;

fn elytra() -> i16 {
    static ID: OnceLock<i16> = OnceLock::new();
    *ID.get_or_init(|| items::item_id("elytra").map_or(0, |id| items::ITEMS[id as usize].bedrock_id))
}

/// Whether a stack is shown as an elytron while it is worn: it lets its wearer glide, and is none for Bedrock's game.
pub fn is_shown_as(s: &ItemStack) -> bool {
    !s.is_empty() && glider_slot(s) == Some(inventory::CHEST) && ids(s).0 != elytra()
}

/// The wear of elytra that are as worn as `s`: they glide for as long as it does.
fn wear(s: &ItemStack) -> u32 {
    let (most, now) = (u32::from(s.max_damage()), s.damage() as u32);
    match most {
        0 => 0,
        _ if now + 1 >= most => BROKEN,
        _ => (now * LASTS / most).min(BROKEN - 1),
    }
}

/// `write_instance` for the place on a player's own chest.
pub fn write_on_chest(b: &mut Vec<u8>, s: &ItemStack, net_id: i32) {
    if !is_shown_as(s) {
        return write_instance(b, s, net_id);
    }
    let mut nbt = user_nbt(s).unwrap_or_default();
    // (No trim, no dye: elytra take none.)
    ["Damage", "Trim", "customColor"].iter().for_each(|k| drop(nbt.remove(k)));
    if wear(s) > 0 {
        nbt.insert("Damage", Tag::Int(wear(s) as i32));
    }
    let mut display = nbt.compound("display").cloned().unwrap_or_default();
    if display.str("Name").is_none() {
        display.insert("Name", Tag::String(format!("§r{}", crate::game::sim::commands::item_name(s).to_bedrock())));
        nbt.insert("display", Tag::Compound(display));
    }
    b.i16_le(elytra());
    b.u16_le(s.count as u16);
    b.uvar(0); // meta
    b.bool(net_id != 0);
    if net_id != 0 {
        b.zz32(net_id);
    }
    b.uvar(0); // no block
    write_data(b, s, elytra(), Some(&nbt));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::args::item_stack;

    /// What a client is told of the place on its chest: the item, and its data.
    fn told(what: &str) -> (i16, Compound) {
        let mut b = Vec::new();
        write_on_chest(&mut b, &item_stack(what).unwrap(), 7);
        let mut r = Reader::new(&b);
        let id = r.i16_le().unwrap();
        assert_eq!((r.u16_le().unwrap(), r.uvar().unwrap(), r.bool().unwrap(), r.zz32().unwrap(), r.uvar().unwrap()), (1, 0, true, 7, 0));
        let n = r.uvar().unwrap() as usize;
        let mut d = Reader::new(r.take(n).unwrap());
        let nbt = if d.i16_le().unwrap() == -1 { (d.u8().unwrap(), le::read_root(&mut d).unwrap()).1 } else { Compound::new() };
        assert_eq!(r.remaining(), 0);
        (id, nbt)
    }

    #[test]
    fn what_glides_is_elytra_on_the_chest() {
        let own = |name: &str| items::ITEMS[items::item_id(name).unwrap() as usize].bedrock_id;
        let (id, nbt) = told("diamond_chestplate[glider={},damage=264]");
        assert_eq!((id, nbt.int("Damage")), (own("elytra"), Some(216)), "half worn, as it is");
        assert_eq!(nbt.compound("display").unwrap().str("Name"), Some("§rDiamond Chestplate"));
        // As long as it glides, and no longer.
        assert_eq!(told("diamond_chestplate[glider={},damage=526]").1.int("Damage"), Some(430));
        assert_eq!(told("diamond_chestplate[glider={},damage=527]").1.int("Damage"), Some(431));
        let (id, nbt) = told("stick[glider={},equippable={slot:chest},custom_name=\"Broom\"]");
        assert_eq!((id, nbt.int("Damage")), (own("elytra"), None));
        assert!(nbt.compound("display").unwrap().str("Name").unwrap().contains("Broom"));
        // What does not glide, or is worn elsewhere, is itself; so are elytra.
        for (what, name) in [
            ("diamond_chestplate[damage=3]", "diamond_chestplate"),
            ("golden_helmet[glider={}]", "golden_helmet"),
            ("stick[glider={}]", "stick"),
            ("elytra[damage=5]", "elytra"),
            ("elytra[!glider]", "elytra"),
        ] {
            let (id, nbt) = told(what);
            assert_eq!(id, own(name), "{what}");
            assert!(nbt.compound("display").is_none(), "{what}");
        }
        assert_eq!(told("elytra[damage=5]").1.int("Damage"), Some(5));
    }
}
