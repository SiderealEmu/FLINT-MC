//! Lightning bolts, lightning rods, copper scraping, storms and channeling on the flat test
//! world (grass top at y = -61, so players stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, stack};
use super::update::P;
use super::*;
use crate::game::mob::lightning as lt;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;

/// Projectile (and bolt) ticks, clearing what was removed.
fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn bolts(s: &Sim) -> Vec<[f64; 3]> {
    s.mobs.list.values().filter(|m| m.ty == ty::LIGHTNING_BOLT && !m.removed).map(|m| m.pos).collect()
}

fn name_at(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.world.get_block(p[0], p[1], p[2])).name
}

/// A thunderstorm at full strength.
fn storm(s: &mut TestSim) {
    s.time.weather_thunder(Some(100_000));
    for t in 0..120 {
        s.time.tick(t, false, true);
    }
    assert!(s.time.is_thundering());
}

fn enchanted(name: &str, ench: &str, level: i32) -> ItemStack {
    let mut st = stack(name, 1);
    let e = crate::game::enchant::by_key(ench).unwrap();
    crate::game::enchant::write(&mut st, "enchantments", &[(e.id, level)]);
    st
}

fn sounds(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<&'static str> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::Sound { java, .. } = *e {
            v.push(java);
        }
    }
    v
}

#[test]
fn a_bolt_burns_and_hurts_what_stands_near_and_lights_fire_on_normal() {
    fastrand::seed(3);
    let mut s = sim("lt_hit");
    s.s.difficulty = 2;
    s.rules.set("fire_spread_radius_around_player", -1);
    let (id, _rx) = join(&mut s, [0.5, -60.0, 1.5]);
    let near = s.summon("cow", [2.5, -60.0, 0.5]).unwrap();
    let far = s.summon("cow", [8.5, -60.0, 0.5]).unwrap();
    let diamond = s.spawn_entity([0.5, -60.0, -1.5], [0.0; 3], Body::Item { stack: stack("diamond", 1), pickup_delay: 40 });
    let netherite = s.spawn_entity([-1.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("netherite_ingot", 1), pickup_delay: 40 });
    let b = s.strike_lightning([0.5, -60.0, 0.5], None, false);
    assert!(lt::bolt(&s.mobs.list[&b]).is_some());
    fly(&mut s, 1);
    assert_eq!(name_at(&s, [0, -60, 0]), "fire", "fire where it struck");
    assert_eq!(s.players[&id].health, 15.0, "5 damage to the player");
    let cow = &s.mobs.list[&near];
    assert_eq!(cow.health, 5.0, "5 damage to the cow");
    assert!(cow.fire_ticks <= 2, "that alone does not set it on fire: {}", cow.fire_ticks);
    assert_eq!(s.mobs.list[&far].health, 10.0, "out of reach");
    assert_eq!(s.mobs.list[&far].fire_ticks, 0);
    assert!(!s.entities.contains_key(&diamond), "items burn up");
    assert!(!s.entities.contains_key(&netherite), "netherite resists fire, not lightning");
    fly(&mut s, 40);
    assert!(bolts(&s).is_empty(), "gone after its flashes");

    // On easy the strike itself lights nothing (each later flash still lights its block).
    let mut s = sim("lt_easy");
    let _p = join(&mut s, [4.5, -60.0, 4.5]);
    s.s.difficulty = 1;
    s.rules.set("fire_spread_radius_around_player", -1);
    s.strike_lightning([0.5, -60.0, 0.5], None, false);
    fly(&mut s, 1);
    assert_eq!(name_at(&s, [0, -60, 0]), "air");

    // Bolts strike each other too, and burn.
    let others = [1.5, 2.5].map(|x| s.strike_lightning([x, -60.0, 0.5], None, false));
    fly(&mut s, 1);
    assert!(others.iter().any(|b| s.mobs.list[b].fire_ticks > 0));
}

#[test]
fn lightning_rods_take_the_strike_and_power_the_block_below() {
    let mut s = sim("lt_rod");
    s.s.difficulty = 2;
    s.rules.set("fire_spread_radius_around_player", -1);
    let _p = join(&mut s, [4.5, -60.0, 4.5]);
    s.command_setblock([0, -60, 0], "lightning_rod");
    s.command_setblock([1, -61, 0], "redstone_lamp");
    s.strike_lightning([0.5, -59.0, 0.5], None, false);
    fly(&mut s, 1);
    assert_eq!(s.prop([0, -60, 0], "powered"), "true", "the rod took the strike");
    assert_eq!(s.prop([1, -61, 0], "lit"), "true", "and strongly powers the block it stands on");
    assert_eq!(name_at(&s, [0, -59, 0]), "air", "no fire on a rod");
    s.run(8);
    assert_eq!(s.prop([0, -60, 0], "powered"), "false", "for 8 ticks");
    s.run(5);
    assert_eq!(s.prop([1, -61, 0], "lit"), "false");
}

