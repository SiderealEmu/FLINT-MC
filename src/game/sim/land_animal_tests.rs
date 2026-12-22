//! Rabbits, foxes, pandas, polar bears, mooshrooms and turtles (mob/kinds/*.rs,
//! sim/animals.rs) on the flat test world (players stand at y = -60 on grass).

use super::environment_tests::join;
use crate::game::time::OVERWORLD;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;
use crate::game::mob::kinds::{mooshroom, panda, rabbit, turtle};
use crate::game::mob::slot;
use crate::game::mob::types_gen::{attr, id as ty, meta};

const NOON: i64 = 6000;
const NIGHT: i64 = 18000;

fn setup(name: &str, time: i64) -> TestSim {
    let mut t = sim(name);
    t.rules.set("spawn_mobs", 0);
    t.set_clock(OVERWORLD, time);
    t
}

fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.tick_entities();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

/// Ticks until `done` (at most `max` ticks).
fn until(s: &mut Sim, max: u32, mut done: impl FnMut(&mut Sim) -> bool) -> bool {
    for _ in 0..max {
        run(s, 1);
        if done(s) {
            return true;
        }
    }
    false
}

fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

/// A mob as saved, standing on the ground (nothing about it left to chance).
fn put(t: &mut Sim, name: &str, pos: [f64; 3], data: &str) -> i32 {
    let more = data.strip_prefix('{').unwrap().strip_suffix('}').unwrap();
    let all = format!("{{PersistenceRequired:1b,OnGround:1b,Motion:[0.0d,-0.08d,0.0d],{more}}}");
    t.summon_nbt(name, pos, &nbt(&all)).unwrap()
}

fn hold(t: &mut Sim, p: i32, s: ItemStack) {
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, s);
}

fn held(t: &Sim, p: i32) -> ItemStack {
    t.players[&p].inv.held().clone()
}

fn alive(t: &Sim, ty: u16) -> Vec<i32> {
    let mut l: Vec<i32> = t.mobs.list.values().filter(|m| m.ty == ty && !m.dead && !m.removed).map(|m| m.id).collect();
    l.sort_unstable();
    l
}

/// How many of an item lie about.
fn dropped(t: &Sim, name: &str) -> u32 {
    t.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { if stack.info().name == name { stack.count as u32 } else { 0 } } else { 0 }).sum()
}

/// A glass pen on the grass around (x, z), `r` blocks each way inside.
fn pen(t: &mut Sim, x: i32, z: i32, r: i32) {
    let glass = st("glass", &[]);
    for a in -r - 1..=r + 1 {
        for y in -60..-56 {
            for (px, pz) in [(x + a, z - r - 1), (x + a, z + r + 1), (x - r - 1, z + a), (x + r + 1, z + a)] {
                t.set_block(px, y, pz, glass, false);
            }
        }
    }
}

fn m(t: &Sim, id: i32) -> &mob::Mob {
    &t.mobs.list[&id]
}

#[test]
fn rabbits_hop_about_and_run_from_players() {
    let mut t = setup("rabbit-hop", NOON);
    let (p, _rp) = join(&mut t, [20.5, -60.0, 0.5]);
    let r = put(&mut t, "rabbit", [0.5, -60.0, 0.5], "{RabbitType:1}");
    // Off to somewhere: always in hops, never walking.
    let (mut hops, mut was, mut slid) = (0, true, 0.0f64);
    let mut last = m(&t, r).pos;
    until(&mut t, 3000, |t| {
        let k = m(t, r);
        if was && !k.on_ground {
            hops += 1;
        }
        if was && k.on_ground {
            slid += ((k.pos[0] - last[0]).powi(2) + (k.pos[2] - last[2]).powi(2)).sqrt();
        }
        was = k.on_ground;
        last = k.pos;
        hops >= 6
    });
    assert!(hops >= 6, "it hops: {hops}");
    assert!(slid < 2.5, "it only slides a little when it lands: {slid}");
    // A player comes close: it is off, faster.
    let at = m(&t, r).pos;
    let pl = t.players.get_mut(&p).unwrap();
    (pl.snap.pos.x, pl.snap.pos.z) = (at[0] + 3.0, at[2]);
    let from = [at[0] + 3.0, -60.0, at[2]];
    assert!(until(&mut t, 600, |t| m(t, r).dist_sqr(from) > 64.0), "it keeps eight blocks away: {:?} from {from:?}", m(&t, r).pos);
}

