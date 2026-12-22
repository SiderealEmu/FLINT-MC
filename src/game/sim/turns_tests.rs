//! The turns of a level's entities (turns.rs): what one does counts from then on within the
//! same tick, whatever kinds they are. Found and held against a real vanilla 26.4.1 server with
//! tools/parity/entities/turns.txt.

use super::brain_tests::{calm, nbt};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::*;

const FLOOR: f64 = -60.0;

fn scene(name: &str) -> TestSim {
    let mut t = sim(name);
    calm(&mut t);
    for x in -8..=8 {
        for z in -8..=8 {
            t.set_block_flags([x, -61, z], st("bedrock", &[]), 2);
        }
    }
    // (Entities only tick with a player near.)
    drop(join(&mut t, [40.5, FLOOR, 0.5]));
    t
}

fn summon(t: &mut TestSim, what: &str, at: [f64; 3], more: &str) -> i32 {
    t.summon_nbt(what, [at[0], FLOOR + at[1], at[2]], &nbt(&format!("{{{more}}}"))).unwrap()
}

/// One tick of the level's entities.
fn tick(t: &mut TestSim) {
    let g = t.world.game_time() + 1;
    t.world.set_game_time(g);
    t.tick += 1;
    t.tick_level_entities();
}

#[test]
fn a_blast_throws_those_before_and_after_it_at_their_own_time() {
    let mut t = scene("turns-blast");
    // (Of the items a nether star outlives a blast.)
    let star = |t: &mut TestSim, x: f64| summon(t, "item", [x, 0.0, 0.5], r#"Item:{id:"nether_star"}"#);
    let before = star(&mut t, 2.5);
    summon(&mut t, "tnt", [0.5, 0.0, 0.5], "fuse:1s");
    let after = star(&mut t, -1.5);
    let pig = summon(&mut t, "pig", [0.5, 0.0, 2.5], "NoAI:1b");
    tick(&mut t);
    assert_eq!(t.entities[&before].pos[0], 2.5, "its turn was over when the blast came");
    assert!(t.entities[&before].vel[0] > 0.1);
    assert!(t.entities[&after].pos[0] < -1.6, "it flies off in the same tick: {:?}", t.entities[&after].pos);
    // (Ten ticks of being hurt, one of which has passed.)
    assert!(t.mobs.list[&pig].hurt_time == 9 && t.mobs.list[&pig].health <= 0.0);
}

#[test]
fn stuck_arrows_and_wind_charges_stay_where_they_are_in_a_blast() {
    let mut t = scene("turns-stuck");
    let arrow = summon(&mut t, "arrow", [3.5, 0.5, 0.5], "Motion:[0d,-1d,0d]");
    tick(&mut t);
    tick(&mut t);
    let at = t.mobs.list[&arrow].pos;
    let charge = summon(&mut t, "wind_charge", [0.5, 1.0, 4.5], "Motion:[0d,0.2d,0d]");
    let pig = summon(&mut t, "pig", [-2.5, 0.0, 0.5], "NoAI:1b");
    let vel = t.mobs.list[&charge].vel;
    t.explode([0.5, FLOOR, 0.5], 3.0, false, explosion::Interaction::Mob, None, None);
    assert_eq!((t.mobs.list[&arrow].pos, t.mobs.list[&arrow].vel), (at, [0.0; 3]));
    assert_eq!(t.mobs.list[&charge].vel, vel);
    assert!(t.mobs.list[&pig].vel[0] < -0.05);
}

#[test]
fn a_blast_throws_who_sat_in_the_boat_it_broke() {
    let mut t = scene("turns-boat");
    let boat = summon(&mut t, "oak_boat", [2.5, 0.0, 0.5], r#"Passengers:[{id:"iron_golem",NoAI:1b}]"#);
    let golem = t.passengers_of(boat)[0];
    t.explode([0.5, FLOOR, 0.5], 3.0, false, explosion::Interaction::Mob, None, None);
    let m = &t.mobs.list[&golem];
    assert_eq!(m.vehicle, None);
    assert!(m.health < 100.0 && m.vel[0].abs() > 0.05, "{} {:?}", m.health, m.vel);
}

#[test]
fn shots_do_not_fly_through_falling_blocks_and_lit_tnt() {
    let mut t = scene("turns-fallers");
    for (what, more) in [("falling_block", r#"BlockState:"sand",Time:1,NoGravity:1b"#), ("tnt", "fuse:80s,NoGravity:1b")] {
        let faller = summon(&mut t, what, [0.5, 0.3, 0.5], more);
        let pig = summon(&mut t, "pig", [2.0, 0.0, 0.5], "NoAI:1b");
        let arrow = summon(&mut t, "arrow", [-1.5, 0.6, 0.5], "Motion:[2.5d,0d,0d]");
        let ball = summon(&mut t, "snowball", [0.5, 0.6, -1.5], "Motion:[0d,0d,1.5d]");
        tick(&mut t);
        tick(&mut t);
        assert_eq!(t.mobs.list[&pig].health, 10.0, "{what}");
        let a = &t.mobs.list[&arrow];
        assert!(a.vel[0] < 0.0 && a.pos[0] < 0.0, "it bounced off {what}: {:?} {:?}", a.pos, a.vel);
        assert!(t.mobs.list.get(&ball).is_none_or(|b| b.removed), "{what}");
        assert!(t.entities.contains_key(&faller));
        for id in [pig, arrow] {
            t.mobs.list.remove(&id);
        }
        t.remove_light(faller);
    }
}

#[test]
fn a_trident_stops_where_it_reaches_the_grown_box() {
    let mut t = scene("turns-trident");
    summon(&mut t, "iron_golem", [4.5, 0.0, 0.5], "NoAI:1b");
    let trident = summon(&mut t, "trident", [-3.5, 1.0, 0.5], "Motion:[2.5d,0d,0d]");
    for _ in 0..3 {
        tick(&mut t);
    }
    // In its third tick boxes count for 0.05 more.
    let m = &t.mobs.list[&trident];
    assert!((m.pos[0] - (4.5 - 0.7 - 0.05)).abs() < 1e-6, "{:?}", m.pos);
    assert!(m.vel[0] < 0.0);
}

#[test]
fn the_dying_still_shove_and_a_creeper_that_blew_up_does_not() {
    let mut t = scene("turns-dying");
    let cow = summon(&mut t, "cow", [0.5, 0.0, 0.5], "NoAI:1b");
    let pig = summon(&mut t, "pig", [0.9, 0.0, 0.5], "NoAI:1b");
    t.mobs.list.get_mut(&pig).unwrap().health = 0.0;
    tick(&mut t);
    // Only the pig's own turn shoves: nobody shoves the dying.
    let shove = 0.05_f32 as f64;
    let (a, b) = (t.mobs.list[&cow].vel[0], t.mobs.list[&pig].vel[0]);
    assert!((a + shove * 0.4_f64.sqrt()).abs() < 1e-9 && b == 0.0, "{a} {b}");
    for id in [cow, pig] {
        t.mobs.list.remove(&id);
    }
    let golem = summon(&mut t, "iron_golem", [0.5, 0.0, 0.5], r#"NoAI:1b,attributes:[{id:"explosion_knockback_resistance",base:1d}]"#);
    let creeper = summon(&mut t, "creeper", [0.5, 0.0, 1.2], "NoAI:1b,ignited:1b,Fuse:3s");
    let mut speeds = vec![0.0];
    while t.mobs.list.get(&creeper).is_some_and(|c| !c.removed) {
        tick(&mut t);
        speeds.push(t.mobs.list[&golem].vel[2]);
        assert!(speeds.len() < 9);
    }
    assert!(t.mobs.list[&golem].health < 100.0, "it blew up");
    let got: Vec<f64> = speeds.windows(2).map(|v| v[1] - v[0] * 0.98).collect();
    let (last, both) = (got[got.len() - 1], got[got.len() - 2]);
    assert!((both + 2.0 * shove * 0.7_f64.sqrt()).abs() < 0.003 && (last - both / 2.0).abs() < 0.003, "{got:?}");
}
