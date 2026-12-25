//! The events of `plugin_potions.rs` and `plugin_counts.rs` as plugins get them: the examples `herald`
//! (tells of each and stops what is forbidden) and `quests` (counts what players do). Whom a plugin
//! spares and what it has villagers sell instead: brawl.test and market.test.

use super::brain_tests::{nbt, run};
use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::plugin_news_tests::{console, heralded, told};
use super::redstone_tests::{TestSim, sim, st};
use super::villager_tests::{pen, wait_for_poi};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::brain::Mem;
use crate::game::mob::kinds::{shulker, villager};
use crate::game::stats::{self, Stat, custom};
use crate::game::time::OVERWORLD;
use crate::plugin::{Host, runtime_tests};

/// A bottle breaks here.
fn throw(s: &mut Sim, bottle: &str, potion: &str, [x, y, z]: [f64; 3]) {
    let item = format!("{{Item:{{id:\"minecraft:{bottle}\",components:{{\"minecraft:potion_contents\":{{potion:\"minecraft:{potion}\"}}}}}}}}");
    s.summon_nbt(bottle, [x, y + 1.0, z], &nbt(&item)).unwrap();
    run(s, 12);
}

fn has(s: &Sim, id: i32, effect: u8) -> bool {
    s.mobs.list.get(&id).map_or_else(|| s.players[&id].effect(effect).is_some(), |m| m.effects.iter().any(|e| e.id == effect))
}

#[test]
fn a_potion_reaches_whom_plugins_let_it_reach() {
    let Some((mut s, id, mut rx)) = heralded("potion-splash") else { return };
    survival(&mut s, id);
    let cow = s.summon("cow", [2.0, -60.0, 0.5]).unwrap();
    throw(&mut s, "splash_potion", "poison", [1.0, -60.0, 0.5]);
    let said = told(&mut s, &mut rx);
    let whom = said.iter().find(|l| l.starts_with("a potion reaches ")).unwrap_or_else(|| panic!("{said:?}"));
    assert!(whom.contains("p1000 (") && whom.contains("a cow (") && whom.contains("%) and "), "{whom}");
    assert!(["a cow", "p1000"].iter().all(|who| said.contains(&format!("{who} gets poison 1 from a splash potion"))), "{said:?}");
    assert!(has(&s, id, effect::POISON) && has(&s, cow, effect::POISON));

    // Nobody gets anything, and the bottle is gone all the same.
    s.players.get_mut(&id).unwrap().effects.clear();
    s.mobs.list.get_mut(&cow).unwrap().effects.clear();
    console(&mut s, "herald forbid splashing");
    throw(&mut s, "splash_potion", "poison", [1.0, -60.0, 0.5]);
    assert!(told(&mut s, &mut rx).iter().any(|l| l.starts_with("a potion reaches ") && l.ends_with(", but that is forbidden")));
    assert!(!has(&s, id, effect::POISON) && !has(&s, cow, effect::POISON));
    assert!(s.mobs.list.values().all(|m| m.ty != crate::game::mob::types_gen::id::SPLASH_POTION));

    // It is the effects that nobody may have.
    console(&mut s, "herald allow splashing");
    console(&mut s, "herald forbid effects");
    throw(&mut s, "splash_potion", "poison", [1.0, -60.0, 0.5]);
    assert!(told(&mut s, &mut rx).contains(&"a cow gets poison 1 from a splash potion, but that is forbidden".to_string()));
    assert!(!has(&s, id, effect::POISON) && !has(&s, cow, effect::POISON));
}

