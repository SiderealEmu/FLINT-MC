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

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A flat world with one player and the herald (None: the example plugins are not built).
fn heralded(name: &str) -> Option<(TestSim, i32, Rx)> {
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

/// What the herald has said since the last time, after a turn of the plugins.
fn told(s: &mut Sim, rx: &mut Rx) -> Vec<String> {
    s.plugin_tick();
    let said =
        |e: Arc<Event>| if let Event::Message { text, .. } = &*e { plugins::strip_codes(&text.to_plain()).strip_prefix("* ").map(String::from) } else { None };
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(said).collect()
}

fn console(s: &mut Sim, line: &str) {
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
    assert_eq!(told(&mut s, &mut rx), ["p1000 lies down at 0 -60 3, but that is forbidden"]);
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

#[test]
fn plugins_hear_of_blows() {
    let Some((mut s, id, mut rx)) = heralded("news-swing") else {
        return;
    };
    let pig = s.summon("pig", [0.5, -60.0, 2.0]).unwrap();
    s.players.get_mut(&id).unwrap().attack_ticker = 100;
    // A Java client says that its arm swung after each blow.
    s.handle(ToGame::Attack { id, target: pig });
    s.handle(ToGame::Swing { id, reset: true });
    assert_eq!(
        told(&mut s, &mut rx),
        ["p1000 strikes at a pig (100% ready)"]
    );
    s.tick += 2;
    s.players.get_mut(&id).unwrap().attack_ticker = 2;
    s.handle(ToGame::Swing { id, reset: true });
    assert_eq!(
        told(&mut s, &mut rx),
        ["p1000 strikes at nobody (50% ready)"]
    );
    // Digging is no blow, and neither is an arm that only moves.
    s.handle(ToGame::Dig {
        id,
        action: Dig::Start,
        x: 0,
        y: -61,
        z: 1,
        face: 1,
        seq: 0,
    });
    s.handle(ToGame::Swing { id, reset: true });
    s.handle(ToGame::SwingFor {
        id,
        source: "interact",
    });
    assert!(told(&mut s, &mut rx).is_empty());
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
    assert_eq!(
        told(&mut s, &mut rx),
        ["p1000 looks into the chest[facing=north,type=single,waterlogged=false] at -1 -60 2 (minecraft:generic_9x3)", "p1000 closes it (minecraft:crafting)"]
    );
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
