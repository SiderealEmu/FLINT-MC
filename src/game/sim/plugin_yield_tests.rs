//! The events of `plugin_yields.rs`, and those about players who see the world, recipes, game rules
//! and the console, as plugins get them: the examples `herald` (tells of each and stops what is
//! forbidden) and `smithy` (makes something else of them).

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::interact_tests::{drain, items_on_ground, survival};
use super::plugin_news_tests::{console, heard, heralded, told};
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::machine::Machine;
use crate::game::mob::types_gen::id as ty;
use crate::plugin::{self as pl, runtime_tests};

const AT: [i32; 3] = [3, -60, 0];

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

/// A world with the smith.
fn smithy(test: &str) -> Option<(TestSim, i32)> {
    let mut s = sim(test);
    calm(&mut s);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.plugins.replace(Some(runtime_tests::load(test, &["smithy"])?));
    s.with_plugins(|rt, h| rt.enable_all(h));
    survival(&mut s, id);
    drain(&mut rx);
    Some((s, id))
}

/// Put a machine down.
fn put_down(s: &mut Sim, block: &str) {
    s.console_command(&format!("setblock {} {} {} air", AT[0], AT[1], AT[2]), false);
    s.console_command(&format!("setblock {} {} {} {block}", AT[0], AT[1], AT[2]), false);
    s.refresh_tickers();
}

/// Let machines work.
fn work(s: &mut Sim, ticks: u64) {
    for _ in 0..ticks {
        let now = s.world.game_time() + 1;
        s.world.set_game_time(now);
        s.tick += 1;
        s.tick_machines();
    }
}

/// How many pieces lie in a slot, and how long the fire still burns.
fn fire(s: &Sim, slot: usize) -> (u8, i32) {
    let c = &s.containers[&AT];
    let burns = if let Some(Machine::Furnace(f)) = &c.machine { f.lit_remaining } else { 0 };
    (c.items[slot].count, burns)
}

const FURNACE: &str = "{Items:[{Slot:0b,id:\"minecraft:raw_iron\",count:2},{Slot:1b,id:\"minecraft:coal\",count:3}]}";

#[test]
fn fuel_burns_as_long_as_plugins_say() {
    let Some((mut s, _, mut rx)) = heralded("yield-fuel") else { return };
    console(&mut s, "herald forbid fuel");
    put_down(&mut s, &format!("furnace{FURNACE}"));
    told(&mut s, &mut rx);
    work(&mut s, 50);
    assert_eq!(told(&mut s, &mut rx), ["the furnace at 3 -60 0 burns coal for 1600, but that is forbidden"], "once, not in every tick");
    assert_eq!(fire(&s, 1), (3, 0));
    // It is asked again after a while, and burns when it may.
    work(&mut s, 60);
    assert_eq!(told(&mut s, &mut rx).len(), 1);
    console(&mut s, "herald allow fuel");
    work(&mut s, 100);
    assert!(told(&mut s, &mut rx).contains(&"the furnace at 3 -60 0 burns coal for 1600".to_string()));
    let (left, burns) = fire(&s, 1);
    assert!(left == 2 && (1500..1600).contains(&burns), "{burns}");

    // A brewing stand takes powder for so many potions.
    put_down(&mut s, "brewing_stand{Items:[{Slot:4b,id:\"minecraft:blaze_powder\",count:2}]}");
    work(&mut s, 3);
    assert_eq!(told(&mut s, &mut rx), ["the brewing stand at 3 -60 0 burns blaze powder for 20"]);
    assert_eq!(fire(&s, 4).0, 1);
}

#[test]
fn a_smith_gets_more_out_of_fuel() {
    let Some((mut s, _)) = smithy("yield-smith") else { return };
    put_down(&mut s, &format!("blast_furnace{FURNACE}"));
    work(&mut s, 1);
    assert_eq!(fire(&s, 1), (2, 1600), "half as long as in a furnace, but for the smith");
    put_down(&mut s, &format!("furnace{FURNACE}"));
    work(&mut s, 1);
    assert_eq!(fire(&s, 1), (2, 1600));
}

const PIGLIN: &str = "{PersistenceRequired:1b,IsImmuneToZombification:1b}";

