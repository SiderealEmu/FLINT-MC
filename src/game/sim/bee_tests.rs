//! Bees and their hives (mob/kinds/bee.rs, sim/hives.rs) on the flat test world (players
//! stand at y = -60 on grass).

use super::environment_tests::join;
use super::interact_tests::click;
use super::redstone_tests::{TestSim, sim, st, stack, state_string};
use super::update::P;
use super::*;
use crate::game::effect;
use crate::game::kind;
use crate::game::mob::kinds::bee;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::time::OVERWORLD;
use crate::nbt::{Compound, Tag};

const NOON: i64 = 6000;
/// A hive on a post, its front to the south.
const HIVE: P = [0, -58, 0];

fn setup(name: &str, time: i64) -> TestSim {
    let mut t = sim(name);
    t.rules.set("spawn_mobs", 0);
    t.set_clock(OVERWORLD, time);
    t.set_weather(1_000_000, 0, false, false);
    t
}

fn hive(t: &mut Sim, honey: i32, be: &str) {
    t.set_block(0, -59, 0, st("oak_fence", &[]), false);
    t.set_block(0, -58, 0, kind::set_int(st("beehive", &[("facing", "south")]), "honey_level", honey), false);
    t.world.set_block_entity(0, -58, 0, "beehive", nbt(be));
}

/// `n` bees inside, `ticks` into their stay.
fn with_bees(n: usize, ticks: i32, data: &str) -> String {
    let b = format!("{{entity_data:{{id:\"minecraft:bee\"{data}}},ticks_in_hive:{ticks},min_ticks_in_hive:600}}");
    format!("{{bees:[{}]}}", vec![b; n].join(","))
}

fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        let state = s.bs(HIVE);
        s.tick_spawner_block(HIVE, state);
        s.tick_mobs();
        s.tick_entities();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn until(s: &mut Sim, max: u32, mut done: impl FnMut(&mut Sim) -> bool) -> bool {
    for _ in 0..max {
        run(s, 1);
        if done(s) {
            return true;
        }
    }
    false
}

fn nbt(s: &str) -> Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

fn bee_at(t: &mut Sim, pos: [f64; 3], data: &str) -> i32 {
    t.summon_nbt("bee", pos, &nbt(&format!("{{PersistenceRequired:1b{data}}}"))).unwrap()
}

fn bees(t: &Sim) -> Vec<i32> {
    let mut l: Vec<i32> = t.mobs.list.values().filter(|m| m.ty == ty::BEE && !m.removed && !m.dead).map(|m| m.id).collect();
    l.sort_unstable();
    l
}

fn honey(t: &Sim) -> i32 {
    kind::get_int(t.bs(HIVE), "honey_level")
}

fn hold(t: &mut Sim, p: i32, s: ItemStack) {
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, s);
}

fn silk() -> ItemStack {
    let mut pick = stack("iron_axe", 1);
    let mut ench = Compound::new();
    ench.insert("minecraft:silk_touch", Tag::Int(1));
    pick.set_component("enchantments", Tag::Compound(ench));
    pick
}

fn dropped(t: &Sim, name: &str) -> Vec<ItemStack> {
    t.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { (stack.info().name == name).then(|| stack.clone()) } else { None }).collect()
}

/// Glass around the hive and what is near it, so that no bee is lost.
fn cage(t: &mut Sim, r: i32) {
    for x in -r..=r {
        for z in -r..=r {
            t.set_block(x, -53, z, st("glass", &[]), false);
            if x.abs() == r || z.abs() == r {
                for y in -60..-53 {
                    t.set_block(x, y, z, st("glass", &[]), false);
                }
            }
        }
    }
}

