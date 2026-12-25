//! How mobs fall, sink and swim, where a comparison of every kind in shafts full of water,
//! bubbles, honey and so on (tools/parity/fall_sweep.py) found Flint different. The speeds are
//! vanilla's.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use crate::game::Event;

/// A shaft of five by five blocks and fifteen high, full of `what`.
fn shaft(name: &str, what: &str, floor: &str) -> TestSim {
    let mut t = sim(name);
    calm(&mut t);
    let _ = join(&mut t, [12.5, -60.0, 0.5]);
    for line in [
        "fill -3 -60 -3 3 -44 3 glass hollow".to_string(),
        format!("fill -2 -61 -2 2 -61 2 {floor}"),
        "fill -2 -60 -2 2 -60 2 air".to_string(),
        format!("fill -2 -60 -2 2 -46 2 {what}"),
    ] {
        t.console_command(&line, false);
    }
    t
}

fn speeds(t: &mut TestSim, mob: &str, ticks: usize) -> Vec<f64> {
    let m = t.summon_nbt(mob, [0.5, -48.0, 0.5], &nbt("{}")).unwrap();
    (0..ticks)
        .map(|_| {
            run(t, 1);
            (t.mobs.list[&m].vel[1] * 1000.0).round() / 1000.0
        })
        .collect()
}

/// The blocks a mob is in act in the order it comes to them: on its way down the open top of
/// the column first, whose pull the blocks below it hold back again.
#[test]
fn wide_mobs_in_bubble_columns() {
    let mut t = shaft("fall-down", "bubble_column[drag=true]", "magma_block");
    assert_eq!(speeds(&mut t, "giant", 6)[2..], [-0.3; 4]);
    let mut t = shaft("fall-up", "bubble_column[drag=false]", "soul_sand");
    let up = speeds(&mut t, "elder_guardian", 3);
    assert!(up.contains(&1.6), "nine open columns push after those below: {up:?}");
}

/// `Mob.jumpInLiquid`: who does not float leaps.
#[test]
fn breezes_leap_out_of_water() {
    let mut t = shaft("fall-breeze", "water", "stone");
    let up = speeds(&mut t, "breeze", 30);
    assert!(up.iter().any(|&v| v > 0.3), "{up:?}");
    let mut t = shaft("fall-cow", "water", "stone");
    let up = speeds(&mut t, "cow", 30);
    assert!(up.iter().all(|&v| v < 0.2), "{up:?}");
}

/// `Breeze.getFluidJumpThreshold`: only when the water is over its eyes, so it bobs up and down.
#[test]
fn breezes_sink_to_their_eyes_before_they_swim_up() {
    let mut t = shaft("fall-breeze-eyes", "water", "stone");
    let m = t.summon_nbt("breeze", [0.5, -46.5, 0.5], &nbt("{}")).unwrap();
    let (mut leaps, mut was) = (0, 0.0);
    for _ in 0..200 {
        run(&mut t, 1);
        let b = &t.mobs.list[&m];
        if b.vel[1] > was + 0.1 {
            assert!(b.water.height > b.eye_height(), "leaps with {} of water", b.water.height);
            leaps += 1;
        }
        was = b.vel[1];
    }
    assert!(leaps > 3, "{leaps}");
}

/// Thrown into the air it finds no new way to its target, and stays on the one it had
/// (`moveTo(Entity, reach, speed)`).
#[test]
fn a_mob_in_the_air_keeps_its_way() {
    let mut t = sim("fall-way");
    calm(&mut t);
    let _ = join(&mut t, [0.5, -60.0, 14.5]);
    let husk = t.summon_nbt("husk", [0.5, -60.0, 0.5], &nbt("{OnGround:1b,Motion:[0.0d,-0.08d,0.0d]}")).unwrap();
    let mut chasing = 0;
    for _ in 0..400 {
        run(&mut t, 1);
        let m = t.mobs.list.get_mut(&husk).unwrap();
        if m.pos[2] > 11.0 {
            break;
        }
        // (It has raised its arms once it is after the player.)
        if m.on_ground && m.aggressive() && !m.ai.nav.done() {
            m.vel[1] = 0.42;
            m.on_ground = false;
            chasing += 1;
        } else if chasing > 0 {
            assert!(!m.ai.nav.done(), "lost its way at {:?}", m.pos);
        }
    }
    assert!(chasing > 5, "{chasing}");
}

