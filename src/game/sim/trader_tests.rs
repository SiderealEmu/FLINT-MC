//! Wandering traders and trader llamas (mob/kinds/wandering_trader.rs, trader_llama.rs,
//! mob/consume.rs, the trader parts of sim/trading.rs, the spawner in sim/mobs/traders.rs)
//! on the flat test world (players stand at y = -60 on grass).

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::piglin_tests::{item, watcher};
use super::redstone_tests::{sim, st};
use super::villager_tests::pen;
use super::*;
use crate::game::effect;
use crate::game::inventory;
use crate::game::mob::kinds::{villager, wandering_trader};
use crate::game::mob::types_gen::id as ty;
use crate::game::stats::{Stat, custom};
use crate::game::time::OVERWORLD;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const GROUND: f64 = -60.0;

fn events(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// The Java mob sounds among some events.
fn sounds(ev: &[Arc<Event>]) -> Vec<&'static str> {
    ev.iter().filter_map(|e| if let Event::MobSound { java, .. } = &**e { Some(*java) } else { None }).collect()
}

fn trader(t: &mut Sim, at: [f64; 3], extra: &str) -> i32 {
    t.summon_nbt("wandering_trader", at, &nbt(&format!("{{PersistenceRequired:1b{extra}}}"))).unwrap()
}

/// Run until the test holds (at most `ticks`).
fn run_until(t: &mut Sim, ticks: u32, mut test: impl FnMut(&Sim) -> bool) -> bool {
    for _ in 0..ticks {
        run(t, 1);
        if test(t) {
            return true;
        }
    }
    false
}

#[test]
fn a_wandering_trader_sells_from_its_own_sets_without_levels() {
    let mut t = sim("trader-sets");
    calm(&mut t);
    let v = trader(&mut t, [0.5, GROUND, 2.5], "");
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 0.5]);
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    assert_eq!(t.players[&p].menu.kind, MenuKind::Merchant);
    assert_eq!(villager::trading(&t.mobs.list[&v]), Some(p));
    assert_eq!(t.stat_value(p, Stat::custom(custom::TALKED_TO_VILLAGER)), 1);
    let ev = events(&mut rx);
    let title = ev.iter().find_map(|e| if let Event::OpenScreen { kind: MenuKind::Merchant, title, .. } = &**e { Some(title.clone()) } else { None });
    assert!(format!("{title:?}").contains("entity.minecraft.wandering_trader"), "{title:?}");
    // Two offers that buy things for emeralds, then two uncommon and five common ones that
    // sell for emeralds; level 1, no experience bar, no restocking.
    let sent = ev.iter().find_map(|e| {
        if let Event::MerchantOffers { offers, level, xp, show_progress, can_restock, .. } = &**e {
            Some((offers.to_vec(), *level, *xp, *show_progress, *can_restock))
        } else {
            None
        }
    });
    let (offers, level, xp, bar, restock) = sent.expect("no offers");
    assert_eq!((offers.len(), level, xp, bar, restock), (9, 1, 0, false, false));
    let emerald = item("emerald");
    assert!(offers[..2].iter().all(|o| o.sell.id == emerald), "{:?}", &offers[..2]);
    assert!(offers[2..].iter().all(|o| o.buy.item == emerald && o.sell.id != emerald), "{:?}", &offers[2..]);
    // Nobody's reputation changes its prices.
    assert!(offers.iter().all(|o| o.special_price == 0));
    // It never shakes its head.
    assert_eq!(t.mobs.list[&v].data.int(crate::game::mob::types_gen::meta::ABSTRACT_VILLAGER_UNHAPPY_COUNTER), 0);
}

