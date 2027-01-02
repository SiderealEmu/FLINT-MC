//! The events of `plugin_news.rs` as a plugin gets them: the example plugin `herald` tells
//! whoever listens of each, and stops what is forbidden.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::inventory::mode;
use crate::game::mob::Action;
use crate::game::mob::view::Region;
use crate::plugin as pl;

pub(super) type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A flat world with one player and the herald (None: the example plugins are not built).
pub(super) fn heralded(name: &str) -> Option<(TestSim, i32, Rx)> {
    let mut s = sim(name);
    calm(&mut s);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let rt = pl::runtime_tests::load(name, &["herald"])?;
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    s.console_command("herald listen p1000", false);
    while rx.try_recv().is_ok() {}
    // What it had not heard of yet it is not told: the level it joined with is known.
    s.players.get_mut(&id).unwrap().xp_dirty = true;
    s.flush();
    Some((s, id, rx))
}

/// What the herald has said since the last time, after a turn of the plugins (but what a test typed
/// itself).
pub(super) fn told(s: &mut Sim, rx: &mut Rx) -> Vec<String> {
    heard(s, rx).into_iter().filter(|l| !l.starts_with("the console runs /")).collect()
}

/// All of it.
pub(super) fn heard(s: &mut Sim, rx: &mut Rx) -> Vec<String> {
    s.plugin_tick();
    let said =
        |e: Arc<Event>| if let Event::Message { text, .. } = &*e { plugins::strip_codes(&text.to_plain()).strip_prefix("* ").map(String::from) } else { None };
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(said).collect()
}

pub(super) fn console(s: &mut Sim, line: &str) {
    s.console_command(line, false);
}

fn put(s: &mut Sim, id: i32, slot: usize, item: &str, n: u8) {
    let stack = ItemStack::new(items::item_id(item).unwrap(), n);
    s.players.get_mut(&id).unwrap().inv.set(slot, stack);
}

fn click(s: &mut Sim, id: i32, slot: i16, mode: u8) {
    let (window, state_id) = (s.players[&id].menu.window, s.players[&id].inv.state_id);
    s.handle(ToGame::Click { id, window, state_id, slot, button: 0, mode });
}

fn use_block(s: &mut Sim, id: i32, [x, y, z]: [i32; 3]) {
    s.use_item_on(id, 0, x, y, z, 1, [0.5, 0.5, 0.5], false);
}

#[test]
fn plugins_hear_of_sleep_and_may_keep_players_up() {
    let Some((mut s, id, mut rx)) = heralded("news-sleep") else { return };
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    for (z, part) in [(2, "foot"), (3, "head")] {
        s.set_block(0, -60, z, st("red_bed", &[("facing", "south"), ("part", part)]), false);
    }
    console(&mut s, "herald forbid sleeping");
    told(&mut s, &mut rx);
    use_block(&mut s, id, [0, -60, 2]);
    assert_eq!(told(&mut s, &mut rx), ["p1000 is at home at 0 -60 3", "p1000 lies down at 0 -60 3, but that is forbidden"]);
    assert!(s.players[&id].sleep.bed.is_none());
    console(&mut s, "herald allow sleeping");
    use_block(&mut s, id, [0, -60, 2]);
    assert_eq!(told(&mut s, &mut rx), ["p1000 lies down at 0 -60 3"]);
    assert!(s.players[&id].sleep.bed.is_some());
    s.leave_bed(id);
    assert_eq!(told(&mut s, &mut rx), ["p1000 gets up from 0 -60 3"]);
}

#[test]
fn plugins_may_keep_players_where_they_are() {
    let Some((mut s, id, mut rx)) = heralded("news-teleport") else { return };
    let x = |s: &Sim| s.players[&id].snap.pos.x;
    console(&mut s, "tp p1000 20 -60 0");
    assert_eq!(told(&mut s, &mut rx), ["a command takes p1000 to 20 -60 0"]);
    assert_eq!(x(&s), 20.5);
    console(&mut s, "herald forbid teleporting");
    console(&mut s, "tp p1000 8 -60 0");
    assert_eq!(told(&mut s, &mut rx), ["a command takes p1000 to 8 -60 0, but that is forbidden"]);
    assert_eq!(x(&s), 20.5);
    // A mob is no player: nobody is asked.
    let pig = s.summon("pig", [3.5, -60.0, 0.5]).unwrap();
    console(&mut s, "tp @e[type=pig] 6 -60 0");
    assert_eq!((told(&mut s, &mut rx).len(), s.mobs.list[&pig].pos[0]), (0, 6.5));
}