#[test]
fn a_cloud_and_a_bottle_of_water_ask_too() {
    let Some((mut s, id, mut rx)) = heralded("potion-cloud") else { return };
    survival(&mut s, id);
    s.players.get_mut(&id).unwrap().snap.pos.x = 30.5;
    let cow = s.summon_nbt("cow", [1.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    console(&mut s, "herald forbid splashing");
    throw(&mut s, "lingering_potion", "poison", [1.0, -60.0, 0.5]);
    run(&mut s, 10);
    let said = told(&mut s, &mut rx);
    assert!(said.contains(&"a cloud reaches a cow (100%), but that is forbidden".to_string()), "{said:?}");
    assert!(!has(&s, cow, effect::POISON));
    console(&mut s, "herald allow splashing");
    run(&mut s, 25);
    assert!(told(&mut s, &mut rx).contains(&"a cloud reaches a cow (100%)".to_string()));
    assert!(has(&s, cow, effect::POISON));

    // Water puts out who burns, if it may.
    console(&mut s, "herald forbid splashing");
    let fire = |s: &Sim| s.players[&id].env.fire;
    s.players.get_mut(&id).unwrap().env.fire = 100;
    throw(&mut s, "splash_potion", "water", [31.0, -60.0, 0.5]);
    assert!(fire(&s) > 0, "still burning");
    console(&mut s, "herald allow splashing");
    throw(&mut s, "splash_potion", "water", [31.0, -60.0, 0.5]);
    assert!(fire(&s) <= 0, "put out");
}

#[test]
fn a_beacon_gives_what_plugins_let_it_give() {
    let Some((mut s, id, mut rx)) = heralded("potion-beacon") else { return };
    let at = [4, -59, 0];
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        s.command_setblock([at[0] + x, at[1] - 1, at[2] + z], "iron_block");
    }
    console(&mut s, "setblock 4 -59 0 beacon{primary_effect:\"minecraft:speed\"}");
    s.load_container(at);
    console(&mut s, "herald forbid beacons");
    let mut turn = |s: &mut Sim, time: u64| {
        s.world.set_game_time(time);
        s.tick_beacon(at);
        told(s, &mut rx)
    };
    turn(&mut s, 79);
    let said = turn(&mut s, 80);
    assert!(said.contains(&"the beacon at 4 -59 0 gives p1000 speed 1, but that is forbidden".to_string()), "{said:?}");
    assert!(!has(&s, id, effect::SPEED));
    console(&mut s, "herald allow beacons");
    let said = turn(&mut s, 160);
    assert!(said.contains(&"the beacon at 4 -59 0 gives p1000 speed 1".to_string()), "{said:?}");
    assert!(has(&s, id, effect::SPEED));
}

#[test]
fn mobs_blink_if_plugins_let_them() {
    let Some((mut s, id, mut rx)) = heralded("potion-blink") else { return };
    s.set_clock(OVERWORLD, 18000);
    let e = s.summon("enderman", [4.5, -60.0, 0.5]).unwrap();
    console(&mut s, "herald forbid blinking");
    drain(&mut rx);
    s.hurt_mob(e, 6.0, DamageKind::Arrow, Some(id));
    assert_eq!(s.mobs.list[&e].pos, [4.5, -60.0, 0.5], "where it was");
    let events = drain(&mut rx);
    assert!(!events.iter().any(|e| matches!(&**e, Event::MobSound { java: "entity.enderman.teleport", .. })), "and nobody heard anything");
    let said = |events: &[Arc<Event>]| {
        let line = |e: &Arc<Event>| if let Event::Message { text, .. } = &**e { Some(plugins::strip_codes(&text.to_plain())) } else { None };
        events.iter().filter_map(line).filter(|l| l.starts_with("* an enderman is at ")).collect::<Vec<_>>()
    };
    let asked = said(&events);
    assert!(asked.len() == 1 && asked[0].ends_with(" at once, but that is forbidden"), "asked once: {asked:?}");
    // For a second it does not try again.
    s.hurt_mob(e, 6.0, DamageKind::Arrow, Some(id));
    assert!(said(&drain(&mut rx)).is_empty());

    console(&mut s, "herald allow blinking");
    let later = s.world.game_time() + 40;
    s.world.set_game_time(later);
    s.hurt_mob(e, 6.0, DamageKind::Arrow, Some(id));
    let now = s.mobs.list[&e].pos;
    assert_ne!(now, [4.5, -60.0, 0.5]);
    let [x, y, z] = now;
    assert_eq!(said(&drain(&mut rx)), [format!("* an enderman is at {x:.0} {y:.0} {z:.0} at once")]);
}

#[test]
fn a_shulker_and_a_dog_stay_where_they_are() {
    let Some((mut s, id, mut rx)) = heralded("potion-stay") else { return };
    // The ground goes from under the shulker.
    let was = [4.5, -60.0, 3.5];
    let e = s.summon("shulker", was).unwrap();
    run(&mut s, 1);
    let face = shulker::face(&s.mobs.list[&e]);
    s.set_block(4, -61, 3, 0, false);
    console(&mut s, "herald forbid blinking");
    let mut asked = 0;
    for _ in 0..300 {
        run(&mut s, 1);
        asked += told(&mut s, &mut rx).iter().filter(|l| l.starts_with("a shulker is at ")).count();
        assert_eq!((s.mobs.list[&e].pos, shulker::face(&s.mobs.list[&e])), (was, face));
    }
    assert!((1..=15).contains(&asked), "asked now and then: {asked}");
    console(&mut s, "herald allow blinking");
    let left = (0..400).any(|_| {
        run(&mut s, 1);
        s.mobs.list[&e].pos != was
    });
    assert!(left);

    // Its owner is far away.
    let uuid = s.players[&id].snap.uuid.as_u128();
    let owner: Vec<String> = (0..4).map(|i| ((uuid >> (96 - 32 * i)) as u32 as i32).to_string()).collect();
    let dog = s.summon_nbt("wolf", [0.5, -60.0, 0.5], &nbt(&format!("{{Owner:[I;{}]}}", owner.join(",")))).unwrap();
    console(&mut s, "herald forbid blinking");
    told(&mut s, &mut rx);
    s.players.get_mut(&id).unwrap().snap.pos.x = 24.5;
    let asked = (0..60).any(|_| {
        run(&mut s, 1);
        told(&mut s, &mut rx).iter().any(|l| l.starts_with("a wolf is at ") && l.ends_with("but that is forbidden"))
    });
    assert!(asked && s.mobs.list[&dog].pos[0] < 12.0, "it walks: {:?}", s.mobs.list[&dog].pos);
    console(&mut s, "herald allow blinking");
    let there = (0..60).any(|_| {
        run(&mut s, 1);
        s.mobs.list[&dog].pos[0] > 19.0
    });
    assert!(there, "{:?}", s.mobs.list[&dog].pos);
}

#[test]
fn villagers_work_as_plugins_let_them() {
    let Some((mut s, _, mut rx)) = heralded("potion-jobs") else { return };
    s.set_clock(OVERWORLD, 1000);
    wait_for_poi(&mut s);
    pen(&mut s, [-4, -4], [8, 5]);
    let lectern = [3, -60, 1];
    s.set_and_update(lectern, st("lectern", &[]));
    s.mobs.poi.apply_changes();
    let v = s.summon_nbt("villager", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let job = |s: &Sim| villager::get(&s.mobs.list[&v]).profession;
    console(&mut s, "herald forbid jobs");
    let mut wait = |s: &mut Sim, line: &str| {
        (0..1200).any(|_| {
            run(s, 1);
            told(s, &mut rx).iter().any(|l| l == line)
        })
    };
    let first = wait(&mut s, "a villager becomes librarian, and was nothing, but that is forbidden");
    let m = &s.mobs.list[&v];
    let doing = m.ai.brain.as_ref().map(|b| b.running());
    assert!(first, "at {:?}, on the ground {}, tickets {:?}, {:?}, does {doing:?}", m.pos, m.on_ground, s.mobs.poi.get(lectern).map(|r| r.free_tickets()), m.ai.mind.describe());
    assert_eq!(job(&s), villager::NONE);
    assert!(!s.mobs.list[&v].ai.mind.has(Mem::JobSite), "somebody else may have the lectern");
    assert_eq!(s.mobs.poi.get(lectern).map(|r| r.free_tickets()), Some(1));
    console(&mut s, "herald allow jobs");
    assert!(wait(&mut s, "a villager becomes librarian, and was nothing"));
    assert_eq!(job(&s), 9);

    // It has sold nothing yet, and its lectern is gone.
    console(&mut s, "herald forbid jobs");
    s.set_and_update(lectern, 0);
    s.mobs.poi.apply_changes();
    assert!(wait(&mut s, "a villager becomes nothing, and was librarian, but that is forbidden"));
    run(&mut s, 50);
    assert_eq!(job(&s), 9);
    console(&mut s, "herald allow jobs");
    assert!(wait(&mut s, "a villager becomes nothing, and was librarian"));
    assert_eq!(job(&s), villager::NONE);
}

const FARMER: &str = "{NoAI:1b,Xp:1,VillagerData:{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"}}";