/// What a piglin gives for an ingot that a player hands to it, or nothing.
fn bartered(s: &mut Sim, player: i32) -> Vec<(&'static str, u8)> {
    s.entities.clear();
    s.mobs.list.retain(|_, m| m.ty != ty::PIGLIN);
    let piglin = s.summon_nbt("piglin", [2.5, -60.0, 2.5], &nbt(PIGLIN)).unwrap();
    s.players.get_mut(&player).unwrap().inv.set(0, stack("gold_ingot", 1));
    s.interact_mob_at(player, piglin, 0, [0.0; 3]);
    assert!(s.players[&player].inv.slots[0].is_empty(), "it takes the gold");
    run(s, 130);
    items_on_ground(s)
}

#[test]
fn piglins_give_what_plugins_let_them() {
    let Some((mut s, id, mut rx)) = heralded("yield-barter") else { return };
    survival(&mut s, id);
    s.players.get_mut(&id).unwrap().inv.set(inventory::HEAD, stack("golden_helmet", 1));
    let gave = bartered(&mut s, id);
    assert!(!gave.is_empty() && gave.iter().all(|i| i.0 != "gold_ingot"), "{gave:?}");
    let said = told(&mut s, &mut rx);
    let line = said.iter().find(|l| l.starts_with("a piglin gives ")).unwrap_or_else(|| panic!("{said:?}"));
    assert!(line.starts_with("a piglin gives p1000 ") && line.ends_with(" for gold ingot"), "{line}");
    assert!(gave.iter().all(|(name, n)| line.contains(&format!("{n} {}", name.replace('_', " ")))), "{line}: {gave:?}");

    console(&mut s, "herald forbid bartering");
    assert_eq!(bartered(&mut s, id), [], "it keeps the gold");
    assert!(told(&mut s, &mut rx).iter().any(|l| l.ends_with(" for gold ingot, but that is forbidden")));
}

#[test]
fn a_smith_has_piglins_give_ingots() {
    let Some((mut s, _)) = smithy("yield-ingots") else { return };
    let piglin = s.summon_nbt("piglin", [4.5, -60.0, 4.5], &nbt(PIGLIN)).unwrap();
    // What stays as it was keeps all it is, also what plugins are not told.
    let mut boots = stack("iron_boots", 1);
    boots.set_damage(7);
    s.plugin_barter(piglin, &stack("gold_ingot", 1), vec![stack("iron_nugget", 20), boots.clone()]);
    assert_eq!(items_on_ground(&s), [("iron_boots", 1), ("iron_ingot", 3)]);
    assert!(s.entities.values().any(|e| matches!(&e.body, Body::Item { stack, .. } if *stack == boots)));
}

/// Pick up so much experience.
fn pick_up(s: &mut Sim, id: i32, value: i16) {
    let at = s.players[&id].snap.pos;
    s.spawn_entity([at.x, at.y, at.z], [0.0; 3], Body::Xp { value, count: 1 });
    for _ in 0..30 {
        s.run_tick();
    }
    assert!(s.entities.is_empty(), "picked up");
}

/// Something of the player's with Mending and so much wear.
fn wear(s: &mut Sim, slot: &str, name: &str) {
    console(s, &format!("item replace entity p1000 {slot} with {name}[enchantments={{mending:1}},damage=100]"));
}

#[test]
fn experience_mends_what_plugins_let_it() {
    let Some((mut s, id, mut rx)) = heralded("yield-mend") else { return };
    survival(&mut s, id);
    wear(&mut s, "hotbar.0", "iron_pickaxe");
    pick_up(&mut s, id, 30);
    let said = told(&mut s, &mut rx);
    assert!(said.contains(&"p1000's iron pickaxe is mended by 60".to_string()) && !said.iter().any(|l| l.contains("learns")), "{said:?}");
    assert_eq!((s.players[&id].inv.slots[0].damage(), s.players[&id].xp_total), (40, 0));
    // The rest is the player's.
    pick_up(&mut s, id, 30);
    assert_eq!((s.players[&id].inv.slots[0].damage(), s.players[&id].xp_total), (0, 10));

    // What must not be mended leaves all of it to the player, whatever else there is.
    console(&mut s, "herald forbid mending");
    wear(&mut s, "hotbar.0", "iron_pickaxe");
    wear(&mut s, "armor.feet", "iron_boots");
    told(&mut s, &mut rx);
    pick_up(&mut s, id, 20);
    let said = told(&mut s, &mut rx);
    assert_eq!(said.iter().filter(|l| l.ends_with("is mended by 40, but that is forbidden")).count(), 2, "{said:?}");
    let p = &s.players[&id];
    assert_eq!((p.inv.slots[0].damage(), p.inv.slots[inventory::FEET].damage(), p.xp_total), (100, 100, 30));
}

