//! Pigs and striders steered with something on a stick (mob/steer.rs, sim/riding.rs).

use super::decor_tests::nbt;
use super::horse_tests::{G, held, hold, m, ticks, world};
use super::redstone_tests::{TestSim, st, stack};
use super::*;
use crate::game::mob::steer;
use crate::game::mob::types_gen::meta;

const SADDLE: &str = "equipment:{saddle:{id:\"minecraft:saddle\",count:1}}";

/// A saddled mount with the player on it, looking south.
fn ridden(t: &mut TestSim, p: i32, name: &str) -> i32 {
    let id = t.summon_nbt(name, [8.5, G, 8.5], &nbt(&format!("{{OnGround:1b,Motion:[0.0d,-0.0784d,0.0d],{SADDLE}}}"))).unwrap();
    assert!(t.start_riding(p, id, true));
    let pl = t.players.get_mut(&p).unwrap();
    pl.server_steers = true;
    pl.snap.pos.yaw = 0.0;
    id
}

/// Blocks a tick to the south, over ten ticks.
fn pace(t: &mut TestSim, id: i32) -> f64 {
    let z = m(t, id).pos[2];
    ticks(t, 10);
    (m(t, id).pos[2] - z) / 10.0
}

/// Many ticks of riding on a short stretch: the mount is put back now and then.
fn ride_on(t: &mut TestSim, id: i32, n: u32) {
    for i in 0..n {
        if i % 40 == 0 {
            t.with_mob(id, |m, _| m.pos[2] = 8.5);
        }
        ticks(t, 1);
    }
}

/// A saddled pig goes where its rider looks as long as they hold a carrot on a stick, and
/// climbs whole blocks on the way.
#[test]
fn a_carrot_on_a_stick_steers_a_pig() {
    let (mut t, p, _rx) = world("stick-pig");
    let pig = ridden(&mut t, p, "pig");
    ticks(&mut t, 1);
    assert!(m(&t, pig).controller.is_none(), "an empty hand steers nothing");
    hold(&mut t, p, stack("carrot_on_a_stick", 1));
    ticks(&mut t, 60);
    assert_eq!(m(&t, pig).controller, Some(p));
    // Speed 0.25 x 0.225 over the friction of plain ground.
    let v = pace(&mut t, pig);
    assert!((v - 0.25 * 0.225 / 0.454).abs() < 0.001, "{v}");
    let z = m(&t, pig).pos[2].floor() as i32 + 3;
    for x in 5..12 {
        for d in 0..6 {
            t.set_block(x, G as i32, z + d, st("stone", &[]), true);
        }
    }
    ticks(&mut t, 30);
    assert_eq!(m(&t, pig).pos[1], G + 1.0, "it steps up a block");
    // In the off hand it steers as well; put away, the pig is its own again.
    hold(&mut t, p, ItemStack::EMPTY);
    ticks(&mut t, 1);
    assert!(m(&t, pig).controller.is_none());
    t.players.get_mut(&p).unwrap().inv.set(inventory::OFFHAND, stack("carrot_on_a_stick", 1));
    ticks(&mut t, 1);
    assert_eq!(m(&t, pig).controller, Some(p));
    assert!(m(&t, pig).steer.is_some());
}

/// Using the stick spurs the pig on for 7 to 35 seconds and wears the stick by seven; worn
/// out it is a fishing rod.
#[test]
fn using_the_stick_spurs_the_mount_on() {
    let (mut t, p, _rx) = world("stick-boost");
    t.players.get_mut(&p).unwrap().gamemode = 0;
    let pig = ridden(&mut t, p, "pig");
    let mut stick = stack("carrot_on_a_stick", 1);
    stick.set_component("custom_name", crate::nbt::Tag::String("Whip".into()));
    hold(&mut t, p, stick);
    ticks(&mut t, 40);
    let slow = pace(&mut t, pig);
    t.use_item(p, 0);
    let total = m(&t, pig).data.int(meta::PIG_BOOST_TIME);
    assert!((140..=700).contains(&total), "{total}");
    assert_eq!(t.players[&p].inv.held().damage(), 7);
    t.use_item(p, 0);
    assert_eq!(t.players[&p].inv.held().damage(), 7, "not while the spurt lasts");
    // Halfway through it runs 2.15 times as fast.
    ride_on(&mut t, pig, total as u32 / 2);
    let fast = pace(&mut t, pig);
    assert!((fast / slow - 2.15).abs() < 0.05, "{fast} of {slow}");
    // What is saved is what comes back.
    let mut c = crate::nbt::Compound::new();
    steer::save_boost(m(&t, pig), &mut c);
    let s = c.compound("item_based_steering").unwrap();
    assert_eq!((s.int("boosting"), s.int("boost_time_total")), (Some(1), Some(total as i64)));
    ride_on(&mut t, pig, total as u32 / 2 + 5);
    assert_eq!(m(&t, pig).data.int(meta::PIG_BOOST_TIME), 0);
    assert_eq!(steer::boost_factor(m(&t, pig)), 1.0);
    // Three more spurts and the stick is gone.
    t.players.get_mut(&p).unwrap().inv.slots[0].set_damage(20);
    t.use_item(p, 0);
    assert_eq!(held(&t, p), ("fishing_rod", 1));
    let rod = t.players[&p].inv.held();
    assert_eq!((rod.damage(), rod.component("custom_name").is_some()), (0, true));
}

/// A strider answers to a warped fungus on a stick only, and is slow in the cold.
#[test]
fn a_warped_fungus_on_a_stick_steers_a_strider() {
    let (mut t, p, _rx) = world("stick-strider");
    let s = ridden(&mut t, p, "strider");
    hold(&mut t, p, stack("carrot_on_a_stick", 1));
    ticks(&mut t, 1);
    assert!(m(&t, s).controller.is_none());
    t.use_item(p, 0);
    assert_eq!(m(&t, s).data.int(meta::STRIDER_BOOST_TIME), 0);
    hold(&mut t, p, stack("warped_fungus_on_a_stick", 1));
    ticks(&mut t, 60);
    let cold = pace(&mut t, s);
    // A third off its speed 0.175 for the cold, and 0.35 of the rest.
    assert!((cold - 0.175 * 0.66 * 0.35 / 0.454).abs() < 0.001, "{cold}");
    // On lava it is warm.
    let z = m(&t, s).pos[2] as i32;
    for x in 5..12 {
        for d in -2..40 {
            t.set_block(x, G as i32 - 1, z + d, st("lava", &[]), false);
        }
    }
    ticks(&mut t, 60);
    let warm = pace(&mut t, s);
    assert!((warm - 0.175 * 0.55 / 0.454).abs() < 0.001, "{warm}");
    t.use_item(p, 0);
    assert!(m(&t, s).data.int(meta::STRIDER_BOOST_TIME) >= 140);
}