#[test]
fn the_killer_bunny_attacks() {
    let mut t = setup("rabbit-killer", NOON);
    let (p, _rp) = join(&mut t, [4.5, -60.0, 0.5]);
    let r = put(&mut t, "rabbit", [0.5, -60.0, 0.5], "{RabbitType:99}");
    assert_eq!(rabbit::variant(m(&t, r)), 99);
    assert_eq!((m(&t, r).attr(attr::ARMOR), m(&t, r).attr(attr::ATTACK_DAMAGE)), (8.0, 8.0));
    assert!(m(&t, r).custom_name.is_some(), "it goes by a name");
    assert!(until(&mut t, 1200, |t| t.players[&p].health < 20.0), "it bites");
}

#[test]
fn rabbits_eat_grown_carrots() {
    let mut t = setup("rabbit-carrots", NOON);
    let (_p, _rp) = join(&mut t, [20.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 4);
    for x in -1..=1 {
        for z in 2..=3 {
            t.set_block(x, -61, z, st("farmland", &[("moisture", "7")]), false);
            t.set_block(x, -60, z, st("carrots", &[("age", "7")]), false);
        }
    }
    put(&mut t, "rabbit", [0.5, -60.0, -2.5], "{RabbitType:0}");
    let age = |t: &Sim| -> Vec<Option<&'static str>> { (-1..=1).flat_map(|x| (2..=3).map(move |z| (x, z))).map(|(x, z)| registry().prop(t.world.get_block(x, -60, z), "age")).collect() };
    assert!(until(&mut t, 20000, |t| age(t).contains(&Some("6"))), "one bite at a time: {:?}", age(&t));
}

#[test]
fn foxes_sleep_by_day_and_wake_for_a_hunt() {
    let mut t = setup("fox-sleep", NOON);
    let (_p, _rp) = join(&mut t, [24.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 5);
    // A roof keeps the sun off.
    for x in -6..=6 {
        for z in -6..=6 {
            t.set_block(x, -56, z, st("stone", &[]), false);
        }
    }
    let f = put(&mut t, "fox", [0.5, -60.0, 0.5], "{Type:\"red\"}");
    let sleeping = |t: &Sim| m(t, f).data.flag(meta::FOX_FLAGS, 32);
    assert!(until(&mut t, 4000, |t| sleeping(t)), "it lies down");
    let at = m(&t, f).pos;
    run(&mut t, 40);
    if sleeping(&t) {
        assert!(m(&t, f).dist_sqr(at) < 0.01, "it stays where it sleeps");
    }
    // A chicken in the pen: up it gets, and that is the end of the chicken.
    let c = put(&mut t, "chicken", [4.5, -60.0, 4.5], "{}");
    assert!(until(&mut t, 12000, |t| t.mobs.list.get(&c).is_none_or(|m| m.dead)), "it hunts");
}

#[test]
fn foxes_carry_and_eat_what_they_find() {
    let mut t = setup("fox-eat", NIGHT);
    let (_p, _rp) = join(&mut t, [24.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 4);
    let f = put(&mut t, "fox", [0.5, -60.0, 0.5], "{CanPickUpLoot:1b,Type:\"red\"}");
    t.spawn_entity([2.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("stick", 3), pickup_delay: 0 });
    let mouth = |t: &Sim| m(t, f).equipment[slot::MAINHAND].clone();
    assert!(until(&mut t, 4000, |t| mouth(t).info().name == "stick"));
    assert_eq!(mouth(&t).count, 1, "one of them");
    // Food is worth more than a stick, and gone after half a minute.
    // (With its mouth full it does not go looking: this one lies at its feet.)
    let at = m(&t, f).pos;
    t.spawn_entity(at, [0.0; 3], Body::Item { stack: stack("chorus_fruit", 1), pickup_delay: 0 });
    assert!(until(&mut t, 6000, |t| mouth(t).info().name == "chorus_fruit"));
    assert!(until(&mut t, 1000, |t| mouth(t).is_empty() || mouth(t).info().name == "stick"), "eaten");
}

#[test]
fn foxes_pick_berries() {
    let mut t = setup("fox-berries", NIGHT);
    let (_p, _rp) = join(&mut t, [24.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 4);
    t.set_block(3, -60, 3, st("sweet_berry_bush", &[("age", "3")]), false);
    let f = put(&mut t, "fox", [0.5, -60.0, 0.5], "{Type:\"red\",CanPickUpLoot:0b}");
    let age = |t: &Sim| registry().prop(t.world.get_block(3, -60, 3), "age");
    assert!(until(&mut t, 20000, |t| age(t) == Some("1")), "{:?}", age(&t));
    assert_eq!(m(&t, f).equipment[slot::MAINHAND].info().name, "sweet_berries", "one for itself");
    assert!(dropped(&t, "sweet_berries") >= 1, "the rest on the ground");
    // Damage from the bush means nothing to a fox.
    assert_eq!(m(&t, f).health, m(&t, f).max_health());
}

#[test]
fn a_cub_trusts_whoever_bred_its_parents() {
    let mut t = setup("fox-trust", NIGHT);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 3);
    let uuid = t.players[&p].snap.uuid;
    let trusting = format!("{{Type:\"snow\",Trusted:[[I;{}]]}}", {
        let b = uuid.as_u128();
        (0..4).rev().map(|i| ((b >> (32 * i)) as u32 as i32).to_string()).collect::<Vec<_>>().join(",")
    });
    let a = put(&mut t, "fox", [1.5, -60.0, 0.5], &trusting);
    let b = put(&mut t, "fox", [-0.5, -60.0, 1.5], &trusting);
    hold(&mut t, p, stack("sweet_berries", 5));
    t.interact_mob(p, a, 0);
    t.interact_mob(p, b, 0);
    assert_eq!(held(&t, p).count, 3);
    assert!(until(&mut t, 1200, |t| alive(t, ty::FOX).len() == 3), "a cub");
    let cub = alive(&t, ty::FOX).into_iter().find(|&i| i != a && i != b).unwrap();
    let c = m(&t, cub);
    assert!(c.is_baby());
    assert_eq!(c.data.int(meta::FOX_TYPE), 1, "white like both");
    let mut saved = crate::nbt::Compound::new();
    c.b.save(c, &mut saved);
    assert_eq!(saved.list("Trusted").map(|l| l.len()), Some(1));
}

#[test]
fn a_mooshroom_gives_stew_and_loses_its_mushrooms() {
    let mut t = setup("mooshroom", NOON);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    let c = put(&mut t, "mooshroom", [2.5, -60.0, 0.5], "{Type:\"red\"}");
    hold(&mut t, p, stack("bowl", 1));
    t.interact_mob(p, c, 0);
    assert_eq!(held(&t, p).info().name, "mushroom_stew");
    // Lightning turns it brown (once a bolt), and unhurt.
    let bolt = put(&mut t, "bat", [9.5, -50.0, 9.5], "{NoAI:1b}");
    for _ in 0..3 {
        t.with_mob(c, |m, cx| {
            let b = m.b;
            assert!(b.thunder_hit(m, cx, bolt));
        });
    }
    assert_eq!((m(&t, c).data.int(meta::MUSHROOM_COW_TYPE), m(&t, c).health), (1, 10.0));
    // A brown one eats a flower and gives it back as a stew, once.
    hold(&mut t, p, stack("azure_bluet", 2));
    t.interact_mob(p, c, 0);
    assert_eq!(held(&t, p).count, 1);
    t.interact_mob(p, c, 0);
    assert_eq!(held(&t, p).count, 1, "one flower at a time");
    hold(&mut t, p, stack("bowl", 1));
    t.interact_mob(p, c, 0);
    let stew = held(&t, p);
    assert_eq!(stew.info().name, "suspicious_stew");
    let Some(crate::nbt::Tag::List(_, l)) = stew.component("suspicious_stew_effects") else { panic!("no effects") };
    let e = l[0].as_compound().unwrap();
    assert_eq!((e.str("id"), e.int("duration")), (Some("minecraft:blindness"), Some(220)));
    // Shears: five mushrooms of its colour and a plain cow.
    hold(&mut t, p, stack("shears", 1));
    t.interact_mob(p, c, 0);
    run(&mut t, 1);
    assert_eq!((alive(&t, ty::MOOSHROOM).len(), alive(&t, ty::COW).len()), (0, 1));
    assert_eq!((dropped(&t, "brown_mushroom"), dropped(&t, "red_mushroom")), (5, 0));
    assert_eq!(held(&t, p).damage(), 1);
}

#[test]
fn a_dispenser_shears_what_stands_in_front() {
    let mut t = setup("dispenser-shear", NOON);
    let (_p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    let sheep = put(&mut t, "sheep", [2.5, -60.0, 0.5], "{Color:0b}");
    assert!(!t.dispenser_shears([6, -60, 6], &crate::game::item::ItemStack::EMPTY));
    assert!(t.dispenser_shears([2, -60, 0], &crate::game::item::ItemStack::EMPTY));
    assert!(mob::kinds::animal::sheep_sheared(m(&t, sheep)));
    assert!(!t.dispenser_shears([2, -60, 0], &crate::game::item::ItemStack::EMPTY), "nothing left");
    assert!((1..=3).contains(&dropped(&t, "white_wool")));
}

#[test]
fn every_small_flower_has_an_effect() {
    let flowers = crate::data::items::tags().item("small_flowers").unwrap();
    for (i, it) in crate::data::items::ITEMS.iter().enumerate() {
        if flowers.contains(i as u16) {
            let e = mooshroom::flower_effect(it.name);
            assert!(e.is_some_and(|(n, d)| crate::game::effect::by_name(n).is_some() && d > 0), "{}: {e:?}", it.name);
        }
    }
}

#[test]
fn polar_bears_guard_their_cubs() {
    let mut t = setup("bear-cub", NOON);
    let (p, _rp) = join(&mut t, [4.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 6);
    let bear = put(&mut t, "polar_bear", [0.5, -60.0, 0.5], "{}");
    run(&mut t, 400);
    assert_eq!(m(&t, bear).target, None, "alone it minds its own business");
    put(&mut t, "polar_bear", [-1.5, -60.0, 0.5], "{Age:-24000}");
    // The first strike comes at once when it already stands next to the player.
    let (mut stood, mut hits) = (false, 0);
    let done = until(&mut t, 3000, |t| {
        stood |= m(t, bear).data.bool(meta::POLAR_BEAR_STANDING);
        hits += (t.players[&p].health < 20.0) as u32;
        let pl = t.players.get_mut(&p).unwrap();
        (pl.health, pl.invulnerable) = (20.0, 0);
        stood && hits > 1
    });
    assert!(done, "it rears up, then strikes: {stood} {hits}");
}

#[test]
fn a_hurt_cub_calls_the_grown_bears() {
    let mut t = setup("bear-call", NOON);
    let (p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    let cub = put(&mut t, "polar_bear", [0.5, -60.0, 0.5], "{Age:-24000}");
    let bear = put(&mut t, "polar_bear", [3.5, -60.0, 3.5], "{}");
    run(&mut t, 5);
    t.hurt_mob(cub, 1.0, DamageKind::PlayerAttack, Some(p));
    assert!(until(&mut t, 10, |t| m(t, bear).target == Some(p)));
    assert_eq!(m(&t, cub).target, None, "the cub itself runs");
}

/// A panda with these genes in a pen of its own.
fn panda_at(t: &mut Sim, pos: [f64; 3], main: &str, hidden: &str, more: &str) -> i32 {
    put(t, "panda", pos, &format!("{{MainGene:\"{main}\",HiddenGene:\"{hidden}\",CanPickUpLoot:1b{more}}}"))
}

#[test]
fn pandas_sit_down_to_eat_bamboo() {
    let mut t = setup("panda-eat", NOON);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 4);
    let a = panda_at(&mut t, [0.5, -60.0, 0.5], "normal", "weak", "");
    assert_eq!(m(&t, a).max_health(), 20.0, "one weak gene does not show");
    t.spawn_entity([2.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("bamboo", 3), pickup_delay: 0 });
    assert!(until(&mut t, 4000, |t| m(t, a).equipment[slot::MAINHAND].count == 3), "it fetches all of it");
    // At once, unless it had sat down with the first of it already: then it waits up to 160 s.
    assert!(until(&mut t, 4000, |t| m(t, a).data.flag(meta::PANDA_ID_FLAGS, 8)), "and sits");
    assert!(until(&mut t, 20000, |t| m(t, a).data.int(meta::PANDA_EAT_COUNTER) > 5), "and eats");
    // It may drop the bamboo and go; when it is not disturbed the bamboo is gone in the end.
    until(&mut t, 3000, |t| m(t, a).equipment[slot::MAINHAND].is_empty());
    assert!(m(&t, a).equipment[slot::MAINHAND].is_empty());
    assert!(t.players[&p].health == 20.0);
}

#[test]
fn pandas_need_bamboo_to_breed() {
    let mut t = setup("panda-breed", NOON);
    let (p, mut rp) = join(&mut t, [0.5, -60.0, 2.5]);
    pen(&mut t, 0, 0, 3);
    let a = panda_at(&mut t, [1.5, -60.0, 0.5], "brown", "brown", "");
    let b = panda_at(&mut t, [-1.5, -60.0, 0.5], "brown", "brown", "");
    hold(&mut t, p, stack("bamboo", 20));
    t.interact_mob(p, a, 0);
    t.interact_mob(p, b, 0);
    assert_eq!(held(&t, p).count, 18);
    let mut cross = false;
    until(&mut t, 200, |t| {
        cross |= m(t, a).data.int(meta::PANDA_UNHAPPY_COUNTER) > 0 || m(t, b).data.int(meta::PANDA_UNHAPPY_COUNTER) > 0;
        false
    });
    assert!(cross, "they shake their heads");
    assert_eq!(alive(&t, ty::PANDA).len(), 2);
    while rp.try_recv().is_ok() {}
    t.set_block(2, -60, 3, st("bamboo", &[]), false);
    for i in [a, b] {
        t.mobs.list.get_mut(&i).unwrap().in_love = 600;
    }
    let born = until(&mut t, 6000, |t| {
        for i in [a, b] {
            let k = t.mobs.list.get_mut(&i).unwrap();
            if k.baby_age == 0 {
                k.in_love = 600;
            }
        }
        alive(t, ty::PANDA).len() == 3
    });
    assert!(born, "with bamboo near they breed");
    let cub = alive(&t, ty::PANDA).into_iter().find(|&i| i != a && i != b).unwrap();
    let genes = |k: &mob::Mob| (k.data.byte(meta::PANDA_MAIN_GENE), k.data.byte(meta::PANDA_HIDDEN_GENE));
    // Both are the parents', but for one in 32 of each that changes (so both do now and then).
    let g = genes(m(&t, cub));
    assert!((0..=6).contains(&g.0) && (0..=6).contains(&g.1), "{g:?}");
}

#[test]
fn only_aggressive_pandas_keep_fighting() {
    assert_eq!((panda::variant_of(4, 4), panda::variant_of(4, 5), panda::variant_of(6, 1)), (4, 0, 6));
    let mut t = setup("panda-fight", NOON);
    let (p, _rp) = join(&mut t, [2.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 4);
    let a = panda_at(&mut t, [0.5, -60.0, 0.5], "normal", "normal", "");
    let friend = panda_at(&mut t, [-2.5, -60.0, 2.5], "aggressive", "normal", "");
    let calm = panda_at(&mut t, [-2.5, -60.0, -2.5], "normal", "normal", "");
    // A mob hurt in its very first tick does not notice (the time is still 0), in vanilla too.
    run(&mut t, 5);
    t.hurt_mob(a, 1.0, DamageKind::PlayerAttack, Some(p));
    assert!(until(&mut t, 10, |t| m(t, friend).target == Some(p)), "the aggressive one joins in");
    assert_eq!(m(&t, calm).target, None, "the others do not");
    t.mobs.list.remove(&friend);
    assert!(until(&mut t, 600, |t| t.players[&p].health < 20.0), "it bites back");
    assert!(until(&mut t, 20, |t| m(t, a).target.is_none()), "once");
}

#[test]
fn cubs_roll_and_sneeze() {
    let mut t = setup("panda-roll", NOON);
    let (_p, _rp) = join(&mut t, [12.5, -60.0, 0.5]);
    pen(&mut t, 0, 0, 5);
    let cub = panda_at(&mut t, [0.5, -60.0, 0.5], "weak", "weak", ",Age:-24000,AgeLocked:1b");
    let grown = panda_at(&mut t, [2.5, -60.0, 2.5], "normal", "normal", "");
    assert_eq!(m(&t, grown).max_health(), 20.0);
    let (mut rolled, mut sneezed, mut jumped) = (false, false, false);
    let done = until(&mut t, 40000, |t| {
        let k = t.mobs.list.get_mut(&cub).unwrap();
        // Kept a cub.
        k.set_baby_age(-24000);
        rolled |= k.data.flag(meta::PANDA_ID_FLAGS, 4) && !k.on_ground;
        let was = sneezed;
        sneezed |= k.data.int(meta::PANDA_SNEEZE_COUNTER) == 20;
        let g = m(t, grown);
        jumped |= was && g.vel[1] > 0.2;
        rolled && jumped
    });
    assert!(done, "rolled {rolled}, sneezed {sneezed}, jumped {jumped}");
}

/// A beach: sand south of the origin and three blocks of water north of it.
fn beach(t: &mut Sim) {
    let (sand, water) = (st("sand", &[]), st("water", &[("level", "0")]));
    for x in -8..=8 {
        for z in -8..=8 {
            if z >= 0 {
                t.set_block(x, -61, z, sand, false);
            } else {
                for y in -63..=-61 {
                    t.set_block(x, y, z, water, false);
                }
            }
        }
    }
}

#[test]
fn turtles_bring_their_eggs_home() {
    let mut t = setup("turtle-eggs", NOON);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 14.5]);
    beach(&mut t);
    let home = "{home_pos:[I;0,-60,4]}";
    let a = put(&mut t, "turtle", [2.5, -60.0, 12.5], home);
    let b = put(&mut t, "turtle", [-1.5, -60.0, 12.5], home);
    hold(&mut t, p, stack("seagrass", 4));
    t.interact_mob(p, a, 0);
    t.interact_mob(p, b, 0);
    assert_eq!(held(&t, p).count, 2);
    let egg = |t: &Sim| [a, b].into_iter().find(|&i| turtle::has_egg(m(t, i)));
    assert!(until(&mut t, 2000, |t| egg(t).is_some()), "one carries an egg");
    assert_eq!(alive(&t, ty::TURTLE).len(), 2, "no baby yet");
    let mother = egg(&t).unwrap();
    let laid = until(&mut t, 12000, |t| !turtle::has_egg(m(t, mother)));
    assert!(laid, "still at {:?}", m(&t, mother).pos);
    let nests: Vec<[i32; 3]> = (-8..=8)
        .flat_map(|x| (0..=8).map(move |z| [x, -60, z]))
        .filter(|q| registry().block_of(t.world.get_block(q[0], q[1], q[2])).name == "turtle_egg")
        .collect();
    assert_eq!(nests.len(), 1, "one nest near home: {nests:?}");
}

#[test]
fn a_baby_turtle_makes_for_the_sea_and_sheds_a_scute() {
    let mut t = setup("turtle-baby", NOON);
    let (_p, _rp) = join(&mut t, [0.5, -60.0, 14.5]);
    beach(&mut t);
    let b = put(&mut t, "turtle", [0.5, -60.0, 5.5], "{Age:-24000,home_pos:[I;0,-60,5]}");
    let w = m(&t, b).width();
    assert!((w - 0.36).abs() < 0.001, "tiny: {w}");
    assert!(until(&mut t, 6000, |t| m(t, b).in_water()), "it swims: {:?}", m(&t, b).pos);
    t.mobs.list.get_mut(&b).unwrap().set_baby_age(-2);
    run(&mut t, 10);
    assert!(!m(&t, b).is_baby());
    assert_eq!(dropped(&t, "turtle_scute"), 1);
    // Lightning is the end of it.
    t.with_mob(b, |m, cx| {
        let k = m.b;
        k.thunder_hit(m, cx, 0);
    });
    assert!(m(&t, b).health <= 0.0);
}