/// A blow is told of with whom it struck and how far the weapon had recharged before it.
#[test]
fn plugins_hear_of_blows() {
    let Some((mut s, id, mut rx)) = heralded("news-blow") else { return };
    let ready = |s: &mut Sim, ticks| s.players.get_mut(&id).unwrap().attack_ticker = ticks;
    let mut blows = |s: &mut Sim| told(s, &mut rx).into_iter().filter(|t| t.contains("strikes")).collect::<Vec<_>>();
    let pig = s.summon("pig", [0.5, -60.0, 2.0]).unwrap();
    ready(&mut s, 100);
    // A Java client says that its arm swung after each blow.
    s.handle(ToGame::Attack { id, target: pig });
    s.handle(ToGame::Swing { id, reset: true });
    assert_eq!(blows(&mut s), ["p1000 strikes at a pig (100% ready)"]);
    // A client may say that it hit what is far away: that is no blow.
    let far = s.summon("pig", [0.5, -60.0, 12.0]).unwrap();
    s.tick += 2;
    for target in [far, 4_000_000] {
        s.handle(ToGame::Attack { id, target });
        s.handle(ToGame::Swing { id, reset: true });
    }
    assert!(blows(&mut s).is_empty());
    console(&mut s, "kill @e[type=pig]");
    s.tick += 2;
    s.mobs.list.clear();
    ready(&mut s, 2);
    s.handle(ToGame::Swing { id, reset: true });
    assert_eq!(blows(&mut s), ["p1000 strikes at nobody (50% ready)"]);
    // Digging is no blow, and neither is an arm that only moves.
    s.tick += 2;
    s.handle(ToGame::Dig { id, action: Dig::Start, x: 0, y: -61, z: 1, face: 1, seq: 0 });
    s.handle(ToGame::Swing { id, reset: true });
    s.handle(ToGame::SwingFor { id, source: "interact" });
    assert!(blows(&mut s).is_empty());
}

#[test]
fn plugins_hear_of_slots_levels_and_advancements() {
    let Some((mut s, id, mut rx)) = heralded("news-slots") else { return };
    s.handle(ToGame::SelectSlot { id, slot: 4 });
    s.handle(ToGame::SelectSlot { id, slot: 4 });
    assert_eq!(told(&mut s, &mut rx), ["p1000 turns from slot 0 to 4"], "once: it is the same slot the second time");
    // Several levels in a tick are one change.
    for _ in 0..3 {
        s.players.get_mut(&id).unwrap().give_levels(2);
    }
    s.flush();
    assert_eq!(told(&mut s, &mut rx), ["p1000 goes from level 0 to 6"]);
    s.players.get_mut(&id).unwrap().give_xp(1);
    s.flush();
    assert_eq!(told(&mut s, &mut rx).len(), 0, "points alone are no level");
    s.adv_join(id);
    console(&mut s, "advancement grant p1000 only minecraft:story/mine_stone");
    let said = told(&mut s, &mut rx);
    assert!(said.iter().any(|l| l.starts_with("p1000 has done ") && l.ends_with("(minecraft:story/mine_stone)")), "{said:?}");
}

#[test]
fn plugins_may_keep_players_fed() {
    let Some((mut s, id, mut rx)) = heralded("news-hunger") else { return };
    let starve = |s: &mut Sim| {
        let p = s.players.get_mut(&id).unwrap();
        (p.saturation, p.exhaustion) = (0.0, 4.5);
        s.tick_player(id);
        s.players[&id].food
    };
    assert_eq!(starve(&mut s), 19);
    assert_eq!(told(&mut s, &mut rx), ["p1000 gets hungrier (19 left)"]);
    console(&mut s, "herald forbid hunger");
    assert_eq!(starve(&mut s), 19);
    assert_eq!(told(&mut s, &mut rx), ["p1000 gets hungrier (18 left), but that is forbidden"]);
    s.tick_player(id);
    assert_eq!(told(&mut s, &mut rx).len(), 0, "that exhaustion is spent");
}

