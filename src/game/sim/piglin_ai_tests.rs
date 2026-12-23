//! Piglins (mob/kinds/piglin.rs) on the flat test world (players stand at y = -60 on
//! grass). The test world is the Overworld, where a piglin turns into a zombified piglin
//! after 15 seconds: the piglins of most tests are immune. `summon_nbt` skips the spawn
//! rolls, so those piglins are grown, empty-handed and ready to hunt.

use super::brain_tests::{blows, calm, flat_dist, nbt, of_type, run};
use super::environment_tests::join;
use super::piglin_tests::{item, watcher};
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::brain::{Activity, Mem};
use crate::game::mob::kinds::{piglin, piglin_base};
use crate::game::mob::slot;
use crate::game::mob::types_gen::{attr, id as ty, meta};

const PIGLIN: &str = "{PersistenceRequired:1b,IsImmuneToZombification:1b}";
const BABY: &str = "{PersistenceRequired:1b,IsImmuneToZombification:1b,IsBaby:1b}";
const STILL_HOGLIN: &str = "{PersistenceRequired:1b,IsImmuneToZombification:1b,NoAI:1b}";

fn grown(t: &mut Sim, pos: [f64; 3]) -> i32 {
    t.summon_nbt("piglin", pos, &nbt(PIGLIN)).unwrap()
}

fn give(t: &mut Sim, id: i32, s: usize, name: &str) {
    t.mobs.list.get_mut(&id).unwrap().set_item(s, ItemStack::new(item(name), 1));
}

/// Drop `count` of an item at a spot, ready to be picked up.
fn drop_at(t: &mut Sim, name: &str, count: u8, pos: [f64; 3]) -> i32 {
    t.spawn_entity(pos, [0.0; 3], Body::Item { stack: ItemStack::new(item(name), count), pickup_delay: 0 })
}

/// The stacks lying about, oldest first.
fn lying(t: &Sim) -> Vec<(&'static str, u8)> {
    let mut v: Vec<(i32, &'static str, u8)> = t
        .entities
        .iter()
        .filter_map(|(id, e)| if let Body::Item { stack, .. } = &e.body { Some((*id, stack.info().name, stack.count)) } else { None })
        .collect();
    v.sort();
    v.into_iter().map(|x| (x.1, x.2)).collect()
}

fn held(t: &Sim, id: i32, s: usize) -> &'static str {
    let st = &t.mobs.list[&id].equipment[s];
    if st.is_empty() { "" } else { st.info().name }
}

fn carried(t: &Sim, id: i32) -> Vec<(&'static str, u8)> {
    piglin::inventory(&t.mobs.list[&id]).iter().map(|s| (s.info().name, s.count)).collect()
}

/// A survival player in a golden helmet: piglins leave them alone.
fn gilded(t: &mut Sim, pos: [f64; 3]) -> (i32, tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) {
    let (p, rx) = join(t, pos);
    t.players.get_mut(&p).unwrap().inv.set(inventory::HEAD, ItemStack::new(item("golden_helmet"), 1));
    (p, rx)
}

/// Run a tick with the given mobs held where they are.
fn run_holding(t: &mut Sim, ticks: u32, hold: &[(i32, [f64; 3])]) {
    for _ in 0..ticks {
        run(t, 1);
        for (id, pos) in hold {
            if let Some(m) = t.mobs.list.get_mut(id) {
                m.pos = *pos;
            }
        }
    }
}

#[test]
fn piglins_spawn_grown_or_small_armed_and_sometimes_in_gold() {
    let mut t = sim("piglin-spawn");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 0.5]);
    let (mut babies, mut crossbows, mut swords, mut spears, mut gold) = (0, 0, 0, 0, 0);
    for i in 0..300 {
        let id = t.summon("piglin", [(i % 5) as f64 + 2.5, -60.0, 2.5]).unwrap();
        let m = &t.mobs.list[&id];
        assert_eq!(m.max_health(), 16.0);
        assert!((600..=2400).contains(&m.ai.mind.ttl(Mem::HuntedRecently)), "no hunt for 30 to 120 seconds: {}", m.ai.mind.ttl(Mem::HuntedRecently));
        let worn = [slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET].iter().filter(|&&s| !m.equipment[s].is_empty()).count();
        if m.is_baby() {
            babies += 1;
            assert!(m.data.bool(meta::PIGLIN_BABY));
            assert!(m.equipment[slot::MAINHAND].is_empty() && worn == 0, "a baby comes with nothing");
            assert_eq!(m.b.dimensions(m), (0.49, 0.98, 0.78));
            assert!((m.attrs.get(attr::MOVEMENT_SPEED) - 0.35_f32 as f64 * (1.0 + 0.2_f32 as f64)).abs() < 1e-9, "a fifth faster");
        } else {
            match held(&t, id, slot::MAINHAND) {
                "crossbow" => crossbows += 1,
                "golden_sword" => swords += 1,
                "golden_spear" => spears += 1,
                other => panic!("a grown piglin holds {other:?}"),
            }
            gold += worn;
            assert!(
                [slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET]
                    .iter()
                    .all(|&s| m.equipment[s].is_empty() || m.equipment[s].info().name.starts_with("golden_"))
            );
        }
        t.mobs.list.remove(&id);
    }
    let adults = 300 - babies;
    assert!((30..=95).contains(&babies), "about one in five is a baby: {babies}");
    assert!((crossbows as i32 - adults / 2).abs() < 45, "half hold crossbows: {crossbows} of {adults}");
    assert!(swords > spears * 2, "spears are rare: {swords} swords, {spears} spears");
    assert!((40..=170).contains(&gold), "each piece of gold armour one time in ten: {gold}");
}

