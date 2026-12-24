//! Enchantments of plugins' own (`plugin::enchants`), from the plugin to what they do: with the
//! example `runes`. The game reads enchantments once, so each test is a process of its own.

use super::commands::start_packs::{self, own_process};
use super::environment_tests::join;
use super::interact_tests::{drain, items_on_ground, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::enchant::{self, Ench};
use crate::plugin::{self as pl, Host, content, runtime_tests::settings_with};
use std::path::Path;

/// A game that started with the plugin, and a player.
fn world(dir: &Path, test: &str) -> Option<(TestSim, i32)> {
    let settings = settings_with(test, &["runes"])?;
    // As main does it.
    let collected = pl::collect(&settings);
    let notes = start_packs::read(dir, None).unwrap();
    collected.install(&settings, notes);
    start_packs::check().unwrap();
    crate::game::enchant_fx::reload();
    let mut s = sim(test);
    s.plugins = pl::Plugins::load(&settings).into();
    s.with_plugins(|rt, h| rt.enable_all(h));
    s.rules.set("spawn_mobs", 0);
    s.rules.set("natural_health_regeneration", 0);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.players.get_mut(&id).unwrap().spawn_protection = 0;
    s.players.get_mut(&id).unwrap().inv.selected = 0;
    drain(&mut rx);
    Some((s, id))
}

fn of(key: &str) -> &'static Ench {
    enchant::by_key(key).unwrap_or_else(|| panic!("there is no {key}"))
}

fn stack(name: &str) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), 1)
}

fn wand() -> ItemStack {
    let c = content::get().unwrap();
    c.stack(c.item("runes:wand").unwrap(), 1)
}

fn with(mut s: ItemStack, list: &[(&str, i32)]) -> ItemStack {
    let list: Vec<_> = list.iter().map(|(k, l)| (of(k).id, *l)).collect();
    let component = enchant::component_of(&s);
    enchant::write(&mut s, component, &list);
    s
}

fn told(s: &ItemStack) -> Vec<(String, u8)> {
    plugins::api_stack(s).unwrap().enchantments.into_iter().map(|e| (e.id, e.level)).collect()
}

fn hold(s: &mut Sim, id: i32, what: ItemStack) {
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(0, what);
    p.dress();
    p.attack_ticker = 100;
}

#[test]
fn plugins_bring_enchantments() {
    let Some(dir) = own_process(module_path!(), "plugins_bring_enchantments") else { return };
    let Some((mut s, id)) = world(&dir, "enchants-bring") else { return };

    // What takes them, at an anvil and at the table.
    let takes = |key: &str, s: &ItemStack| (of(key).fits(s), of(key).fits_at_table(s));
    assert_eq!([takes("runes:ember", &stack("iron_pickaxe")), takes("runes:ember", &stack("stick"))], [(true, true), (false, false)]);
    assert_eq!([takes("runes:thirst", &stack("iron_axe")), takes("runes:thirst", &stack("iron_sword"))], [(true, false), (true, true)]);
    assert_eq!([takes("runes:echo", &wand()), takes("runes:ember", &wand()), takes("unbreaking", &wand())], [(true, true), (false, false), (false, false)]);
    assert_eq!(takes("runes:echo", &stack("recovery_compass")), (false, false), "the item plugins' items are made of");
    assert!(!enchant::compatible(of("runes:ember").id, of("silk_touch").id) && enchant::compatible(of("runes:ember").id, of("efficiency").id));
    assert_eq!((of("runes:leap").max_level, of("runes:leap").full_name(3).to_plain().as_str()), (3, "Leap III"));

    // Where they turn up.
    let ours = |tag: &str| enchant::tag(tag).iter().map(|&i| enchant::all()[i as usize].key).filter(|k| k.starts_with("runes:")).collect::<Vec<_>>();
    assert_eq!(ours("in_enchanting_table"), ["runes:ember", "runes:leap", "runes:thirst", "runes:echo"]);
    assert_eq!((ours("on_random_loot").len(), ours("tradeable").len(), ours("double_trade_price").len()), (5, 4, 0));
    assert_eq!(ours("curse"), ["runes:rust"]);
    assert!(enchant::tag("in_enchanting_table").contains(&of("sharpness").id), "the game's are still there");

    // At a table a wand gets nothing but this one, and a pickaxe gets one now and then.
    let mut got = std::collections::BTreeSet::new();
    for seed in 0..200 {
        for (item, name) in [(wand(), "wand"), (stack("diamond_pickaxe"), "pickaxe")] {
            let o = enchant::offers(seed, 15, &item);
            got.extend(
                (0..3)
                    .filter(|&i| o.costs[i] > 0)
                    .flat_map(|i| enchant::table_list(seed, &item, i, o.costs[i]))
                    .map(|(e, l)| (name, enchant::all()[e as usize].key, l)),
            );
        }
    }
    let of_wand: Vec<_> = got.iter().filter(|g| g.0 == "wand").map(|g| (g.1, g.2)).collect();
    assert_eq!(of_wand, [("runes:echo", 1), ("runes:echo", 2), ("runes:echo", 3), ("runes:echo", 4)]);
    assert!(got.contains(&("pickaxe", "runes:ember", 1)) && !got.iter().any(|g| g.1 == "runes:rust"));

    // The command goes by the same rules, and plugins read what it did.
    let run = |s: &mut Sim, c: &str| s.console_command(c, false).join("\n");
    hold(&mut s, id, stack("iron_pickaxe"));
    let said = run(&mut s, "enchant @a runes:ember 1");
    assert!(said.contains("Ember Touch"), "{said}");
    let held = s.players[&id].inv.held().clone();
    assert_eq!(told(&held), [("runes:ember".to_string(), 1)]);
    run(&mut s, "enchant @a silk_touch 1");
    assert_eq!(told(s.players[&id].inv.held()).len(), 1, "not both");
    // (A Bedrock player reads it below the item's name, and sees it shimmer.)
    let nbt = format!("{:?}", crate::bedrock::item_disk_nbt(&held).unwrap());
    assert!(nbt.contains("Ember Touch") && nbt.contains("\"ench\", List(10, [])"), "{nbt}");

    // An anvil puts it on from a book, and does not where it does not belong.
    let book = with(stack("enchanted_book"), &[("runes:ember", 1)]);
    let joined = |a: ItemStack| crate::game::menu::anvil(&a, &book, None, false).result;
    assert_eq!(told(&joined(stack("iron_shovel"))), [("runes:ember".to_string(), 1)]);
    assert!(joined(stack("iron_sword")).is_empty() && joined(wand()).is_empty());
}

