//! Copper golems and their statues (copper_golem.rs, mob/kinds/copper_golem.rs) on the
//! flat test world.

use super::environment_tests::join;
use super::interact_tests::{block, click, drain, give, held, survival};
use super::redstone_tests::{TestSim, sim, st, stack};
use super::water_mob_tests::{calm, nbt, of_type, sounds};
use super::*;
use crate::game::mob::kinds::copper_golem::{self as golem, state};
use crate::game::mob::slot;
use crate::game::mob::types_gen::id as ty;

const PLAIN: &str = "{OnGround:1b,PersistenceRequired:1b}";
const COPPER: [i32; 3] = [0, -60, 0];
const PLACE: [i32; 3] = [6, -60, 0];

fn summon(t: &mut Sim, at: [f64; 3], tag: &str) -> i32 {
    t.summon_nbt("copper_golem", at, &nbt(tag)).unwrap()
}

/// Ticks with the check of open chests.
fn run(t: &mut Sim, n: u32) {
    for _ in 0..n {
        super::water_mob_tests::run(t, 1);
        if t.tick % 5 == 0 {
            t.check_screens();
        }
    }
}

fn until(t: &mut Sim, most: u32, what: &str, mut done: impl FnMut(&Sim) -> bool) -> u32 {
    (1..=most)
        .find(|_| {
            run(t, 1);
            done(t)
        })
        .unwrap_or_else(|| panic!("never: {what}"))
}

fn chests(t: &mut TestSim, copper: &[ItemStack], place: &[ItemStack]) {
    t.put_container(COPPER, st("copper_chest", &[]), "chest", 27, copper);
    t.put_container(PLACE, st("chest", &[]), "chest", 27, place);
}

fn hand(t: &Sim, id: i32) -> (&'static str, u8) {
    let s = &t.mobs.list[&id].equipment[slot::MAINHAND];
    if s.is_empty() { ("air", 0) } else { (s.info().name, s.count) }
}

/// Right-click it with one of `item`: how many are left of it, and how worn it is.
fn click_golem(t: &mut Sim, g: i32, p: i32, item: &str) -> (u8, u16) {
    give(t, p, item, !item.is_empty() as u8);
    t.interact_mob(p, g, 0);
    let s = t.players[&p].inv.held();
    (s.count, s.damage())
}

#[test]
fn a_golem_carries_items_from_copper_chests_to_chests() {
    let mut t = sim("golem-carries");
    calm(&mut t);
    let (_p, mut rp) = join(&mut t, [3.5, -50.0, 8.5]);
    chests(&mut t, &[stack("dirt", 20)], &[stack("dirt", 60)]);
    let g = summon(&mut t, [2.5, -60.0, 2.5], PLAIN);
    let wait = until(&mut t, 400, "at the copper chest", |t| golem::doing(&t.mobs.list[&g]) == state::GETTING_ITEM);
    assert!(wait > 50, "it waits 60 to 99 ticks first: {wait}");
    assert_eq!(t.openers.get(&COPPER), Some(&1));
    assert_eq!(hand(&t, g), ("air", 0));
    let busy = until(&mut t, 80, "done there", |t| golem::doing(&t.mobs.list[&g]) == state::IDLE);
    assert_eq!(busy, 59);
    assert_eq!((hand(&t, g), t.count_of(COPPER, "dirt")), (("dirt", 16), 4));
    assert!(!t.openers.contains_key(&COPPER) && t.bx.golem_lids.is_empty());
    let heard = sounds(&mut rp);
    for s in ["block.copper_chest.open", "entity.copper_golem.no_item_get", "block.copper_chest.close"] {
        assert!(heard.contains(&s), "{s}: {heard:?}");
    }
    until(&mut t, 400, "at the chest", |t| golem::doing(&t.mobs.list[&g]) == state::DROPPING_ITEM);
    until(&mut t, 80, "done there", |t| golem::doing(&t.mobs.list[&g]) == state::IDLE);
    // The stack there is filled up first.
    assert_eq!(hand(&t, g), ("air", 0));
    assert_eq!(t.items_at(PLACE).iter().take(3).map(|s| s.count).collect::<Vec<_>>(), [64, 12, 0]);
    assert!(sounds(&mut rp).contains(&"entity.copper_golem.item_drop"));
    // Then the rest, until nothing is left.
    until(&mut t, 1000, "all moved", |t| t.containers[&PLACE].items.iter().map(|s| s.count as u32).sum::<u32>() == 80);
    assert_eq!(t.count_of(COPPER, "dirt"), 0);
}