#[test]
fn piglins_attack_players_who_wear_no_gold() {
    let mut t = sim("piglin-attack");
    calm(&mut t);
    t.s.difficulty = 2; // on easy a blow does less
    let (p, mut rx) = join(&mut t, [1.5, -60.0, 0.5]);
    let g = grown(&mut t, [0.5, -60.0, 0.5]);
    give(&mut t, g, slot::MAINHAND, "golden_sword");
    let hits = blows(&mut t, g, p, &mut rx, 3);
    assert_eq!(hits.len(), 3, "it kept hitting: {hits:?}");
    // Five of its own and three for the sword.
    assert!(hits.iter().all(|h| h.1 == 8.0), "{hits:?}");
    let gaps: Vec<u32> = hits.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.iter().all(|&g| g >= 20), "a second between blows: {gaps:?}");
    let m = &t.mobs.list[&g];
    assert!(m.target == Some(p) && m.ai.mind.is_active(Activity::Fight) && m.aggressive(), "it fights and shows it");
    assert_eq!(m.ai.mind.entity(Mem::NearestTargetablePlayerNotWearingGold), Some(p));
    // A piece of gold armour makes peace.
    t.players.get_mut(&p).unwrap().inv.set(inventory::FEET, ItemStack::new(item("golden_boots"), 1));
    run_holding(&mut t, 45, &[(g, [0.5, -60.0, 0.5])]);
    let m = &t.mobs.list[&g];
    assert!(m.target.is_none() && m.ai.mind.is_active(Activity::Idle) && !m.aggressive(), "back to idling");
    assert_eq!(m.ai.mind.entity(Mem::NearestTargetablePlayerNotWearingGold), None);
    // A baby never starts a fight.
    t.players.get_mut(&p).unwrap().inv.set(inventory::FEET, ItemStack::EMPTY);
    t.mobs.list.remove(&g);
    let b = t.summon_nbt("piglin", [0.5, -60.0, 0.5], &nbt(BABY)).unwrap();
    run_holding(&mut t, 60, &[(b, [0.5, -60.0, 0.5])]);
    let m = &t.mobs.list[&b];
    assert_eq!(m.ai.mind.entity(Mem::NearestTargetablePlayerNotWearingGold), Some(p), "it sees the player has no gold");
    assert!(m.target.is_none() && !m.aggressive(), "and leaves it at that");
    assert_eq!(t.players[&p].health, 20.0);
}