#[test]
fn plugins_hear_what_is_crafted_and_who_looks_into_what() {
    let Some((mut s, id, mut rx)) = heralded("news-containers") else { return };
    s.set_block(1, -60, 2, st("crafting_table", &[]), false);
    s.set_block(-1, -60, 2, st("chest", &[("facing", "north")]), false);
    use_block(&mut s, id, [1, -60, 2]);
    assert_eq!(told(&mut s, &mut rx), ["p1000 looks into the crafting table at 1 -60 2 (minecraft:crafting)"]);
    // Two planks above each other make four sticks; both pairs at once with a shift-click.
    put(&mut s, id, 0, "oak_planks", 4);
    click(&mut s, id, 37, mode::PICKUP);
    click(&mut s, id, -999, mode::PICKUP);
    put(&mut s, id, 0, "oak_planks", 2);
    put(&mut s, id, 1, "oak_planks", 2);
    click(&mut s, id, 37, mode::PICKUP);
    click(&mut s, id, 1, mode::PICKUP);
    click(&mut s, id, 38, mode::PICKUP);
    click(&mut s, id, 4, mode::PICKUP);
    click(&mut s, id, 0, mode::QUICK_MOVE);
    assert_eq!(told(&mut s, &mut rx), ["p1000 makes 4 stick (minecraft:stick)"; 2]);
    // Another screen takes this one's place.
    use_block(&mut s, id, [-1, -60, 2]);
    assert_eq!(told(&mut s, &mut rx), ["p1000 looks into the chest at -1 -60 2 (minecraft:generic_9x3)", "p1000 closes it (minecraft:crafting)"]);
    s.close_screen(id, true);
    assert_eq!(told(&mut s, &mut rx), ["p1000 closes it (minecraft:generic_9x3)"]);
    console(&mut s, "herald forbid containers");
    use_block(&mut s, id, [-1, -60, 2]);
    assert_eq!(s.players[&id].menu.kind, MenuKind::Inventory);
    let said = told(&mut s, &mut rx);
    assert!(said.len() == 1 && said[0].ends_with("but that is forbidden"), "{said:?}");
}

