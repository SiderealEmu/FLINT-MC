//! Trade screens and templates as plugins use them (`plugin_trades.rs`, `plugin_templates.rs`),
//! and the example plugin `market`.

use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::inventory::{ReqSlot, StackAction, mode};
use crate::game::menu::WorkReq;
use crate::game::mob::types_gen::id as ty;
use crate::game::trade;
use crate::plugin::{self as pl, Host, News, content::tests::with_test_blocks, own_names};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn world(name: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    s.rules.set("spawn_mobs", 0);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    drain(&mut rx);
    (s, id, rx)
}

fn stack(id: &str, count: u8) -> pl::ItemStack {
    pl::ItemStack { id: id.into(), count, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None }
}

fn offer(wants: (&str, u8), gives: (&str, u8)) -> pl::TradeOffer {
    pl::TradeOffer {
        wants: stack(wants.0, wants.1),
        also: None,
        gives: stack(gives.0, gives.1),
        uses: 0,
        max_uses: None,
        experience: false,
        villager_experience: 0,
        price_multiplier: 0.0,
    }
}

fn put(s: &mut Sim, id: i32, slot: usize, item: &pl::ItemStack) {
    let item = plugins::game_stack(item).unwrap();
    s.players.get_mut(&id).unwrap().inv.set(slot, item);
}

/// What a player has of an item (a plugin's too).
fn has(s: &Sim, id: i32, item: &str) -> u32 {
    let inv = &s.players[&id].inv;
    inv.slots.iter().chain([&inv.cursor]).filter_map(plugins::api_stack).filter(|i| i.id == item).map(|i| i.count as u32).sum()
}

fn click(s: &mut Sim, id: i32, slot: i16, mode: u8) {
    let (window, state_id) = (s.players[&id].menu.window, s.players[&id].inv.state_id);
    s.handle(ToGame::Click { id, window, state_id, slot, button: 0, mode });
}

/// The offers a client was sent, as (merchant, title, uses of each).
fn sent(rx: &mut Rx) -> Vec<(i32, String, Vec<i32>)> {
    let of = |e: &Arc<Event>| match &**e {
        Event::MerchantOffers { merchant, title, offers, .. } => {
            Some((*merchant, crate::text::Text(title.clone()).to_plain(), offers.iter().map(|o| o.uses).collect()))
        }
        _ => None,
    };
    drain(rx).iter().filter_map(of).collect()
}

/// The offers taken that plugins are yet to hear of.
fn taken(s: &Sim) -> Vec<(u32, u32)> {
    s.plugins.news.iter().filter_map(|n| if let News::Offer(_, _, menu, offer) = n { Some((*menu, *offer)) } else { None }).collect()
}

fn at(x: i32, y: i32, z: i32) -> pl::BlockPos {
    pl::BlockPos { dimension: pl::Dimension::Overworld, x, y, z }
}

#[test]
fn a_plugins_offers_are_traded_like_a_villagers() {
    let (mut s, id, mut rx) = world("trades-own");
    let twice = pl::TradeOffer {
        also: Some(stack("minecraft:stick", 2)),
        max_uses: Some(2),
        experience: true,
        ..offer(("minecraft:emerald", 3), ("minecraft:bow", 1))
    };
    let offers = [offer(("minecraft:emerald", 1), ("minecraft:bread", 6)), twice];
    let menu = s.open_trades("shop", id, "The Shop", &offers).unwrap();
    assert_eq!(sent(&mut rx), [(trade::NOBODY, "The Shop".into(), vec![0, 0])]);
    assert_eq!(s.plugin_menu(id), Some((menu, "shop")));
    s.run_tick();
    assert_eq!(s.players[&id].menu.kind, MenuKind::Merchant, "it stays open with nobody behind it");

    put(&mut s, id, 0, &stack("minecraft:emerald", 20));
    put(&mut s, id, 1, &stack("minecraft:stick", 9));
    s.handle(ToGame::SelectTrade { id, item: 1 });
    // Shift-click: as often as it goes, which is twice.
    click(&mut s, id, 2, mode::QUICK_MOVE);
    assert_eq!((has(&s, id, "minecraft:bow"), taken(&s)), (2, vec![(menu, 1), (menu, 1)]));
    assert_eq!(s.entities.values().filter(|e| matches!(e.body, Body::Xp { .. })).count(), 2);
    s.run_tick();
    assert!(taken(&s).is_empty(), "they heard");
    click(&mut s, id, 2, mode::QUICK_MOVE);
    assert_eq!(has(&s, id, "minecraft:bow"), 2, "sold out");

    // Only its plugin changes the offers.
    assert!(s.set_trades("other", id, &offers[..1]).is_err());
    s.set_trades("shop", id, &offers[..1]).unwrap();
    assert_eq!(sent(&mut rx), [(trade::NOBODY, "The Shop".into(), vec![0])]);
    s.handle(ToGame::SelectTrade { id, item: 0 });
    click(&mut s, id, 2, mode::PICKUP);
    assert_eq!((has(&s, id, "minecraft:bread"), taken(&s)), (6, vec![(menu, 0)]));
    // Its slots are no buttons and not the plugin's to fill.
    s.set_menu_item("shop", id, 0, Some(stack("minecraft:diamond", 64)));
    assert_eq!((has(&s, id, "minecraft:diamond"), s.menu_items("shop", id).len()), (0, 0));

    // What is left lying there goes back, and the last sale is told before the end.
    s.close_menu("shop", id);
    assert!(taken(&s).is_empty() && s.plugin_menu(id).is_none() && s.plugins.screens.menus.is_empty());
    assert_eq!((has(&s, id, "minecraft:emerald"), has(&s, id, "minecraft:stick")), (20 - 6 - 1, 9 - 4));
    assert!(s.set_trades("shop", id, &offers).is_err(), "it is closed");
}

