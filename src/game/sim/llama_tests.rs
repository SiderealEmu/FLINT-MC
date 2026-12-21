//! Llamas and trader llamas (mob/kinds/llama.rs).

use super::decor_tests::nbt;
use super::horse_tests::{G, click, drops, held, hold, m, sounds, ticks, world};
use super::redstone_tests::{TestSim, stack};
use super::*;
use crate::game::menu::MenuKind;
use crate::game::mob::kinds::{horse, llama};
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{Mob, SpawnReason, slot};

fn llama_at(s: &mut Sim, name: &str, at: [f64; 2], extra: &str) -> i32 {
    let tag = format!("{{OnGround:1b,Motion:[0.0d,-0.0784d,0.0d],{extra}}}");
    s.summon_nbt(name, [at[0], G, at[1]], &nbt(&tag)).unwrap()
}

/// The size of a llama's chest is its strength; it wears a carpet and never a saddle.
#[test]
fn a_llama_carries_what_its_strength_allows() {
    let (mut t, p, mut rx) = world("llama-chest");
    let l = llama_at(&mut t, "llama", [10.5, 8.5], "NoAI:1b,Tame:1b,Strength:4,Variant:2");
    for (item, count) in [("chest", 2), ("blue_carpet", 2), ("saddle", 1)] {
        hold(&mut t, p, stack(item, count));
        click(&mut t, p, l);
    }
    let mob = m(&t, l);
    assert_eq!((horse::chest(mob).unwrap().items.len(), mob.equipment[slot::BODY].info().name, held(&t, p)), (12, "blue_carpet", ("saddle", 1)));
    assert!(mob.equipment[slot::SADDLE].is_empty());
    let heard = sounds(&mut rx);
    assert!(heard.contains(&"entity.llama.chest") && heard.contains(&"entity.llama.swag"), "{heard:?}");
    // With a saddle in the hand the click got on; a llama does not go where it is told.
    assert_eq!(t.vehicle_of(p), Some(l));
    assert!(mob.controller.is_none());
    t.open_vehicle(p, l);
    assert_eq!((t.players[&p].menu.kind, t.players[&p].menu.slots.len()), (MenuKind::Mount { mount: ty::LLAMA, columns: 4 }, 14 + 36));
    t.players.get_mut(&p).unwrap().inv.set(9, stack("diamond", 5));
    t.with_view(p, |v| v.click(14, 0, 1));
    assert_eq!(horse::chest(m(&t, l)).unwrap().items[0].info().name, "diamond");

    let saved = crate::game::mob::save::save(m(&t, l));
    assert_eq!((saved.int("Strength"), saved.int("Variant"), saved.int("ChestedHorse")), (Some(4), Some(2), Some(1)));
    let back = crate::game::mob::save::load(&saved, 900).unwrap();
    assert_eq!((llama::strength(&back), horse::chest(&back).unwrap().items.len(), horse::chest(&back).unwrap().items[0].count), (4, 12, 5));

    t.with_mob(l, |m, cx| {
        crate::game::mob::combat::hurt(m, cx, crate::game::mob::Damage::of(DamageKind::Kill), 1000.0);
    });
    let got = drops(&t);
    for want in ["blue_carpet", "chest", "diamond"] {
        assert!(got.contains(&want), "{want} of {got:?}");
    }
}

/// Wheat and hay soothe a llama up to 30; hay brings a tame one in the mood; nothing else
/// is food to it.
#[test]
fn llamas_eat_wheat_and_hay() {
    let (mut t, p, mut rx) = world("llama-food");
    let l = llama_at(&mut t, "llama", [10.5, 8.5], "NoAI:1b,Health:5f,Temper:26");
    let temper = |t: &TestSim| horse::state(m(t, l)).unwrap().temper;
    hold(&mut t, p, stack("wheat", 3));
    click(&mut t, p, l);
    assert_eq!((m(&t, l).health, temper(&t), held(&t, p).1), (7.0, 29, 2));
    hold(&mut t, p, stack("hay_block", 3));
    click(&mut t, p, l);
    assert_eq!((m(&t, l).health, temper(&t), m(&t, l).in_love), (17.0, 30, 0));
    assert!(sounds(&mut rx).contains(&"entity.llama.eat"));
    hold(&mut t, p, stack("golden_carrot", 1));
    click(&mut t, p, l);
    assert!(held(&t, p).1 == 1 && sounds(&mut rx).contains(&"entity.llama.angry"), "a wild one is angered");
    t.with_mob(l, |m, _| horse::set_tamed(m, true));
    hold(&mut t, p, stack("hay_block", 1));
    click(&mut t, p, l);
    assert!(m(&t, l).in_love > 0);
}