#[test]
fn struck_copper_is_scraped_clean_and_its_neighbours_a_stage_back() {
    fastrand::seed(7);
    let mut s = sim("lt_copper");
    let _p = join(&mut s, [4.5, -60.0, 4.5]);
    for x in -1..=1 {
        for z in -1..=1 {
            s.command_setblock([x, -61, z], "oxidized_copper");
        }
    }
    s.command_setblock([0, -60, 2], "waxed_oxidized_copper");
    s.strike_lightning([0.5, -60.0, 0.5], None, true);
    fly(&mut s, 1);
    assert_eq!(name_at(&s, [0, -61, 0]), "copper_block", "the struck block, all the way back");
    let scraped = (-1..=1).flat_map(|x| (-1..=1).map(move |z| [x, -61, z])).filter(|&p| name_at(&s, p) == "weathered_copper").count();
    assert!(scraped > 0, "neighbours a stage back");
    assert_eq!(name_at(&s, [0, -60, 2]), "waxed_oxidized_copper", "wax keeps copper as it is");
}

#[test]
fn channeling_calls_lightning_on_what_a_trident_hits_in_a_storm() {
    let mut s = sim("lt_channel");
    storm(&mut s);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, enchanted("trident", "channeling", 1));
    let golem = s.summon("iron_golem", [0.5, -60.0, 5.5]).unwrap();
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 5.0;
    s.use_item(id, 0);
    s.tick += 10;
    s.stop_using(id);
    sounds(&mut rx);
    fly(&mut s, 4);
    let g = &s.mobs.list[&golem];
    assert!(g.health <= 92.0, "the trident hit: {}", g.health);
    let b = bolts(&s);
    assert_eq!(b.len(), 1, "a bolt");
    assert!((b[0][0] - g.pos[0]).abs() < 1e-6 && (b[0][2] - g.pos[2]).abs() < 1e-6, "on the golem: {b:?} {:?}", g.pos);
    let cause = s.mobs.list.values().find_map(|m| lt::bolt(m).and_then(|b| b.cause));
    assert_eq!(cause, Some(id), "called down by the thrower");
    assert!(sounds(&mut rx).contains(&"item.trident.thunder"));
    fly(&mut s, 1);
    assert!(s.mobs.list[&golem].fire_ticks > 0, "the golem burns");

    // No storm, no lightning.
    let mut s = sim("lt_channel_clear");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, enchanted("trident", "channeling", 1));
    s.summon("iron_golem", [0.5, -60.0, 5.5]).unwrap();
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 5.0;
    s.use_item(id, 0);
    s.tick += 10;
    s.stop_using(id);
    fly(&mut s, 4);
    assert!(bolts(&s).is_empty());
}

#[test]
fn a_channeling_trident_on_a_lightning_rod_calls_a_bolt_onto_it() {
    let mut s = sim("lt_channel_rod");
    storm(&mut s);
    let _p = join(&mut s, [4.5, -60.0, 0.5]);
    s.command_setblock([0, -60, 5], "lightning_rod");
    let mut t = pj::new(ty::TRIDENT, [0.5, -57.5, 5.5]);
    pj::proj_mut(&mut t).unwrap().item = enchanted("trident", "channeling", 1);
    t.vel = [0.0, -1.0, 0.0];
    s.add_mob(t);
    fly(&mut s, 4);
    assert_eq!(s.prop([0, -60, 5], "powered"), "true", "the rod took the strike");
    // A rod a plain trident hits stays quiet.
    let mut s = sim("lt_plain_rod");
    storm(&mut s);
    let _p = join(&mut s, [4.5, -60.0, 0.5]);
    s.command_setblock([0, -60, 5], "lightning_rod");
    let mut t = pj::new(ty::TRIDENT, [0.5, -57.5, 5.5]);
    t.vel = [0.0, -1.0, 0.0];
    s.add_mob(t);
    fly(&mut s, 4);
    assert!(bolts(&s).is_empty());
    assert_eq!(s.prop([0, -60, 5], "powered"), "false");
}

#[test]
fn storms_aim_at_the_nearest_rod_topping_its_column_else_something_alive() {
    let mut s = sim("lt_aim");
    s.command_setblock([10, -60, 0], "lightning_rod");
    s.command_setblock([5, -60, 0], "lightning_rod");
    s.command_setblock([5, -59, 0], "stone");
    assert_eq!(s.find_lightning_target([0, 0, 0]), [10, -59, 0], "above the rod that tops its column");
    s.command_setblock([10, -60, 0], "air");
    s.command_setblock([5, -59, 0], "air");
    assert_eq!(s.find_lightning_target([0, 0, 0]), [5, -59, 0]);
    s.command_setblock([5, -60, 0], "air");
    assert_eq!(s.find_lightning_target([0, 0, 0]), [0, -60, 0], "the top of the column");
    s.summon("cow", [2.5, -60.0, 1.5]).unwrap();
    assert_eq!(s.find_lightning_target([0, 0, 0]), [2, -60, 1], "a living thing near the column");
}

#[test]
fn storms_strike_where_it_rains() {
    fastrand::seed(11);
    let mut s = sim("lt_storm");
    storm(&mut s);
    let cp = ChunkPos { x: 0, z: 0 };
    for _ in 0..400_000 {
        s.tick_thunder_chunk(cp);
        if !bolts(&s).is_empty() {
            break;
        }
    }
    let b = bolts(&s);
    assert!(!b.is_empty(), "a bolt in 400000 tries at 1 in 100000");
    assert!((0.0..16.0).contains(&b[0][0]) && (0.0..16.0).contains(&b[0][2]) && b[0][1] == -60.0, "{b:?}");
}