#[test]
fn a_bee_brings_nectar_home_and_the_hive_makes_honey() {
    let mut t = setup("bee-honey", NOON);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    cage(&mut t, 6);
    hive(&mut t, 0, "{}");
    t.set_block(3, -60, 3, st("dandelion", &[]), false);
    let b = bee_at(&mut t, [1.5, -58.0, 3.5], "");
    let nectar = |t: &Sim| t.mobs.list.get(&b).is_some_and(|m| bee::has_nectar(m));
    assert!(until(&mut t, 6000, |t| nectar(t)), "it finds the flower and collects nectar");
    assert_eq!(bee::state(&t.mobs.list[&b]).unwrap().flower, Some([3, -60, 3]));
    assert!(until(&mut t, 6000, |t| bees(t).is_empty()), "it goes home");
    assert_eq!(t.hive_count(HIVE), 1);
    let be = t.world.block_entity(HIVE[0], HIVE[1], HIVE[2]).unwrap();
    let inside = be.list("bees").unwrap()[0].as_compound().unwrap().clone();
    assert_eq!(inside.int("min_ticks_in_hive"), Some(2400));
    assert!(inside.compound("entity_data").unwrap().get("Pos").is_none(), "the hive forgets where it was");
    assert_eq!(be.get("flower_pos"), Some(&Tag::IntArray(vec![3, -60, 3])));
    run(&mut t, 2390);
    assert_eq!((t.hive_count(HIVE), honey(&t)), (1, 0), "it stays two minutes");
    assert!(until(&mut t, 20, |t| !bees(t).is_empty()));
    assert!((1..=2).contains(&honey(&t)));
    let out = bees(&t)[0];
    let m = &t.mobs.list[&out];
    assert!(!bee::has_nectar(m) && bee::state(m).unwrap().hive == Some(HIVE));
    assert!(m.pos[2] > 1.0, "it came out at the front");
}

#[test]
fn bees_stay_in_at_night_and_in_the_rain() {
    let mut t = setup("bee-night", 13000);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    hive(&mut t, 0, &with_bees(2, 601, ""));
    run(&mut t, 50);
    assert_eq!(t.hive_count(HIVE), 2, "night");
    t.set_clock(OVERWORLD, NOON);
    t.set_weather(0, 100_000, true, false);
    for _ in 0..30 {
        t.tick_time();
    }
    run(&mut t, 50);
    assert_eq!(t.hive_count(HIVE), 2, "rain");
    t.set_weather(1_000_000, 0, false, false);
    for _ in 0..100 {
        t.tick_time();
    }
    // Something solid in front keeps them in as well.
    t.set_block(0, -58, 1, st("stone", &[]), false);
    run(&mut t, 50);
    assert_eq!(t.hive_count(HIVE), 2, "blocked");
    t.set_block(0, -58, 1, 0, false);
    run(&mut t, 2);
    assert_eq!((t.hive_count(HIVE), bees(&t).len(), honey(&t)), (0, 2, 0), "without nectar there is no honey");
    // At dusk a bee goes home.
    t.set_clock(OVERWORLD, 13000);
    let mut left = Vec::new();
    assert!(
        until(&mut t, 4000, |t| {
            left = bees(t);
            t.hive_count(HIVE) == 2
        }),
        "{left:?}"
    );
}

#[test]
fn shears_take_honeycomb_and_anger_the_bees() {
    let mut t = setup("bee-shears", NOON);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 2.5]);
    hive(&mut t, 4, &with_bees(3, 0, ""));
    hold(&mut t, p, stack("shears", 1));
    click(&mut t, p, HIVE);
    assert_eq!((honey(&t), t.hive_count(HIVE)), (4, 3), "not ripe yet");
    hive(&mut t, 5, &with_bees(3, 0, ""));
    // A bee that was out already joins in.
    let near = bee_at(&mut t, [3.5, -58.0, 3.5], "");
    click(&mut t, p, HIVE);
    assert_eq!((honey(&t), t.hive_count(HIVE)), (0, 0));
    assert_eq!(dropped(&t, "honeycomb").iter().map(|s| s.count).sum::<u8>(), 3);
    assert_eq!(t.players[&p].inv.held().damage(), 1);
    assert_eq!(bees(&t).len(), 4);
    assert!(bees(&t).iter().all(|b| t.mobs.list[b].target == Some(p)), "all of them are after the robber");
    assert!(bees(&t).contains(&near));
}

