//! What mobs save, and what damage and lightning do to things that are not mobs, where a
//! comparison of every type with vanilla (over RCON) found Flint different.

use super::brain_tests::nbt;
use super::environment_tests::join;
use super::redstone_tests::sim;
use crate::game::damage::DamageKind;
use crate::game::effect::{self, Effect};
use crate::game::mob::combat::can_be_affected;
use crate::game::mob::types_gen::attr;
use crate::nbt::Tag;

#[test]
fn mobs_save_what_vanilla_saves() {
    let mut t = sim("mob-data");
    let speed = |t: &super::redstone_tests::TestSim, id: i32| {
        let c = t.mob_nbt(id).unwrap();
        let l = c.list("attributes").unwrap();
        l.iter()
            .filter_map(|a| a.as_compound())
            .map(|a| (a.str("id").unwrap()["minecraft:".len()..].to_string(), a.get("base").and_then(Tag::as_f64).unwrap()))
            .collect::<Vec<_>>()
    };
    let g = t.summon_nbt("ravager", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    assert_eq!(speed(&t, g), [("movement_speed".to_string(), 0.3)], "the speed, as the double it is, and no other default");
    let z = t.summon_nbt("husk", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    assert_eq!(speed(&t, z), [("movement_speed".to_string(), 0.23_f32 as f64)]);
    // Every living thing has a brain, only those that can be babies an age.
    let c = t.mob_nbt(z).unwrap();
    assert_eq!(c.compound("Brain").and_then(|b| b.compound("memories")).map(|m| m.0.len()), Some(0));
    for (name, ages) in [("slime", false), ("parrot", false), ("camel_husk", false), ("zombie_nautilus", false), ("camel", true), ("nautilus", true)] {
        let id = t.summon_nbt(name, [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
        assert_eq!(t.mob_nbt(id).unwrap().get("Age").is_some(), ages, "{name}");
    }
    // Data is read before the mob is put in its place.
    let turtle = t.summon_nbt("turtle", [40.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    assert_eq!(t.mob_nbt(turtle).unwrap().get("home_pos"), Some(&Tag::IntArray(vec![0, 0, 0])));
    // A wild wolf's health is its own, whatever its data says; a tame one keeps it.
    let wild = t.summon_nbt("wolf", [0.5, -60.0, 0.5], &nbt("{attributes:[{id:\"minecraft:max_health\",base:100d}]}")).unwrap();
    assert_eq!(t.mobs.list[&wild].attr(attr::MAX_HEALTH), 8.0);
    let tame = t.summon_nbt("wolf", [0.5, -60.0, 0.5], &nbt("{Owner:[I;1,2,3,4],attributes:[{id:\"minecraft:max_health\",base:100d}]}")).unwrap();
    assert_eq!(t.mobs.list[&tame].attr(attr::MAX_HEALTH), 100.0);
}

#[test]
fn lightning_breaks_boats_but_not_paintings() {
    let mut t = sim("mob-data-bolt");
    let (_p, _rx) = join(&mut t, [12.5, -60.0, 0.5]);
    let boat = t.summon("oak_boat", [0.5, -60.0, 0.5]).unwrap();
    let cart = t.summon("minecart", [1.5, -60.0, 1.5]).unwrap();
    let knot = t.summon_nbt("leash_knot", [0.5, -60.0, 2.5], &nbt("{Tags:[\"a\"]}")).expect("knots come from data too");
    t.summon_nbt("lightning_bolt", [0.5, -60.0, 0.5], &nbt("{Tags:[\"a\"]}")).expect("and so do bolts");
    for _ in 0..3 {
        t.tick += 1;
        t.tick_projectiles();
    }
    let there = |id: i32| t.mobs.list.get(&id).is_some_and(|m| !m.removed);
    assert_eq!([boat, cart, knot].map(there), [false, false, true]);
}

#[test]
fn a_shulker_bullet_breaks_at_any_hurt() {
    let mut t = sim("mob-data-bullet");
    let b = t.summon_nbt("shulker_bullet", [0.5, -58.0, 0.5], &nbt("{NoGravity:1b}")).unwrap();
    assert!(t.hurt_mob(b, 0.5, DamageKind::Generic, None));
    assert!(t.mobs.list.get(&b).is_none_or(|m| m.removed));
}

/// `EnderDragon.hurt`: whatever no player is behind counts as a hit and takes nothing, but
/// for blasts.
#[test]
fn dragons_shrug_off_what_no_player_does() {
    let mut t = sim("mob-data-dragon");
    let d = t.summon_nbt("ender_dragon", [0.5, -40.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let mut hit = |kind| {
        t.mobs.list.get_mut(&d).unwrap().invulnerable_time = 0;
        let counts = t.hurt_mob(d, 10.0, kind, None);
        (counts, t.mobs.list[&d].health)
    };
    assert_eq!(hit(DamageKind::Magic), (true, 200.0));
    assert_eq!(hit(DamageKind::Fall), (true, 200.0));
    // A quarter and one, on the body.
    assert_eq!(hit(DamageKind::Explosion), (true, 196.5));
}

/// `canBeAffected`: what each kind shrugs off comes from the tags.
#[test]
fn some_effects_never_take_hold_of_some_mobs() {
    let mut t = sim("mob-data-immune");
    let immune = [
        ("wither_skeleton", "wither"),
        ("zombie", "poison"),
        ("zombie", "regeneration"),
        ("spider", "poison"),
        ("nautilus", "poison"),
        ("parched", "weakness"),
        ("polar_bear", "freezing"),
        ("slime", "oozing"),
        ("silverfish", "infested"),
    ];
    for (i, (ty, effect)) in immune.into_iter().enumerate() {
        let m = t.summon_nbt(ty, [i as f64 * 3.0 + 0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
        let pig = t.summon_nbt("pig", [i as f64 * 3.0 + 0.5, -60.0, 4.5], &nbt("{NoAI:1b}")).unwrap();
        let e = Effect::new(effect::by_name(effect).unwrap(), 100, 0);
        let takes = |id: i32| can_be_affected(&t.mobs.list[&id], &e);
        assert_eq!((takes(m), takes(pig)), (false, true), "{effect} on {ty}");
    }
}