#[test]
fn plugins_hear_of_trades() {
    let Some((mut s, id, mut rx)) = heralded("news-trade") else { return };
    let data = "{PersistenceRequired:1b,CustomName:\"Otto\",VillagerData:{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"},Xp:1,\
        Offers:{Recipes:[{buy:{id:\"minecraft:wheat\",count:20},sell:{id:\"minecraft:emerald\",count:1},maxUses:16,xp:2,priceMultiplier:0.05f}]}}";
    let otto = s.summon_nbt("villager", [0.5, -60.0, 2.5], &nbt(data)).unwrap();
    put(&mut s, id, 0, "wheat", 20);
    console(&mut s, "herald forbid containers");
    s.interact_mob_at(id, otto, 0, [0.0; 3]);
    assert_eq!(told(&mut s, &mut rx), ["p1000 looks into Otto (minecraft:merchant), but that is forbidden"]);
    assert_eq!(s.players[&id].menu.kind, MenuKind::Inventory);
    assert_eq!(crate::game::mob::kinds::villager::trading(&s.mobs.list[&otto]), None, "he is free for others");
    console(&mut s, "herald allow containers");
    s.interact_mob_at(id, otto, 0, [0.0; 3]);
    click(&mut s, id, 30, mode::PICKUP);
    click(&mut s, id, 0, mode::PICKUP);
    click(&mut s, id, 2, mode::PICKUP);
    s.close_screen(id, true);
    assert_eq!(told(&mut s, &mut rx), ["p1000 looks into Otto (minecraft:merchant)", "p1000 buys 1 emerald from Otto", "p1000 closes it (minecraft:merchant)"]);
}

#[test]
fn plugins_hear_of_riders_and_may_keep_them_off() {
    let Some((mut s, id, mut rx)) = heralded("news-riding") else { return };
    let boat = s.summon("oak_boat", [2.5, -60.0, 0.5]).unwrap();
    assert!(s.start_riding(id, boat, false));
    s.stop_riding(id);
    assert_eq!(told(&mut s, &mut rx), ["p1000 gets on an oak boat", "p1000 gets off an oak boat"]);
    console(&mut s, "herald forbid riding");
    assert!(!s.start_riding(id, boat, false));
    assert!(s.players[&id].vehicle.is_none() && s.riders(boat).is_empty());
    assert_eq!(told(&mut s, &mut rx), ["p1000 gets on an oak boat, but that is forbidden"]);
}

#[test]
fn plugins_hear_of_the_tamed_and_the_young() {
    let Some((mut s, id, mut rx)) = heralded("news-animals") else { return };
    let env = s.mob_env();
    let act = |s: &mut Sim, a: Action| {
        let world = s.world.clone();
        s.run_mob_actions(&env, &Region::new(&world), vec![a]);
    };
    let wolf = s.summon("wolf", [3.5, -60.0, 0.5]).unwrap();
    act(&mut s, Action::Tamed { id: wolf, player: id });
    assert_eq!(told(&mut s, &mut rx), ["a wolf is a friend of p1000 now"]);
    let cows = [0, 1].map(|i| s.summon("cow", [5.5 + i as f64, -60.0, 0.5]).unwrap());
    let uuid = s.players[&id].snap.uuid;
    for c in cows {
        let m = s.mobs.list.get_mut(&c).unwrap();
        (m.in_love, m.love_cause) = (600, Some(uuid));
    }
    act(&mut s, Action::Breed { id: cows[0], partner: cows[1] });
    assert_eq!(told(&mut s, &mut rx), ["a cow and a cow have a young one, thanks to p1000"]);
}

#[test]
fn plugins_may_call_mobs_off() {
    let Some((mut s, id, mut rx)) = heralded("news-targets") else { return };
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    let zombie = s.summon_nbt("zombie", [6.5, -60.0, 0.5], &nbt("{IsBaby:0b,PersistenceRequired:1b}")).unwrap();
    // Ticks until the herald has something to say (mobs look for people at random times), and
    // whether the zombie was after the player at the end of any of them.
    let mut asked = |s: &mut Sim| {
        let mut hunted = false;
        for tick in 1..1000 {
            run(s, 1);
            s.plugin_targets();
            hunted |= s.mobs.list[&zombie].target == Some(id);
            let said = told(s, &mut rx);
            if !said.is_empty() {
                return (said, tick, hunted);
            }
        }
        panic!("nobody was asked");
    };
    let (said, _, hunted) = asked(&mut s);
    assert_eq!((said, hunted), (vec!["a zombie goes after p1000".to_string()], true));
    // Once, not every tick: it is after them for two seconds more, and next to them then.
    for _ in 0..40 {
        run(&mut s, 1);
        s.plugin_targets();
    }
    // With nothing new to ask, no mob counts as changed: the kept picture stays good.
    let before = s.mobs.list.touched.mark();
    s.plugin_targets();
    assert_eq!(s.mobs.list.touched.since(before), Some(&[][..]));
    let health = s.players[&id].health;
    console(&mut s, "herald forbid hunting");
    // It goes on after whom it was after already; when it looks for someone again it is told.
    s.mobs.list.get_mut(&zombie).unwrap().hunt = None;
    let off = || vec!["a zombie goes after p1000, but that is forbidden".to_string()];
    let (said, _, hunted) = asked(&mut s);
    assert_eq!((said, hunted), (off(), false));
    let (said, ticks, hunted) = asked(&mut s);
    assert_eq!((said, hunted), (off(), false));
    assert!(ticks >= 100, "asked again after {ticks} ticks, not five seconds");
    // Next to them by now, it has no time for a blow before anybody is asked.
    for _ in 0..5 {
        s.mobs.list.get_mut(&zombie).unwrap().hunt = None;
        let (said, _, hunted) = asked(&mut s);
        assert_eq!((said, hunted), (off(), false));
    }
    assert_eq!(s.players[&id].health, health);
}

#[test]
fn plugins_may_keep_the_sky_as_it_is() {
    let Some((mut s, _, mut rx)) = heralded("news-weather") else { return };
    s.rules.set("advance_weather", 1);
    console(&mut s, "weather rain");
    assert_eq!(told(&mut s, &mut rx), ["rain is coming"]);
    console(&mut s, "weather clear 40");
    assert_eq!(told(&mut s, &mut rx), ["the sky clears"]);
    console(&mut s, "herald forbid weather");
    console(&mut s, "weather thunder");
    assert_eq!(told(&mut s, &mut rx), ["a storm is coming, but that is forbidden"]);
    assert!(!s.time.weather.raining && !s.time.weather.thundering);
    // Rain that comes by itself is asked about when it is due, not every tick after that.
    let w = &mut s.time.weather;
    (w.clear_time, w.rain_time, w.thunder_time) = (0, 3, 5000);
    for _ in 0..20 {
        s.tick_time();
        s.tick += 1;
    }
    assert_eq!(told(&mut s, &mut rx), ["rain is coming, but that is forbidden"]);
    assert!(!s.time.weather.raining && s.time.weather.rain_time > 100);
}

/// Whoever is about to press a plate is told of once: the plate asks again after a second when it
/// was kept up, and does not ask while it is down.
#[test]
fn plugins_hear_who_steps_on_plates_and_may_keep_them_up() {
    let Some((mut s, id, mut rx)) = heralded("news-plate") else { return };
    let at = [2, -60, 2];
    s.set_block(2, -60, 2, st("stone_pressure_plate", &[]), false);
    s.set_block(5, -60, 2, st("oak_pressure_plate", &[]), false);
    let powered = |s: &Sim, at: [i32; 3]| registry().prop(s.bs(at), "powered") == Some("true");
    let stand = |s: &mut Sim, x: f64, ticks: u32| {
        for _ in 0..ticks {
            s.enter_player(id);
            let from = s.players[&id].snap.pos;
            s.moved(id, Pos { x, y: -60.0, z: 2.5, ..from });
            s.player_environment(id);
            s.run(1);
        }
    };
    console(&mut s, "herald forbid pressing");
    told(&mut s, &mut rx);
    stand(&mut s, 2.5, 15);
    let line = "p1000 steps on the stone pressure plate at 2 -60 2";
    assert_eq!((told(&mut s, &mut rx), powered(&s, at)), (vec![format!("{line}, but that is forbidden")], false));
    stand(&mut s, 2.5, 20);
    assert_eq!((told(&mut s, &mut rx).len(), powered(&s, at)), (1, false));
    console(&mut s, "herald allow pressing");
    stand(&mut s, 2.5, 25);
    assert_eq!((told(&mut s, &mut rx), powered(&s, at)), (vec![line.to_string()], true));
    // An item presses one of wood. One of stone is not asked about it.
    stand(&mut s, 0.5, 40);
    assert!(!powered(&s, at));
    for x in [2.5, 5.5] {
        console(&mut s, &format!("summon item {x} -60.0 2.5 {{Item:{{id:\"minecraft:stone\"}}}}"));
    }
    told(&mut s, &mut rx);
    for _ in 0..3 {
        s.tick += 1;
        s.tick_entities();
    }
    assert_eq!((told(&mut s, &mut rx), powered(&s, [5, -60, 2])), (vec!["an item steps on the oak pressure plate at 5 -60 2".to_string()], true));
}

/// A click with nothing in reach is told of, with what is in the hand. One that hits a block or
/// a mob is not, nor the swings of a Java client while it digs.
#[test]
fn plugins_hear_of_swings_at_nothing() {
    let Some((mut s, id, mut rx)) = heralded("news-swing") else { return };
    let look = |s: &mut Sim, yaw: f32, pitch: f32| {
        let p = s.players.get_mut(&id).unwrap();
        (p.snap.pos.yaw, p.snap.pos.pitch) = (yaw, pitch);
    };
    let mut swing = |s: &mut Sim| {
        s.tick += 2;
        s.handle(ToGame::Swing { id, reset: true });
        s.tick += 1;
        told(s, &mut rx).into_iter().filter(|t| t.contains("swings")).collect::<Vec<_>>()
    };
    let miss = |what: &str| vec![format!("p1000 swings {what} at nothing")];
    look(&mut s, 0.0, 0.0);
    assert_eq!(swing(&mut s), miss("an empty hand"));
    put(&mut s, id, 0, "stick", 1);
    assert_eq!(swing(&mut s), miss("a stick"));
    // The ground is in reach, and so is a cow, but only up to three blocks away.
    look(&mut s, 0.0, 60.0);
    assert!(swing(&mut s).is_empty());
    look(&mut s, 0.0, 10.0);
    let cow = s.summon("cow", [0.5, -60.0, 2.5]).unwrap();
    assert!(swing(&mut s).is_empty());
    s.mobs.list.get_mut(&cow).unwrap().pos = [0.5, -60.0, 5.0];
    look(&mut s, 0.0, 0.0);
    assert_eq!(swing(&mut s), miss("a stick"));
    // The swing after a hit belongs to it, even if the block is gone by then.
    let (x, y, z) = (0, -59, 2);
    s.set_block(x, y, z, st("short_grass", &[]), false);
    s.tick += 2;
    for action in [Dig::Start, Dig::Finish] {
        s.handle(ToGame::Dig { id, action, x, y, z, face: 2, seq: 0 });
    }
    s.handle(ToGame::Swing { id, reset: true });
    assert!(registry().info(s.bs([x, y, z])).has(flag::AIR));
    // Two clicks in one tick are told of once, and the dead and spectators swing at nobody.
    s.tick += 2;
    s.handle(ToGame::Swing { id, reset: true });
    assert_eq!(swing(&mut s).len(), 2);
    s.tick += 2;
    s.handle(ToGame::Swing { id, reset: true });
    s.handle(ToGame::Swing { id, reset: true });
    assert_eq!(swing(&mut s).len(), 2);
    // Who digs at a block that only they are shown swings at that, for as long as it takes: in
    // creative mode it is gone at once, and the client says nothing more of it.
    let gold = pl::ShownBlock { pos: pl::BlockPos { dimension: pl::Dimension::Overworld, x, y, z }, block: Some("gold_block".into()) };
    s.plug_show_blocks(id, &[gold], false).unwrap();
    for (mode, goes_on) in [(1, false), (0, true)] {
        s.players.get_mut(&id).unwrap().gamemode = mode;
        s.tick += 2;
        s.handle(ToGame::Dig { id, action: Dig::Start, x, y, z, face: 2, seq: 0 });
        s.handle(ToGame::Swing { id, reset: true });
        assert_eq!(swing(&mut s).is_empty(), goes_on, "in game mode {mode}");
        s.handle(ToGame::Dig { id, action: Dig::Abort, x, y, z, face: 2, seq: 0 });
        assert_eq!(swing(&mut s).len(), 1, "in game mode {mode}");
    }
    s.players.get_mut(&id).unwrap().gamemode = 3;
    assert!(swing(&mut s).is_empty());
}

/// Furnaces, campfires, brewing stands and crafters tell what they made, and of what.
#[test]
fn plugins_hear_what_machines_make() {
    let Some((mut s, _, mut rx)) = heralded("news-make") else { return };
    let item = |slot: u8, id: &str, n: u8| format!("{{Slot:{slot}b,id:\"minecraft:{id}\",count:{n}}}");
    let water =
        |slot: u8| format!("{{Slot:{slot}b,id:\"minecraft:potion\",count:1,components:{{\"minecraft:potion_contents\":{{potion:\"minecraft:water\"}}}}}}");
    let mut works = |s: &mut Sim, block: &str, data: String| {
        console(s, "setblock 3 -60 0 air");
        console(s, &format!("setblock 3 -60 0 {block}{data}"));
        told(s, &mut rx);
        s.refresh_tickers();
        for _ in 0..3 {
            s.tick += 1;
            s.tick_machines();
        }
        told(s, &mut rx)
    };
    let fire = "cooking_time_spent:198,cooking_total_time:200,lit_time_remaining:100,lit_total_time:1600";
    let said = works(&mut s, "furnace[lit=true]", format!("{{Items:[{},{}],{fire}}}", item(0, "raw_iron", 2), item(1, "coal", 1)));
    assert_eq!(said, ["the furnace at 3 -60 0 makes 1 iron ingot of 1 raw iron"]);
    let said = works(
        &mut s,
        "campfire[lit=true]",
        format!("{{Items:[{},{}],CookingTimes:[I;599,599,0,0],CookingTotalTimes:[I;600,600,0,0]}}", item(0, "beef", 1), item(1, "potato", 1)),
    );
    assert_eq!(said, ["the campfire at 3 -60 0 makes 1 cooked beef of 1 beef", "the campfire at 3 -60 0 makes 1 baked potato of 1 potato"]);
    let said = works(&mut s, "brewing_stand", format!("{{Items:[{},{},{}],BrewTime:2s,Fuel:3b}}", water(0), water(2), item(3, "nether_wart", 5)));
    assert_eq!(said, ["the brewing stand at 3 -60 0 makes 1 potion and 1 potion of 1 nether wart and 1 potion and 1 potion"]);
    // A crafter's cake leaves the buckets of its milk.
    let cake = ["milk_bucket", "milk_bucket", "milk_bucket", "sugar", "egg", "sugar", "wheat", "wheat", "wheat"];
    let cake: Vec<String> = cake.iter().enumerate().map(|(i, id)| item(i as u8, id, 1)).collect();
    works(&mut s, "crafter", format!("{{Items:[{}]}}", cake.join(",")));
    console(&mut s, "setblock 3 -60 1 redstone_block");
    s.run(5);
    let said = told(&mut s, &mut rx);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("the crafter at 3 -60 0 makes 1 cake and 1 bucket and 1 bucket and 1 bucket of 1 milk bucket and"), "{said:?}");
}

/// A Bedrock player's emote is told to plugins, and to the others unless one forbids it.
#[test]
fn plugins_hear_of_emotes() {
    let Some((mut s, id, mut rx)) = heralded("news-emote") else { return };
    let (_, mut other) = join(&mut s, [2.5, -60.0, 0.5]);
    let emote = crate::game::Emote { id: "4c8ae710-df2e-47cd-814d-cc7bf21a3d67".into(), ticks: 60, quiet: false };
    let mut does = |s: &mut Sim| {
        while other.try_recv().is_ok() {}
        s.handle(ToGame::Emote { id, emote: emote.clone() });
        let seen = std::iter::from_fn(|| other.try_recv().ok()).filter(|e| matches!(&**e, Event::Emote { id: who, emote: e } if *who == id && *e == emote)).count();
        (told(s, &mut rx), seen)
    };
    assert_eq!(does(&mut s), (vec!["p1000 does an emote".to_string()], 1));
    console(&mut s, "herald forbid emotes");
    let (said, seen) = does(&mut s);
    assert_eq!((said.last().map(String::as_str), seen), (Some("p1000 does an emote, but that is forbidden"), 0));
    console(&mut s, "herald allow emotes");
    s.players.get_mut(&id).unwrap().dead = true;
    assert_eq!(does(&mut s).1, 0, "the dead do not dance");
}

/// What a plugin asks and does at once: the item on the pointer, a push for who glides, how ready a weapon is.
#[test]
fn plugins_have_the_pointer_and_push_gliders() {
    use crate::plugin::Host;
    let mut s = sim("news-pointer");
    calm(&mut s);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.flush();
    while rx.try_recv().is_ok() {}
    let item = |id: &str, count| pl::ItemStack { id: format!("minecraft:{id}"), count, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None };
    assert!(s.cursor_item(id).is_none());
    s.set_cursor_item(id, Some(&item("diamond", 3))).unwrap();
    assert_eq!(s.cursor_item(id).map(|i| (i.id, i.count)), Some(("minecraft:diamond".into(), 3)));
    s.flush();
    let shown = std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::Inventory { cursor: Some(c), .. } if c.count == 3)).count();
    assert_eq!(shown, 1, "their client is told");
    s.set_cursor_item(id, None).unwrap();
    assert!(s.cursor_item(id).is_none() && s.set_cursor_item(id, Some(&item("no_such_thing", 1))).is_err() && s.set_cursor_item(-5, None).is_err());

    assert!(s.boost_glide(id, None).unwrap_err().contains("does not glide"));
    s.players.get_mut(&id).unwrap().fall_flying = true;
    assert!(s.boost_glide(id, Some(&item("stick", 1))).unwrap_err().contains("no firework rocket"));
    let rocket = s.boost_glide(id, None).unwrap();
    assert_eq!(crate::game::mob::projectile::proj(&s.mobs.list[&rocket]).unwrap().attached, Some(id));

    s.players.get_mut(&id).unwrap().attack_ticker = 0;
    assert!(s.attack_strength(id) < 0.3);
    s.players.get_mut(&id).unwrap().attack_ticker = 100;
    assert_eq!((s.attack_strength(id), s.attack_strength(-5)), (1.0, 0.0));
}
