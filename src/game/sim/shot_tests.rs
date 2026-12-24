//! What flies does to what it hits and to what is near (sim/projectile.rs): cases where vanilla
//! spares someone, found by `tools/parity/shot_sweep.py`.

use super::brain_tests::{calm, nbt};
use super::environment_tests::join;
use super::explosion::Interaction;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::shulker_tests::run;

const AT: [f64; 3] = [0.5, -60.0, 0.5];

fn scene(name: &str) -> TestSim {
    let mut t = sim(name);
    calm(&mut t);
    // (Mobs only tick with a player near.)
    let (_p, rx) = join(&mut t, [12.5, -60.0, 0.5]);
    drop(rx);
    t
}

/// Something let go beside `AT`, towards it.
fn shoot(t: &mut TestSim, what: &str, more: &str) -> i32 {
    t.summon_nbt(what, [AT[0] - 2.9, AT[1] + 0.15, AT[2]], &nbt(&format!("{{Motion:[3d,0d,0d]{more}}}"))).unwrap()
}

#[test]
fn rockets_and_potions_of_harming_leave_boats_alone() {
    let mut t = scene("shot-boats");
    let boat = t.summon_nbt("oak_boat", AT, &nbt("{NoGravity:1b}")).unwrap();
    let cow = t.summon_nbt("cow", [0.5, -60.0, 3.5], &nbt("{NoAI:1b}")).unwrap();
    let star = r#",ShotAtAngle:1b,LifeTime:20,FireworksItem:{id:"minecraft:firework_rocket",count:1,components:{fireworks:{explosions:[{shape:"star",colors:[I;255]}]}}}"#;
    shoot(&mut t, "firework_rocket", star);
    run(&mut t, 2);
    assert!(t.mobs.list[&cow].health < 10.0, "the rocket went off: {}", t.mobs.list[&cow].health);
    let hurt = t.mobs.list[&cow].health;
    run(&mut t, 12);
    shoot(&mut t, "splash_potion", r#",Item:{id:"minecraft:splash_potion",count:1,components:{potion_contents:{potion:"harming"}}}"#);
    run(&mut t, 2);
    assert!(t.mobs.list.get(&cow).is_none_or(|c| c.health < hurt), "the potion broke");
    assert!(t.mobs.list.get(&boat).is_some_and(|b| !b.removed), "the boat is whole");
}

#[test]
fn arrows_bounce_off_a_closed_shulker() {
    let mut t = scene("shot-shulker");
    let s = t.summon_nbt("shulker", AT, &nbt("{NoAI:1b}")).unwrap();
    let arrow = shoot(&mut t, "arrow", "");
    run(&mut t, 1);
    assert_eq!(t.mobs.list[&s].health, 30.0);
    let a = &t.mobs.list[&arrow];
    assert!(!a.removed && a.vel[0] < 0.0, "it flew back: {:?}", a.vel);
    // A blast hurts it but does not move it.
    shoot(&mut t, "wither_skull", "");
    run(&mut t, 1);
    let m = &t.mobs.list[&s];
    assert!(m.health < 30.0 && m.vel == [0.0; 3], "{} {:?}", m.health, m.vel);
}

#[test]
fn arrows_do_nothing_to_an_armoured_wither() {
    let mut t = scene("shot-wither");
    let w = t.summon_nbt("wither", AT, &nbt("{NoAI:1b,Health:100f}")).unwrap();
    shoot(&mut t, "arrow", "");
    run(&mut t, 1);
    assert_eq!(t.mobs.list[&w].health, 100.0);
}

#[test]
fn water_bottles_give_axolotls_air() {
    let mut t = scene("shot-axolotl");
    let a = t.summon_nbt("axolotl", [0.5, -60.0, 2.5], &nbt("{NoAI:1b,Air:1000}")).unwrap();
    shoot(&mut t, "splash_potion", r#",Item:{id:"minecraft:splash_potion",count:1,components:{potion_contents:{potion:"water"}}}"#);
    run(&mut t, 4);
    // (Without AI it breathes on land as well, four a tick.)
    assert_eq!(t.mobs.list[&a].air, 1000 + 1800 + 4 * 4);
}

#[test]
fn a_splash_keeps_what_never_ends_and_freezing_freezes() {
    let mut t = scene("shot-endless");
    let cow = t.summon_nbt("cow", [0.5, -60.0, 2.5], &nbt("{NoAI:1b}")).unwrap();
    let brew = r#"[{id:"minecraft:night_vision",duration:-1},{id:"minecraft:freezing",duration:-1},{id:"minecraft:luck",duration:400}]"#;
    shoot(&mut t, "splash_potion", &format!(r#",Item:{{id:"minecraft:splash_potion",count:1,components:{{potion_contents:{{custom_effects:{brew}}}}}}}"#));
    run(&mut t, 4);
    use crate::game::effect;
    let left = |t: &TestSim, id: u8| t.mobs.list[&cow].effects.iter().find(|e| e.id == id).map(|e| e.duration);
    assert_eq!((left(&t, effect::NIGHT_VISION), left(&t, effect::FREEZING)), (Some(-1), Some(-1)));
    assert!(left(&t, effect::LUCK).is_some_and(|d| d < 396), "farther off it lasts less long");
    assert!(t.mobs.list[&cow].frozen_ticks > 0);
    run(&mut t, 200);
    let c = &t.mobs.list[&cow];
    assert!(c.frozen_ticks >= 139 && c.health < 10.0, "{} {}", c.frozen_ticks, c.health);
}

#[test]
fn an_arrow_has_the_colour_of_the_effects_one_can_see() {
    let of = |effects: &str| crate::game::mob::projectile::potion_color(Some(&crate::nbt::Tag::Compound(nbt(&format!("{{custom_effects:[{effects}]}}")))));
    let seen = r#"{id:"minecraft:nausea",duration:100}"#;
    let hidden = r#"{id:"minecraft:night_vision",duration:5,amplifier:1,show_particles:0b}"#;
    assert_eq!(of(&format!("{hidden},{seen}")), of(seen));
    assert_eq!(of(hidden), of(""), "nothing to see: the colour of a bottle of water");
}

#[test]
fn blasts_and_who_sits_them_out() {
    let mut t = scene("shot-blasts");
    t.console_command("gamerule mob_griefing false", false);
    let zombie = t.summon_nbt("zombie", [0.5, -60.0, 8.5], &nbt("{NoAI:1b}")).unwrap();
    let boat = t.summon_nbt("oak_boat", [1.5, -60.0, 0.5], &nbt("{NoGravity:1b}")).unwrap();
    let cart = t.summon_nbt("minecart", [0.5, -60.0, 2.0], &nbt("{NoGravity:1b}")).unwrap();
    let rider = nbt(r#"{NoGravity:1b,Passengers:[{id:"minecraft:pig",NoAI:1b}]}"#);
    let stand = t.summon_nbt("armor_stand", [-1.5, -60.0, 0.5], &rider).unwrap();
    let tough = nbt(r#"{NoGravity:1b,Health:20f,attributes:[{id:"minecraft:explosion_knockback_resistance",base:1d}]}"#);
    let cow = t.summon_nbt("cow", [0.5, -60.0, -1.0], &tough).unwrap();
    let pig = t.mobs.list[&stand].passengers[0];
    let still = |t: &TestSim, id: i32| t.mobs.list[&id].vel == [0.0; 3];
    let blast = |t: &mut TestSim, by: Option<i32>| t.explode([0.5, -60.0, 0.5], 2.0, false, Interaction::None, None, by);
    // A mob's leaves vehicles alone (mobs may not grief), whoever is on something stays put, and
    // so does who resists.
    blast(&mut t, Some(zombie));
    assert!(still(&t, boat) && still(&t, cart), "a mob's blast");
    assert!(still(&t, pig) && still(&t, cow), "{:?} {:?}", t.mobs.list[&pig].vel, t.mobs.list[&cow].vel);
    assert!(t.mobs.list[&cow].health < 20.0, "it hurts all the same");
    blast(&mut t, None);
    assert!(t.mobs.list[&boat].vel[0] > 0.0, "nobody's blast");
}

#[test]
fn a_creeper_spares_its_team_but_pushes_it() {
    let mut t = scene("shot-team");
    let source = t.summon_nbt("creeper", AT, &nbt("{NoAI:1b,Tags:[\"a\"]}")).unwrap();
    let mate = t.summon_nbt("cow", [2.5, -60.0, 0.5], &nbt("{NoAI:1b,Tags:[\"a\"]}")).unwrap();
    let other = t.summon_nbt("cow", [-1.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    t.console_command("team add red", false);
    t.console_command("team join red @e[tag=a]", false);
    t.console_command("team modify red friendlyFire false", false);
    t.explode([0.5, -60.0, 0.5], 2.0, false, Interaction::None, Some(source), Some(source));
    assert_eq!(t.mobs.list[&mate].health, 10.0);
    assert!(t.mobs.list[&mate].vel[0] > 0.0);
    assert!(t.mobs.list[&other].health < 10.0);
}

#[test]
fn rockets_stop_at_boats() {
    let mut t = scene("shot-rocket");
    t.summon_nbt("oak_boat", [0.5, -60.0, 0.5], &nbt("{NoGravity:1b}")).unwrap();
    let cow = t.summon_nbt("cow", [3.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let star = r#"{ShotAtAngle:1b,LifeTime:20,Motion:[0d,-3d,0d],FireworksItem:{id:"minecraft:firework_rocket",count:1,components:{fireworks:{explosions:[{shape:"star",colors:[I;255]}]}}}}"#;
    t.summon_nbt("firework_rocket", [0.5, -58.0, 0.5], &nbt(star)).unwrap();
    run(&mut t, 1);
    // It bursts on top of the boat, not inside: how far that is from the cow says how much it hurts.
    let far = (3.0f64.powi(2) + 0.5625f64.powi(2)).sqrt();
    let harm = 7.0 * ((5.0 - far) / 5.0).sqrt();
    let health = t.mobs.list[&cow].health as f64;
    assert!((10.0 - harm - health).abs() < 0.01, "{harm} {health}");
}

#[test]
fn small_mobs_catch_what_a_dispenser_drops() {
    let mut t = scene("shot-dispenser");
    // An item flies off over an axolotl's head: it takes it before the item moves.
    for x in 0..12 {
        t.summon_nbt("axolotl", [x as f64 * 3.0 + 1.5, -60.0, 5.5], &nbt("{NoAI:1b,CanPickUpLoot:1b}")).unwrap();
        t.put_container([x * 3, -60, 5], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("iron_sword", 1)]);
        t.set_block_flags([x * 3, -60, 6], st("redstone_block", &[]), 3);
    }
    (0..6).for_each(|_| t.run_tick());
    assert_eq!(t.count_of([0, -60, 5], "iron_sword"), 0);
    let armed = t.mobs.list.values().filter(|m| !m.equipment[crate::game::mob::slot::MAINHAND].is_empty()).count();
    assert!(armed >= 10, "{armed} of 12");
}

/// Falling blocks and lit TNT are in the way of what flies, though nothing hurts them.
#[test]
fn shots_meet_falling_blocks_and_tnt() {
    let mut t = scene("shot-falling");
    let sand = t.summon_nbt("falling_block", AT, &nbt("{NoGravity:1b,Time:1,BlockState:{Name:sand}}")).unwrap();
    let arrow = shoot(&mut t, "arrow", "");
    run(&mut t, 1);
    let a = &t.mobs.list[&arrow];
    assert!(!a.removed && a.vel[0] < 0.0, "it flew back: {:?}", a.vel);
    let egg = shoot(&mut t, "snowball", "");
    run(&mut t, 1);
    assert!(!t.mobs.list.contains_key(&egg), "the snowball broke on it");
    assert!(t.entities.contains_key(&sand));
    t.entities.remove(&sand);
    let tnt = t.summon_nbt("tnt", AT, &nbt("{NoGravity:1b,fuse:80s}")).unwrap();
    let arrow = shoot(&mut t, "arrow", ",Fire:100s");
    run(&mut t, 1);
    assert!(t.mobs.list[&arrow].vel[0] < 0.0 && t.entities.contains_key(&tnt));
    // An item lying there is not.
    t.entities.remove(&tnt);
    t.summon_nbt("item", AT, &nbt("{NoGravity:1b,Item:{id:\"minecraft:stone\",count:1}}")).unwrap();
    let arrow = shoot(&mut t, "arrow", "");
    run(&mut t, 1);
    assert!(t.mobs.list[&arrow].vel[0] > 0.0);
}