#[test]
fn smoke_keeps_the_bees_calm() {
    let mut t = setup("bee-smoke", NOON);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 2.5]);
    hive(&mut t, 5, &with_bees(3, 0, ""));
    t.set_block(0, -59, 0, 0, false);
    t.set_block(0, -60, 0, st("campfire", &[("lit", "true")]), false);
    hold(&mut t, p, stack("glass_bottle", 2));
    click(&mut t, p, HIVE);
    assert_eq!((honey(&t), t.hive_count(HIVE)), (0, 3), "they stay inside");
    let inv = &t.players[&p].inv;
    assert_eq!(inv.held().count, 1);
    assert_eq!(inv.slots.iter().filter(|s| s.info().name == "honey_bottle").count(), 1);
    // The bottle is used up in creative mode too.
    t.players.get_mut(&p).unwrap().gamemode = 1;
    hive(&mut t, 5, &with_bees(3, 0, ""));
    click(&mut t, p, HIVE);
    assert_eq!(t.players[&p].inv.held().info().name, "honey_bottle");
}

#[test]
fn a_broken_hive_lets_its_bees_out_unless_silk_touch_keeps_them() {
    let mut t = setup("bee-break", NOON);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 2.5]);
    hive(&mut t, 3, &with_bees(2, 0, ""));
    hold(&mut t, p, stack("iron_axe", 1));
    t.destroy_block(p, HIVE[0], HIVE[1], HIVE[2]);
    assert_eq!(bees(&t).len(), 2);
    assert!(bees(&t).iter().all(|b| t.mobs.list[b].target == Some(p)));
    assert!(dropped(&t, "beehive")[0].component("bees").is_none_or(|b| matches!(b, Tag::List(_, l) if l.is_empty())), "an empty hive drops");
    t.entities.clear();
    t.mobs.list.clear();
    // With silk touch the bees and the honey stay in the item.
    hive(&mut t, 3, &with_bees(2, 0, ",CustomName:\"Bzz\""));
    hold(&mut t, p, silk());
    t.destroy_block(p, HIVE[0], HIVE[1], HIVE[2]);
    assert!(bees(&t).is_empty());
    let item = dropped(&t, "beehive").remove(0);
    assert!(matches!(item.component("bees"), Some(Tag::List(_, l)) if l.len() == 2), "{item:?}");
    // And come back with it.
    t.set_block(0, -58, 0, st("beehive", &[]), false);
    t.apply_item_to_block(0, -58, 0, &item);
    assert_eq!((t.hive_count(HIVE), honey(&t)), (2, 3));
    // A creative player gets a hive with something in it back.
    t.entities.clear();
    t.players.get_mut(&p).unwrap().gamemode = 1;
    t.destroy_block(p, HIVE[0], HIVE[1], HIVE[2]);
    let item = dropped(&t, "beehive").remove(0);
    assert!(matches!(item.component("bees"), Some(Tag::List(_, l)) if l.len() == 2));
    assert!(bees(&t).is_empty());
}

#[test]
fn fire_and_explosions_drive_the_bees_out() {
    let mut t = setup("bee-fire", 18000);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    hive(&mut t, 0, &with_bees(3, 0, ""));
    t.set_block(1, -59, 0, st("netherrack", &[]), true);
    t.set_block(1, -58, 0, st("fire", &[]), true);
    assert_eq!((t.hive_count(HIVE), bees(&t).len()), (0, 3), "even at night");
    t.mobs.list.clear();
    t.set_block(1, -58, 0, 0, true);
    hive(&mut t, 0, &with_bees(3, 0, ""));
    t.explode([0.5, -57.5, 1.5], 2.0, false, super::explosion::Interaction::Tnt, None, None);
    assert_eq!(t.bs(HIVE), 0);
    // (The blast is over before the bees are there; they were never hurt.)
    assert_eq!(bees(&t).len(), 3);
}