#[test]
fn a_golem_keeps_what_no_chest_wants() {
    let mut t = sim("golem-keeps");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [3.5, -50.0, 8.5]);
    chests(&mut t, &[stack("dirt", 5)], &[stack("stone", 1)]);
    let g = summon(&mut t, [2.5, -60.0, 2.5], PLAIN);
    until(&mut t, 800, "at the chest", |t| golem::doing(&t.mobs.list[&g]) == state::DROPPING_NO_ITEM);
    until(&mut t, 80, "done there", |t| golem::doing(&t.mobs.list[&g]) == state::IDLE);
    assert_eq!((hand(&t, g), t.count_of(PLACE, "dirt")), (("dirt", 5), 0));
    // It has been to the only chest: it rests, then looks again.
    run(&mut t, 5);
    assert!(t.mobs.list[&g].ai.mind.has(mob::brain::Mem::TransportItemsCooldownTicks));
    until(&mut t, 600, "back again", |t| golem::doing(&t.mobs.list[&g]) == state::DROPPING_NO_ITEM);
    // Dying with the lid up: it comes down, and what it carried drops.
    assert_eq!(t.openers.get(&PLACE), Some(&1));
    t.with_mob(g, |m, cx| mob::combat::hurt(m, cx, mob::Damage::of(DamageKind::Generic), 100.0));
    run(&mut t, 6);
    assert!(!t.openers.contains_key(&PLACE));
    let on_ground = super::interact_tests::items_on_ground(&t);
    assert!(on_ground.contains(&("dirt", 5)), "{on_ground:?}");
}

#[test]
fn golems_leave_shut_chests_alone() {
    let mut t = sim("golem-shut");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [3.5, -50.0, 8.5]);
    chests(&mut t, &[stack("dirt", 5)], &[]);
    // A solid block on the lid, and one behind walls.
    t.set_block(0, -59, 0, st("stone", &[]), true);
    let g = summon(&mut t, [2.5, -60.0, 2.5], PLAIN);
    run(&mut t, 400);
    assert_eq!(hand(&t, g), ("air", 0));
    t.set_block(0, -59, 0, st("air", &[]), true);
    let c = t.summon_nbt("cat", [0.5, -59.125, 0.5], &nbt("{NoAI:1b,Sitting:1b,OnGround:1b}")).unwrap();
    assert!(t.cat_on_chest(COPPER));
    run(&mut t, 400);
    assert_eq!(hand(&t, g), ("air", 0));
    t.mobs.list.get_mut(&c).unwrap().removed = true;
    until(&mut t, 600, "took it", |t| hand(t, g) == ("dirt", 5));
}

#[test]
fn wax_axes_flowers_and_hands() {
    let mut t = sim("golem-clicks");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [2.5, -60.0, 0.5]);
    survival(&mut t, p);
    let g = summon(&mut t, [0.5, -60.0, 0.5], "{NoAI:1b,OnGround:1b,weather_state:\"weathered\"}");
    let m = |t: &Sim| (golem::weather(&t.mobs.list[&g]), golem::waxed(&t.mobs.list[&g]));
    assert_eq!(m(&t), (2, false));
    assert_eq!(click_golem(&mut t, g, p, "honeycomb"), (0, 0));
    assert_eq!(m(&t), (2, true));
    assert_eq!(click_golem(&mut t, g, p, "honeycomb"), (1, 0));
    // The wax first, then the rust a layer at a time.
    for left in [2, 1, 0] {
        assert_eq!(click_golem(&mut t, g, p, "iron_axe"), (1, 1));
        assert_eq!(m(&t), (left, false));
    }
    assert_eq!(click_golem(&mut t, g, p, "iron_axe"), (1, 0));
    let heard = sounds(&mut rp);
    assert!(heard.contains(&"item.honeycomb.wax_on") && heard.contains(&"item.axe.scrape"), "{heard:?}");
    // The iron golem's gift, which shears take off again.
    assert_eq!(click_golem(&mut t, g, p, "shears"), (1, 0));
    golem::take_flower(t.mobs.list.get_mut(&g).unwrap());
    assert!(golem::has_flower(&t.mobs.list[&g]));
    assert_eq!(click_golem(&mut t, g, p, "shears"), (1, 1));
    assert!(!golem::has_flower(&t.mobs.list[&g]));
    t.mobs.list.get_mut(&g).unwrap().set_item(slot::MAINHAND, stack("dirt", 3));
    assert_eq!(click_golem(&mut t, g, p, ""), (0, 0));
    assert_eq!(super::interact_tests::items_on_ground(&t), [("dirt", 3), ("poppy", 1)]);
    // Lightning takes a layer off too, once for each bolt.
    t.with_mob(g, |m, cx| {
        golem::set_weather(m, 3);
        m.b.thunder_hit(m, cx, 7);
        m.b.thunder_hit(m, cx, 7);
    });
    assert_eq!(m(&t), (2, false));
}