#[test]
fn a_trade_with_a_wandering_trader_drops_an_orb_but_teaches_it_nothing() {
    let mut t = sim("trader-orb");
    calm(&mut t);
    let offers = "Offers:{Recipes:[{buy:{id:\"minecraft:emerald\",count:1},sell:{id:\"minecraft:lily_pad\",count:2},maxUses:5,xp:1,rewardExp:1b}]}";
    let v = trader(&mut t, [0.5, GROUND, 2.5], &format!(",{offers}"));
    let (p, _rx) = join(&mut t, [0.5, GROUND, 0.5]);
    t.players.get_mut(&p).unwrap().inv.set(0, ItemStack::new(item("emerald"), 3));
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    t.handle(ToGame::SelectTrade { id: p, item: 0 });
    let (window, state_id) = (t.players[&p].menu.window, t.players[&p].inv.state_id);
    t.handle(ToGame::Click { id: p, window, state_id, slot: 2, button: 0, mode: inventory::mode::PICKUP });
    assert_eq!(t.players[&p].inv.cursor.info().name, "lily_pad");
    let m = &t.mobs.list[&v];
    assert_eq!(villager::offers(m)[0].uses, 1);
    assert_eq!(villager::xp(m), 0);
    assert_eq!(villager::get(m).level, 1);
    assert_eq!(t.stat_value(p, Stat::custom(custom::TRADED_WITH_VILLAGER)), 1);
    let orbs: Vec<i16> = t.entities.values().filter_map(|e| if let Body::Xp { value, .. } = e.body { Some(value) } else { None }).collect();
    assert!(orbs.len() == 1 && (3..=6).contains(&orbs[0]), "{orbs:?}");
}

#[test]
fn a_wandering_trader_drinks_invisibility_at_dusk_and_milk_at_dawn() {
    let mut t = sim("trader-drink");
    calm(&mut t);
    t.set_clock(OVERWORLD, 18000);
    pen(&mut t, [-4, -4], [4, 4]);
    let (_p, mut rx) = join(&mut t, [0.5, GROUND, -6.5]);
    let v = trader(&mut t, [0.5, GROUND, 0.5], "");
    let potion = item("potion");
    assert!(
        run_until(&mut t, 5, |t| t.mobs.list[&v].equipment[crate::game::mob::slot::MAINHAND].id == potion && t.mobs.list[&v].is_using_item()),
        "it never took the potion"
    );
    events(&mut rx);
    // 32 ticks of drinking; then it is invisible for three minutes, its hand empty.
    assert!(run_until(&mut t, 40, |t| t.mobs.list[&v].effect(effect::INVISIBILITY).is_some()), "it never drank");
    let m = &t.mobs.list[&v];
    assert!(m.effect(effect::INVISIBILITY).is_some_and(|e| e.duration > 3590), "{:?}", m.effect(effect::INVISIBILITY));
    // The flag goes up at the end of the tick, so it may start on a second potion first, as
    // on vanilla.
    run(&mut t, 1);
    assert!(t.mobs.list[&v].invisible());
    let done = |t: &Sim| !t.mobs.list[&v].is_using_item() && t.mobs.list[&v].equipment[crate::game::mob::slot::MAINHAND].is_empty();
    assert!(run_until(&mut t, 40, done), "it never stopped drinking");
    run(&mut t, 2);
    let heard = sounds(&events(&mut rx));
    // Every fourth tick after the first seven (six times), once more when done, then the
    // goal's own sound.
    let times = |name: &str| heard.iter().filter(|s| **s == name).count();
    let rounds = times("entity.wandering_trader.disappeared");
    assert!((1..=2).contains(&rounds), "{heard:?}");
    assert_eq!(times("entity.wandering_trader.drink_potion"), 7 * rounds, "{heard:?}");
    // Not again while it is invisible.
    run(&mut t, 20);
    assert!(!t.mobs.list[&v].is_using_item());

    // Morning: milk takes the invisibility away.
    t.set_clock(OVERWORLD, 1000);
    let milk = item("milk_bucket");
    assert!(run_until(&mut t, 5, |t| t.mobs.list[&v].equipment[crate::game::mob::slot::MAINHAND].id == milk), "it never took the milk");
    assert!(run_until(&mut t, 40, |t| t.mobs.list[&v].effects.is_empty()), "the milk did nothing");
    // A second bucket, for the same reason.
    run(&mut t, 1);
    assert!(!t.mobs.list[&v].invisible());
    assert!(run_until(&mut t, 40, done), "it never stopped drinking");
    run(&mut t, 2);
    let heard = sounds(&events(&mut rx));
    assert!(heard.contains(&"entity.wandering_trader.drink_milk"), "{heard:?}");
    assert!(heard.contains(&"entity.wandering_trader.reappeared"), "{heard:?}");
    run(&mut t, 20);
    assert!(done(&t), "it drinks no more once it is seen");
}