#[test]
fn a_full_hive_takes_no_more_bees() {
    let mut t = setup("bee-full", 13000);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    hive(&mut t, 0, &with_bees(3, 0, ""));
    run(&mut t, 1);
    let b = bee_at(&mut t, [0.5, -58.0, 1.6], ",hive_pos:[I;0,-58,0]");
    run(&mut t, 5);
    assert_eq!(t.hive_count(HIVE), 3);
    assert_eq!(bee::state(&t.mobs.list[&b]).unwrap().hive, None, "it looks for another");
    // Two bees at the door and one place left.
    hive(&mut t, 0, &with_bees(2, 0, ""));
    let c = bee_at(&mut t, [0.5, -58.0, 1.6], ",hive_pos:[I;0,-58,0]");
    t.bee_enters_hive(b, HIVE);
    t.bee_enters_hive(c, HIVE);
    assert_eq!(t.hive_count(HIVE), 3);
    assert_eq!(bee::state(&t.mobs.list[&c]).unwrap().hive, None);
}

#[test]
fn a_sting_poisons_and_costs_the_bee_its_life() {
    let mut t = setup("bee-sting", NOON);
    t.s.difficulty = 2;
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    cage(&mut t, 5);
    let b = bee_at(&mut t, [2.5, -59.0, 0.5], "");
    let friend = bee_at(&mut t, [3.5, -59.0, 0.5], "");
    run(&mut t, 5);
    t.attack(p, b);
    let stung = |t: &Sim, b: i32| t.mobs.list.get(&b).is_some_and(|m| bee::has_stung(m));
    assert!(until(&mut t, 2000, |t| {
        let pl = t.players.get_mut(&p).unwrap();
        (pl.health, pl.invulnerable) = (20.0, 0);
        stung(t, b)
    }));
    let pl = &t.players[&p];
    assert!(pl.effects.iter().any(|e| e.id == effect::POISON && e.duration <= 200 && e.amplifier == 0));
    assert!(pl.env.stingers >= 1);
    assert!(t.mobs.list[&b].anger_end <= 0 && t.mobs.list[&b].target.is_none(), "it is done being angry");
    assert!(
        until(&mut t, 2000, |t| {
            let pl = t.players.get_mut(&p).unwrap();
            (pl.health, pl.invulnerable) = (20.0, 0);
            stung(t, friend) || !t.mobs.list.contains_key(&friend)
        }),
        "the other bee joined in"
    );
    assert!(until(&mut t, 1300, |t| t.mobs.list.get(&b).is_none_or(|m| m.dead)), "it dies within a minute");
}

#[test]
fn pollen_makes_crops_grow() {
    let mut t = setup("bee-crops", NOON);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    let b = bee_at(&mut t, [0.5, -58.0, 5.5], ",HasNectar:1b");
    let at = [3, -60, 3];
    t.set_block(3, -61, 3, st("farmland", &[]), false);
    for (from, to) in [
        (st("wheat", &[("age", "3")]), "wheat[age=4]"),
        (st("torchflower_crop", &[("age", "1")]), "torchflower"),
        (st("melon_stem", &[("age", "6")]), "melon_stem[age=7]"),
        (st("sweet_berry_bush", &[("age", "0")]), "sweet_berry_bush[age=1]"),
        (st("cave_vines", &[("age", "2")]), "cave_vines[age=2,berries=true]"),
        // Grown already, or nothing for bees.
        (st("wheat", &[("age", "7")]), "wheat[age=7]"),
        (st("nether_wart", &[]), "nether_wart"),
    ] {
        t.world.set_block(3, -60, 3, from);
        t.bee_grows(b, at);
        assert_eq!(state_string(t.bs(at)).trim_start_matches("minecraft:"), to);
    }
    // And a bee with nectar and a hive does it as it flies.
    hive(&mut t, 0, &with_bees(3, 0, ""));
    cage(&mut t, 4);
    for x in -3..=3 {
        for z in -3..=3 {
            if (x, z) != (0, 0) {
                t.world.set_block(x, -61, z, st("farmland", &[]));
                t.world.set_block(x, -60, z, st("wheat", &[("age", "0")]));
            }
        }
    }
    t.mobs.list.clear();
    let grown = |t: &Sim| (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))).any(|(x, z)| kind::get_int(t.bs([x, -60, z]), "age") > 0);
    let b = bee_at(&mut t, [2.5, -58.9, 2.5], ",HasNectar:1b,hive_pos:[I;0,-58,0],CannotEnterHiveTicks:100000");
    assert!(until(&mut t, 20000, |t| grown(t)));
    assert!(t.mobs.list.contains_key(&b));
}

