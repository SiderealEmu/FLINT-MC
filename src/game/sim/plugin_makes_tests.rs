//! What plugins make of what the game does by itself (`plugin_makes.rs`): with the example
//! `smithy`.

use super::environment_tests::join;
use super::interact_tests::{drain, items_on_ground, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::enchant;
use crate::game::inventory::{ReqSlot, StackAction, mode};
use crate::game::mob::types_gen::id as ty;
use crate::plugin::{self as pl, runtime_tests::settings_with};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const AT: [i32; 3] = [3, -60, 0];

/// A world with the plugin and a player.
fn world(test: &str) -> Option<(TestSim, i32, Rx)> {
    let settings = settings_with(test, &["smithy"])?;
    let mut s = sim(test);
    s.rules.set("spawn_mobs", 0);
    s.plugins.replace(Some(Box::new(pl::Runtime::load(&settings).expect("plugins load"))));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    drain(&mut rx);
    Some((s, id, rx))
}

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

fn short(s: &ItemStack) -> String {
    if s.is_empty() { "-".into() } else { format!("{} {}", s.info().name, s.count) }
}

fn item(slot: u8, id: &str, n: u8) -> String {
    format!("{{Slot:{slot}b,id:\"minecraft:{id}\",count:{n}}}")
}

/// Put a machine down and let it work.
fn works(s: &mut Sim, block: &str, data: &str, ticks: u32) {
    s.entities.clear();
    s.console_command(&format!("setblock {} {} {} air", AT[0], AT[1], AT[2]), false);
    s.console_command(&format!("setblock {} {} {} {block}{data}", AT[0], AT[1], AT[2]), false);
    s.refresh_tickers();
    for _ in 0..ticks {
        s.tick += 1;
        s.tick_machines();
    }
}

fn inside(s: &Sim) -> Vec<String> {
    s.containers[&AT].items.iter().map(short).collect()
}

#[test]
fn furnaces_make_what_plugins_say() {
    let Some((mut s, ..)) = world("makes-furnace") else { return };
    let fire = "cooking_time_spent:98,cooking_total_time:100,lit_time_remaining:1000,lit_total_time:1600";
    let furnace =
        |s: &mut Sim, block: &str, items: &[String], ticks| works(s, &format!("{block}[lit=true]"), &format!("{{Items:[{}],{fire}}}", items.join(",")), ticks);
    furnace(&mut s, "blast_furnace", &[item(0, "raw_iron", 2)], 3);
    assert_eq!(inside(&s), ["raw_iron 1", "-", "iron_ingot 2"]);
    // Onto what lies there, as long as there is room for both.
    furnace(&mut s, "blast_furnace", &[item(0, "raw_iron", 2), item(2, "iron_ingot", 62)], 3);
    assert_eq!(inside(&s), ["raw_iron 1", "-", "iron_ingot 64"]);
    furnace(&mut s, "blast_furnace", &[item(0, "raw_iron", 2), item(2, "iron_ingot", 63)], 150);
    assert_eq!(inside(&s), ["raw_iron 2", "-", "iron_ingot 63"]);
    // Nobody has a word about the others, or about what is no ingot.
    furnace(&mut s, "furnace", &[item(0, "raw_iron", 2)], 3);
    assert_eq!(inside(&s), ["raw_iron 1", "-", "iron_ingot 1"]);
    furnace(&mut s, "blast_furnace", &[item(0, "ancient_debris", 2)], 3);
    assert_eq!(inside(&s), ["ancient_debris 1", "-", "netherite_scrap 1"]);
}

#[test]
fn campfires_stands_and_crafters_make_what_plugins_say() {
    let Some((mut s, ..)) = world("makes-others") else { return };
    let beef = format!("{{Items:[{}],CookingTimes:[I;598,0,0,0],CookingTotalTimes:[I;600,0,0,0]}}", item(0, "beef", 1));
    works(&mut s, "campfire[lit=true]", &beef, 4);
    assert_eq!(items_on_ground(&s), [("charcoal", 1), ("cooked_beef", 1)]);
    assert_eq!(inside(&s)[0], "-");
    works(&mut s, "soul_campfire[lit=true]", &beef, 4);
    assert_eq!(items_on_ground(&s), [("cooked_beef", 1)]);

    let water =
        |slot: u8| format!("{{Slot:{slot}b,id:\"minecraft:potion\",count:1,components:{{\"minecraft:potion_contents\":{{potion:\"minecraft:water\"}}}}}}");
    works(&mut s, "brewing_stand", &format!("{{Items:[{},{},{}],BrewTime:2s,Fuel:3b}}", water(0), water(2), item(3, "nether_wart", 5)), 3);
    assert_eq!(inside(&s), ["potion 1", "-", "potion 1", "nether_wart 4", "-"]);
    for slot in [0, 2] {
        let p = plugins::api_stack(&s.containers[&AT].items[slot]).unwrap();
        assert!(p.lore == ["§7Brewed at the smithy"] && p.components.as_ref().unwrap().contains("awkward"), "{p:?}");
    }

    let mut crafter = |items: &[&str]| {
        let list: Vec<String> = items.iter().enumerate().map(|(i, id)| item(i as u8, id, 1)).collect();
        s.set_block(AT[0], AT[1], AT[2] + 1, 0, true);
        works(&mut s, "crafter", &format!("{{Items:[{}]}}", list.join(",")), 1);
        s.set_block(AT[0], AT[1], AT[2] + 1, st("redstone_block", &[]), true);
        s.run(5);
        (items_on_ground(&s), s.containers[&AT].items.iter().filter(|i| !i.is_empty()).count())
    };
    assert_eq!(crafter(&["oak_log"]), (vec![("oak_planks", 4)], 0));
    assert_eq!(crafter(&["gunpowder", "sand", "gunpowder", "sand", "gunpowder", "sand", "gunpowder", "sand", "gunpowder"]), (vec![], 9));
}

/// The levels of the three buttons.
fn levels(s: &Sim, id: i32) -> [i32; 3] {
    let o = &s.players[&id].menu.work.offers;
    [o[0], o[1], o[2]]
}

fn put(s: &mut Sim, id: i32, slot: i16, what: ItemStack) {
    s.players.get_mut(&id).unwrap().inv.cursor = what;
    let (window, state_id) = (s.players[&id].menu.window, s.players[&id].inv.state_id);
    s.handle(ToGame::Click { id, window, state_id, slot, button: 0, mode: mode::PICKUP });
}

fn enchants(s: &ItemStack) -> Vec<(String, u8)> {
    plugins::api_stack(s).unwrap().enchantments.into_iter().map(|e| (e.id, e.level)).collect()
}

/// An enchanting table with this many shelves around it, and a player with it open.
fn at_a_table(s: &mut Sim, id: i32, shelves: usize) {
    for (x, z) in (-2..=2).flat_map(|x| [(x, -2), (x, 2)]).chain((-1..=1).flat_map(|z| [(-2, z), (2, z)])).take(shelves) {
        s.set_block(8 + x, -60, z, st("bookshelf", &[]), false);
    }
    s.set_block(8, -60, 0, st("enchanting_table", &[]), false);
    s.open_screen(id, MenuKind::Enchanting, [8, -60, 0]);
}

#[test]
fn enchanting_tables_offer_what_plugins_say() {
    let Some((mut s, id, mut rx)) = world("makes-table") else { return };
    s.players.get_mut(&id).unwrap().xp_level = 40;
    at_a_table(&mut s, id, 0);
    put(&mut s, id, 0, stack("stick", 1));
    assert_eq!(levels(&s, id), [1, 5, 0]);
    let knockback = enchant::by_key("minecraft:knockback").unwrap().id as i32;
    assert_eq!(s.players[&id].menu.work.offers[4..], [knockback, knockback, -1, 1, 3, -1]);
    put(&mut s, id, 1, stack("lapis_lazuli", 10));
    // The third offers nothing, the second is what it says.
    let window = s.players[&id].menu.window;
    s.handle(ToGame::Button { id, window, button: 2 });
    assert!(enchants(&s.players[&id].menu.own[0]).is_empty());
    s.handle(ToGame::Button { id, window, button: 1 });
    let p = &s.players[&id];
    assert_eq!(enchants(&p.menu.own[0]), [("minecraft:knockback".to_string(), 3)]);
    assert_eq!((p.xp_level, p.menu.own[1].count), (38, 8));
    // It has one now: nobody offers it anything more.
    assert_eq!(levels(&s, id), [0; 3]);

    // What the game offers itself stays as it is, and is what comes out.
    s.players.get_mut(&id).unwrap().menu.own[0] = ItemStack::EMPTY;
    put(&mut s, id, 0, stack("diamond_sword", 1));
    let w = s.players[&id].menu.work.clone();
    assert_eq!(w.offers, crate::game::menu::judge::usual_offers(w.seed, w.bookcases, &stack("diamond_sword", 1)));
    assert!(w.offers[0] > 0);
    let list = w.offered(0, &stack("diamond_sword", 1));
    assert!(list.contains(&(w.offers[4] as u16, w.offers[7])));
    s.handle(ToGame::Button { id, window, button: 0 });
    let got = enchants(&s.players[&id].menu.own[0]);
    assert_eq!(got.len(), list.len());

    // With books around it, and to a Bedrock player too.
    s.players.get_mut(&id).unwrap().menu.own[0] = ItemStack::EMPTY;
    at_a_table(&mut s, id, 15);
    drain(&mut rx);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("stick", 1));
    s.handle(ToGame::StackRequest { id, req: 1, actions: vec![StackAction::Move { count: 1, from: ReqSlot::Slot(0), to: ReqSlot::Menu(0) }] });
    assert_eq!(levels(&s, id), [1, 5, 30]);
    s.run_tick();
    let offers = drain(&mut rx).into_iter().find_map(|e| if let Event::EnchantOptions(o) = &*e { Some(o.clone()) } else { None }).expect("they are told");
    let fire = enchant::by_key("minecraft:fire_aspect").unwrap().id;
    assert_eq!(offers, [(0, 1, vec![(knockback as u16, 1)]), (1, 5, vec![(knockback as u16, 3)]), (2, 30, vec![(knockback as u16, 5), (fire, 1)])]);
}

