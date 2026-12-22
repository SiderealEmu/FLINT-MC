//! Mobs picking up dropped items (mob/pickup.rs, `Sim::mob_pick_up`) on the flat test
//! world. The mobs have no AI, so they stand where they are put; husks are used for the
//! zombie rules because they do not burn by day.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::mob::slot;

const STILL: &str = "{CanPickUpLoot:1b,PersistenceRequired:1b,NoAI:1b}";

fn item(name: &str) -> u16 {
    crate::data::items::item_id(name).unwrap()
}

/// Drop `count` of an item at a spot, ready to be picked up.
fn drop_at(t: &mut Sim, name: &str, count: u8, pos: [f64; 3]) -> i32 {
    t.spawn_entity(pos, [0.0; 3], Body::Item { stack: ItemStack::new(item(name), count), pickup_delay: 0 })
}

/// How many of an item lie around.
fn lying(t: &Sim, name: &str) -> u32 {
    t.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { if stack.id == item(name) { stack.count as u32 } else { 0 } } else { 0 }).sum()
}

fn held(t: &Sim, id: i32, s: usize) -> (&'static str, u8) {
    let st = &t.mobs.list[&id].equipment[s];
    if st.is_empty() { ("", 0) } else { (st.info().name, st.count) }
}

fn watcher(t: &mut Sim) -> tokio::sync::mpsc::UnboundedReceiver<Arc<Event>> {
    let (p, rx) = join(t, [0.5, -60.0, 8.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    rx
}

#[test]
fn a_mob_that_picks_up_loot_takes_better_gear() {
    let mut t = sim("pickup-gear");
    calm(&mut t);
    let mut rx = watcher(&mut t);
    let husk = t.summon_nbt("husk", [0.5, -60.0, 0.5], &nbt(STILL)).unwrap();
    t.mobs.list.get_mut(&husk).unwrap().persistent = false;
    while rx.try_recv().is_ok() {}

    // An iron sword into the empty hand: everyone sees it fly to the husk.
    let sword = drop_at(&mut t, "iron_sword", 1, [1.2, -60.0, 0.5]);
    run(&mut t, 2);
    assert_eq!(held(&t, husk, slot::MAINHAND), ("iron_sword", 1));
    assert!(!t.entities.contains_key(&sword), "the sword is gone from the ground");
    let mut seen = Vec::new();
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::TakeItem { collector, item, count, .. } => seen.push((*collector, *item, *count)),
            _ => {}
        }
    }
    assert_eq!(seen, vec![(husk, sword, 1)]);
    let m = &t.mobs.list[&husk];
    assert!(m.persistent, "a mob that took something never despawns");
    assert_eq!(m.drop_chances[slot::MAINHAND], 2.0, "and always drops it again");

    // A worse sword stays where it is, a better one is swapped in and the old one dropped.
    drop_at(&mut t, "wooden_sword", 1, [1.2, -60.0, 0.5]);
    run(&mut t, 3);
    assert_eq!(held(&t, husk, slot::MAINHAND), ("iron_sword", 1));
    assert_eq!(lying(&t, "wooden_sword"), 1);
    drop_at(&mut t, "diamond_sword", 1, [0.5, -60.0, 1.2]);
    run(&mut t, 3);
    assert_eq!(held(&t, husk, slot::MAINHAND), ("diamond_sword", 1));
    assert_eq!(lying(&t, "iron_sword"), 1, "the old sword lies on the ground");
    assert_eq!(held(&t, husk, slot::MAINHAND), ("diamond_sword", 1), "and is not taken back");

    // Armour goes where it is worn, one piece of a stack.
    let helmets = drop_at(&mut t, "iron_helmet", 3, [0.5, -60.0, -0.2]);
    run(&mut t, 3);
    assert_eq!(held(&t, husk, slot::HEAD), ("iron_helmet", 1));
    assert_eq!(lying(&t, "iron_helmet"), 2, "one of the three was taken");
    assert!(t.entities.contains_key(&helmets));
    drop_at(&mut t, "leather_helmet", 1, [-0.2, -60.0, 0.5]);
    drop_at(&mut t, "diamond_helmet", 1, [-0.2, -60.0, 0.5]);
    run(&mut t, 3);
    assert_eq!(held(&t, husk, slot::HEAD), ("diamond_helmet", 1));
    assert_eq!(lying(&t, "leather_helmet"), 1, "worse armour is left (the hand is full)");
    assert_eq!(lying(&t, "iron_helmet"), 3, "the iron helmet came off");
}