#[test]
fn a_smith_mends_twice_as_much() {
    let Some((mut s, id)) = smithy("yield-twice") else { return };
    wear(&mut s, "hotbar.0", "iron_pickaxe");
    pick_up(&mut s, id, 20);
    assert_eq!((s.players[&id].inv.slots[0].damage(), s.players[&id].xp_total), (20, 0));
}

#[test]
fn slimes_leave_as_many_as_plugins_say() {
    let Some((mut s, _, mut rx)) = heralded("yield-split") else { return };
    s.rules.set("spawn_mobs", 0);
    let slimes = |s: &Sim| s.mobs.list.values().filter(|m| m.ty == ty::SLIME && !m.dead).count();
    let dies = |s: &mut Sim, size: u8| {
        s.mobs.list.retain(|_, m| m.ty != ty::SLIME);
        let slime = s.summon_nbt("slime", [6.5, -60.0, 6.5], &nbt(&format!("{{Size:{size}}}"))).unwrap();
        s.hurt_mob(slime, 100.0, DamageKind::Kill, None);
        run(s, 22);
    };
    told(&mut s, &mut rx);
    dies(&mut s, 3);
    let n = slimes(&s);
    assert!((2..=4).contains(&n), "{n}");
    let said = told(&mut s, &mut rx);
    assert!(said.contains(&format!("a slime leaves {n} smaller ones")), "{said:?}");
    // The smallest leave none, which is not worth a word.
    dies(&mut s, 0);
    assert!(slimes(&s) == 0 && !told(&mut s, &mut rx).iter().any(|l| l.contains("smaller ones")));

    console(&mut s, "herald forbid splitting");
    dies(&mut s, 3);
    assert_eq!(slimes(&s), 0);
    assert!(told(&mut s, &mut rx).iter().any(|l| l.ends_with("smaller ones, but that is forbidden")));
}

#[test]
fn chicks_come_out_of_eggs_if_plugins_let_them() {
    let Some((mut s, id, mut rx)) = heralded("yield-hatch") else { return };
    s.rules.set("spawn_mobs", 0);
    let uuid = s.players[&id].snap.uuid.as_u128();
    let owner = [96, 64, 32, 0].map(|at| (uuid >> at) as u32 as i32);
    let eggs = |s: &mut Sim| {
        s.mobs.list.retain(|_, m| m.ty != ty::CHICKEN);
        // (One in eight has something in it.)
        for i in 0..120 {
            let at = [8.5 + (i % 12) as f64, -58.0, 8.5 + (i / 12) as f64];
            s.summon_nbt("egg", at, &nbt(&format!("{{Owner:[I;{},{},{},{}]}}", owner[0], owner[1], owner[2], owner[3]))).unwrap();
        }
        run(s, 20);
        assert!(!s.mobs.list.values().any(|m| m.ty == ty::EGG));
        s.mobs.list.values().filter(|m| m.ty == ty::CHICKEN).count()
    };
    told(&mut s, &mut rx);
    let n = eggs(&mut s);
    let said = told(&mut s, &mut rx);
    let count = |said: &[String], end: &str| -> usize {
        said.iter().filter_map(|l| l.strip_suffix(end)?.strip_suffix(" chicks come out of an egg from p1000")?.parse::<usize>().ok()).sum()
    };
    assert!(n > 0 && count(&said, "") == n, "{n}: {said:?}");
    console(&mut s, "herald forbid hatching");
    assert_eq!(eggs(&mut s), 0);
    assert!(count(&told(&mut s, &mut rx), ", but that is forbidden") > 0);
}

#[test]
fn recipes_are_learned_as_plugins_say() {
    let Some((mut s, id, mut rx)) = heralded("yield-recipes") else { return };
    s.adv_join(id);
    let knows = |s: &Sim, what: &str| pl::Host::knows_recipe(s, id, what);
    console(&mut s, "herald forbid learning");
    told(&mut s, &mut rx);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("oak_log", 1));
    s.tell_inventory(id);
    let said = told(&mut s, &mut rx);
    assert!(said.contains(&"p1000 learns to make oak planks, but that is forbidden".to_string()), "{said:?}");
    assert!(!knows(&s, "oak_planks"));

    console(&mut s, "herald allow learning");
    console(&mut s, "recipe give p1000 minecraft:oak_planks");
    assert!(told(&mut s, &mut rx).contains(&"p1000 learns to make oak planks".to_string()));
    assert!(knows(&s, "oak_planks"));
    // What they know they do not learn again.
    console(&mut s, "recipe give p1000 minecraft:oak_planks");
    assert!(!told(&mut s, &mut rx).iter().any(|l| l.contains("learns to make")));
}

