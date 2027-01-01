//! The events of API 0.118 as plugins get them: skipped nights, respawn places, picked items, what
//! mobs pick up, loot of chests, who was sent away and why (the example `herald` tells of each and
//! stops what is forbidden), and room on a full server for some (the example `staff`).

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::plugin_news_tests::{console, heralded, told};
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::mob::slot;
use crate::plugin as pl;

const HEAD: [i32; 3] = [0, -60, 3];

fn bed(s: &mut Sim) {
    for (z, part) in [(2, "foot"), (3, "head")] {
        s.set_block(0, -60, z, st("red_bed", &[("facing", "south"), ("part", part)]), false);
    }
}

fn use_block(s: &mut Sim, id: i32, [x, y, z]: [i32; 3]) {
    s.use_item_on(id, 0, x, y, z, 1, [0.5, 0.5, 0.5], false);
}

/// Level ticks as far as sleeping goes, with the clock the plugins' patience is counted by.
fn sleep(s: &mut Sim, id: i32, n: u32) {
    for _ in 0..n {
        s.enter(Dim::Overworld);
        s.sleep_level_tick();
        s.sleep_tick(id);
        let now = s.worlds.overworld.game_time();
        s.worlds.overworld.set_game_time(now + 1);
    }
}

#[test]
fn a_plugin_may_have_a_night_go_on() {
    let Some((mut s, id, mut rx)) = heralded("news-night") else { return };
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    bed(&mut s);
    use_block(&mut s, id, HEAD);
    console(&mut s, "herald forbid mornings");
    told(&mut s, &mut rx);
    // Asked once they have slept long enough, and again after five seconds.
    sleep(&mut s, id, 99);
    assert!(told(&mut s, &mut rx).is_empty());
    sleep(&mut s, id, 100);
    assert_eq!(told(&mut s, &mut rx), ["p1000 slept until the morning, but that is forbidden"]);
    assert!(s.players[&id].sleep.bed.is_some(), "they sleep on");
    console(&mut s, "herald allow mornings");
    sleep(&mut s, id, 102);
    assert_eq!(told(&mut s, &mut rx), ["p1000 slept until the morning", "p1000 gets up from 0 -60 3"]);
    assert!(s.players[&id].sleep.bed.is_none());
}

#[test]
fn a_plugin_may_keep_a_bed_from_being_a_home() {
    let Some((mut s, id, mut rx)) = heralded("news-home") else { return };
    s.set_clock(crate::game::time::OVERWORLD, 6000);
    bed(&mut s);
    console(&mut s, "herald forbid homes");
    told(&mut s, &mut rx);
    let home = |s: &Sim| super::bed::Spawn::of(&s.players[&id]).map(|h| h.pos);
    use_block(&mut s, id, HEAD);
    assert_eq!((told(&mut s, &mut rx), home(&s)), (vec!["p1000 is at home at 0 -60 3, but that is forbidden".to_string()], None));
    console(&mut s, "herald allow homes");
    use_block(&mut s, id, HEAD);
    assert_eq!((told(&mut s, &mut rx), home(&s)), (vec!["p1000 is at home at 0 -60 3".to_string()], Some(HEAD)));
    // The same bed once more is nothing new.
    use_block(&mut s, id, HEAD);
    assert!(told(&mut s, &mut rx).is_empty());
}

#[test]
fn a_plugin_may_keep_players_from_picking() {
    let Some((mut s, id, mut rx)) = heralded("news-pick") else { return };
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let pig = s.summon("pig", [2.5, -60.0, 0.5]).unwrap();
    let held = |s: &Sim| s.players[&id].inv.held().info().name;
    console(&mut s, "herald forbid picking");
    told(&mut s, &mut rx);
    s.handle(ToGame::PickBlock { id, x: 1, y: -61, z: 1, data: false });
    s.handle(ToGame::PickEntity { id, target: pig, data: false });
    assert_eq!(told(&mut s, &mut rx), ["p1000 picks grass block, but that is forbidden", "p1000 picks a pig, but that is forbidden"]);
    assert!(s.players[&id].inv.held().is_empty());
    console(&mut s, "herald allow picking");
    s.handle(ToGame::PickBlock { id, x: 1, y: -61, z: 1, data: true });
    assert_eq!(told(&mut s, &mut rx), ["p1000 picks grass block and all that is in it"]);
    assert_eq!(held(&s), "grass_block");
    s.handle(ToGame::PickEntity { id, target: pig, data: false });
    assert_eq!(told(&mut s, &mut rx), ["p1000 picks a pig", "p1000 turns from slot 0 to 1"]);
    assert_eq!(held(&s), "pig_spawn_egg");
}