#[test]
fn villagers_sell_what_plugins_let_them() {
    let Some((mut s, id, mut rx)) = heralded("potion-trades") else { return };
    console(&mut s, "herald forbid trades");
    let v = s.summon_nbt("villager", [2.0, -60.0, 0.5], &nbt(FARMER)).unwrap();
    s.interact_mob_at(id, v, 0, [0.0; 3]);
    let said = told(&mut s, &mut rx);
    assert!(said.iter().any(|l| l.starts_with("a villager has ") && l.ends_with(" to give, but that is forbidden")), "{said:?}");
    assert!(villager::offers(&s.mobs.list[&v]).is_empty());
    console(&mut s, "herald allow trades");
    let w = s.summon_nbt("villager", [2.0, -60.0, 1.5], &nbt(FARMER)).unwrap();
    s.interact_mob_at(id, w, 0, [0.0; 3]);
    let said = told(&mut s, &mut rx);
    assert!(said.iter().any(|l| l.starts_with("a villager has ") && l.ends_with(" to give")), "{said:?}");
    assert_eq!(villager::offers(&s.mobs.list[&w]).len(), 2);
}

/// A flat world with one player and this example plugin.
fn with(name: &str, plugin: &str) -> Option<(TestSim, i32, super::plugin_news_tests::Rx)> {
    let mut s = sim(name);
    super::brain_tests::calm(&mut s);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    let rt = runtime_tests::load(name, &[plugin])?;
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    drain(&mut rx);
    Some((s, id, rx))
}