#[test]
fn game_rules_and_the_console_ask_first() {
    let Some((mut s, _, mut rx)) = heralded("yield-rules") else { return };
    console(&mut s, "gamerule keep_inventory false");
    console(&mut s, "gamerule random_tick_speed 3");
    told(&mut s, &mut rx);
    console(&mut s, "gamerule keep_inventory true");
    let said = heard(&mut s, &mut rx);
    let (runs, rule) = ("the console runs /gamerule keep_inventory true", "keep_inventory is true from now on, and was false");
    assert!(said.contains(&runs.to_string()) && said.contains(&rule.to_string()), "{said:?}");
    assert_eq!(s.rules.get("keep_inventory"), 1);
    // (Nothing is said when it was so before.)
    console(&mut s, "gamerule keep_inventory true");
    assert!(!told(&mut s, &mut rx).iter().any(|l| l.contains("from now on")));

    console(&mut s, "herald forbid rules");
    let said = s.console_command("gamerule random_tick_speed 9", false);
    assert!(said.iter().any(|l| l.contains("A plugin keeps")), "{said:?}");
    assert_eq!(s.rules.get("random_tick_speed"), 3);
    assert!(told(&mut s, &mut rx).contains(&"random_tick_speed is 9 from now on, and was 3, but that is forbidden".to_string()));

    console(&mut s, "herald allow rules");
    console(&mut s, "herald forbid console");
    console(&mut s, "/gamerule random_tick_speed 9");
    assert_eq!(s.rules.get("random_tick_speed"), 3);
    assert!(heard(&mut s, &mut rx).contains(&"the console runs /gamerule random_tick_speed 9, but that is forbidden".to_string()));
    s.console_command("gamerule random_tick_speed 9", true);
    assert!(told(&mut s, &mut rx).contains(&"somebody from afar runs /gamerule random_tick_speed 9, but that is forbidden".to_string()));
    console(&mut s, "herald allow console");
    console(&mut s, "gamerule random_tick_speed 9");
    assert_eq!(s.rules.get("random_tick_speed"), 9);
}

#[test]
fn players_are_ready_once_they_see_the_world() {
    let Some((mut s, first, mut rx)) = heralded("yield-ready") else { return };
    let sees = |said: &[String]| said.iter().filter(|l| l.ends_with(" sees the world")).cloned().collect::<Vec<_>>();
    // Who was there before the plugin is not new.
    s.handle(ToGame::Loaded { id: first });
    assert!(sees(&told(&mut s, &mut rx)).is_empty());

    let mut comes = |s: &mut TestSim, edition: Edition| {
        let (id, _) = join(s, [0.5, -60.0, 4.5]);
        s.players.get_mut(&id).unwrap().snap.edition = edition;
        s.players.get_mut(&id).unwrap().spawn_protection = 60;
        s.plugin_join(id);
        id
    };
    for edition in [Edition::Java, Edition::Bedrock] {
        let id = comes(&mut s, edition);
        assert!(sees(&told(&mut s, &mut rx)).is_empty());
        s.handle(ToGame::Loaded { id });
        assert_eq!(sees(&told(&mut s, &mut rx)), [format!("p{id} sees the world")]);
        assert_eq!(s.players[&id].spawn_protection, if edition == Edition::Java { 0 } else { 60 });
        // (After every journey they say it again.)
        s.handle(ToGame::Loaded { id });
        assert!(sees(&told(&mut s, &mut rx)).is_empty());
    }
    // Who stays while Flint moves on to a newer version of itself has it on their screen all along.
    let id = comes(&mut s, Edition::Bedrock);
    s.players.get_mut(&id).unwrap().carried_over = true;
    assert_eq!(sees(&told(&mut s, &mut rx)), [format!("p{id} sees the world")]);
    // A Java game that never says it is taken to be ready when its time is up.
    let id = comes(&mut s, Edition::Java);
    assert!(sees(&told(&mut s, &mut rx)).is_empty());
    s.players.get_mut(&id).unwrap().spawn_protection = 0;
    assert_eq!(sees(&told(&mut s, &mut rx)), [format!("p{id} sees the world")]);
}