#[test]
fn piglins_barter_gold_ingots() {
    let mut t = sim("piglin-barter");
    calm(&mut t);
    let (p, _rx) = gilded(&mut t, [0.5, -60.0, 4.5]);
    let g = grown(&mut t, [0.5, -60.0, 0.5]);
    give(&mut t, g, slot::MAINHAND, "golden_sword");
    // Three ingots lying three blocks off: it walks over and takes one.
    drop_at(&mut t, "gold_ingot", 3, [3.5, -60.0, 0.5]);
    let mut took = None;
    for tick in 0..400 {
        run(&mut t, 1);
        if held(&t, g, slot::OFFHAND) == "gold_ingot" {
            took = Some(tick);
            break;
        }
    }
    assert!(took.is_some(), "it went for the gold: {:?}", t.mobs.list[&g].pos);
    let m = &t.mobs.list[&g];
    assert_eq!(m.equipment[slot::OFFHAND].count, 1, "one ingot at a time");
    assert_eq!(lying(&t), vec![("gold_ingot", 2)]);
    assert!(m.ai.mind.has(Mem::AdmiringItem), "it admires it");
    assert_eq!(m.drop_chances[slot::OFFHAND], 2.0, "and would drop it if killed");
    run(&mut t, 2);
    let m = &t.mobs.list[&g];
    assert!(m.ai.mind.is_active(Activity::AdmireItem));
    assert!(m.data.snapshot().admiring, "Bedrock is told it holds gold");
    // Six seconds later something from the bartering table flies towards the player.
    let mut bartered = None;
    for tick in 0..200 {
        run(&mut t, 1);
        if lying(&t).iter().any(|s| s.0 != "gold_ingot") {
            bartered = Some(tick);
            break;
        }
    }
    let bartered = bartered.expect("it bartered");
    assert!((110..=125).contains(&bartered), "after six seconds of looking: {bartered}");
    let at = t.mobs.list[&g].pos;
    let (thrown, vel, from) = t
        .entities
        .values()
        .find_map(|e| match &e.body {
            Body::Item { stack, pickup_delay } if stack.info().name != "gold_ingot" => {
                assert_eq!(*pickup_delay, 10);
                Some((stack.clone(), e.vel, e.pos))
            }
            _ => None,
        })
        .unwrap();
    let table = [
        "enchanted_book",
        "iron_boots",
        "potion",
        "splash_potion",
        "iron_nugget",
        "ender_pearl",
        "dried_ghast",
        "string",
        "quartz",
        "obsidian",
        "crying_obsidian",
        "fire_charge",
        "leather",
        "soul_sand",
        "nether_brick",
        "spectral_arrow",
        "gravel",
        "blackstone",
    ];
    assert!(table.contains(&thrown.info().name), "from the bartering table: {}", thrown.info().name);
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
    assert!((speed - 0.3_f32 as f64).abs() < 1e-6, "thrown at 0.3 a tick: {speed}");
    let to_player = [0.5 - at[0], 1.0, 4.5 - at[2]];
    let dot = vel[0] * to_player[0] + vel[1] * to_player[1] + vel[2] * to_player[2];
    let len = (to_player[0] * to_player[0] + to_player[1] * to_player[1] + to_player[2] * to_player[2]).sqrt();
    assert!(dot / (speed * len) > 0.999, "at the player: {vel:?}");
    assert!((from[1] - (at[1] + 1.79_f32 as f64 - 0.3_f32 as f64)).abs() < 1e-6, "from its hand: {from:?}");
    // It goes on until the ingots are gone: three ingots, three throws. It is kept by the
    // ingots: as in vanilla, a piglin that has just bartered is idle for one tick before it
    // picks up the next ingot, may set off on a stroll then and walk on while it admires
    // the ingot, and gold more than nine blocks away it leaves lying.
    let mut done = false;
    for _ in 0..800 {
        run_holding(&mut t, 1, &[(g, [3.5, -60.0, 0.5])]);
        if !lying(&t).iter().any(|s| s.0 == "gold_ingot") && held(&t, g, slot::OFFHAND).is_empty() {
            done = true;
            break;
        }
    }
    assert!(done, "all ingots bartered: {:?}", lying(&t));
    assert_eq!(lying(&t).len(), 3, "{:?}", lying(&t));
    assert!(carried(&t, g).is_empty(), "ingots are spent, not kept");
    // Handing it an ingot works too, and takes one from a survival player's hand.
    let sel = t.players[&p].inv.selected;
    t.players.get_mut(&p).unwrap().inv.set(sel, ItemStack::new(item("gold_ingot"), 5));
    t.mobs.list.get_mut(&g).unwrap().pos = [0.5, -60.0, 2.5];
    t.interact_mob(p, g, 0);
    assert_eq!(held(&t, g, slot::OFFHAND), "gold_ingot");
    assert_eq!(t.players[&p].inv.slots[sel].count, 4);
    t.interact_mob(p, g, 0);
    assert_eq!(t.players[&p].inv.slots[sel].count, 4, "not a second one while it admires the first");
    // Hit by a player it loses the ingot, gives nothing for it, and is put off gold for
    // twenty seconds.
    let before = lying(&t).len();
    t.hurt_mob(g, 1.0, DamageKind::PlayerAttack, Some(p));
    let m = &t.mobs.list[&g];
    assert!(m.equipment[slot::OFFHAND].is_empty() && !m.ai.mind.has(Mem::AdmiringItem));
    assert!((390..=400).contains(&m.ai.mind.ttl(Mem::AdmiringDisabled)), "{}", m.ai.mind.ttl(Mem::AdmiringDisabled));
    assert_eq!(lying(&t).len(), before, "nothing was thrown");
    t.interact_mob(p, g, 0);
    assert_eq!(t.players[&p].inv.slots[sel].count, 4, "it takes no gold now");
    assert_eq!(t.mobs.list[&g].ai.mind.uuid(Mem::AngryAt), Some(t.players[&p].snap.uuid), "gold helmet or not, it is angry now");
}

#[test]
fn piglins_keep_other_gold_stow_nuggets_and_eat_pork() {
    let mut t = sim("piglin-items");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 6.5]);
    let home = [0.5, -60.0, 0.5];
    let g = grown(&mut t, home);
    give(&mut t, g, slot::MAINHAND, "golden_sword");
    // A golden helmet at its feet: admired for six seconds, then worn.
    drop_at(&mut t, "golden_helmet", 1, home);
    run_holding(&mut t, 2, &[(g, home)]);
    assert_eq!(held(&t, g, slot::OFFHAND), "golden_helmet");
    assert!(t.mobs.list[&g].ai.mind.has(Mem::AdmiringItem));
    run_holding(&mut t, 125, &[(g, home)]);
    assert_eq!((held(&t, g, slot::OFFHAND), held(&t, g, slot::HEAD)), ("", "golden_helmet"), "it put the helmet on");
    // A block of gold it cannot wear goes into its inventory.
    drop_at(&mut t, "gold_block", 1, home);
    run_holding(&mut t, 2, &[(g, home)]);
    assert_eq!(held(&t, g, slot::OFFHAND), "gold_block");
    run_holding(&mut t, 125, &[(g, home)]);
    assert_eq!((held(&t, g, slot::OFFHAND), carried(&t, g)), ("", vec![("gold_block", 1)]));
    // Gold nuggets are taken by the stack, without admiring.
    drop_at(&mut t, "gold_nugget", 40, home);
    run_holding(&mut t, 2, &[(g, home)]);
    assert_eq!(carried(&t, g), vec![("gold_block", 1), ("gold_nugget", 40)]);
    assert!(lying(&t).is_empty() && held(&t, g, slot::OFFHAND).is_empty());
    // Pork is eaten one piece every ten seconds.
    drop_at(&mut t, "porkchop", 2, home);
    run_holding(&mut t, 3, &[(g, home)]);
    assert_eq!(lying(&t), vec![("porkchop", 1)]);
    assert!(t.mobs.list[&g].ai.mind.has(Mem::AteRecently));
    run_holding(&mut t, 100, &[(g, home)]);
    assert_eq!(lying(&t), vec![("porkchop", 1)], "it is not hungry yet");
    run_holding(&mut t, 110, &[(g, home)]);
    assert!(lying(&t).is_empty(), "the second piece went ten seconds later");
    assert_eq!(carried(&t, g).len(), 2, "eaten, not kept");
    // Soul torches repel it, and a stick is no better than its sword.
    drop_at(&mut t, "soul_torch", 1, home);
    drop_at(&mut t, "stick", 1, home);
    run_holding(&mut t, 40, &[(g, home)]);
    assert_eq!(lying(&t), vec![("soul_torch", 1), ("stick", 1)]);
    // It is saved with what it carries.
    let c = crate::game::mob::save::save(&t.mobs.list[&g]);
    assert_eq!(c.list("Inventory").map(|l| l.len()), Some(2));
    assert_eq!((c.int("IsBaby"), c.int("CannotHunt")), (Some(0), Some(0)));
    // Killed, it drops all of it.
    t.entities.clear();
    t.hurt_mob(g, 100.0, DamageKind::Generic, None);
    run(&mut t, 25);
    let left = lying(&t);
    for want in [("gold_block", 1), ("gold_nugget", 40), ("golden_helmet", 1)] {
        assert!(left.contains(&want), "{want:?} in {left:?}");
    }
}

