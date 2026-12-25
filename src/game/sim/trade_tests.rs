//! Trading with villagers (sim/trading.rs, trade.rs, the merchant screen in menu/work.rs,
//! the trading parts of kinds/villager.rs and brain/village.rs) on the flat test world.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::piglin_tests::item;
use super::redstone_tests::sim;
use super::*;
use crate::game::inventory;
use crate::game::mob::kinds::villager;
use crate::game::mob::vehicle;
use crate::game::stats::{Stat, custom};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const GROUND: f64 = -60.0;

/// A farmer that buys 20 wheat for an emerald (16 times, 2 experience each). `extra` goes
/// into the villager's data (Xp keeps the job without a composter).
fn farmer(t: &mut Sim, at: [f64; 3], extra: &str) -> i32 {
    let s = format!(
        "{{PersistenceRequired:1b,VillagerData:{{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"}},Xp:1,\
         Offers:{{Recipes:[{{buy:{{id:\"minecraft:wheat\",count:20}},sell:{{id:\"minecraft:emerald\",count:1}},maxUses:16,xp:2,priceMultiplier:0.05f}}]}}{extra}}}"
    );
    t.summon_nbt("villager", at, &nbt(&s)).unwrap()
}

fn events(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn stat(t: &Sim, id: i32, which: u32) -> i32 {
    t.stat_value(id, Stat::custom(which))
}

fn offers(t: &Sim, v: i32) -> Vec<trade::Offer> {
    villager::offers(&t.mobs.list[&v]).to_vec()
}

fn slot(t: &Sim, p: i32, i: usize) -> (&'static str, u8) {
    let m = &t.players[&p].menu;
    let s = &m.own[i];
    (if s.is_empty() { "air" } else { s.info().name }, s.count)
}

fn click(t: &mut Sim, p: i32, slot: i16, mode: u8) {
    let (window, state_id) = (t.players[&p].menu.window, t.players[&p].inv.state_id);
    t.handle(ToGame::Click { id: p, window, state_id, slot, button: 0, mode });
}

fn orbs(t: &Sim) -> Vec<i16> {
    t.entities.values().filter_map(|e| if let Body::Xp { value, .. } = e.body { Some(value) } else { None }).collect()
}

fn setup(name: &str) -> (redstone_tests::TestSim, i32, Rx, i32) {
    let mut t = sim(name);
    calm(&mut t);
    let v = farmer(&mut t, [0.5, GROUND, 2.5], "");
    let (p, rx) = join(&mut t, [0.5, GROUND, 0.5]);
    (t, v, rx, p)
}

/// `AbstractVillager.teleport`.
#[test]
fn a_teleported_villager_stops_trading() {
    let (mut t, v, _rx, p) = setup("trade-teleport");
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    assert_eq!(villager::trading(&t.mobs.list[&v]), Some(p));
    t.console_command("tp @e[type=villager] 0.5 -60 1.5", false);
    assert_eq!(t.mobs.list[&v].pos[2], 1.5, "it went");
    assert_eq!(villager::trading(&t.mobs.list[&v]), None);
    assert_ne!(t.players[&p].menu.kind, MenuKind::Merchant, "its screen is closed");
}

/// `/data merge` on something whose screen is open: the trade goes on, with the new offers, and
/// new things in a cart are seen.
#[test]
fn data_written_behind_an_open_screen() {
    let (mut t, v, mut rx, p) = setup("trade-data");
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    t.console_command("data merge entity @e[type=villager,limit=1] {Offers:{Recipes:[{buy:{id:stick,count:1},sell:{id:coal,count:2}}]}}", false);
    let new = |rx: &mut Rx| events(rx).iter().filter(|e| matches!(&***e, Event::MerchantOffers { offers, .. } if offers[0].sell.info().name == "coal")).count();
    assert_eq!(new(&mut rx), 1);
    run(&mut t, 3);
    assert_eq!((villager::trading(&t.mobs.list[&v]), t.players[&p].menu.kind), (Some(p), MenuKind::Merchant));
    t.players.get_mut(&p).unwrap().inv.set(0, ItemStack::new(item("stick"), 4));
    t.handle(ToGame::SelectTrade { id: p, item: 0 });
    assert_eq!((slot(&t, p, 0), slot(&t, p, 2)), (("stick", 4), ("coal", 2)));

    t.console_command("summon chest_minecart 1.5 -60 1.5 {Items:[{Slot:0b,id:stone,count:5}]}", false);
    let cart = t.mobs.list.values().find(|m| m.t.name == "chest_minecart").unwrap().id;
    t.open_vehicle(p, cart);
    t.run_tick();
    events(&mut rx);
    assert_eq!(t.players[&p].menu.kind, MenuKind::Chest(3));
    t.console_command("data merge entity @e[type=chest_minecart,limit=1] {Items:[]}", false);
    t.run_tick();
    let told: Vec<_> = events(&mut rx).iter().filter_map(|e| if let Event::ScreenSlots { slots, .. } = &**e { Some(slots.iter().map(|s| s.0 as usize).collect::<Vec<_>>()) } else { None }).collect();
    assert_eq!(told, [[0]], "{:?} {:?}", t.players[&p].menu.kind, vehicle::chest(&t.mobs.list[&cart]).map(|c| c.items[0].count));
}

#[test]
fn a_farmer_opens_its_trades_and_buys_wheat() {
    let (mut t, v, mut rx, p) = setup("trade-buy");
    t.players.get_mut(&p).unwrap().inv.set(0, ItemStack::new(item("wheat"), 45));
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    assert_eq!(t.players[&p].menu.kind, MenuKind::Merchant);
    assert_eq!(villager::trading(&t.mobs.list[&v]), Some(p));
    assert_eq!(stat(&t, p, custom::TALKED_TO_VILLAGER), 1);
    let ev = events(&mut rx);
    // The screen is titled with the profession, and the offers follow it.
    let title = ev
        .iter()
        .find_map(|e| if let Event::OpenScreen { kind: MenuKind::Merchant, title, entity, .. } = &**e { Some((title.clone(), *entity)) } else { None });
    let (title, entity) = title.expect("no trading screen");
    assert_eq!(entity, Some(v));
    assert!(format!("{title:?}").contains("entity.minecraft.villager.farmer"), "{title:?}");
    let sent = ev.iter().find_map(|e| {
        if let Event::MerchantOffers { offers, level, xp, show_progress, can_restock, .. } = &**e {
            Some((offers.len(), *level, *xp, *show_progress, *can_restock))
        } else {
            None
        }
    });
    assert_eq!(sent, Some((1, 1, 1, true, true)));

    // Picking the trade moves what the inventory has of its price (up to a stack) into the
    // first payment slot; the emerald shows.
    t.handle(ToGame::SelectTrade { id: p, item: 0 });
    assert_eq!(slot(&t, p, 0), ("wheat", 45));
    assert_eq!(slot(&t, p, 2), ("emerald", 1));
    assert!(t.players[&p].inv.slots[0].is_empty());

    // Taking the emerald pays for it.
    click(&mut t, p, 2, inventory::mode::PICKUP);
    assert_eq!(t.players[&p].inv.cursor.info().name, "emerald");
    assert_eq!(slot(&t, p, 0), ("wheat", 25));
    assert_eq!(stat(&t, p, custom::TRADED_WITH_VILLAGER), 1);
    let o = &offers(&t, v)[0];
    assert_eq!(o.uses, 1);
    assert_eq!(villager::xp(&t.mobs.list[&v]), 3);
    // One orb of 3 to 6 experience, half a block up.
    let got = orbs(&t);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!((3..=6).contains(&got[0]), "{got:?}");

    // The villager gossips about the trade on its next step.
    run(&mut t, 1);
    assert_eq!(villager::reputation(&t.mobs.list[&v], t.players[&p].snap.uuid), 2);

    // Shift-clicking the result trades as long as the payment lasts: 25 wheat pay once more.
    t.players.get_mut(&p).unwrap().inv.set_cursor(ItemStack::EMPTY);
    click(&mut t, p, 2, inventory::mode::QUICK_MOVE);
    assert_eq!(offers(&t, v)[0].uses, 2);
    assert_eq!(stat(&t, p, custom::TRADED_WITH_VILLAGER), 2);
    assert_eq!(slot(&t, p, 0), ("wheat", 5));
    assert_eq!(slot(&t, p, 2), ("air", 0));
    let emeralds: u32 = t.players[&p].inv.slots.iter().filter(|s| !s.is_empty() && s.info().name == "emerald").map(|s| s.count as u32).sum();
    assert_eq!(emeralds, 1);

    // Closing the screen ends the trading.
    t.close_screen(p, false);
    assert_eq!(villager::trading(&t.mobs.list[&v]), None);
    assert_eq!(t.players[&p].menu.kind, MenuKind::Inventory);
    let wheat: u32 = t.players[&p].inv.slots.iter().filter(|s| !s.is_empty() && s.info().name == "wheat").map(|s| s.count as u32).sum();
    assert_eq!(wheat, 5);
}

#[test]
fn enough_experience_levels_a_villager_up_with_new_offers() {
    let mut t = sim("trade-level");
    calm(&mut t);
    let v = farmer(&mut t, [0.5, GROUND, 2.5], ",Xp:8");
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 0.5]);
    t.players.get_mut(&p).unwrap().inv.set(0, ItemStack::new(item("wheat"), 20));
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    t.handle(ToGame::SelectTrade { id: p, item: 0 });
    events(&mut rx);
    click(&mut t, p, 2, inventory::mode::PICKUP);
    let m = &t.mobs.list[&v];
    assert_eq!(villager::get(m).level, 2);
    assert_eq!(villager::xp(m), 10);
    assert!(m.effect(crate::game::effect::REGENERATION).is_some_and(|e| e.duration == 200));
    // The farmer's level 2 set adds two offers, and the screen gets the new list.
    let n = villager::offers(m).len();
    assert!(n >= 2, "{n}");
    let sent = events(&mut rx).iter().find_map(|e| if let Event::MerchantOffers { offers, level, .. } = &**e { Some((offers.len(), *level)) } else { None });
    assert_eq!(sent, Some((n, 2)));
    // Levelling up adds five to the orb.
    let got = orbs(&t);
    assert!(got.len() == 1 && (8..=11).contains(&got[0]), "{got:?}");
}

#[test]
fn gossip_and_hero_of_the_village_lower_prices() {
    let mut t = sim("trade-prices");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 0.5]);
    let u = t.players[&p].snap.uuid.as_u128();
    let target = format!("[I;{},{},{},{}]", (u >> 96) as u32 as i32, (u >> 64) as u32 as i32, (u >> 32) as u32 as i32, u as u32 as i32);
    let v = farmer(&mut t, [0.5, GROUND, 2.5], &format!(",Gossips:[{{Type:\"major_positive\",Target:{target},Value:20}}]"));
    // Reputation 5 * 20 = 100 takes floor(100 * 0.05) = 5 off the 20 wheat.
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    let menu_cost = |t: &Sim| t.players[&p].menu.work.trade.as_ref().unwrap().offers[0].cost_a().count;
    assert_eq!(menu_cost(&t), 15);
    t.close_screen(p, false);
    // Hero of the Village takes another 30% of the base price (6).
    t.players.get_mut(&p).unwrap().effects.push(crate::game::effect::Effect::new(crate::game::effect::HERO_OF_THE_VILLAGE, 1000, 0));
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    assert_eq!(menu_cost(&t), 9);
    assert_eq!(offers(&t, v)[0].special_price, -11);
}

#[test]
fn a_jobless_villager_or_a_baby_shakes_its_head() {
    let mut t = sim("trade-none");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 0.5]);
    let jobless = t.summon_nbt("villager", [0.5, GROUND, 2.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    t.interact_mob_at(p, jobless, 0, [0.0; 3]);
    assert_eq!(t.players[&p].menu.kind, MenuKind::Inventory);
    assert_eq!(t.mobs.list[&jobless].data.int(crate::game::mob::types_gen::meta::ABSTRACT_VILLAGER_UNHAPPY_COUNTER), 40);
    assert_eq!(stat(&t, p, custom::TALKED_TO_VILLAGER), 1);
    // The off hand neither counts nor shakes heads.
    t.interact_mob_at(p, jobless, 1, [0.0; 3]);
    assert_eq!(stat(&t, p, custom::TALKED_TO_VILLAGER), 1);
    let baby = farmer(&mut t, [2.5, GROUND, 2.5], ",Age:-24000");
    t.interact_mob_at(p, baby, 0, [0.0; 3]);
    assert_eq!(t.players[&p].menu.kind, MenuKind::Inventory);
    assert_eq!(t.mobs.list[&baby].data.int(crate::game::mob::types_gen::meta::ABSTRACT_VILLAGER_UNHAPPY_COUNTER), 40);
    assert_eq!(stat(&t, p, custom::TALKED_TO_VILLAGER), 1);
    // The counter runs down.
    run(&mut t, 5);
    assert_eq!(t.mobs.list[&baby].data.int(crate::game::mob::types_gen::meta::ABSTRACT_VILLAGER_UNHAPPY_COUNTER), 35);
}

#[test]
fn the_screen_closes_when_the_player_walks_off_or_the_villager_dies() {
    let (mut t, v, _rx, p) = setup("trade-close");
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    assert_eq!(t.players[&p].menu.kind, MenuKind::Merchant);
    // A second player cannot trade with a busy villager.
    let (q, _rq) = join(&mut t, [1.5, GROUND, 1.5]);
    t.interact_mob_at(q, v, 0, [0.0; 3]);
    assert_eq!(t.players[&q].menu.kind, MenuKind::Inventory);
    t.check_screens();
    assert_eq!(t.players[&p].menu.kind, MenuKind::Merchant);
    t.players.get_mut(&p).unwrap().snap.pos.z = -9.5;
    t.check_screens();
    assert_eq!(t.players[&p].menu.kind, MenuKind::Inventory);
    assert_eq!(villager::trading(&t.mobs.list[&v]), None);
    // Now the other player may; the villager's death closes their screen.
    t.interact_mob_at(q, v, 0, [0.0; 3]);
    assert_eq!(t.players[&q].menu.kind, MenuKind::Merchant);
    t.mobs.list.get_mut(&v).unwrap().health = 0.0;
    t.check_screens();
    assert_eq!(t.players[&q].menu.kind, MenuKind::Inventory);
}

#[test]
fn offers_are_drawn_once_and_kept_through_a_save() {
    let mut t = sim("trade-save");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 0.5]);
    let s = "{PersistenceRequired:1b,Xp:1,VillagerData:{profession:\"minecraft:librarian\",level:1,type:\"minecraft:plains\"}}";
    let v = t.summon_nbt("villager", [0.5, GROUND, 2.5], &nbt(s)).unwrap();
    assert!(villager::state(&t.mobs.list[&v]).is_some_and(|s| s.offers.is_none()));
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    let first = offers(&t, v);
    assert_eq!(first.len(), 2, "{first:?}");
    t.close_screen(p, false);
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    assert_eq!(offers(&t, v), first);
    t.close_screen(p, false);
    let mut saved = t.mob_nbt(v).unwrap();
    saved.remove("UUID");
    assert_eq!(saved.compound("Offers").and_then(|o| o.list("Recipes")).map(|l| l.len()), Some(2));
    // One without a trade has none to save.
    let idle = t.summon_nbt("villager", [0.5, GROUND, -1.5], &nbt("{}")).unwrap();
    t.interact_mob_at(p, idle, 0, [0.0; 3]);
    assert!(t.mob_nbt(idle).unwrap().compound("Offers").unwrap().0.is_empty());
    let again = t.summon_nbt("villager", [3.5, GROUND, 2.5], &saved).unwrap();
    assert_eq!(offers(&t, again), first);
}