#[test]
fn offers_with_a_mistake_are_refused() {
    let (mut s, id, _rx) = world("trades-wrong");
    let ok = offer(("minecraft:emerald", 1), ("minecraft:bread", 1));
    for wrong in [
        offer(("minecraft:cheese", 1), ("minecraft:bread", 1)),
        offer(("minecraft:emerald", 0), ("minecraft:bread", 1)),
        offer(("minecraft:emerald", 65), ("minecraft:bread", 1)),
        offer(("minecraft:emerald", 1), ("minecraft:iron_sword", 2)),
        pl::TradeOffer { also: Some(stack("minecraft:nothing", 1)), ..ok.clone() },
        pl::TradeOffer { price_multiplier: f32::NAN, ..ok.clone() },
    ] {
        assert!(s.open_trades("shop", id, "Shop", &[ok.clone(), wrong.clone()]).is_err(), "{wrong:?}");
    }
    assert!(s.open_trades("shop", id, "Shop", &vec![ok.clone(); 129]).is_err());
    assert!(s.open_trades("shop", id + 50, "Shop", &[ok]).is_err());
    assert_eq!(s.players[&id].menu.kind, MenuKind::Inventory);
}

#[test]
fn a_plugins_item_pays_only_where_it_is_asked_for() {
    let _content = with_test_blocks();
    let (mut s, id, _rx) = world("trades-items");
    const SHARD: &str = "flint_test:shard";
    let shard = plugins::game_stack(&stack(SHARD, 9)).unwrap();
    // What a client without the plugin takes the shard for.
    let carrier = format!("minecraft:{}", shard.info().name);
    let offers = [offer((&carrier, 1), ("minecraft:dirt", 1)), offer((SHARD, 2), ("minecraft:bread", 1))];
    s.open_trades("shop", id, "Shop", &offers).unwrap();
    s.players.get_mut(&id).unwrap().inv.set(0, shard);
    s.handle(ToGame::SelectTrade { id, item: 0 });
    click(&mut s, id, 2, mode::QUICK_MOVE);
    assert_eq!((has(&s, id, "minecraft:dirt"), has(&s, id, SHARD)), (0, 9));
    s.handle(ToGame::SelectTrade { id, item: 1 });
    click(&mut s, id, 2, mode::QUICK_MOVE);
    s.close_menu("shop", id);
    assert_eq!((has(&s, id, "minecraft:bread"), has(&s, id, SHARD)), (4, 1));
}

#[test]
fn a_bedrock_player_buys_from_a_plugin() {
    let (mut s, id, mut rx) = world("trades-bedrock");
    let menu = s.open_trades("shop", id, "Shop", &[offer(("minecraft:emerald", 2), ("minecraft:bread", 6))]).unwrap();
    put(&mut s, id, 0, &stack("minecraft:emerald", 7));
    drain(&mut rx);
    s.handle(ToGame::StackRequest {
        id,
        req: 1,
        actions: vec![
            StackAction::Move { count: 6, from: ReqSlot::Slot(0), to: ReqSlot::Menu(0) },
            StackAction::Work(WorkReq::Trade(0, 3)),
            StackAction::Consume { count: 6, from: ReqSlot::Menu(0) },
            StackAction::Move { count: 18, from: ReqSlot::Created, to: ReqSlot::Slot(5) },
        ],
    });
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::StackResponse { ok: true, .. })), "the request is granted");
    assert_eq!((has(&s, id, "minecraft:bread"), has(&s, id, "minecraft:emerald"), taken(&s).len()), (18, 1, 3));
    assert_eq!(taken(&s)[0], (menu, 0));
}