#[test]
fn piglins_with_crossbows_shoot_and_step_back() {
    let mut t = sim("piglin-crossbow");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, -60.0, 6.5]);
    let home = [0.5, -60.0, 0.5];
    let g = grown(&mut t, home);
    give(&mut t, g, slot::MAINHAND, "crossbow");
    let mut seen = std::collections::BTreeSet::new();
    let mut shots = Vec::new();
    let (mut pulling, mut loaded) = (false, false);
    for tick in 0..2000u32 {
        run_holding(&mut t, 1, &[(g, home)]);
        let pl = t.players.get_mut(&p).unwrap();
        pl.health = 20.0;
        pl.invulnerable = 0;
        let m = &t.mobs.list[&g];
        pulling |= m.data.bool(meta::PIGLIN_IS_CHARGING_CROSSBOW);
        loaded |= m.data.snapshot().charged;
        for id in of_type(&t, ty::ARROW) {
            if seen.insert(id) {
                shots.push(tick);
            }
        }
        if shots.len() >= 3 {
            break;
        }
    }
    assert_eq!(shots.len(), 3, "it kept shooting: {shots:?}");
    assert!(pulling && loaded, "it pulled the string ({pulling}) and held the crossbow loaded ({loaded})");
    let gaps: Vec<u32> = shots.windows(2).map(|w| w[1] - w[0]).collect();
    // A second and a quarter to load, then one to two seconds of aiming.
    assert!(gaps.iter().all(|&g| (45..=75).contains(&g)), "{gaps:?}");
    let m = &t.mobs.list[&g];
    assert!(m.target == Some(p) && m.ai.mind.is_active(Activity::Fight));
    assert!(m.data.snapshot().ranged, "Bedrock is told it holds a crossbow");
    assert_eq!(held(&t, g, slot::MAINHAND), "crossbow");
    // With the player two blocks away it backs off.
    t.mobs.list.get_mut(&g).unwrap().pos = [0.5, -60.0, 4.5];
    let mut furthest: f64 = 0.0;
    for _ in 0..100 {
        run(&mut t, 1);
        let pl = t.players.get_mut(&p).unwrap();
        pl.health = 20.0;
        pl.invulnerable = 0;
        furthest = furthest.max(flat_dist(&t, g, [0.5, -60.0, 6.5]));
    }
    assert!(furthest > 4.0, "it stepped back: {furthest}");
}