/// Whoever hears of what is counted hears of all of it, but of ways and times only once a second,
/// and not of what a plugin wrote there itself.
#[test]
fn what_is_counted_waits_for_plugins() {
    let Some((mut s, id, _rx)) = with("potion-counts", "quests") else { return };
    let left = |s: &Sim| s.players[&id].counted.iter().filter(|c| *c.1 != 0).map(|(stat, by)| (stat.value_name().unwrap(), *by)).collect::<Vec<_>>();
    s.tick = 41;
    s.plugin_counts_told();
    s.players.get_mut(&id).unwrap().counted.clear();
    s.award_stat(id, Stat::custom(custom::WALK_ONE_CM), 30);
    s.award_stat(id, Stat::parse("mined", "stone").unwrap(), 1);
    s.award_stat(id, Stat::parse("mined", "stone").unwrap(), 1);
    assert_eq!(left(&s).len(), 2);
    s.plugin_counts_told();
    assert_eq!(left(&s), [("walk_one_cm", 30)]);
    s.award_stat(id, Stat::custom(custom::WALK_ONE_CM), 12);
    s.tick = 59;
    s.plugin_counts_told();
    assert_eq!(left(&s), [("walk_one_cm", 42)]);
    s.tick = 60;
    s.plugin_counts_told();
    assert!(left(&s).is_empty());
    Host::set_statistic(&mut *s, id, "mined", "minecraft:stone", 40).unwrap();
    assert!(left(&s).is_empty(), "a plugin knows what it wrote");
    assert_eq!(s.stat_value(id, Stat::parse("mined", "stone").unwrap()), 40);
    // Nobody listens: nothing is kept.
    s.with_plugins(|rt, h| rt.disable_all(h));
    s.plugins.replace(None);
    s.award_stat(id, Stat::parse("mined", "stone").unwrap(), 1);
    assert!(left(&s).is_empty());
    assert_eq!(stats::TYPES[stats::MINED as usize], "mined");
}

/// Whatever comes and goes among a player's things is told once, as it is when the tick ends.
#[test]
fn what_players_carry_is_looked_at_after_the_tick() {
    let Some((mut s, id, _rx)) = with("potion-carried", "quests") else { return };
    let put = |s: &mut Sim, slot: usize, item: &str, n: u8| {
        let stack = if n == 0 { ItemStack::EMPTY } else { ItemStack::new(items::item_id(item).unwrap(), n) };
        s.players.get_mut(&id).unwrap().inv.set(slot, stack);
    };
    put(&mut s, 9, "stone", 3);
    s.plugin_counts_told(); // (What was there when somebody first asked is no news.)
    let news = |s: &mut Sim| {
        let changes = plugin_counts::changes(s.players.get_mut(&id).unwrap());
        changes.iter().map(|c| (c.slot, c.now.as_ref().map(|i| (i.id.clone(), i.count)), c.was.as_ref().map(|i| i.count))).collect::<Vec<_>>()
    };
    assert!(news(&mut s).is_empty());
    put(&mut s, 9, "stone", 5);
    put(&mut s, 0, "dirt", 1);
    put(&mut s, 40, "shield", 1);
    let told = |slot, now: Option<(&str, u8)>, was| (slot, now.map(|(i, n)| (format!("minecraft:{i}"), n)), was);
    assert_eq!(news(&mut s), [told(0, Some(("dirt", 1)), None), told(9, Some(("stone", 5)), Some(3)), told(40, Some(("shield", 1)), None)]);
    // There and gone within a tick.
    put(&mut s, 10, "dirt", 1);
    put(&mut s, 10, "dirt", 0);
    assert!(news(&mut s).is_empty());
    // Whoever dies loses it all.
    s.rules.set("keep_inventory", 0);
    s.hurt(id, 100.0, DamageKind::Generic, None, 0.0);
    assert_eq!(news(&mut s).iter().filter(|c| c.1.is_none()).count(), 3);
}