#[test]
fn a_plugin_may_have_mobs_leave_things_where_they_are() {
    let Some((mut s, _, mut rx)) = heralded("news-scavenge") else { return };
    let husk = s.summon_nbt("husk", [0.5, -60.0, 6.5], &nbt("{CanPickUpLoot:1b,PersistenceRequired:1b,NoAI:1b}")).unwrap();
    console(&mut s, "herald forbid scavenging");
    told(&mut s, &mut rx);
    let sword = ItemStack::new(items::item_id("iron_sword").unwrap(), 1);
    let lies = s.spawn_entity([1.2, -60.0, 6.5], [0.0; 3], Body::Item { stack: sword, pickup_delay: 0 });
    // Asked once in five seconds, not every tick.
    run(&mut s, 60);
    assert_eq!(told(&mut s, &mut rx), ["a husk picks up 1 iron sword, but that is forbidden"]);
    assert!(s.entities.contains_key(&lies) && s.mobs.list[&husk].equipment[slot::MAINHAND].is_empty());
    console(&mut s, "herald allow scavenging");
    run(&mut s, 60);
    assert_eq!(told(&mut s, &mut rx), ["a husk picks up 1 iron sword"]);
    assert!(!s.entities.contains_key(&lies) && !s.mobs.list[&husk].equipment[slot::MAINHAND].is_empty());
}

/// What is in the chest at 2 -60 0 once somebody has looked into it.
fn looked_into(s: &mut Sim, id: i32) -> Vec<(usize, &'static str, u8)> {
    use_block(s, id, [2, -60, 0]);
    s.containers[&[2, -60, 0]].items.iter().enumerate().filter(|(_, i)| !i.is_empty()).map(|(n, i)| (n, i.info().name, i.count)).collect()
}

#[test]
fn plugins_hear_of_loot_and_may_keep_chests_empty() {
    let chest = "setblock 2 -60 0 chest{LootTable:\"chests/simple_dungeon\",LootTableSeed:7L}";
    let mut plain = sim("news-loot-plain");
    calm(&mut plain);
    let (id, _rx) = join(&mut plain, [0.5, -60.0, 0.5]);
    console(&mut plain, chest);
    let vanilla = looked_into(&mut plain, id);
    assert!(vanilla.len() > 5, "{vanilla:?}");

    let Some((mut s, id, mut rx)) = heralded("news-loot") else { return };
    console(&mut s, chest);
    told(&mut s, &mut rx);
    // A plugin that only listens changes nothing, not even where in the chest things lie.
    assert_eq!(looked_into(&mut s, id), vanilla);
    let news = told(&mut s, &mut rx);
    assert!(news.iter().any(|l| l.starts_with("p1000 finds ") && l.ends_with(" things of minecraft:chests/simple_dungeon")), "{news:?}");
    s.handle(ToGame::CloseScreen { id });
    console(&mut s, "setblock 2 -60 0 air");
    console(&mut s, chest);
    console(&mut s, "herald forbid treasure");
    told(&mut s, &mut rx);
    assert_eq!(looked_into(&mut s, id), []);
}

#[test]
fn plugins_hear_why_somebody_was_sent_away() {
    let Some((mut s, _, mut rx)) = heralded("news-kick") else { return };
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = threads.enter();
    let (a, _ra) = join(&mut s, [3.5, -60.0, 0.5]);
    let (b, _rb) = join(&mut s, [5.5, -60.0, 0.5]);
    told(&mut s, &mut rx);
    // (Both connections say that they have ended, whoever ended them.)
    console(&mut s, "kick p1001 Too loud");
    s.handle(ToGame::Leave { id: a });
    s.handle(ToGame::Leave { id: b });
    let news = told(&mut s, &mut rx);
    assert_eq!(news, ["p1001 was sent away: Too loud", "p1002 went"]);
}

#[test]
fn a_plugin_may_have_room_on_a_full_server() {
    let mut s = sim("news-full");
    calm(&mut s);
    join(&mut s, [0.5, -60.0, 0.5]);
    s.s.max_players = 1;
    let comes = |s: &mut Sim, n: u128| {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let (reply, mut got) = oneshot::channel();
        let (uuid, name) = (Uuid::from_u128(n), format!("c{n}"));
        s.cmd.admin.remember(uuid, &name);
        s.handle(ToGame::Join {
            uuid,
            name: name.into(),
            edition: Edition::Java,
            properties: Arc::new([]),
            bedrock: None,
            skin: None,
            ip: None,
            saved: None,
            resume: None,
            tx: tx.into(),
            reply,
        });
        got.try_recv().unwrap().map(|w| w.id).map_err(|why| why.text().to_plain())
    };
    let full = Err("The server is full!".to_string());
    assert_eq!(comes(&mut s, 5).map(|_| ()), full);
    let Some(rt) = pl::runtime_tests::load("news-full", &["staff"]) else { return };
    s.plugins.replace(Some(rt));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    // The plugin has room for those with its permission, and for nobody else.
    assert_eq!(comes(&mut s, 5).map(|_| ()), full);
    s.cmd.admin.remember(Uuid::from_u128(6), "c6");
    console(&mut s, "perm player c6 add staff.slot");
    assert!(comes(&mut s, 6).is_ok());
    // A ban counts for them too.
    s.cmd.admin.remember(Uuid::from_u128(7), "c7");
    console(&mut s, "perm player c7 add staff.slot");
    console(&mut s, "ban c7 Enough");
    assert!(comes(&mut s, 7).is_err_and(|why| why.contains("Enough")));
}