#[test]
fn enchantments_of_plugins_do_something() {
    let Some(dir) = own_process(module_path!(), "enchantments_of_plugins_do_something") else { return };
    let Some((mut s, id)) = world(&dir, "enchants-do") else { return };

    // Ember Touch: what a block drops comes out smelted.
    let at = [2, -60, 0];
    let mined = |s: &mut Sim, block: &str| {
        s.set_block_flags(at, st(block, &[]), update::fl::ALL);
        s.destroy_block(id, at[0], at[1], at[2]);
        let lies = items_on_ground(s);
        s.entities.clear();
        lies
    };
    hold(&mut s, id, stack("iron_pickaxe"));
    assert_eq!(mined(&mut s, "iron_ore"), [("raw_iron", 1)]);
    hold(&mut s, id, with(stack("iron_pickaxe"), &[("runes:ember", 1)]));
    assert_eq!([mined(&mut s, "iron_ore"), mined(&mut s, "cobblestone")], [[("iron_ingot", 1)], [("stone", 1)]]);
    // Not from the other hand.
    let one = s.players[&id].inv.held().clone();
    assert_eq!(s.enchantment_level(id, "runes:ember"), 1);
    hold(&mut s, id, stack("iron_pickaxe"));
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, one);
    assert_eq!((s.enchantment_level(id, "runes:ember"), mined(&mut s, "iron_ore")), (0, vec![("raw_iron", 1)]));
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, ItemStack::EMPTY);

    // Leap: the attributes go with the boots.
    let jump = |s: &mut Sim| {
        s.run_tick();
        (s.attribute(id, "jump_strength").unwrap() * 1000.0).round() as i32
    };
    assert_eq!(jump(&mut s), 420);
    s.players.get_mut(&id).unwrap().inv.set(inventory::FEET, with(stack("iron_boots"), &[("runes:leap", 3)]));
    assert_eq!(jump(&mut s), 672);
    assert_eq!((s.attribute(id, "safe_fall_distance"), s.enchantment_level(id, "runes:leap")), (Some(9.0), 3));
    s.players.get_mut(&id).unwrap().inv.set(inventory::FEET, ItemStack::EMPTY);
    assert_eq!(jump(&mut s), 420);

    // Thirst: a blow gives health back.
    s.console_command("summon husk 0.5 -60 2.5 {NoAI:1b,Health:100f,attributes:[{id:max_health,base:100}]}", false);
    let mob = *s.mobs.list.keys().next().unwrap();
    let mut left = |sword: ItemStack| {
        hold(&mut s, id, sword);
        s.players.get_mut(&id).unwrap().health = 5.0;
        s.mobs.list.get_mut(&mob).unwrap().invulnerable_time = 0;
        s.attack(id, mob);
        s.players[&id].health
    };
    assert_eq!([left(stack("iron_sword")), left(with(stack("iron_sword"), &[("runes:thirst", 3)]))], [5.0, 8.0]);

    // Rust: twice as much wear for each block.
    hold(&mut s, id, with(stack("iron_pickaxe"), &[("runes:rust", 1)]));
    mined(&mut s, "stone");
    s.run_tick();
    assert_eq!(s.players[&id].inv.held().damage(), 2);
}