#[test]
fn piglins_hunt_hoglins_together_and_celebrate() {
    let mut t = sim("piglin-hunt");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 9.5]);
    let a = grown(&mut t, [0.5, -60.0, 0.5]);
    let b = grown(&mut t, [2.5, -60.0, 0.5]);
    give(&mut t, a, slot::MAINHAND, "golden_sword");
    give(&mut t, b, slot::MAINHAND, "golden_sword");
    let h = t.summon_nbt("hoglin", [1.5, -60.0, 4.5], &nbt(STILL_HOGLIN)).unwrap();
    let uuid = t.mobs.list[&h].uuid;
    let mut hunting = false;
    for _ in 0..100 {
        run(&mut t, 1);
        t.mobs.list.get_mut(&h).unwrap().health = 40.0;
        if [a, b].iter().all(|id| t.mobs.list[id].target == Some(h)) {
            hunting = true;
            break;
        }
    }
    assert!(hunting, "both went for the hoglin");
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert_eq!(m.ai.mind.uuid(Mem::AngryAt), Some(uuid));
        assert!((500..=2400).contains(&m.ai.mind.ttl(Mem::HuntedRecently)), "one hunt, then a rest: {}", m.ai.mind.ttl(Mem::HuntedRecently));
    }
    // They bring it down.
    let mut hurt = false;
    for _ in 0..300 {
        run(&mut t, 1);
        if t.mobs.list[&h].health < 40.0 {
            hurt = true;
            break;
        }
    }
    assert!(hurt, "they reached it and struck");
    let spot = t.mobs.list[&h].block_pos();
    t.mobs.list.get_mut(&h).unwrap().health = 1.0;
    let mut party = false;
    for _ in 0..200 {
        run(&mut t, 1);
        if [a, b].iter().all(|id| t.mobs.list[id].ai.mind.is_active(Activity::Celebrate)) {
            party = true;
            break;
        }
    }
    assert!(party, "the hoglin is dead and both celebrate");
    let dance = t.mobs.list[&a].ai.mind.has(Mem::Dancing);
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert_eq!(m.ai.mind.pos(Mem::CelebrateLocation), Some(spot), "where it fell");
        assert!(!m.ai.mind.has(Mem::AttackTarget) && !m.ai.mind.has(Mem::AngryAt) && !m.aggressive());
        assert_eq!(m.ai.mind.has(Mem::Dancing), dance, "they dance together or not at all");
        assert_eq!(piglin::is_dancing(m), dance, "and clients are told");
    }
    assert!(of_type(&t, ty::HOGLIN).len() <= 1);
    // The party lasts fifteen seconds.
    run(&mut t, 330);
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert!(m.ai.mind.is_active(Activity::Idle) && !piglin::is_dancing(m), "back to idling");
    }
    // Having hunted, they leave the next hoglin alone for a while.
    let next = t.summon_nbt("hoglin", [1.5, -60.0, 3.5], &nbt(STILL_HOGLIN)).unwrap();
    run(&mut t, 100);
    assert!([a, b].iter().all(|id| t.mobs.list[id].target.is_none()), "no second hunt so soon");
    assert_eq!(t.mobs.list[&next].health, 40.0);
    // One told not to hunt never starts one.
    let mut t = sim("piglin-no-hunt");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 9.5]);
    let g = t.summon_nbt("piglin", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,IsImmuneToZombification:1b,CannotHunt:1b}")).unwrap();
    assert!(!piglin_base::can_hunt(&t.mobs.list[&g]));
    let h = t.summon_nbt("hoglin", [1.5, -60.0, 3.5], &nbt(STILL_HOGLIN)).unwrap();
    run(&mut t, 100);
    assert_eq!(t.mobs.list[&g].ai.mind.entity(Mem::NearestVisibleHuntableHoglin), Some(h), "it sees the hoglin");
    assert!(t.mobs.list[&g].target.is_none() && !t.mobs.list[&g].ai.mind.has(Mem::AngryAt));
}

#[test]
fn piglins_keep_away_from_zombified_piglins() {
    let mut t = sim("piglin-zombified");
    calm(&mut t);
    // A player without gold stands near: next to a zombified piglin that is no matter.
    let (p, _rx) = join(&mut t, [0.5, -60.0, 5.5]);
    let g = grown(&mut t, [0.5, -60.0, 0.5]);
    give(&mut t, g, slot::MAINHAND, "golden_sword");
    let z = t.summon_nbt("zombified_piglin", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    let mut fled = false;
    for _ in 0..100 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        let m = &t.mobs.list[&g];
        assert!(m.target.is_none() || flat_dist(&t, g, [2.5, -60.0, 0.5]) >= 6.0, "no fighting within six blocks of a zombified piglin");
        if m.ai.mind.is_active(Activity::Avoid) {
            fled = true;
            break;
        }
    }
    assert!(fled, "it flees the zombified piglin");
    let m = &t.mobs.list[&g];
    assert_eq!(m.ai.mind.entity(Mem::AvoidTarget), Some(z));
    assert!((95..=140).contains(&m.ai.mind.ttl(Mem::AvoidTarget)), "for five to seven seconds: {}", m.ai.mind.ttl(Mem::AvoidTarget));
    let mut furthest: f64 = 0.0;
    for _ in 0..200 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        furthest = furthest.max(flat_dist(&t, g, [2.5, -60.0, 0.5]));
    }
    assert!(furthest > 8.0, "it ran: {furthest}");
}

#[test]
fn soul_fire_repels_piglins() {
    let mut t = sim("piglin-repellent");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 8.5]);
    // An unlit soul campfire is nothing to it.
    t.set_block(2, -60, 0, st("soul_campfire", &[("lit", "false")]), true);
    let home = [0.5, -60.0, 0.5];
    let g = grown(&mut t, home);
    run_holding(&mut t, 45, &[(g, home)]);
    assert_eq!(t.mobs.list[&g].ai.mind.pos(Mem::NearestRepellent), None);
    // Lit, it is.
    t.set_block(2, -60, 0, st("soul_campfire", &[("lit", "true")]), true);
    run_holding(&mut t, 45, &[(g, home)]);
    assert_eq!(t.mobs.list[&g].ai.mind.pos(Mem::NearestRepellent), Some([2, -60, 0]));
    let mut furthest: f64 = 0.0;
    for _ in 0..400 {
        run(&mut t, 1);
        furthest = furthest.max(flat_dist(&t, g, [2.5, -60.0, 0.5]));
        if furthest > 8.0 {
            break;
        }
    }
    assert!(furthest > 8.0, "it kept eight blocks away: {furthest}");
}