#[test]
fn a_wandering_trader_waits_for_a_trade_to_end_before_it_leaves() {
    let mut t = sim("trader-despawn");
    calm(&mut t);
    let v = trader(&mut t, [0.5, GROUND, 2.5], ",DespawnDelay:5,wander_target:[I;0,-60,2]");
    let (p, _rx) = join(&mut t, [0.5, GROUND, 0.5]);
    // Its save keeps the delay and the target.
    let c = crate::game::mob::save::save(&t.mobs.list[&v]);
    assert_eq!(c.int("DespawnDelay"), Some(5));
    assert!(matches!(c.get("wander_target"), Some(crate::nbt::Tag::IntArray(a)) if a[..] == [0, -60, 2]));
    let back = crate::game::mob::save::load(&c, 99).unwrap();
    assert_eq!(wandering_trader::despawn_delay(&back), 5);
    t.interact_mob_at(p, v, 0, [0.0; 3]);
    assert_eq!(villager::trading(&t.mobs.list[&v]), Some(p));
    run(&mut t, 10);
    assert!(t.mobs.list.contains_key(&v), "it left in the middle of a trade");
    assert_eq!(wandering_trader::despawn_delay(&t.mobs.list[&v]), 5);
    t.close_screen(p, false);
    run(&mut t, 4);
    assert!(t.mobs.list.contains_key(&v));
    run(&mut t, 1);
    assert!(!t.mobs.list.contains_key(&v), "it never left");
}

#[test]
fn a_wandering_trader_walks_to_its_wander_target_and_forgets_it_there() {
    let mut t = sim("trader-wander");
    calm(&mut t);
    watcher(&mut t, [0.5, GROUND, -3.5]);
    let v = trader(&mut t, [0.5, GROUND, 0.5], ",wander_target:[I;24,-60,0]");
    let arrived = run_until(&mut t, 600, |t| villager::state(&t.mobs.list[&v]).is_some_and(|s| s.wander_target.is_none()));
    assert!(arrived, "it never got there");
    let pos = t.mobs.list[&v].pos;
    let d2 = (pos[0] - 24.5).powi(2) + (pos[2] - 0.5).powi(2);
    assert!(d2 < 3.0 * 3.0, "{pos:?}");
}

#[test]
fn trader_llamas_leave_with_their_trader_and_take_the_lead() {
    let mut t = sim("trader-llamas");
    calm(&mut t);
    watcher(&mut t, [0.5, GROUND, -3.5]);
    let v = trader(&mut t, [0.5, GROUND, 2.5], ",DespawnDelay:6");
    let llama = t.summon("trader_llama", [2.5, GROUND, 2.5]).unwrap();
    t.leash_to(llama, v);
    // A loose one counts down on its own.
    let loose = t.summon_nbt("trader_llama", [-2.5, GROUND, 2.5], &nbt("{DespawnDelay:3}")).unwrap();
    run(&mut t, 2);
    assert!(t.mobs.list.contains_key(&loose));
    run(&mut t, 1);
    assert!(!t.mobs.list.contains_key(&loose), "the loose llama stayed");
    // The llama reads the delay its trader is left with and goes a tick before it.
    run(&mut t, 2);
    assert!(t.mobs.list.contains_key(&v) && !t.mobs.list.contains_key(&llama), "its llama stayed");
    run(&mut t, 1);
    assert!(!t.mobs.list.contains_key(&v), "the trader stayed");
    // Its lead went with it rather than falling.
    let leads = t.entities.values().filter(|e| matches!(&e.body, Body::Item { stack, .. } if stack.id == item("lead"))).count();
    assert_eq!(leads, 0);
}

