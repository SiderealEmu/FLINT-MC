//! Statistics counted by the game itself: a click, a kill, a meal, on the flat test world
//! (grass top at y = -61).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::update::*;
use super::*;
use crate::game::stats::{self, custom, Stat};

fn give(s: &mut Sim, id: i32, item: &str, n: u8) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    let stack = if n == 0 { ItemStack::EMPTY } else { ItemStack::new(items::item_id(item).unwrap(), n) };
    p.inv.set(slot, stack);
}

fn put(s: &mut Sim, p: P, block: &str) {
    s.set_block(p[0], p[1], p[2], registry().block(block).unwrap().default, true);
}

/// A right-click as the connection sends it (so the game knows who clicked).
fn click(s: &mut Sim, id: i32, p: P) {
    s.handle(ToGame::UseItemOn { id, hand: 0, x: p[0], y: p[1], z: p[2], face: 1, cursor: [0.5, 0.4, 0.5], sneaking: false, seq: 1 });
}

fn value(s: &Sim, id: i32, which: u32) -> i32 {
    s.stat_value(id, Stat::custom(which))
}

fn stat(s: &Sim, id: i32, criterion: &str) -> i32 {
    s.stat_value(id, Stat::from_criterion(criterion).unwrap())
}

#[test]
fn clicks_on_blocks_are_counted() {
    let mut s = sim("stats-clicks");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().gamemode = 0;
    let (note, cake, pot, chest) = ([1, -60, 1], [1, -60, 0], [0, -60, 1], [-1, -60, 0]);
    put(&mut s, note, "note_block");
    put(&mut s, cake, "cake");
    put(&mut s, pot, "flower_pot");
    put(&mut s, chest, "chest");
    give(&mut s, id, "", 0);
    click(&mut s, id, note);
    click(&mut s, id, note);
    assert_eq!(value(&s, id, custom::TUNE_NOTEBLOCK), 2);
    // A full player cannot eat cake; a hungry one eats a slice a click.
    click(&mut s, id, cake);
    assert_eq!(value(&s, id, custom::EAT_CAKE_SLICE), 0);
    s.players.get_mut(&id).unwrap().food = 10;
    click(&mut s, id, cake);
    assert_eq!(value(&s, id, custom::EAT_CAKE_SLICE), 1);
    // An empty hand does nothing to an empty pot; a flower is potted.
    click(&mut s, id, pot);
    assert_eq!(value(&s, id, custom::POT_FLOWER), 0);
    give(&mut s, id, "poppy", 1);
    click(&mut s, id, pot);
    assert_eq!(value(&s, id, custom::POT_FLOWER), 1);
    give(&mut s, id, "", 0);
    click(&mut s, id, chest);
    assert_eq!(value(&s, id, custom::OPEN_CHEST), 1);
    s.handle(ToGame::CloseScreen { id });
    // A placed block is a used item.
    give(&mut s, id, "stone", 2);
    click(&mut s, id, [2, -61, 2]);
    assert_eq!(stat(&s, id, "used:stone"), 1);
}

#[test]
fn a_kill_counts_for_the_killer() {
    let mut s = sim("stats-kill");
    s.console_command("gamerule spawn_mobs false", false);
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let p = s.players.get_mut(&id).unwrap();
    (p.gamemode, p.attack_ticker) = (0, 100);
    let pig = s.summon_nbt("pig", [1.5, -60.0, 0.5], &Default::default()).unwrap();
    s.mobs.list.get_mut(&pig).unwrap().health = 0.5;
    s.attack_mob(id, pig);
    for _ in 0..3 {
        s.tick_mobs();
    }
    assert_eq!((stat(&s, id, "killed:pig"), value(&s, id, custom::MOB_KILLS), value(&s, id, custom::PLAYER_KILLS)), (1, 1, 0));
    assert_eq!(value(&s, id, custom::DAMAGE_DEALT), 5, "half a heart was left to take");
    assert_eq!(s.stat_value(id, Stat::entity(stats::KILLED, crate::data::items::entity_type("cow"))), 0);
}