#[test]
fn what_is_worn_down_need_not_break() {
    let Some((mut s, id, mut rx)) = world("makes-wear") else { return };
    let worn = |by: u16| {
        let mut p = stack("stone_pickaxe", 1);
        p.set_damage(p.max_damage() - by);
        p
    };
    s.run_tick();
    let mine = |s: &mut Sim, rx: &mut Rx| {
        s.set_block(AT[0], AT[1], AT[2], st("stone", &[]), false);
        s.destroy_block(id, AT[0], AT[1], AT[2]);
        assert_eq!(s.bs(AT), 0);
        s.run_tick();
        let held = s.players[&id].inv.slots[0].clone();
        let evs = drain(rx);
        let told = evs.iter().any(|e| matches!(&**e, Event::Message { text, overlay: true } if text.to_plain().contains("Your stone pickaxe needs mending.")));
        let broke = evs.iter().any(|e| matches!(&**e, Event::ItemBroke { .. }));
        (if held.is_empty() { 0 } else { held.max_damage() - held.damage() }, told, broke)
    };
    s.players.get_mut(&id).unwrap().inv.set(0, worn(3));
    s.players.get_mut(&id).unwrap().inv.selected = 0;
    drain(&mut rx);
    assert_eq!(mine(&mut s, &mut rx), (2, false, false));
    assert_eq!(mine(&mut s, &mut rx), (1, false, false));
    assert_eq!(mine(&mut s, &mut rx), (1, true, false));
    assert_eq!(mine(&mut s, &mut rx), (1, true, false));
    // More at once than it has left leaves it that last bit, wherever they put it since.
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(0, worn(5));
    damage_item(p, 0, 20);
    p.inv.slots.swap(0, 7);
    s.run_tick();
    drain(&mut rx);
    let p = &s.players[&id].inv.slots;
    assert!(p[0].is_empty() && p[7].max_damage() - p[7].damage() == 1);
    // Without the plugin it breaks.
    s.plugins.replace(None);
    s.run_tick();
    s.players.get_mut(&id).unwrap().inv.set(0, worn(1));
    assert_eq!(mine(&mut s, &mut rx), (0, false, true));
}

fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn kinds(s: &Sim) -> Vec<&'static str> {
    let mut all: Vec<&str> = s.mobs.list.values().filter(|m| !m.removed && m.t.name != "lightning_bolt").map(|m| m.t.name).collect();
    all.sort();
    all
}

#[test]
fn mobs_stay_what_they_are() {
    let Some((mut s, ..)) = world("makes-mobs") else { return };
    s.rules.set("fire_damage", 0);
    for mob in ["pig", "villager"] {
        s.console_command(&format!("summon {mob} 6.5 -60 0.5 {{NoAI:1b,Health:1000f}}"), false);
    }
    s.console_command("summon lightning_bolt 6.5 -60 0.5", false);
    run(&mut s, 4);
    assert_eq!(kinds(&s), ["villager", "zombified_piglin"]);
    s.mobs.list.retain(|_, m| m.ty == ty::VILLAGER);

    // A zombie's blow kills a villager for good, who would turn otherwise.
    s.console_command("difficulty hard", false);
    let v = *s.mobs.list.keys().next().unwrap();
    let z = s.summon("zombie", [7.5, -60.0, 0.5]).unwrap();
    s.mobs.list.get_mut(&v).unwrap().health = 1.0;
    s.hurt_mob(v, 50.0, crate::game::damage::DamageKind::MobAttack, Some(z));
    run(&mut s, 2);
    assert!(s.mobs.list.get(&v).is_none_or(|m| m.dead), "{:?}", kinds(&s));
    assert!(!kinds(&s).contains(&"zombie_villager"));
}