#[test]
fn piglins_outnumbered_by_hoglins_retreat_together() {
    let mut t = sim("piglin-retreat");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 9.5]);
    let (pa, pb) = ([0.5, -60.0, 0.5], [0.5, -60.0, -1.5]);
    let a = grown(&mut t, pa);
    let b = grown(&mut t, pb);
    let still = "{PersistenceRequired:1b,IsImmuneToZombification:1b,NoAI:1b,CannotBeHunted:1b}";
    let hoglins: Vec<i32> = (0..4).map(|i| t.summon_nbt("hoglin", [4.5, -60.0, i as f64 * 1.5 - 2.5], &nbt(still)).unwrap()).collect();
    run_holding(&mut t, 45, &[(a, pa), (b, pb)]);
    let m = &t.mobs.list[&a];
    assert_eq!((m.ai.mind.int(Mem::VisibleAdultHoglinCount), m.ai.mind.int(Mem::VisibleAdultPiglinCount)), (Some(4), Some(1)));
    assert_eq!(m.ai.mind.entity(Mem::NearestVisibleHuntableHoglin), None, "these are not to be hunted");
    assert!(m.target.is_none());
    // Struck by one of four hoglins, two piglins think better of it.
    t.hurt_mob(a, 1.0, DamageKind::MobAttack, Some(hoglins[1]));
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert_eq!(m.ai.mind.entity(Mem::AvoidTarget), Some(hoglins[1]), "both flee the hoglin");
        assert!((100..=400).contains(&m.ai.mind.ttl(Mem::AvoidTarget)));
        assert!(m.ai.mind.has(Mem::HuntedRecently) && !m.ai.mind.has(Mem::AngryAt) && !m.ai.mind.has(Mem::AttackTarget));
    }
    run(&mut t, 2);
    assert!([a, b].iter().all(|id| t.mobs.list[id].ai.mind.is_active(Activity::Avoid)));
    let mut furthest = [0.0f64; 2];
    for _ in 0..200 {
        run(&mut t, 1);
        for (i, id) in [a, b].iter().enumerate() {
            furthest[i] = furthest[i].max(flat_dist(&t, *id, [4.5, -60.0, -1.0]));
        }
    }
    assert!(furthest.iter().all(|&d| d > 9.0), "they ran: {furthest:?}");
    // A fair fight is another matter: one piglin struck by one hoglin strikes back.
    let mut t = sim("piglin-no-retreat");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 9.5]);
    let a = grown(&mut t, pa);
    let h = t.summon_nbt("hoglin", [3.5, -60.0, 0.5], &nbt(still)).unwrap();
    run_holding(&mut t, 45, &[(a, pa)]);
    t.hurt_mob(a, 1.0, DamageKind::MobAttack, Some(h));
    run(&mut t, 3);
    assert_eq!(t.mobs.list[&a].target, Some(h));
}

#[test]
fn baby_piglins_run_when_hit_and_the_grown_ones_take_it_up() {
    let mut t = sim("piglin-baby");
    calm(&mut t);
    let (p, _rx) = gilded(&mut t, [0.5, -60.0, 3.5]);
    let (pb, pa) = ([0.5, -60.0, 0.5], [3.5, -60.0, 0.5]);
    let baby = t.summon_nbt("piglin", pb, &nbt(BABY)).unwrap();
    let adult = grown(&mut t, pa);
    // Leather is nothing to a baby; a grown piglin with a free hand takes it.
    drop_at(&mut t, "leather", 1, pb);
    run_holding(&mut t, 45, &[(baby, pb), (adult, pa)]);
    assert_eq!(lying(&t), vec![("leather", 1)]);
    assert!(t.mobs.list[&baby].is_baby() && t.mobs.list[&baby].target.is_none() && t.mobs.list[&adult].target.is_none());
    t.entities.clear();
    drop_at(&mut t, "leather", 1, pa);
    run_holding(&mut t, 3, &[(baby, pb), (adult, pa)]);
    assert_eq!(held(&t, adult, slot::MAINHAND), "leather");
    // The player hits the baby: it runs for five seconds, and the grown one is angry.
    let uuid = t.players[&p].snap.uuid;
    t.hurt_mob(baby, 1.0, DamageKind::PlayerAttack, Some(p));
    let m = &t.mobs.list[&baby];
    assert_eq!(m.ai.mind.entity(Mem::AvoidTarget), Some(p));
    assert!((95..=100).contains(&m.ai.mind.ttl(Mem::AvoidTarget)), "{}", m.ai.mind.ttl(Mem::AvoidTarget));
    assert!(!m.ai.mind.has(Mem::AngryAt), "a baby does not fight");
    assert_eq!(t.mobs.list[&adult].ai.mind.uuid(Mem::AngryAt), Some(uuid), "the grown one was told");
    run(&mut t, 3);
    assert!(t.mobs.list[&baby].ai.mind.is_active(Activity::Avoid) && t.mobs.list[&baby].target.is_none());
    assert_eq!(t.mobs.list[&adult].target, Some(p), "gold helmet or not");
    let mut furthest: f64 = 0.0;
    for _ in 0..100 {
        run(&mut t, 1);
        let pl = t.players.get_mut(&p).unwrap();
        pl.health = 20.0;
        pl.invulnerable = 0;
        furthest = furthest.max(flat_dist(&t, baby, [0.5, -60.0, 3.5]));
    }
    assert!(furthest > 8.0, "the baby ran: {furthest}");
}