#[test]
fn flowers_breed_bees_and_some_flowers_are_bad_for_them() {
    let mut t = setup("bee-feed", NOON);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 2.5]);
    let b = bee_at(&mut t, [1.5, -60.0, 1.5], ",NoAI:1b");
    hold(&mut t, p, stack("wither_rose", 2));
    t.interact_mob(p, b, 0);
    let has = |t: &Sim, id| t.mobs.list[&b].effects.iter().any(|e| e.id == id);
    assert!(has(&t, effect::WITHER) && t.mobs.list[&b].in_love == 0);
    hold(&mut t, p, stack("open_eyeblossom", 2));
    t.interact_mob(p, b, 0);
    assert!(has(&t, effect::POISON) && t.mobs.list[&b].in_love == 0);
    hold(&mut t, p, stack("poppy", 2));
    t.interact_mob(p, b, 0);
    assert!(t.mobs.list[&b].in_love > 0);
    assert_eq!(t.players[&p].inv.held().count, 1);
    // Flying through one is enough.
    let c = bee_at(&mut t, [3.5, -60.0, 3.5], "");
    t.set_block(3, -60, 3, st("closed_eyeblossom", &[]), false);
    run(&mut t, 2);
    assert!(!t.mobs.list[&c].has_effect(effect::POISON), "a closed one is no flower for bees");
    t.set_block(3, -60, 3, st("open_eyeblossom", &[]), false);
    t.mobs.list.get_mut(&c).unwrap().pos = [3.5, -60.0, 3.5];
    run(&mut t, 1);
    assert!(t.mobs.list[&c].has_effect(effect::POISON));
}

#[test]
fn hives_and_bees_are_saved() {
    let mut t = setup("bee-save", 18000);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    hive(&mut t, 2, &with_bees(1, 7, ",HasNectar:1b,CustomName:\"Bzz\""));
    run(&mut t, 10);
    t.store_spawners();
    let be = t.world.block_entity(HIVE[0], HIVE[1], HIVE[2]).unwrap();
    let b = be.list("bees").unwrap()[0].as_compound().unwrap();
    assert_eq!((b.int("ticks_in_hive"), b.int("min_ticks_in_hive")), (Some(17), Some(600)));
    assert_eq!(b.compound("entity_data").unwrap().str("CustomName"), Some("Bzz"));
    let id = bee_at(
        &mut t,
        [5.5, -58.0, 5.5],
        ",HasNectar:1b,HasStung:1b,hive_pos:[I;1,2,3],flower_pos:[I;4,5,6],TicksSincePollination:0,CannotEnterHiveTicks:44,CropsGrownSincePollination:3",
    );
    let c = mob::save::save(&t.mobs.list[&id]);
    assert_eq!(
        (c.int("HasNectar"), c.int("HasStung"), c.int("CannotEnterHiveTicks"), c.int("CropsGrownSincePollination")),
        (Some(1), Some(1), Some(44), Some(3))
    );
    assert_eq!((c.get("hive_pos"), c.get("flower_pos")), (Some(&Tag::IntArray(vec![1, 2, 3])), Some(&Tag::IntArray(vec![4, 5, 6]))));
    assert!(!t.mobs.list[&id].data.flag(meta::BEE_FLAGS, 2));
}

#[test]
fn arrows_and_stingers_fall_out_in_time() {
    let mut s = effect::Stuck::default();
    let mut n = 2;
    let mut ticks = 0;
    while n > 1 {
        n = s.tick(n);
        ticks += 1;
    }
    assert_eq!(ticks, 20 * 28);
    while n > 0 {
        n = s.tick(n);
        ticks += 1;
    }
    assert_eq!(ticks, 20 * (28 + 29));
    assert_eq!(s.tick(0), 0);
}