/// What sculk hears of wings: `Chicken.isFlapping` as it falls, `Phantom.isFlapping` once
/// in 25 ticks.
#[test]
fn chickens_and_phantoms_flap() {
    let mut t = sim("flaps");
    calm(&mut t);
    let _ = join(&mut t, [6.5, -60.0, 0.5]);
    let chicken = t.summon_nbt("chicken", [2.5, -40.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let phantom = t.summon_nbt("phantom", [0.5, -50.0, 2.5], &nbt("{NoAI:1b,PersistenceRequired:1b}")).unwrap();
    let next = |t: &TestSim| match t.mobs.list[&chicken].kind {
        crate::game::mob::kinds::Kind::Chicken { next_flap, .. } => next_flap,
        _ => panic!("no chicken"),
    };
    let flaps = |t: &TestSim, id: i32| t.mobs.list[&id].b.is_flapping(&t.mobs.list[&id]);
    let (mut beats, mut last, mut wings) = (0, next(&t), 0);
    for _ in 0..100 {
        run(&mut t, 1);
        wings += flaps(&t, phantom) as i32;
        if next(&t) != last {
            (beats, last) = (beats + 1, next(&t));
        }
    }
    assert_eq!(wings, 4);
    assert!(beats > 5, "{beats} beats");
}

/// What comes off slime, a bed or a shelf mushroom has a sound of its own on Bedrock
/// (tools/bedrock_diff, `events` with EVENT=bounces).
#[test]
fn bounces_are_heard_on_bedrock() {
    for (floor, heard) in [("slime_block", true), ("shelf_mushroom", true), ("red_bed", true), ("stone", false)] {
        let mut t = sim(&format!("fall-bounce-{floor}"));
        calm(&mut t);
        let (_, mut rx) = join(&mut t, [6.5, -60.0, 0.5]);
        t.command_setblock([0, -60, 0], "stone");
        t.command_setblock([0, -59, 0], floor);
        let pig = t.summon_nbt("pig", [0.5, -54.0, 0.5], &nbt("{NoGravity:0b}")).unwrap();
        let mut bounces = 0;
        for _ in 0..30 {
            run(&mut t, 1);
            while let Ok(e) = rx.try_recv() {
                bounces += matches!(&*e, Event::MobSound { java: "", bedrock: "bounce", entity: "minecraft:pig", .. }) as i32;
            }
        }
        assert_eq!(bounces > 0, heard, "{bounces} on {floor}");
        assert!(!heard || !t.mobs.list[&pig].removed);
    }
}

/// A cow that burns goes out in water: a hiss and smoke on Bedrock (tools/bedrock_diff, `events`
/// with EVENT=burn).
#[test]
fn going_out_is_seen_on_bedrock() {
    let mut t = sim("fall-goes-out");
    calm(&mut t);
    let (_, mut rx) = join(&mut t, [6.5, -60.0, 0.5]);
    t.command_setblock([0, -60, 0], "water");
    let cow = t.summon_nbt("cow", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,Fire:200s}")).unwrap();
    run(&mut t, 3);
    assert!(!t.mobs.list[&cow].on_fire());
    let (mut hiss, mut smoke) = (0, 0);
    while let Ok(e) = rx.try_recv() {
        hiss += matches!(&*e, Event::LevelSound { name: "fizz", entity: "", .. }) as i32;
        smoke += matches!(&*e, Event::BedrockLevelEvent { id: 2029, data: 513, .. }) as i32;
    }
    assert_eq!((hiss, smoke), (1, 1));
}

/// Who breathes air shows bubbles under water in every tick on Bedrock: an animal before its body,
/// others at their head, the undead none (tools/bedrock_diff, `events` with EVENT="deep water").
#[test]
fn breath_under_water_is_seen_on_bedrock() {
    for (kind, before) in [("cow", Some(0.765)), ("pillager", Some(0.0)), ("hoglin", Some(0.0)), ("zombie", None), ("iron_golem", None)] {
        let mut t = sim(&format!("fall-bubbles-{kind}"));
        calm(&mut t);
        let (_, mut rx) = join(&mut t, [6.5, -60.0, 0.5]);
        for (x, z) in (-1..2).flat_map(|x| (-1..2).map(move |z| (x, z))) {
            for y in -60..-56 {
                t.command_setblock([x, y, z], "water");
            }
        }
        let id = t.summon_nbt(kind, [0.5, -60.0, 0.5], &nbt("{NoAI:1b,PersistenceRequired:1b}")).unwrap();
        run(&mut t, 5);
        let high = t.mobs.list[&id].height() * 0.85 - 60.0;
        let mut seen = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::BedrockLevelEvent { id: 2015, data: 8, pos } = &*e {
                seen.push(*pos);
            }
        }
        let Some(before) = before else {
            assert!(seen.is_empty(), "{kind}: {seen:?}");
            continue;
        };
        assert!(seen.len() >= 4, "{kind}: {seen:?}");
        let near = |a: f32, b: f64| (a as f64 - b).abs() < 0.02;
        assert!(seen.iter().all(|p| near(p[0], 0.5) && near(p[1], high) && near(p[2], 0.5 + before)), "{kind}: {seen:?}, {high}");
    }
}