#[test]
fn what_a_mob_leaves_lying() {
    let mut t = sim("pickup-rules");
    calm(&mut t);
    let _rx = watcher(&mut t);
    let husk = t.summon_nbt("husk", [0.5, -60.0, 0.5], &nbt(STILL)).unwrap();
    // Out of reach: one block around its box, nothing above or below it.
    drop_at(&mut t, "iron_sword", 1, [2.2, -60.0, 0.5]);
    drop_at(&mut t, "iron_sword", 1, [0.5, -57.5, 0.5]);
    // Zombies never take glow ink sacs, and nothing that was dropped just now.
    drop_at(&mut t, "glow_ink_sac", 1, [1.0, -60.0, 0.5]);
    let fresh = t.spawn_entity([1.0, -60.0, 0.5], [0.0; 3], Body::Item { stack: ItemStack::new(item("stone_sword"), 1), pickup_delay: 10 });
    run(&mut t, 5);
    assert_eq!(held(&t, husk, slot::MAINHAND), ("", 0));
    assert_eq!((lying(&t, "iron_sword"), lying(&t, "glow_ink_sac"), lying(&t, "stone_sword")), (2, 1, 1));
    // Mobs that may not change the world take nothing.
    if let Some(Body::Item { pickup_delay, .. }) = t.entities.get_mut(&fresh).map(|e| &mut e.body) {
        *pickup_delay = 0;
    }
    t.rules.set("mob_griefing", 0);
    run(&mut t, 5);
    assert_eq!(held(&t, husk, slot::MAINHAND), ("", 0));
    t.rules.set("mob_griefing", 1);
    run(&mut t, 2);
    assert_eq!(held(&t, husk, slot::MAINHAND), ("stone_sword", 1));

    // A mob that does not pick up loot takes nothing; an empty hand takes anything, whole.
    let plain = t.summon_nbt("husk", [0.5, -60.0, 5.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    let keen = t.summon_nbt("husk", [5.5, -60.0, 5.5], &nbt(STILL)).unwrap();
    drop_at(&mut t, "stick", 7, [1.0, -60.0, 5.5]);
    drop_at(&mut t, "stick", 7, [6.0, -60.0, 5.5]);
    // Armour worse than what is worn goes into a free hand instead.
    let worn = t.summon_nbt("husk", [5.5, -60.0, 0.5], &nbt(STILL)).unwrap();
    t.mobs.list.get_mut(&worn).unwrap().set_item(slot::HEAD, ItemStack::new(item("diamond_helmet"), 1));
    drop_at(&mut t, "leather_helmet", 1, [6.0, -60.0, 0.5]);
    run(&mut t, 3);
    assert_eq!(held(&t, plain, slot::MAINHAND), ("", 0));
    assert_eq!(held(&t, keen, slot::MAINHAND), ("stick", 7));
    assert_eq!(lying(&t, "stick"), 7);
    assert_eq!((held(&t, worn, slot::HEAD), held(&t, worn, slot::MAINHAND)), (("diamond_helmet", 1), ("leather_helmet", 1)));
}

#[test]
fn two_mobs_never_take_the_same_item() {
    let mut t = sim("pickup-race");
    calm(&mut t);
    let _rx = watcher(&mut t);
    let a = t.summon_nbt("husk", [0.5, -60.0, 0.5], &nbt(STILL)).unwrap();
    let b = t.summon_nbt("husk", [1.5, -60.0, 0.5], &nbt(STILL)).unwrap();
    drop_at(&mut t, "iron_sword", 1, [1.0, -60.0, 0.5]);
    run(&mut t, 3);
    let got = [held(&t, a, slot::MAINHAND), held(&t, b, slot::MAINHAND)];
    assert_eq!(got.iter().filter(|g| g.0 == "iron_sword").count(), 1, "{got:?}");
    assert_eq!(lying(&t, "iron_sword"), 0);
    // A stack of armour is shared out one piece each.
    drop_at(&mut t, "golden_boots", 2, [1.0, -60.0, 0.5]);
    run(&mut t, 3);
    assert_eq!((held(&t, a, slot::FEET), held(&t, b, slot::FEET)), (("golden_boots", 1), ("golden_boots", 1)));
    assert_eq!(lying(&t, "golden_boots"), 0);
}

#[test]
fn skeletons_keep_their_bows_and_brutes_only_take_golden_axes() {
    let mut t = sim("pickup-kinds");
    calm(&mut t);
    let _rx = watcher(&mut t);
    // A roof, so the skeletons do not burn.
    for x in -1..=8 {
        for z in -1..=7 {
            t.set_block(x, -57, z, st("stone", &[]), false);
        }
    }
    let archer = t.summon_nbt("skeleton", [0.5, -60.0, 0.5], &nbt(STILL)).unwrap();
    t.mobs.list.get_mut(&archer).unwrap().set_item(slot::MAINHAND, ItemStack::new(item("bow"), 1));
    drop_at(&mut t, "diamond_sword", 1, [1.0, -60.0, 0.5]);
    let fighter = t.summon_nbt("skeleton", [0.5, -60.0, 5.5], &nbt(STILL)).unwrap();
    t.mobs.list.get_mut(&fighter).unwrap().set_item(slot::MAINHAND, ItemStack::new(item("diamond_sword"), 1));
    // Gear a mob spawned with is only sometimes dropped when it is swapped: make it sure.
    t.mobs.list.get_mut(&fighter).unwrap().drop_chances[slot::MAINHAND] = 2.0;
    drop_at(&mut t, "bow", 1, [1.0, -60.0, 5.5]);
    let wither = t.summon_nbt("wither_skeleton", [5.5, -60.0, 0.5], &nbt(STILL)).unwrap();
    drop_at(&mut t, "bow", 1, [6.0, -60.0, 0.5]);
    let brute = t.summon_nbt("piglin_brute", [5.5, -60.0, 5.5], &nbt("{CanPickUpLoot:1b,PersistenceRequired:1b,NoAI:1b,IsImmuneToZombification:1b}")).unwrap();
    drop_at(&mut t, "diamond_sword", 1, [6.0, -60.0, 5.5]);
    run(&mut t, 4);
    assert_eq!(held(&t, archer, slot::MAINHAND), ("bow", 1), "a bow is what skeletons like best");
    assert_eq!(held(&t, fighter, slot::MAINHAND), ("bow", 1), "so a sword is swapped for one");
    assert_eq!(held(&t, wither, slot::MAINHAND), ("", 0), "wither skeletons dislike bows");
    assert_eq!(held(&t, brute, slot::MAINHAND), ("", 0), "a brute cares for no sword");
    drop_at(&mut t, "golden_axe", 1, [6.0, -60.0, 5.5]);
    run(&mut t, 3);
    assert_eq!(held(&t, brute, slot::MAINHAND), ("golden_axe", 1));
    assert_eq!(lying(&t, "diamond_sword"), 3, "the three swords nobody wanted");
}