#[test]
fn dropped_items_vanish_when_plugins_let_them() {
    let Some((mut s, ..)) = world("makes-items") else { return };
    for item in ["diamond", "dirt"] {
        s.console_command(&format!("summon item 6.5 -60 0.5 {{Item:{{id:\"{item}\",count:3}},Age:5990s,PickupDelay:32767s}}"), false);
    }
    for _ in 0..20 {
        s.run_tick();
    }
    assert_eq!(items_on_ground(&s), [("diamond", 3)]);
    // It is as if it had just been dropped.
    assert!(s.entities.values().all(|e| e.age < 20));
}

#[test]
fn portals_tell_where_they_lead() {
    let Some((mut s, id, _rx)) = world("makes-portal") else { return };
    let portal = |s: &mut Sim, at: [i32; 3]| {
        for (w, h) in (-1..3).flat_map(|w| (-1..4).map(move |h| (w, h))) {
            let frame = w == -1 || w == 2 || h == -1 || h == 3;
            let state = if frame { st("obsidian", &[]) } else { st("nether_portal", &[("axis", "x")]) };
            s.set_block_flags([at[0] + w, at[1] + h, at[2]], state, update::fl::CLIENTS | update::fl::KNOWN_SHAPE);
        }
    };
    let at = |x, y, z, dimension| pl::BlockPos { x, y, z, dimension };
    s.enter_player(id);
    portal(&mut s, [0, -60, 0]);
    let there = at(0, -60, 0, pl::Dimension::Overworld);
    assert_eq!(s.plug_portal_exit(there).unwrap().map(|p| (p.x, p.y, p.z)), None);
    s.enter(Dim::Nether);
    portal(&mut s, [2, 64, 0]);
    s.enter(Dim::Overworld);
    let out = s.plug_portal_exit(there).unwrap().unwrap();
    assert_eq!((out.y, out.z, out.dimension), (64, 0, pl::Dimension::Nether));
    assert!((2..4).contains(&out.x));
    assert!(s.dim() == Dim::Overworld);
    let back = s.plug_portal_exit(out).unwrap().unwrap();
    assert_eq!((back.y, back.z, back.dimension), (-60, 0, pl::Dimension::Overworld));
    assert!(s.plug_portal_exit(at(0, 60, 0, pl::Dimension::TheEnd)).unwrap().is_none());
}