#[test]
fn baby_piglins_ride_baby_hoglins_one_on_top_of_the_other() {
    let mut t = sim("piglin-ride");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 7.5]);
    let h = t.summon_nbt("hoglin", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,IsImmuneToZombification:1b,NoAI:1b,Age:-24000}")).unwrap();
    let a = t.summon_nbt("piglin", [2.5, -60.0, 0.5], &nbt(BABY)).unwrap();
    let b = t.summon_nbt("piglin", [-1.5, -60.0, 0.5], &nbt(BABY)).unwrap();
    // A pen, so that the babies keep the hoglin in sight: they count down to a ride only
    // while they see one, 10 to 40 seconds of seeing it.
    for y in [-60, -59] {
        for i in -4..=5 {
            for (x, z) in [(i, -3), (i, 4), (-4, i.min(4)), (5, i.min(4))] {
                t.set_block(x, y, z, st("stone", &[]), true);
            }
        }
    }
    let mut stacked = false;
    // Each ride lasts 10 to 30 seconds, so the two rides can miss each other a few times.
    let mut rode = [0; 2];
    for _ in 0..12_000 {
        run(&mut t, 1);
        for (n, id) in rode.iter_mut().zip([a, b]) {
            *n += t.mobs.list[&id].vehicle.is_some() as u32;
        }
        if t.mobs.list[&a].vehicle.is_some() && t.mobs.list[&b].vehicle.is_some() {
            stacked = true;
            break;
        }
    }
    let (va, vb) = (t.mobs.list[&a].vehicle, t.mobs.list[&b].vehicle);
    let where_now = [h, a, b].map(|id| (t.mobs.list[&id].pos, t.mobs.list[&id].ai.mind.activity()));
    assert!(stacked, "both babies got on: {va:?} {vb:?}, {rode:?} ticks of riding, {where_now:?}");
    assert!((va == Some(h) && vb == Some(a)) || (vb == Some(h) && va == Some(b)), "one on the hoglin, one on the other: {va:?} {vb:?}");
    assert!([a, b].iter().all(|id| t.mobs.list[id].ai.mind.is_active(Activity::Ride)));
    // The ride lasts ten to thirty seconds.
    let mut off = false;
    for _ in 0..700 {
        run(&mut t, 1);
        if t.mobs.list[&a].vehicle.is_none() && t.mobs.list[&b].vehicle.is_none() {
            off = true;
            break;
        }
    }
    assert!(off, "both got off again");
    assert!(t.mobs.list[&h].passengers.is_empty());
}