#[test]
fn plugins_read_and_change_what_villagers_sell() {
    let (mut s, id, mut rx) = world("trades-villager");
    s.console_command("summon villager 0.5 -60 2.5 {NoAI:1b,Xp:1,VillagerData:{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"}}", false);
    s.console_command("summon cow 5.5 -60 2.5 {NoAI:1b}", false);
    let of = |s: &Sim, kind: u16| s.mobs.list.values().find(|m| m.ty == kind).map(|m| m.id).unwrap();
    let (v, cow) = (of(&s, ty::VILLAGER), of(&s, ty::COW));
    let mut trades = s.villager_trades(v).unwrap();
    assert!(!trades.is_empty() && trades.iter().all(|t| t.uses == 0 && t.max_uses.is_some() && t.experience), "{trades:?}");
    assert!(s.villager_trades(cow).is_err() && s.villager_trades(999).is_err() && s.set_villager_trades(cow, &trades).is_err());

    s.interact_mob_at(id, v, 0, [0.0; 3]);
    drain(&mut rx);
    trades.insert(0, pl::TradeOffer { max_uses: Some(3), uses: 1, ..offer(("minecraft:dirt", 1), ("minecraft:diamond", 1)) });
    s.set_villager_trades(v, &trades).unwrap();
    let shown = sent(&mut rx);
    assert_eq!((shown[0].0, shown[0].2.len(), shown[0].2[0]), (v, trades.len(), 1), "the open screen shows them");
    put(&mut s, id, 0, &stack("minecraft:dirt", 9));
    s.handle(ToGame::SelectTrade { id, item: 0 });
    click(&mut s, id, 2, mode::QUICK_MOVE);
    assert_eq!((has(&s, id, "minecraft:diamond"), s.villager_trades(v).unwrap()[0].uses), (2, 3));
    assert!(taken(&s).is_empty(), "that is `on-trade`");

    // They go into the save as any other.
    let kept = mob::kinds::villager::offers(&s.mobs.list[&v]);
    assert_eq!(trade::offers_from_nbt(&trade::offers_to_nbt(kept)), kept);
    // With nothing to sell they stop.
    s.set_villager_trades(v, &[]).unwrap();
    assert_eq!((s.players[&id].menu.kind, s.villager_trades(v).unwrap().len()), (MenuKind::Inventory, 0));
}

#[test]
fn a_box_is_kept_as_a_template_and_put_down_turned() {
    let (mut s, _id, _rx) = world("templates");
    let oak = |facing: &str| st("oak_stairs", &[("facing", facing), ("half", "bottom"), ("shape", "straight"), ("waterlogged", "false")]);
    s.set_block(10, -60, 10, st("gold_block", &[]), true);
    s.set_block(12, -60, 10, oak("east"), true);
    s.console_command("summon armor_stand 11.5 -60 11.5 {NoGravity:1b}", false);
    s.save_template("shop", "stall/small", at(12, -59, 11), at(10, -60, 10), true).unwrap();
    let id = "shop:stall/small";
    assert!(s.templates().contains(&id.to_string()));
    assert_eq!(s.template_size(id).map(|v| (v.x, v.y, v.z)), Ok((3.0, 2.0, 2.0)));

    // A quarter clockwise, east is south.
    let mut blocks = s.template_blocks(id, pl::TemplateTurn::Right, pl::TemplateMirror::None).unwrap();
    assert_eq!(blocks.len(), 12, "with its air");
    blocks.retain(|(_, b)| b != "minecraft:air");
    let look = |b: &(pl::BlockPos, String)| ((b.0.x, b.0.y, b.0.z), b.1.split(',').next().unwrap().to_string());
    assert_eq!(
        blocks.iter().map(look).collect::<Vec<_>>(),
        [((0, 0, 0), "minecraft:gold_block".into()), ((0, 0, 2), "minecraft:oak_stairs[facing=south".into())]
    );

    let how = pl::TemplatePlacing { turn: pl::TemplateTurn::Right, mirror: pl::TemplateMirror::None, integrity: 1.0, entities: true };
    let stands = |s: &Sim| s.mobs.list.values().filter(|m| m.ty == ty::ARMOR_STAND).map(|m| m.pos.map(|v| v.floor() as i32)).collect::<Vec<_>>();
    s.place_template(id, at(-5, -60, 5), how).unwrap();
    assert_eq!((s.world.get_block(-5, -60, 5), s.world.get_block(-5, -60, 7)), (st("gold_block", &[]), oak("south")));
    assert_eq!(stands(&s), [[11, -60, 11], [-6, -60, 6]]);
    s.place_template(id, at(-20, -60, 5), pl::TemplatePlacing { entities: false, ..how }).unwrap();
    assert_eq!(stands(&s).len(), 2, "without who lives in it");
    s.place_template(id, at(-30, -60, 5), pl::TemplatePlacing { integrity: 0.0, ..how }).unwrap();
    assert_eq!(s.world.get_block(-30, -60, 5), st("air", &[]));

    assert!(s.place_template("shop:none", at(0, -60, 0), how).is_err() && s.place_template(id, at(100_000, -60, 0), how).is_err());
    assert!(s.place_template(id, at(0, -60, 0), pl::TemplatePlacing { integrity: 1.5, ..how }).is_err());
    for name in ["", "Stall", "a b", "../stall", "x:y"] {
        assert!(s.save_template("shop", name, at(0, -60, 0), at(1, -60, 1), false).is_err(), "{name:?}");
    }
    assert!(s.save_template("shop", "large", at(0, -60, 0), at(48, -60, 0), false).is_err());
    // Whoever made it need not say whose it is, and hears of it who looks for it among the structures.
    let before = own_names::asks(own_names::whose("shop"));
    s.place_template("stall/small", at(-30, -60, 12), how).unwrap();
    let said = s.place_structure("stall/small", at(-30, -60, 5));
    own_names::asks(before);
    assert_eq!(s.world.get_block(-30, -60, 12), st("gold_block", &[]));
    assert_eq!(said, Err("stall/small is a template and not a structure: `place-template` places it".into()));
    assert!(s.place_template("stall/small", at(-30, -60, 12), how).is_err());
    // It is a file of the world's, and gone when it is thrown away. Another's is not theirs.
    assert_eq!((s.remove_template("other", "stall/small"), s.remove_template("shop", "stall/small")), (Ok(false), Ok(true)));
    assert!(s.template_size(id).is_err() && !s.templates().contains(&id.to_string()));
    assert_eq!(s.remove_template("shop", "stall/small"), Ok(false));
    // The game's own are there too.
    assert!(s.template_blocks("minecraft:igloo/top", pl::TemplateTurn::None, pl::TemplateMirror::LeftRight).unwrap().len() > 50);
}