#[test]
fn restocking_resets_uses_and_prices_follow_demand() {
    let mut t = sim("trade-restock");
    calm(&mut t);
    let v = farmer(&mut t, [0.5, GROUND, 2.5], "");
    villager::st(t.mobs.list.get_mut(&v).unwrap()).offers.as_mut().unwrap()[0].uses = 16;
    t.world.set_game_time(100);
    assert_eq!(t.with_mob(v, |m, cx| villager::should_restock(m, cx)), Some(true));
    t.with_mob(v, |m, cx| villager::restock(m, cx));
    let o = &offers(&t, v)[0];
    assert_eq!((o.uses, o.demand), (0, 16));
    // 20 + floor(20 * 16 * 0.05) = 36 wheat now.
    assert_eq!(o.cost_a().count, 36);
    let s = villager::state(&t.mobs.list[&v]).unwrap();
    assert_eq!(s.restocks_today, 1);
    // Not again for two minutes, and only when something sold.
    villager::st(t.mobs.list.get_mut(&v).unwrap()).offers.as_mut().unwrap()[0].uses = 1;
    assert_eq!(t.with_mob(v, |m, cx| villager::should_restock(m, cx)), Some(false));
    t.world.set_game_time(2600);
    assert_eq!(t.with_mob(v, |m, cx| villager::should_restock(m, cx)), Some(true));
}