#[test]
fn baby_piglins_put_on_a_hoglin_sit_on_each_other() {
    let mut t = sim("piglin-stack");
    calm(&mut t);
    let h = t.summon_nbt("hoglin", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let [a, b, c, d] = [0; 4].map(|_| t.summon_nbt("piglin", [2.5, -60.0, 0.5], &nbt(BABY)).unwrap());
    assert!([a, b, c].iter().all(|&p| t.start_riding(p, h, true)) && t.start_riding(d, h, true));
    // At most three high, so the last one shares the second one's head.
    assert_eq!([a, b, c, d].map(|p| t.mobs.list[&p].vehicle), [Some(h), Some(a), Some(b), Some(b)]);
}

#[test]
fn piglins_mind_their_gold_and_chests() {
    let mut t = sim("piglin-guard");
    calm(&mut t);
    let (p, _rx) = gilded(&mut t, [0.5, -60.0, 0.5]);
    let uuid = t.players[&p].snap.uuid;
    // A wall hides one piglin from the player.
    for x in -2..=2 {
        for y in -60..=-58 {
            t.set_block(x, y, -2, st("stone", &[]), true);
        }
    }
    let (ps, ph) = ([0.5, -60.0, 4.5], [0.5, -60.0, -4.5]);
    let seer = grown(&mut t, ps);
    let hidden = grown(&mut t, ph);
    t.set_block(2, -60, 1, st("chest", &[]), true);
    t.set_block(-2, -60, 1, st("gold_block", &[]), true);
    run_holding(&mut t, 45, &[(seer, ps), (hidden, ph)]);
    let angry = |t: &Sim, id: i32| t.mobs.list[&id].ai.mind.uuid(Mem::AngryAt);
    assert!(angry(&t, seer).is_none() && angry(&t, hidden).is_none(), "a player in gold is left alone");
    // A creative player may open what they like.
    t.players.get_mut(&p).unwrap().gamemode = 1;
    t.open_screen(p, MenuKind::Chest(3), [2, -60, 1]);
    assert!(angry(&t, seer).is_none());
    t.close_screen(p, false);
    // Opening a chest angers the piglins that see it done.
    t.players.get_mut(&p).unwrap().gamemode = 0;
    run_holding(&mut t, 25, &[(seer, ps), (hidden, ph)]);
    t.open_screen(p, MenuKind::Chest(3), [2, -60, 1]);
    assert_eq!(angry(&t, seer), Some(uuid), "it saw the chest opened");
    assert_eq!(angry(&t, hidden), None, "the one behind the wall saw nothing");
    t.close_screen(p, false);
    // Breaking a block of gold angers them seen or not.
    t.destroy_block(p, -2, -60, 1);
    assert_eq!(angry(&t, hidden), Some(uuid), "it knows its gold is gone");
    run_holding(&mut t, 3, &[(seer, ps), (hidden, ph)]);
    assert_eq!(t.mobs.list[&seer].target, Some(p));
}

#[test]
fn piglins_mind_chest_boats_and_chest_carts() {
    let mut t = sim("piglin-chest-vehicles");
    calm(&mut t);
    let (p, _rx) = gilded(&mut t, [0.5, -60.0, 0.5]);
    let uuid = t.players[&p].snap.uuid;
    let at = [0.5, -60.0, 5.5];
    let g = grown(&mut t, at);
    run_holding(&mut t, 45, &[(g, at)]);
    let angry = |t: &Sim| t.mobs.list[&g].ai.mind.uuid(Mem::AngryAt);
    let punch = |t: &mut Sim, v: i32| {
        for _ in 0..20 {
            if t.mobs.list.get(&v).is_none_or(|m| m.removed) {
                return;
            }
            t.players.get_mut(&p).unwrap().attack_ticker = 100;
            t.attack(p, v);
        }
        panic!("the vehicle stood twenty punches");
    };
    // A creative player's punch takes a chest boat away; that is no business of theirs.
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let boat = t.summon_nbt("oak_chest_boat", [2.5, -60.0, 0.5], &nbt("{}")).unwrap();
    punch(&mut t, boat);
    assert_eq!(angry(&t), None, "a creative player broke it");
    // Opening one in survival is.
    t.players.get_mut(&p).unwrap().gamemode = 0;
    run_holding(&mut t, 25, &[(g, at)]);
    let boat = t.summon_nbt("oak_chest_boat", [2.5, -60.0, 0.5], &nbt("{}")).unwrap();
    t.open_vehicle(p, boat);
    assert_eq!(angry(&t), Some(uuid), "it saw the chest boat opened");
    t.close_screen(p, false);
    // So is breaking one by hand, a chest boat or a chest minecart.
    for name in ["oak_chest_boat", "chest_minecart"] {
        t.mobs.list.get_mut(&g).unwrap().ai.mind.erase(Mem::AngryAt);
        let v = t.summon_nbt(name, [2.5, -60.0, 0.5], &nbt("{}")).unwrap();
        punch(&mut t, v);
        assert_eq!(angry(&t), Some(uuid), "it saw the {name} broken");
    }
}

#[test]
fn piglins_turn_into_zombified_piglins_and_drop_what_they_carry() {
    let mut t = sim("piglin-zombify");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 6.5]);
    let home = [0.5, -60.0, 0.5];
    let g = t.summon_nbt("piglin", home, &nbt("{PersistenceRequired:1b,Inventory:[{id:\"minecraft:gold_nugget\",count:20},{id:\"minecraft:gold_nugget\",count:50},{id:\"minecraft:porkchop\",count:3}]}")).unwrap();
    assert_eq!(carried(&t, g), vec![("gold_nugget", 64), ("gold_nugget", 6), ("porkchop", 3)], "loaded stacks are added one by one");
    give(&mut t, g, slot::MAINHAND, "golden_sword");
    run_holding(&mut t, 1, &[(g, home)]);
    assert!(t.mobs.list[&g].data.snapshot().shaking, "Bedrock is told it shakes");
    run_holding(&mut t, 249, &[(g, home)]);
    drop_at(&mut t, "gold_block", 1, home);
    run_holding(&mut t, 2, &[(g, home)]);
    assert_eq!(held(&t, g, slot::OFFHAND), "gold_block");
    run_holding(&mut t, 48, &[(g, home)]);
    assert_eq!(of_type(&t, ty::PIGLIN), vec![g], "fifteen seconds as a piglin");
    run(&mut t, 2);
    assert!(of_type(&t, ty::PIGLIN).is_empty());
    let zombified = of_type(&t, ty::ZOMBIFIED_PIGLIN);
    assert_eq!(zombified.len(), 1);
    let z = &t.mobs.list[&zombified[0]];
    assert_eq!(z.equipment[slot::MAINHAND].id, item("golden_sword"), "it keeps its sword");
    assert!(z.equipment[slot::OFFHAND].is_empty(), "but not what it was admiring");
    let left = lying(&t);
    for want in [("gold_nugget", 64), ("gold_nugget", 6), ("porkchop", 3), ("gold_block", 1)] {
        assert!(left.contains(&want), "{want:?} in {left:?}");
    }
    // A baby stays a baby when saved and loaded.
    let mut t = sim("piglin-save");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 6.5]);
    let b = t
        .summon_nbt(
            "piglin",
            home,
            &nbt("{PersistenceRequired:1b,IsBaby:1b,CannotHunt:1b,IsImmuneToZombification:1b,Inventory:[{id:\"minecraft:gold_nugget\",count:7}]}"),
        )
        .unwrap();
    let c = crate::game::mob::save::save(&t.mobs.list[&b]);
    let back = crate::game::mob::save::load(&c, 9).unwrap();
    assert!(back.is_baby() && back.data.bool(meta::PIGLIN_BABY) && !piglin_base::can_hunt(&back));
    assert_eq!(piglin::inventory(&back).iter().map(|s| (s.info().name, s.count)).collect::<Vec<_>>(), vec![("gold_nugget", 7)]);
    assert_eq!((c.int("IsBaby"), c.int("CannotHunt"), c.int("IsImmuneToZombification")), (Some(1), Some(1), Some(1)));
}
