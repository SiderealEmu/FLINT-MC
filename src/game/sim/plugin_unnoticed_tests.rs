//! Players a plugin takes out of everyone's notice (`set-unnoticed-by`): mobs, blocks, what lies
//! about, sleepers, commands and other players.

use super::environment_tests::join;
use super::growing_tests::summon;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::scene::Ent;
use crate::plugin::{self as pl, Host, Onlookers};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// What a player is told, after a command of theirs.
fn answer(s: &mut Sim, id: i32, rx: &mut Rx, line: &str) -> String {
    drain(rx);
    s.handle(ToGame::Command { id, line: line.into(), signed: None });
    let said: Vec<String> = drain(rx).iter().filter_map(|e| if let Event::Message { text, .. } = &**e { Some(text.to_plain()) } else { None }).collect();
    said.join("\n")
}

fn two(name: &str) -> (TestSim, i32, Rx, i32, Rx) {
    let mut s = sim(name);
    let (a, ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, rb) = join(&mut s, [4.5, -60.0, 0.5]);
    (s, a, ra, b, rb)
}

#[test]
fn commands_do_not_find_whom_they_are_not_to_find() {
    let (mut s, a, mut ra, b, mut rb) = two("unnoticed_commands");
    let (name, uuid) = (s.players[&a].snap.name.to_string(), s.players[&a].snap.uuid);
    let (id, op) = (s.players[&b].snap.uuid, s.players[&b].snap.name.to_string());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid: id, name: op, level: 4, bypasses_limit: false });
    let names = |s: &mut Sim, by: i32| {
        let src = s.player_source(by).unwrap();
        s.suggestions(&src, "msg ").1.into_iter().map(|n| n.0).collect::<Vec<_>>()
    };
    assert!(names(&mut s, b).contains(&name));
    s.hide_player(a, None);
    // Hidden, but not from commands.
    assert!(answer(&mut s, b, &mut rb, "list").contains(&name));
    s.set_unnoticed_by(a, Onlookers::COMMANDS);
    assert_eq!(s.unnoticed_by(a), Onlookers::COMMANDS);
    assert!(!answer(&mut s, b, &mut rb, "list").contains(&name));
    assert!(!names(&mut s, b).contains(&name));
    for who in [name.clone(), uuid.to_string()] {
        let said = answer(&mut s, b, &mut rb, &format!("msg {who} hello"));
        assert!(drain(&mut ra).iter().all(|e| !matches!(&**e, Event::ChatLine(_))), "{said}");
    }
    let mut count = |s: &mut Sim, what: &str| answer(s, b, &mut rb, &format!("execute if entity {what}"));
    assert_eq!(count(&mut s, "@a"), "Test passed. Count: 1");
    assert_eq!(count(&mut s, "@e[type=player]"), "Test passed. Count: 1");
    assert_eq!(count(&mut s, &uuid.to_string()), "Test failed");
    assert_eq!(count(&mut s, &name), "Test failed");
    assert_eq!(s.console_command("execute if entity @a", false), ["Test passed. Count: 2"], "the console finds them");
    let own = s.player_source(a).unwrap();
    assert!(!s.out_of_reach(&own, a), "and they themselves do");
    // Whoever may see them finds them as well.
    s.hide_player(a, Some(crate::plugin::Viewers::WithPermission("staff.vanish".into())));
    assert_eq!(count(&mut s, "@a"), "Test passed. Count: 2");
    // Plugins stopping undoes it.
    s.plugin_screens_clear();
    assert_eq!(s.unnoticed_by(a), Onlookers::empty());
}

#[test]
fn mobs_leave_unnoticed_players_alone() {
    let mut s = sim("unnoticed_mobs");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&a).unwrap().gamemode = 0;
    s.set_unnoticed_by(a, Onlookers::MOBS);
    assert!(mobs::player_ent(&s.players[&a], 0).has(Ent::SPECTATOR));
    let zombie = summon(&mut s, "zombie", [6.5, -60.0, 0.5], "NoAI:0b");
    let mut hunts = |s: &mut TestSim, ticks: usize| {
        for _ in 0..ticks {
            s.tick += 1;
            s.tick_mobs();
            if s.mobs.list.get(&zombie).unwrap().target.is_some() {
                return true;
            }
        }
        false
    };
    assert!(!hunts(&mut s, 200));
    s.set_unnoticed_by(a, Onlookers::all() ^ Onlookers::MOBS);
    assert!(hunts(&mut s, 400));
    // One that is after them already gives up.
    s.set_unnoticed_by(a, Onlookers::MOBS);
    for _ in 0..5 {
        s.tick += 1;
        s.tick_mobs();
    }
    assert_eq!(s.mobs.list.get(&zombie).unwrap().target, None);
}

#[test]
fn plates_and_what_lies_about_do_not_notice_them() {
    let mut s = sim("unnoticed_blocks");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&a).unwrap().gamemode = 0;
    let plate = [0, -60, 0];
    s.console_command("setblock 0 -60 0 minecraft:stone_pressure_plate", false);
    s.set_unnoticed_by(a, Onlookers::BLOCKS | Onlookers::ITEMS);
    s.whole_player_tick(a);
    assert_eq!(s.bs(plate), st("stone_pressure_plate", &[("powered", "false")]));
    let stack = ItemStack::new(items::item_id("diamond").unwrap(), 3);
    s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Item { stack, pickup_delay: 0 });
    s.tick_entities();
    let has = |s: &Sim| s.players[&a].inv.slots.iter().any(|i| i.count == 3);
    assert!(!has(&s) && s.entities.len() == 1);
    // Farmland stays, however far they fall.
    s.console_command("setblock 3 -61 3 minecraft:farmland", false);
    for _ in 0..40 {
        s.player_landed_on(a, [3, -61, 3], 10.0);
    }
    assert_eq!(s.bs([3, -61, 3]), st("farmland", &[("moisture", "0")]));

    s.set_unnoticed_by(a, Onlookers::empty());
    s.whole_player_tick(a);
    s.tick_entities();
    assert_eq!(s.bs(plate), st("stone_pressure_plate", &[("powered", "true")]));
    assert!(has(&s) && s.entities.len() == 0);
    s.player_landed_on(a, [3, -61, 3], 10.0);
    assert_eq!(s.bs([3, -61, 3]), st("dirt", &[]));
}