#[test]
fn a_villager_shows_what_it_sells_for_the_item_a_player_holds() {
    let (mut t, v, _rx, p) = setup("trade-show");
    t.set_clock(crate::game::time::OVERWORLD, 1000);
    t.players.get_mut(&p).unwrap().inv.set(0, ItemStack::new(item("wheat"), 1));
    let shown = |t: &Sim| t.mobs.list[&v].equipment[crate::game::mob::slot::MAINHAND].id == item("emerald");
    let mut ok = false;
    for _ in 0..200 {
        run(&mut t, 1);
        if shown(&t) {
            ok = true;
            break;
        }
    }
    assert!(ok, "the villager never held up an emerald");
    // Nothing it buys in hand: it puts the emerald away.
    t.players.get_mut(&p).unwrap().inv.set(0, ItemStack::new(item("stone"), 1));
    run(&mut t, 2);
    assert!(t.mobs.list[&v].equipment[crate::game::mob::slot::MAINHAND].is_empty());
}

#[test]
fn the_java_offers_packet_reads_back() {
    let (t, v, _rx, _p) = setup("trade-java");
    let o = offers(&t, v);
    let mut b = Vec::new();
    trade::write_java_offers(&o, 1, 1, true, true, &mut b);
    let mut r = crate::net::buf::Reader::new(&b);
    assert_eq!(r.var().unwrap(), 1);
    assert_eq!(r.var().unwrap(), item("wheat") as i32);
    assert_eq!(r.var().unwrap(), 20);
    assert_eq!(r.var().unwrap(), 0, "no exact components");
    assert_eq!(ItemStack::read_java(&mut r).unwrap().info().name, "emerald");
    assert!(!r.bool().unwrap(), "no second cost");
    assert!(!r.bool().unwrap(), "in stock");
    assert_eq!([r.i32_be().unwrap(), r.i32_be().unwrap(), r.i32_be().unwrap(), r.i32_be().unwrap()], [0, 16, 2, 0]);
    assert_eq!(r.f32_be().unwrap(), 0.05);
    assert_eq!(r.i32_be().unwrap(), 0);
    assert_eq!((r.var().unwrap(), r.var().unwrap(), r.bool().unwrap(), r.bool().unwrap()), (1, 1, true, true));
    assert_eq!(r.remaining(), 0);
}