#[test]
fn golems_rust_and_turn_into_statues_that_an_axe_wakes() {
    let mut t = sim("golem-statue");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [2.5, -60.0, 0.5]);
    survival(&mut t, p);
    let tag = "{NoAI:1b,OnGround:1b,weather_state:\"weathered\",next_weather_age:1L,CustomName:\"Rusty\",Rotation:[90f,0f],equipment:{mainhand:{id:\"minecraft:dirt\",count:3}},drop_chances:{mainhand:2.0f}}";
    let g = summon(&mut t, [0.5, -60.0, 0.5], tag);
    run(&mut t, 1);
    assert_eq!(golem::weather(&t.mobs.list[&g]), 3);
    until(&mut t, 4000, "a statue", |t| !t.mobs.list.contains_key(&g));
    let at = [0, -60, 0];
    let statue = block(&t, at);
    assert!(statue.starts_with("oxidized_copper_golem_statue[") && statue.contains("facing=west"), "{statue}");
    assert!(sounds(&mut rp).contains(&"entity.copper_golem_become_statue"));
    assert_eq!(super::interact_tests::items_on_ground(&t), [("dirt", 3)]);
    // A hand poses it, and comparators read the pose.
    let before = super::copper_golem::statue_signal(t.bs(at));
    give(&mut t, p, "dirt", 0);
    click(&mut t, p, at);
    let state = t.bs(at);
    assert_eq!(super::copper_golem::statue_signal(state), before % 4 + 1);
    assert_eq!(t.analog_signal(state, at), before % 4 + 1);
    assert!(crate::data::behavior::analog_output(state));
    // Honeycomb waxes it, a click poses it again, and the axe takes wax and rust off.
    give(&mut t, p, "honeycomb", 3);
    click(&mut t, p, at);
    assert!(block(&t, at).starts_with("waxed_oxidized_copper_golem_statue["));
    give(&mut t, p, "iron_axe", 1);
    for name in ["oxidized_", "weathered_", "exposed_", ""] {
        click(&mut t, p, at);
        assert!(block(&t, at).starts_with(&format!("{name}copper_golem_statue[")), "{} {name}", block(&t, at));
    }
    // Bare copper wakes with its name.
    click(&mut t, p, at);
    assert_eq!(block(&t, at), "air");
    let woken = of_type(&t, ty::COPPER_GOLEM);
    let m = &t.mobs.list[&woken[0]];
    assert_eq!((woken.len(), golem::weather(m), m.yaw, m.pos), (1, 0, 90.0, [0.5, -60.0, 0.5]));
    assert_eq!(m.custom_name.as_deref(), Some(&crate::nbt::Tag::String("Rusty".into())));
    assert_eq!(t.players[&p].inv.held().damage(), 5);
}

#[test]
fn a_pumpkin_on_copper_makes_a_golem_and_a_chest() {
    let mut t = sim("golem-build-copper");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, -60.0, 3.5]);
    survival(&mut t, p);
    t.set_and_update([0, -60, 0], st("waxed_exposed_copper", &[]));
    drain(&mut rx);
    give(&mut t, p, "carved_pumpkin", 2);
    t.use_item_on(p, 0, 0, -60, 0, 1, [0.5, 1.0, 0.5], false);
    let g = of_type(&t, ty::COPPER_GOLEM);
    let m = &t.mobs.list[&g[0]];
    assert_eq!((g.len(), m.pos, golem::weather(m), golem::waxed(m)), (1, [0.5, -58.95, 0.5], 1, false));
    let chest = block(&t, [0, -60, 0]);
    assert!(chest.starts_with("waxed_exposed_copper_chest[") && chest.contains("type=single"), "{chest}");
    assert_eq!((block(&t, [0, -59, 0]).as_str(), held(&t, p)), ("air", ("carved_pumpkin", 1)));
    assert!(sounds(&mut rx).contains(&"entity.copper_golem.spawn"));
    // Beside a chest that faces the same way the two join, as clean as the cleaner one.
    let facing = kind::value(t.bs([0, -60, 0]), "facing").unwrap();
    assert_eq!(facing, "north", "as the pumpkin, turned to the player: yaw 0 looks south");
    t.set_and_update([1, -60, 0], st("copper_block", &[]));
    t.use_item_on(p, 0, 1, -60, 0, 1, [0.5, 1.0, 0.5], false);
    let (a, b) = (block(&t, [0, -60, 0]), block(&t, [1, -60, 0]));
    assert!(a.starts_with("copper_chest[") && a.contains("type=left"), "{a}");
    assert!(b.starts_with("copper_chest[") && b.contains("type=right"), "{b}");
}

