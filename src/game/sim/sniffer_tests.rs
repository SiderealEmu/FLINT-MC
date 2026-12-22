//! Sniffers (mob/kinds/sniffer.rs) on the flat test world, which is grass they can dig.

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::water_mob_tests::{calm, held, hold, nbt, run, sounds};
use super::*;
use crate::game::mob::brain::Mem;
use crate::game::mob::kinds::sniffer::{state, state_of};

/// Mobs more than two chunks from every player stand still: a wall keeps them near.
fn pen(t: &mut Sim) {
    let glass = st("glass", &[]);
    for i in -20..=20 {
        for y in -60..-57 {
            for (x, z) in [(i, -20), (i, 20), (-20, i), (20, i)] {
                t.set_block(x, y, z, glass, false);
            }
        }
    }
}

fn summon(t: &mut Sim, at: [f64; 3], tag: &str) -> i32 {
    t.summon_nbt("sniffer", at, &nbt(tag)).unwrap()
}

fn now(t: &Sim, id: i32) -> i32 {
    state_of(&t.mobs.list[&id])
}

fn lying(t: &Sim) -> Vec<(&'static str, [f64; 3])> {
    t.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some((stack.info().name, e.pos)) } else { None }).collect()
}

fn saved(t: &Sim, id: i32) -> crate::nbt::Compound {
    crate::game::mob::save::save(&t.mobs.list[&id])
}

#[test]
fn a_sniffer_digs_up_a_seed() {
    let mut t = sim("sniffer-dig");
    calm(&mut t);
    pen(&mut t);
    // Out of reach of the seed: whoever picks it up tempts the sniffer.
    let (p, mut rp) = join(&mut t, [0.5, -55.0, 14.5]);
    // (A Java player hears no further than 16 blocks, less than the pen.)
    t.players.get_mut(&p).unwrap().snap.edition = Edition::Bedrock;
    let s = summon(&mut t, [0.5, -60.0, 0.5], "{OnGround:1b,PersistenceRequired:1b}");
    let (mut seen, mut dug_for, mut found) = (Vec::new(), 0, Vec::new());
    for _ in 0..40000 {
        run(&mut t, 1);
        let st = now(&t, s);
        if seen.last() != Some(&st) {
            // A dig that something cut short does not count.
            if st == state::DIGGING {
                dug_for = 0;
            }
            seen.push(st);
        }
        if st == state::DIGGING {
            dug_for += 1;
            let tall = t.mobs.list[&s].height();
            assert!((tall - 1.35).abs() < 1.0e-3, "it lies low: {tall}");
        }
        if found.is_empty() {
            found = lying(&t);
            assert!(found.is_empty() || (120..=122).contains(&dug_for), "after six seconds of digging: {dug_for}");
        }
        if st == state::FEELING_HAPPY {
            break;
        }
    }
    assert_eq!(seen[seen.len() - 5..], [state::SEARCHING, state::DIGGING, state::RISING, state::IDLING, state::FEELING_HAPPY], "{seen:?}");
    assert!((160..=182).contains(&dug_for), "{dug_for}");
    let [(what, at)] = found[..] else { panic!("{found:?}") };
    assert!(matches!(what, "torchflower_seeds" | "pitcher_pod"), "{what}");
    let m = &t.mobs.list[&s];
    assert!(m.dist_sqr(at) < 16.0, "it lies at its nose: {at:?} from {:?}", m.pos);
    let heard = sounds(&mut rp);
    for want in ["sniffing", "drop_seed", "digging_stop", "happy"] {
        assert!(heard.iter().any(|h| h.strip_prefix("entity.sniffer.") == Some(want)), "{want}: {heard:?}");
    }
    // It remembers the spot, and rests for eight minutes; both are saved.
    let explored = m.ai.mind.globals(Mem::SnifferExploredPositions).to_vec();
    assert_eq!(explored.len(), 1);
    assert!(m.ai.mind.has(Mem::SniffCooldown));
    let c = saved(&t, s);
    t.mobs.list.get_mut(&s).unwrap().removed = true;
    run(&mut t, 1);
    let again = t.summon_nbt("sniffer", [0.5, -60.0, 0.5], &c).unwrap();
    let mind = &t.mobs.list[&again].ai.mind;
    assert_eq!(mind.globals(Mem::SnifferExploredPositions), explored);
    assert!((9000..9600).contains(&mind.ttl(Mem::SniffCooldown)), "{}", mind.ttl(Mem::SniffCooldown));
    for _ in 0..600 {
        run(&mut t, 1);
        assert!(matches!(now(&t, again), state::IDLING | state::SCENTING), "{}", now(&t, again));
    }
}

#[test]
fn sniffers_lay_an_egg() {
    let mut t = sim("sniffer-egg");
    calm(&mut t);
    pen(&mut t);
    let (p, mut rp) = join(&mut t, [0.5, -60.0, 3.5]);
    let pair = [-2.5, 2.5].map(|x| summon(&mut t, [x, -60.0, 0.5], "{OnGround:1b,PersistenceRequired:1b}"));
    run(&mut t, 2);
    hold(&mut t, p, stack("torchflower_seeds", 3));
    sounds(&mut rp);
    for id in pair {
        t.interact_mob(p, id, 0);
        assert!(t.mobs.list[&id].in_love > 0);
    }
    assert_eq!(held(&t, p).count, 1);
    assert_eq!(sounds(&mut rp).iter().filter(|s| **s == "entity.sniffer.eat").count(), 4, "each plays it twice, as in vanilla");
    hold(&mut t, p, ItemStack::EMPTY);
    let mut eggs = Vec::new();
    for _ in 0..600 {
        run(&mut t, 1);
        eggs = lying(&t);
        if !eggs.is_empty() {
            break;
        }
    }
    assert_eq!(eggs.iter().map(|e| e.0).collect::<Vec<_>>(), ["sniffer_egg"]);
    assert_eq!(t.mobs.list.len(), 2, "no baby yet");
    assert!(pair.iter().all(|id| t.mobs.list[id].in_love == 0 && t.mobs.list[id].baby_age > 5900));
}

#[test]
fn sniffer_babies_take_twice_as_long_and_do_not_dig() {
    let mut t = sim("sniffer-baby");
    calm(&mut t);
    pen(&mut t);
    let (p, mut rp) = join(&mut t, [0.5, -60.0, 3.5]);
    let s = summon(&mut t, [0.5, -60.0, 0.5], "{OnGround:1b,PersistenceRequired:1b}");
    run(&mut t, 2);
    hold(&mut t, p, stack("sniffer_spawn_egg", 1));
    t.interact_mob(p, s, 0);
    run(&mut t, 1);
    let baby = *t.mobs.list.keys().find(|&&id| id != s).expect("a baby");
    assert!((-48000..-47990).contains(&t.mobs.list[&baby].baby_age), "{}", t.mobs.list[&baby].baby_age);
    t.mobs.list.get_mut(&s).unwrap().removed = true;
    for _ in 0..3000 {
        run(&mut t, 1);
        assert!(matches!(now(&t, baby), state::IDLING | state::SCENTING));
    }
    assert!(sounds(&mut rp).contains(&"entity.sniffer.scenting"));
}