/// One Bedrock item stack request; true when the game accepted it.
fn request(t: &mut Sim, p: i32, rx: &mut Rx, req: i32, actions: Vec<inventory::StackAction>) -> bool {
    events(rx);
    t.handle(ToGame::StackRequest { id: p, req, actions });
    events(rx).iter().any(|e| matches!(&**e, Event::StackResponse { req: r, ok: true, .. } if *r == req))
}

#[test]
fn a_bedrock_player_pays_and_buys_with_a_trade_request() {
    use inventory::ReqSlot::{Created, Menu, Slot};
    use inventory::StackAction::{Consume, Move, Work};
    let (mut t, v, mut rx, p) = setup("trade-bedrock");
    t.players.get_mut(&p).unwrap().snap.edition = crate::game::Edition::Bedrock;
    t.players.get_mut(&p).unwrap().inv.set(0, ItemStack::new(item("wheat"), 45));
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    assert_eq!(t.players[&p].menu.kind, MenuKind::Merchant, "Bedrock players trade too");
    let ev = events(&mut rx);
    assert!(ev.iter().any(|e| matches!(&**e, Event::MerchantOffers { merchant, .. } if *merchant == v)));
    // BDS: the client puts the payment in the first ingredient slot itself...
    assert!(request(&mut t, p, &mut rx, -1, vec![Move { count: 20, from: Slot(0), to: Menu(0) }]));
    assert_eq!(slot(&t, p, 0), ("wheat", 20));
    // ...then buys: the offer (netId 1 = index 0), the payment used up, the result taken.
    let wrong = vec![Work(crate::game::menu::WorkReq::Trade(1, 1)), Consume { count: 20, from: Menu(0) }, Move { count: 1, from: Created, to: Slot(1) }];
    assert!(!request(&mut t, p, &mut rx, -3, wrong), "there is no second offer");
    let buy = vec![Work(crate::game::menu::WorkReq::Trade(0, 1)), Consume { count: 20, from: Menu(0) }, Move { count: 1, from: Created, to: Slot(1) }];
    assert!(request(&mut t, p, &mut rx, -5, buy));
    assert_eq!(slot(&t, p, 0), ("air", 0));
    let inv = &t.players[&p].inv;
    assert_eq!((inv.slots[1].info().name, inv.slots[1].count), ("emerald", 1));
    assert_eq!(inv.slots[0].count, 25);
    assert_eq!(offers(&t, v)[0].uses, 1);
    assert_eq!(villager::xp(&t.mobs.list[&v]), 3, "one experience it had and two from the trade");
    // Paying too little buys nothing.
    assert!(request(&mut t, p, &mut rx, -7, vec![Move { count: 5, from: Slot(0), to: Menu(0) }]));
    let buy = vec![Work(crate::game::menu::WorkReq::Trade(0, 1)), Consume { count: 5, from: Menu(0) }, Move { count: 1, from: Created, to: Slot(2) }];
    assert!(!request(&mut t, p, &mut rx, -9, buy));
    assert_eq!(slot(&t, p, 0), ("wheat", 5));
}