#[test]
fn copper_chests_keep_their_items_as_they_rust() {
    let mut t = sim("copper-chest-rust");
    let at = [0, -60, 0];
    t.put_container(at, st("copper_chest", &[]), "chest", 27, &[stack("dirt", 7)]);
    t.store_container(at, true);
    t.set_and_update(at, st("exposed_copper_chest", &[]));
    assert_eq!(t.count_of(at, "dirt"), 7, "read from the world");
    t.load_container(at);
    t.set_and_update(at, st("waxed_exposed_copper_chest", &[]));
    assert_eq!(t.count_of(at, "dirt"), 7, "open");
    t.set_and_update(at, st("chest", &[]));
    assert_eq!(t.count_of(at, "dirt"), 0, "another chest is a new one");
}

#[test]
fn an_iron_golem_gives_a_copper_golem_a_poppy() {
    use crate::game::mob::goal::Goal;
    let mut t = sim("golem-poppy");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [3.5, -50.0, 8.5]);
    let g = summon(&mut t, [2.5, -60.0, 0.5], "{NoAI:1b,OnGround:1b}");
    let iron = t.summon_nbt("iron_golem", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,OnGround:1b}")).unwrap();
    run(&mut t, 2);
    let mut offer = mob::kinds::iron_golem::OfferFlower::new();
    t.with_mob(iron, |m, cx| {
        assert!((0..200_000).any(|_| offer.can_use(m, cx)), "once in 8000 tries");
        offer.start(m, cx);
        offer.tick(m, cx);
        // Called away, it keeps the flower.
        offer.stop(m, cx);
    });
    assert!(!golem::has_flower(&t.mobs.list[&g]));
    t.with_mob(iron, |m, cx| {
        assert!((0..200_000).any(|_| offer.can_use(m, cx)));
        offer.start(m, cx);
        while offer.can_continue(m, cx) {
            offer.tick(m, cx);
        }
        offer.stop(m, cx);
    });
    assert!(golem::has_flower(&t.mobs.list[&g]));
    assert_eq!(t.mobs.list[&g].drop_chances[slot::SADDLE], 2.0);
}

#[test]
fn copper_chests_join_and_rust_together() {
    let mut t = sim("copper-chest-join");
    let (p, _rx) = join(&mut t, [0.5, -60.0, 3.5]);
    survival(&mut t, p);
    let single = |name: &str| st(name, &[("facing", "north"), ("type", "single")]);
    t.set_and_update([0, -60, 0], single("waxed_weathered_copper_chest"));
    give(&mut t, p, "exposed_copper_chest", 1);
    t.use_item_on(p, 0, 1, -61, 0, 1, [0.5, 1.0, 0.5], false);
    let both = |t: &Sim| [block(t, [0, -60, 0]), block(t, [1, -60, 0])].map(|b| b.replace("facing=north,", "").replace(",waterlogged=false", ""));
    assert_eq!(both(&t), ["exposed_copper_chest[type=left]", "exposed_copper_chest[type=right]"]);
    let older = crate::world::worldgen::feature::state::with_properties_of(st("oxidized_copper_chest", &[]), t.bs([1, -60, 0]));
    t.set_and_update([1, -60, 0], older);
    assert_eq!(both(&t), ["oxidized_copper_chest[type=left]", "oxidized_copper_chest[type=right]"]);
    t.set_and_update([1, -60, 0], st("air", &[]));
    assert_eq!(both(&t), ["oxidized_copper_chest[type=single]", "air"]);
    // A plain chest does not join a trapped one.
    t.set_and_update([1, -60, 0], single("chest"));
    give(&mut t, p, "trapped_chest", 1);
    t.use_item_on(p, 0, 2, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert!(block(&t, [2, -60, 0]).contains("type=single"));
}