#[test]
fn trees_igloos_and_bone_meal_are_put_down() {
    let (mut s, _id, _rx) = world("templates-land");
    s.place_feature("minecraft:oak", at(8, -60, 8)).unwrap();
    assert_eq!(s.world.get_block(8, -60, 8), st("oak_log", &[("axis", "y")]));
    assert!(s.place_feature("minecraft:cheese", at(8, -60, 8)).is_err() && s.place_feature("oak", at(100_000, -60, 8)).is_err());
    assert!(s.place_structure("minecraft:cheese", at(0, -60, 0)).is_err());
    s.place_structure("minecraft:desert_pyramid", at(0, -60, 0)).unwrap();
    let changed = (0..21).flat_map(|x| (0..21).map(move |z| (x, z))).filter(|&(x, z)| s.world.get_block(x, -58, z) != st("air", &[])).count();
    assert!(changed > 20, "{changed} blocks of a pyramid");
    s.set_block(-9, -61, 8, st("farmland", &[("moisture", "7")]), true);
    s.set_block(-9, -60, 8, st("wheat", &[("age", "0")]), true);
    assert!(s.bone_meal(at(-9, -60, 8)));
    assert_ne!(s.world.get_block(-9, -60, 8), st("wheat", &[("age", "0")]));
    assert!(!s.bone_meal(at(-9, -55, 8)) && !s.bone_meal(at(100_000, -60, 8)));
}

/// What the market says, without colours.
fn said(rx: &mut Rx) -> Vec<String> {
    let of = |e: &Arc<Event>| if let Event::Message { text, .. } = &**e { Some(plugins::strip_codes(&text.to_plain())) } else { None };
    drain(rx).iter().filter_map(of).collect()
}

#[test]
fn the_market_sells_and_builds() {
    let (mut s, id, mut rx) = world("market");
    let Some(rt) = pl::runtime_tests::load("market", &["market"]) else { return };
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let command = |s: &mut Sim, line: &str| s.handle(ToGame::Command { id, line: line.into(), signed: None });
    // (Its coin is no item here: tests have content of their own. The scripted players trade.)
    command(&mut s, "market");
    assert_eq!(said(&mut rx), ["unknown item market:coin"]);
    s.set_block(2, -60, 4, st("gold_block", &[]), true);
    command(&mut s, "market save");
    assert_eq!(said(&mut rx), ["That is what a stall looks like"]);
    s.players.get_mut(&id).unwrap().snap.pos.x += 20.0;
    command(&mut s, "market build left");
    assert_eq!(said(&mut rx), ["A new stall is open"]);
}