/// A llama spits at whoever hits it, once, and lets it go at that.
#[test]
fn a_hurt_llama_spits_back_once() {
    let (mut t, p, _rx) = world("llama-spit");
    t.s.difficulty = 2;
    let l = llama_at(&mut t, "llama", [14.5, 8.5], "");
    ticks(&mut t, 2);
    t.with_mob(l, |m, cx| {
        crate::game::mob::combat::hurt(m, cx, crate::game::mob::Damage::by(DamageKind::PlayerAttack, p), 1.0);
    });
    assert_eq!(m(&t, l).last_hurt_by_mob, Some(p));
    let (mut spits, mut seen) = (0, std::collections::BTreeSet::new());
    for _ in 0..400 {
        ticks(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        for s in t.mobs.list.values().filter(|m| m.ty == ty::LLAMA_SPIT) {
            if seen.insert(s.id) {
                spits += 1;
            }
        }
        if spits > 0 && m(&t, l).target.is_none() {
            break;
        }
    }
    assert!(spits == 1 && m(&t, l).target.is_none(), "{spits}");
    ticks(&mut t, 100);
    assert!(!t.mobs.list.values().any(|m| m.ty == ty::LLAMA_SPIT), "no more of it");
}

/// Llamas fall in behind one on a lead, one after another, and stop when it is let go.
#[test]
fn llamas_walk_in_a_caravan() {
    let (mut t, p, _rx) = world("llama-caravan");
    let first = llama_at(&mut t, "llama", [10.5, 8.5], "");
    let others: Vec<i32> = (0..3).map(|i| llama_at(&mut t, "llama", [14.5, 6.5 + 2.0 * i as f64], "")).collect();
    t.leash_to(first, p);
    let head = |t: &TestSim, id: i32| horse::state(m(t, id)).unwrap().caravan;
    let mut left = 2000;
    while others.iter().any(|&o| head(&t, o).is_none()) && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
        // Everyone at most once: a llama has one llama behind it.
        let mut heads: Vec<i32> = others.iter().filter_map(|&o| head(&t, o)).collect();
        heads.sort_unstable();
        let n = heads.len();
        heads.dedup();
        assert_eq!(heads.len(), n, "two behind one");
    }
    assert!(left > 0, "all three join: {:?}", others.iter().map(|&o| head(&t, o)).collect::<Vec<_>>());
    assert_eq!(others.iter().filter(|&&o| head(&t, o) == Some(first)).count(), 1);
    // They keep up with it.
    t.players.get_mut(&p).unwrap().snap.pos.x = 20.5;
    ticks(&mut t, 300);
    for &o in &others {
        let h = m(&t, head(&t, o).unwrap()).pos;
        assert!(m(&t, o).dist_sqr(h) < 36.0, "{:?} behind {h:?}", m(&t, o).pos);
    }
    t.with_mob(first, |m, cx| crate::game::mob::leash::drop(m, cx, true));
    ticks(&mut t, 4);
    assert!(others.iter().all(|&o| head(&t, o).is_none()), "nobody leads them any more");
}

/// Nobody rides a trader's llama while the trader holds it, and it stands up for the trader.
#[test]
fn trader_llamas_stand_by_their_trader() {
    let (mut t, p, _rx) = world("llama-trader");
    t.s.difficulty = 2;
    let v = llama_at(&mut t, "wandering_trader", [12.5, 8.5], "PersistenceRequired:1b,NoAI:1b");
    let l = llama_at(&mut t, "trader_llama", [10.5, 8.5], "PersistenceRequired:1b");
    t.leash_to(l, v);
    click(&mut t, p, l);
    assert_eq!(t.vehicle_of(p), None, "not while the trader holds it");
    ticks(&mut t, 2);
    t.with_mob(v, |m, cx| {
        crate::game::mob::combat::hurt(m, cx, crate::game::mob::Damage::by(DamageKind::PlayerAttack, p), 1.0);
    });
    let mut left = 200;
    while m(&t, l).target != Some(p) && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    assert!(left > 0, "it goes for whoever hurt its trader");
    t.with_mob(l, |m, cx| crate::game::mob::leash::drop(m, cx, false));
    click(&mut t, p, l);
    assert_eq!(t.vehicle_of(p), Some(l));
}

/// Young llamas are at most one stronger than the stronger parent and take a parent's coat.
#[test]
fn crias_take_after_their_parents() {
    let (mut t, _p, _rx) = world("llama-young");
    let a = llama_at(&mut t, "llama", [10.5, 8.5], "Tame:1b,Strength:2,Variant:1");
    let mut other = Mob::new(ty::LLAMA, 9000, [0.0; 3], SpawnReason::Load);
    let b = other.b;
    b.load(&mut other, &nbt("{Tame:1b,Strength:3,Variant:3}"));
    let mut seen = [0; 6];
    for _ in 0..300 {
        t.with_mob(a, |m, cx| {
            let b = m.b;
            let c = b.offspring(m, Some(&other), cx).unwrap();
            let coat = c.data.int(crate::game::mob::types_gen::meta::LLAMA_VARIANT);
            assert!(coat == 1 || coat == 3, "{coat}");
            seen[llama::strength(&c) as usize] += 1;
        });
    }
    assert!(seen[1] > 50 && seen[2] > 50 && seen[3] > 50 && seen[4] < 30 && seen[5] == 0, "{seen:?}");
}

/// A fall of under six blocks does a llama no harm.
#[test]
fn llamas_land_well() {
    let (mut t, _p, _rx) = world("llama-fall");
    let l = llama_at(&mut t, "llama", [10.5, 8.5], "Health:15f");
    let low = t.with_mob(l, |m, cx| {
        let b = m.b;
        b.cause_fall_damage(m, cx, 5.9, 1.0, DamageKind::Fall);
        let after = m.health;
        b.cause_fall_damage(m, cx, 8.0, 1.0, DamageKind::Fall);
        (after, m.health)
    });
    assert_eq!(low, Some((15.0, 14.0)));
}