#[test]
fn sleeping_resets_the_time_since_rest() {
    let mut s = sim("stats-sleep");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    for _ in 0..30 {
        s.player_stats_tick(id);
    }
    assert_eq!(value(&s, id, custom::TIME_SINCE_REST), 30);
    s.console_command("time set 13000", false);
    s.console_command("setblock 1 -60 0 red_bed[part=foot,facing=east]", false);
    s.console_command("setblock 2 -60 0 red_bed[part=head,facing=east]", false);
    click(&mut s, id, [2, -60, 0]);
    assert!(s.players[&id].sleep.bed.is_some(), "in bed");
    assert_eq!((value(&s, id, custom::TIME_SINCE_REST), value(&s, id, custom::SLEEP_IN_BED)), (0, 1));
    // Asleep, the time since the last rest stands still.
    s.player_stats_tick(id);
    assert_eq!((value(&s, id, custom::TIME_SINCE_REST), value(&s, id, custom::PLAY_TIME)), (0, 31));
}

#[test]
fn items_put_to_use_are_counted() {
    let mut s = sim("stats-used");
    s.console_command("gamerule spawn_mobs false", false);
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().gamemode = 0;
    // A spawn egg on the ground, a bucket of water poured out, the empty bucket filled again.
    give(&mut s, id, "pig_spawn_egg", 1);
    click(&mut s, id, [2, -61, 0]);
    assert_eq!(stat(&s, id, "used:pig_spawn_egg"), 1);
    give(&mut s, id, "water_bucket", 1);
    s.use_bucket(id, 0, Some(([2, -61, 2], 1)));
    assert_eq!((stat(&s, id, "used:water_bucket"), s.players[&id].inv.held().info().name), (1, "bucket"));
    s.use_bucket(id, 0, Some(([2, -60, 2], 1)));
    assert_eq!((stat(&s, id, "used:bucket"), s.players[&id].inv.held().info().name), (1, "water_bucket"));
    // An empty hand uses nothing.
    give(&mut s, id, "", 0);
    click(&mut s, id, [2, -61, 0]);
    assert_eq!(s.players[&id].stats.all().iter().filter(|(st, _)| st.ty == stats::USED).count(), 3);
}

#[test]
fn what_a_mob_absorbs_is_counted_for_the_attacker() {
    let mut s = sim("stats-absorbed");
    s.console_command("gamerule spawn_mobs false", false);
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let p = s.players.get_mut(&id).unwrap();
    (p.gamemode, p.attack_ticker) = (0, 100);
    let pig = s.summon_nbt("pig", [1.5, -60.0, 0.5], &Default::default()).unwrap();
    s.mobs.list.get_mut(&pig).unwrap().absorption = 4.0;
    s.console_command("scoreboard objectives add dealt minecraft.custom:minecraft.damage_dealt", false);
    let dealt = |s: &mut Sim| s.console_command("scoreboard players get @p dealt", false).concat();
    assert!(dealt(&mut s).contains("none is set"));
    s.attack_mob(id, pig);
    // A punch is one point: the absorption took it all, the pig lost no health.
    assert_eq!((value(&s, id, custom::DAMAGE_DEALT_ABSORBED), value(&s, id, custom::DAMAGE_DEALT)), (10, 0));
    assert_eq!(s.mobs.list[&pig].health, 10.0);
    // It is written down all the same.
    assert!(dealt(&mut s).contains("has 0 "), "{}", dealt(&mut s));
}

#[test]
fn what_crafting_leaves_over_is_not_thrown() {
    let mut s = sim("stats-leftover");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let p = s.players.get_mut(&id).unwrap();
    p.gamemode = 0;
    for i in (0..inventory::MAIN_END).chain([inventory::OFFHAND]) {
        p.inv.set(i, ItemStack::new(items::item_id("dirt").unwrap(), 64));
    }
    p.inv.set_cursor(ItemStack::new(items::item_id("honey_bottle").unwrap(), 16));
    let click = |s: &mut Sim, slot: i16| s.handle(ToGame::Click { id, window: 0, state_id: 0, slot, button: 0, mode: inventory::mode::PICKUP });
    click(&mut s, 1);
    click(&mut s, 0);
    assert_eq!(s.players[&id].inv.cursor.info().name, "sugar");
    let bottle = |s: &Sim| s.entities.values().find_map(|e| match &e.body {
        Body::Item { stack, .. } if stack.info().name == "glass_bottle" => Some(e.more.as_ref().is_some_and(|m| m.thrower.is_some())),
        _ => None,
    });
    assert_eq!(bottle(&s), Some(false), "the empty bottle has no room and falls out");
    assert_eq!(value(&s, id, custom::DROP), 0);
    // Thrown out by the player, that is another matter.
    click(&mut s, -999);
    assert_eq!(value(&s, id, custom::DROP), 1);
}