#[test]
fn the_others_sleep_without_them() {
    let (mut s, a, _ra, _b, _rb) = two("unnoticed_sleep");
    let awake = |s: &mut TestSim| {
        s.update_sleeping_list();
        s.players.sleep[0].active
    };
    assert_eq!(awake(&mut s), 2);
    s.set_unnoticed_by(a, Onlookers::SLEEPERS);
    assert_eq!(s.players.sleep[0].active, 1, "counted again at once");
    s.set_unnoticed_by(a, Onlookers::MOBS);
    assert_eq!(s.players.sleep[0].active, 2);
}

#[test]
fn nobody_hears_what_they_do() {
    let (mut s, a, mut ra, b, mut rb) = two("unnoticed_players");
    let chest = [2, -60, 0];
    s.console_command("setblock 2 -60 0 minecraft:chest", false);
    let heard = |rx: &mut Rx| {
        let noise = |e: &Arc<Event>| {
            matches!(&**e, Event::Sound { .. } | Event::LevelSound { .. } | Event::SoundFrom { .. } | Event::BlockAction { .. } | Event::BlockBroken { .. })
        };
        drain(rx).iter().filter(|e| noise(e)).count()
    };
    let look_in = |s: &mut Sim, id: i32| s.handle(ToGame::UseItemOn { id, hand: 0, x: 2, y: -60, z: 0, face: 1, cursor: [0.5; 3], sneaking: false, seq: 0 });
    s.hide_player(a, None);
    s.set_unnoticed_by(a, Onlookers::PLAYERS);
    heard(&mut rb);
    look_in(&mut s, a);
    assert!(s.players[&a].menu.sources.len() == 1 && !s.openers.contains_key(&chest), "the lid stays shut");
    // Noticed again meanwhile: the lid that never opened does not close either.
    look_in(&mut s, b);
    assert_eq!(s.openers.get(&chest), Some(&1));
    s.set_unnoticed_by(a, Onlookers::empty());
    s.close_screen(a, true);
    assert_eq!(s.openers.get(&chest), Some(&1));
    s.close_screen(b, true);
    assert!(s.openers.is_empty());

    // A block they put down and break is there and gone for all, without a sound.
    s.set_unnoticed_by(a, Onlookers::PLAYERS);
    s.players.get_mut(&a).unwrap().inv.set(0, ItemStack::new(items::item_id("stone").unwrap(), 9));
    heard(&mut rb);
    s.handle(ToGame::UseItemOn { id: a, hand: 0, x: 1, y: -61, z: 1, face: 1, cursor: [0.5; 3], sneaking: false, seq: 0 });
    assert_eq!(s.bs([1, -60, 1]), st("stone", &[]));
    s.players.get_mut(&a).unwrap().gamemode = 1;
    heard(&mut ra);
    s.doing(a, |s| s.destroy_block(a, 1, -60, 1));
    assert_eq!(heard(&mut rb), 0);
    assert!(heard(&mut ra) > 0, "they hear themselves");
    s.set_unnoticed_by(a, Onlookers::all() ^ Onlookers::PLAYERS);
    s.console_command("setblock 1 -60 1 minecraft:stone", false);
    heard(&mut rb);
    s.doing(a, |s| s.destroy_block(a, 1, -60, 1));
    assert!(heard(&mut rb) > 0);
}

/// A signal that a plugin's own call sends to its block is told at its next turn, once.
#[test]
fn plugins_hear_of_redstone_they_cause() {
    let _content = pl::content::tests::with_test_blocks();
    let Some((mut s, _id, _rx)) = super::plugin_news_tests::heralded("unnoticed-redstone") else { return };
    s.plugins.want(pl::Ev::Redstone);
    s.console_command(&format!("setblock 5 -60 5 {}", crate::data::blocks::TEST_CRATE), false);
    let at = [5, -60, 5];
    let lever = |s: &mut TestSim, on: bool| {
        let block = if on { "minecraft:redstone_block" } else { "minecraft:air" };
        let pos = pl::BlockPos { dimension: pl::Dimension::Overworld, x: 6, y: -60, z: 5 };
        s.with_plugins(|_, h| h.set_block(pos, block)).unwrap().unwrap();
    };
    let kept =
        |s: &TestSim| -> Vec<u8> { s.plugins.news.iter().filter_map(|n| if let pl::News::Redstone { was, .. } = n { Some(*was) } else { None }).collect() };
    lever(&mut s, true);
    lever(&mut s, false);
    lever(&mut s, true);
    assert_eq!(kept(&s), [0], "one for each block");
    assert_eq!(s.plugins.redstone.heard.get(&(Dim::Overworld, at)), Some(&15));
    s.plugin_news();
    assert!(kept(&s).is_empty());
    // (The herald has no use for it and is not asked again.)
    s.plugins.want(pl::Ev::Redstone);
    lever(&mut s, false);
    assert_eq!(kept(&s), [15]);
}