#[test]
fn the_spawner_brings_a_trader_and_two_llamas_to_the_meeting_point() {
    let mut t = sim("trader-spawn");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [8.5, GROUND, 8.5]);
    let _ = p;
    // Without a meeting point, near the player.
    let v = (0..20).find_map(|_| t.wandering_trader_near([8, -60, 8])).expect("no trader came");
    let m = &t.mobs.list[&v];
    assert_eq!(m.ty, ty::WANDERING_TRADER);
    assert_eq!(wandering_trader::despawn_delay(m), 48000);
    assert_eq!(villager::state(m).unwrap().wander_target, Some([8, -60, 8]));
    assert_eq!(m.home, Some(([8, -60, 8], 16)));
    assert_eq!(m.spawn_reason, crate::game::mob::SpawnReason::Event);
    assert!(!m.is_baby());
    let llamas: Vec<&crate::game::mob::Mob> = t.mobs.list.values().filter(|l| l.ty == ty::TRADER_LLAMA).map(|l| &**l).collect();
    assert!(!llamas.is_empty() && llamas.len() <= 2, "{}", llamas.len());
    for l in &llamas {
        assert_eq!(l.leash.as_ref().and_then(|l| l.holder()), Some(v));
        assert!(!l.is_baby());
        let d = ((l.pos[0] - m.pos[0]).powi(2) + (l.pos[2] - m.pos[2]).powi(2)).sqrt();
        assert!(d <= 6.0, "{d}");
    }

    // A bell within 48 blocks is where it heads instead. Its column's points of interest are
    // read on a thread: give a slow disk real time, not only ticks.
    let bell = [-10, -60, 4];
    for _ in 0..400 {
        run(&mut t, 1);
        if t.mobs.poi.is_loaded(-1, 0) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    t.set_and_update(bell, st("bell", &[]));
    t.mobs.poi.apply_changes();
    assert!(run_until(&mut t, 400, |t| t.mobs.poi.kind_at(bell).is_some()), "the bell never became a meeting point");
    let v = (0..20).find_map(|_| t.wandering_trader_near([8, -60, 8])).expect("no trader came");
    assert_eq!(villager::state(&t.mobs.list[&v]).unwrap().wander_target, Some(bell));
    assert_eq!(t.mobs.list[&v].home, Some((bell, 16)));
}

#[test]
fn the_spawner_counts_down_a_day_and_keeps_its_count_in_the_world() {
    let mut t = sim("trader-countdown");
    t.rules.set("spawn_mobs", 1);
    // No players: a roll that comes up counts as done for the day.
    for _ in 0..1200 {
        t.tick_trader_spawner();
    }
    assert_eq!(t.trader_data(), super::mobs::TraderData { spawn_delay: 24000 - 1200, spawn_chance: 25 });
    t.save_mobs(false);
    let saved = crate::world::read_gzip_nbt(&t.world.dir.join("data/minecraft/wandering_trader.dat")).unwrap();
    assert_eq!(saved.compound("data").and_then(|d| d.int("spawn_delay")), Some(22800));
    for _ in 0..1200 * 19 {
        t.tick_trader_spawner();
    }
    let d = t.trader_data();
    // At the end of the day: a new day, and the chance either went up or the roll came up.
    assert_eq!(d.spawn_delay, 24000);
    assert!(d.spawn_chance == 25 || d.spawn_chance == 50, "{d:?}");
    // The rule turns it off.
    t.rules.set("spawn_wandering_traders", 0);
    for _ in 0..1200 {
        t.tick_trader_spawner();
    }
    assert_eq!(t.trader_data().spawn_delay, 24000);
}
