//! Raids (sim/mobs/raids.rs, mob/raid.rs, the raid parts of mob/kinds/raider.rs) on the
//! flat test world (players stand at y = -60 on grass). A claimed bell makes the village.

use super::brain_tests::{calm, nbt};
use super::environment_tests::join;
use super::interact_tests::survival;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::damage::DamageKind;
use crate::game::effect::{self, Effect};
use crate::game::mob::brain::{Activity, Mem, Val};
use crate::game::mob::kinds::raider;
use crate::game::mob::raid::Status;
use crate::game::mob::slot;
use crate::game::mob::types_gen::id as ty;
use crate::game::stats::{Stat, custom};
use crate::game::time::OVERWORLD;
use crate::text::Text;

pub(super) type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const GROUND: f64 = -60.0;
const BELL: [i32; 3] = [0, -60, 0];

pub(super) fn events(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// One game tick of what raids need: the raids, the players' effects, dropped items, then
/// the mobs.
pub(super) fn step(t: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = t.world.game_time() + 1;
        t.world.set_game_time(g);
        t.tick += 1;
        t.tick_raids();
        let ids: Vec<i32> = t.players.keys().copied().collect();
        for id in ids {
            t.tick_effects(id);
        }
        t.tick_entities();
        t.tick_mobs();
        t.tick_projectiles();
        t.tick_bells();
        t.mobs.list.retain(|_, m| !m.removed);
    }
}

/// A village of one claimed bell at the world's centre, on Normal, at night.
pub(super) fn village(name: &str) -> redstone_tests::TestSim {
    let mut t = sim(name);
    calm(&mut t);
    t.s.difficulty = 2;
    t.set_clock(OVERWORLD, 18000);
    // A creative watcher: entities and points of interest load round players.
    let (w, _rx) = join(&mut t, [0.5, GROUND, -6.5]);
    t.players.get_mut(&w).unwrap().gamemode = 1;
    // All of the test's chunks: with a slow disk, a bed in the next one was not known yet.
    let there = |t: &Sim| (-2..=2).all(|cx| (-2..=2).all(|cz| t.mobs.poi.is_loaded(cx, cz)));
    for _ in 0..2000 {
        step(&mut t, 1);
        if there(&t) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(there(&t), "the points of interest never came in");
    t.set_and_update(BELL, st("bell", &[]));
    t.mobs.poi.apply_changes();
    assert!(t.mobs.poi.acquire(BELL));
    assert!(t.mobs.poi.is_village(BELL));
    t
}

fn stat(t: &Sim, id: i32, which: u32) -> i32 {
    t.stat_value(id, Stat::custom(which))
}

/// A survival player at the bell with Raid Omen about to run out: the raid it starts.
pub(super) fn start_raid(t: &mut Sim, amp: u8) -> (i32, Rx, i32) {
    let (p, rx) = join(t, [0.5, GROUND, 2.5]);
    survival(t, p);
    t.add_effect(p, Effect::new(effect::BAD_OMEN, 120000, amp));
    step(t, 1);
    t.players.get_mut(&p).unwrap().effects.iter_mut().find(|e| e.id == effect::RAID_OMEN).unwrap().duration = 2;
    step(t, 2);
    let raids = t.raid_infos();
    assert_eq!(raids.len(), 1, "the Raid Omen ran out in the village: a raid");
    (p, rx, raids[0].id)
}

/// The mobs of a raid now (wave, id).
fn raiders(t: &Sim, raid: i32) -> Vec<(i32, i32)> {
    t.raid_state(raid).unwrap().members
}

/// Run until the raid's next wave is in (at most `ticks`).
fn until_wave(t: &mut Sim, raid: i32, ticks: u32) -> bool {
    let before = t.raid_infos().iter().find(|r| r.id == raid).map_or(0, |r| r.groups_spawned);
    for _ in 0..ticks {
        step(t, 1);
        if t.raid_infos().iter().find(|r| r.id == raid).is_some_and(|r| r.groups_spawned > before) {
            return true;
        }
    }
    false
}

fn boss_ops(ev: &[Arc<Event>]) -> Vec<BossOp> {
    ev.iter()
        .filter_map(|e| match &**e {
            Event::Cmd(c) => match &**c {
                CmdEvent::BossBar { op, .. } => Some(op.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn bad_omen_in_a_village_becomes_raid_omen_and_then_a_raid() {
    let mut t = village("raid-omen");
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    survival(&mut t, p);
    t.players.get_mut(&p).unwrap().snap.edition = Edition::Bedrock;
    t.add_effect(p, Effect::new(effect::BAD_OMEN, 120000, 1));
    events(&mut rx);
    step(&mut t, 1);
    let pictures = events(&mut rx).iter().filter(|e| format!("{e:?}").contains("OnScreen(36)")).count();
    assert_eq!(pictures, 1, "Bedrock fills the screen with it");
    let pl = &t.players[&p];
    assert!(pl.effect(effect::BAD_OMEN).is_none(), "Bad Omen is used up in the village");
    let omen = pl.effect(effect::RAID_OMEN).expect("Raid Omen instead");
    assert_eq!((omen.amplifier, omen.duration), (1, 600));
    assert!(matches!(pl.extra.get("raid_omen_position"), Some(crate::nbt::Tag::IntArray(v)) if v == &vec![0, -60, 2]));
    assert!(t.raid_infos().is_empty(), "no raid until the omen runs out");
    t.players.get_mut(&p).unwrap().effects.iter_mut().find(|e| e.id == effect::RAID_OMEN).unwrap().duration = 2;
    step(&mut t, 2);
    let raids = t.raid_infos();
    assert_eq!(raids.len(), 1);
    let r = &raids[0];
    assert_eq!((r.center, r.omen_level, r.groups, r.status), (BELL, 2, 5, Status::Ongoing), "round the bell, omen II, five waves on Normal");
    assert_eq!(r.id, 2, "vanilla's first raid id is 2");
    assert!(t.players[&p].effect(effect::RAID_OMEN).is_none());
    assert!(t.players[&p].extra.get("raid_omen_position").is_none());
    assert_eq!(stat(&t, p, custom::RAID_TRIGGER), 1);

    // Out of the village, Bad Omen stays Bad Omen.
    let (q, _rx2) = join(&mut t, [0.5, GROUND, 40.5]);
    survival(&mut t, q);
    t.add_effect(q, Effect::new(effect::BAD_OMEN, 100, 0));
    step(&mut t, 1);
    assert!(t.players[&q].effect(effect::BAD_OMEN).is_some() && t.players[&q].effect(effect::RAID_OMEN).is_none());
}

#[test]
fn the_first_wave_comes_with_a_horn_a_red_bar_and_a_captain() {
    let mut t = village("raid-wave");
    let (p, mut rx, raid) = start_raid(&mut t, 0);
    assert!(until_wave(&mut t, raid, 400), "the first wave comes after 15 seconds");
    let ev = events(&mut rx);
    let ops = boss_ops(&ev);
    match ops.iter().find(|o| matches!(o, BossOp::Add { .. })) {
        Some(BossOp::Add { name, color, style, .. }) => {
            assert_eq!((*color, *style), (2, 2), "red, ten notches");
            assert_eq!(name.to_plain(), Text::key("event.minecraft.raid").to_plain());
        }
        _ => panic!("the player sees the raid's bar: {ops:?}"),
    }
    let progress: Vec<f32> = ops.iter().filter_map(|o| if let BossOp::Progress(v) = o { Some(*v) } else { None }).collect();
    assert!(progress.windows(2).all(|w| w[1] >= w[0]) && progress.last() == Some(&1.0), "the bar fills while the wave nears: {progress:?}");
    let horn = ev.iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(&**c, CmdEvent::Sound { id, category: 6, volume, .. } if id == "minecraft:event.raid.horn" && *volume == 64.0)));
    assert!(horn, "the horn sounds");

    let members = raiders(&t, raid);
    let kinds: Vec<u16> = members.iter().map(|&(_, id)| t.mobs.list[&id].ty).collect();
    let pillagers = kinds.iter().filter(|&&k| k == ty::PILLAGER).count();
    let vindicators = kinds.iter().filter(|&&k| k == ty::VINDICATOR).count();
    assert!((4..=5).contains(&pillagers) && vindicators <= 1 && pillagers + vindicators == kinds.len(), "wave 1 on Normal: {kinds:?}");
    assert!(members.iter().all(|&(w, _)| w == 1));
    let info = t.raid_infos()[0].clone();
    let leader = info.leader(1).expect("the wave has a captain");
    let lm = &t.mobs.list[&leader];
    assert!(raider::is_captain(lm) && lm.drop_chances[slot::HEAD] > 1.0, "the captain wears the banner and drops it");
    for &(_, id) in &members {
        let m = &t.mobs.list[&id];
        assert_eq!((raider::raid_id(m), raider::wave(m)), (Some(raid), 1));
        assert!(raider::requires_persistence(m), "raiders stay");
        assert!(crate::game::mob::raid::dist_sqr(m.block_pos(), BELL) < 64.0 * 64.0);
    }
    let st = t.raid_state(raid).unwrap();
    let health: f32 = members.iter().map(|&(_, id)| t.mobs.list[&id].health).sum();
    assert_eq!(st.total_health, health);
    assert!(st.bar_players.contains(&p));
    // The bar shows a raider's health as it was before each blow (`Raider.hurtServer`).
    t.hurt_mob(members[0].1, 4.0, DamageKind::PlayerAttack, Some(p));
    assert_eq!(t.raid_state(raid).unwrap().bar_progress, 1.0);
    step(&mut t, 11);
    t.hurt_mob(members[0].1, 0.5, DamageKind::Generic, None);
    let bar = t.raid_state(raid).unwrap().bar_progress;
    assert!((bar - (health - 4.0) / health).abs() < 1e-4, "{bar}");
}

#[test]
fn killing_every_wave_wins_the_raid_and_heroes_get_their_reward() {
    let mut t = village("raid-win");
    t.s.difficulty = 1; // Easy: three waves
    let (p, mut rx, raid) = start_raid(&mut t, 0);
    let mut waves = 0;
    for _ in 0..3 {
        t.raid_set_cooldown(raid, 5);
        assert!(until_wave(&mut t, raid, 50), "wave {} comes", waves + 1);
        waves += 1;
        for (_, id) in raiders(&t, raid) {
            t.hurt_mob(id, 1000.0, DamageKind::PlayerAttack, Some(p));
        }
        assert!(raiders(&t, raid).is_empty());
    }
    assert_eq!(t.raid_state(raid).unwrap().heroes, vec![t.players[&p].snap.uuid]);
    // Two seconds after the last wave came (vanilla counts from the tick it spawned, as
    // nobody was alive when the tick began), the raid is won.
    step(&mut t, 39);
    assert_eq!(t.raid_infos()[0].status, Status::Ongoing);
    step(&mut t, 1);
    assert_eq!(t.raid_infos()[0].status, Status::Victory);
    let hero = t.players[&p].effect(effect::HERO_OF_THE_VILLAGE).expect("Hero of the Village");
    assert_eq!((hero.amplifier, hero.duration, hero.particles, hero.icon), (0, 47999, false, true), "40 minutes (ticked once since)");
    assert_eq!(stat(&t, p, custom::RAID_WIN), 1);
    let pictures = events(&mut rx).iter().filter(|e| format!("{e:?}").contains("OnScreen(29)")).count();
    assert_eq!(pictures, 1, "Bedrock players there see the heroes' picture");
    step(&mut t, 20);
    let ops = boss_ops(&events(&mut rx));
    assert!(ops.iter().any(|o| matches!(o, BossOp::Name(n) if n.to_plain() == Text::key("event.minecraft.raid.victory.full").to_plain())), "{ops:?}");
    assert_eq!(t.raid_state(raid).unwrap().bar_progress, 0.0, "empty (it emptied as the last raider fell)");
    // Thirty seconds of celebration, then the raid is over and its bar gone.
    step(&mut t, 600);
    assert!(t.raid_infos().is_empty());
    assert!(boss_ops(&events(&mut rx)).iter().any(|o| matches!(o, BossOp::Remove)));
}

#[test]
fn a_raid_is_lost_when_the_village_goes_and_the_raiders_celebrate() {
    let mut t = village("raid-loss");
    let (p, _rx, raid) = start_raid(&mut t, 0);
    // Creative: nobody for the raiders to fight.
    t.players.get_mut(&p).unwrap().gamemode = 1;
    t.raid_set_cooldown(raid, 5);
    assert!(until_wave(&mut t, raid, 50));
    t.set_and_update(BELL, 0);
    t.mobs.poi.apply_changes();
    step(&mut t, 1);
    assert_eq!(t.raid_infos()[0].status, Status::Loss);
    let members = raiders(&t, raid);
    step(&mut t, 40);
    let celebrating = members.iter().filter(|&&(_, id)| raider::is_celebrating(&t.mobs.list[&id])).count();
    assert!(celebrating > 0, "raiders with nothing to fight celebrate");
}

#[test]
fn raiders_nearby_join_and_raids_last_over_a_restart() {
    let mut t = village("raid-save");
    let (_p, _rx, raid) = start_raid(&mut t, 2);
    // A vindicator that wanders in joins with the coming wave's number (none spawned yet).
    let v = t.summon_nbt("vindicator", [6.5, GROUND, 6.5], &nbt("{PersistenceRequired:1b,CanJoinRaid:1b}")).unwrap();
    step(&mut t, 40);
    assert_eq!(raider::raid_id(&t.mobs.list[&v]), Some(raid));
    assert_eq!(raiders(&t, raid), vec![(0, v)]);
    assert!(t.raid_state(raid).unwrap().total_health > 0.0);
    // Saved and read back: the raid, and the vindicator's place in it once it is loaded.
    let c = crate::game::mob::save::save(&t.mobs.list[&v]);
    assert_eq!(c.int("RaidId"), Some(raid as i64));
    t.mobs.list.remove(&v);
    t.reload_raids();
    let r = t.raid_infos();
    assert_eq!((r.len(), r[0].id, r[0].omen_level, r[0].center), (1, raid, 3, BELL));
    assert!(raiders(&t, raid).is_empty(), "nobody is in it until they are loaded");
    let back = t.load_with_passengers(&c).unwrap();
    assert_eq!(raiders(&t, raid), vec![(0, back)]);
    // A raider whose raid is gone is in none.
    let mut c2 = c.clone();
    c2.insert("RaidId", crate::nbt::Tag::Int(99));
    c2.insert("UUID", crate::nbt::Tag::IntArray(vec![1, 2, 3, 4]));
    let lost = t.load_with_passengers(&c2).unwrap();
    assert_eq!(raider::raid_id(&t.mobs.list[&lost]), None);
}

#[test]
fn raids_stop_on_peaceful_and_with_the_rule_off() {
    let mut t = village("raid-stop");
    let (_p, mut rx, _raid) = start_raid(&mut t, 0);
    step(&mut t, 20);
    t.s.difficulty = 0;
    events(&mut rx);
    step(&mut t, 2);
    assert!(t.raid_infos().is_empty(), "Peaceful stops the raid");
    assert!(boss_ops(&events(&mut rx)).iter().any(|o| matches!(o, BossOp::Remove)));
    t.s.difficulty = 2;
    t.rules.set("raids", 0);
    let (q, _rx2) = join(&mut t, [0.5, GROUND, 2.5]);
    survival(&mut t, q);
    t.add_effect(q, Effect::new(effect::BAD_OMEN, 120000, 0));
    step(&mut t, 1);
    t.players.get_mut(&q).unwrap().effects.iter_mut().find(|e| e.id == effect::RAID_OMEN).unwrap().duration = 2;
    step(&mut t, 2);
    assert!(t.raid_infos().is_empty(), "no raids with the rule off");
}

/// The dropped items of a kind lying in the world.
fn items_named(t: &Sim, name: &str) -> Vec<i32> {
    let mut v: Vec<i32> =
        t.entities.iter().filter(|(_, e)| matches!(&e.body, Body::Item { stack, .. } if stack.info().name == name)).map(|(&id, _)| id).collect();
    v.sort_unstable();
    v
}

#[test]
fn a_raider_takes_up_the_banner_of_a_fallen_captain() {
    let mut t = village("raid-banner");
    let (p, _rx, raid) = start_raid(&mut t, 0);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    t.raid_set_cooldown(raid, 5);
    assert!(until_wave(&mut t, raid, 50));
    // Players stand well off: they would pick the banner up themselves.
    for pl in t.players.values_mut() {
        pl.snap.pos.z = if pl.snap.pos.z < 0.0 { -30.5 } else { 30.5 };
    }
    step(&mut t, 20);
    let leader = t.raid_infos()[0].leader(1).unwrap();
    t.hurt_mob(leader, 1000.0, DamageKind::Generic, None);
    assert_eq!(t.raid_infos()[0].leader(1), None, "the wave lost its captain");
    let banners: Vec<i32> = items_named(&t, "white_banner");
    assert_eq!(banners.len(), 1, "the captain's banner always drops");
    let mut new = None;
    for _ in 0..600 {
        step(&mut t, 1);
        if let Some(l) = t.raid_infos()[0].leader(1) {
            new = Some(l);
            break;
        }
    }
    let new = new.expect("another raider fetches the banner");
    assert_ne!(new, leader);
    assert!(raider::is_captain(&t.mobs.list[&new]), "it wears the banner and leads");
    assert!(items_named(&t, "white_banner").is_empty());
}

#[test]
fn a_witch_in_a_raid_heals_a_hurt_raider() {
    let mut t = village("raid-witch");
    let (p, _rx, raid) = start_raid(&mut t, 0);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let data = nbt("{PersistenceRequired:1b,CanJoinRaid:1b}");
    // Walled in, so neither strolls out of the other's sight.
    super::villager_tests::pen(&mut t, [-4, 1], [8, 9]);
    let w = t.summon_nbt("witch", [4.5, GROUND, 4.5], &data).unwrap();
    let g = t.summon_nbt("pillager", [-1.5, GROUND, 4.5], &data).unwrap();
    step(&mut t, 40);
    assert_eq!(raiders(&t, raid).len(), 2, "both joined the raid nearby");
    t.mobs.list.get_mut(&g).unwrap().health = 10.0;
    let mut healed = false;
    let mut thrown = std::collections::BTreeSet::new();
    // (It throws every 100 ticks or so and does not aim well: four in a row went wide in 1 of 1,000 runs.)
    for _ in 0..4000 {
        step(&mut t, 1);
        thrown.extend(t.mobs.list.values().filter(|m| m.ty == ty::SPLASH_POTION).map(|m| m.id));
        if t.mobs.list[&g].effects.iter().any(|e| e.id == effect::REGENERATION) {
            healed = true;
            break;
        }
    }
    let (wp, gp) = (t.mobs.list[&w].pos, t.mobs.list[&g].pos);
    assert!(healed, "the witch threw regeneration at the pillager: {} thrown, witch {wp:?} pillager {gp:?}", thrown.len());
    assert!(t.mobs.list.contains_key(&w));
}

#[test]
fn a_captain_drops_an_ominous_bottle_only_away_from_raids() {
    let mut t = village("raid-bottle");
    let (p, _rx) = join(&mut t, [0.5, GROUND, -40.5]);
    survival(&mut t, p);
    let captain = |t: &mut Sim, at: [f64; 3]| {
        let id = t.summon("pillager", at).unwrap();
        let m = t.mobs.list.get_mut(&id).unwrap();
        raider::set_leader(m, true);
        raider::wear_leader_banner(m);
        id
    };
    let c = captain(&mut t, [0.5, GROUND, -150.5]);
    t.hurt_mob(c, 1000.0, DamageKind::PlayerAttack, Some(p));
    assert_eq!(items_named(&t, "ominous_bottle").len(), 1, "a patrol captain drops an ominous bottle");
    for id in items_named(&t, "ominous_bottle").into_iter().chain(items_named(&t, "white_banner")) {
        t.entities.remove(&id);
    }
    let (_q, _rx2, raid) = start_raid(&mut t, 0);
    t.raid_set_cooldown(raid, 5);
    assert!(until_wave(&mut t, raid, 50));
    let leader = t.raid_infos()[0].leader(1).unwrap();
    t.hurt_mob(leader, 1000.0, DamageKind::PlayerAttack, Some(p));
    assert!(items_named(&t, "ominous_bottle").is_empty(), "a raid captain drops none");
    assert_eq!(items_named(&t, "white_banner").len(), 1);
}

/// A villager standing in the village whose meeting point is the bell. No raider's axe can end
/// a test early.
fn villager(t: &mut Sim, pos: [f64; 3]) -> i32 {
    let brain = "Brain:{memories:{\"minecraft:meeting_point\":{value:{dimension:\"minecraft:overworld\",pos:[I;0,-60,0]}}}}";
    t.summon_nbt("villager", pos, &nbt(&format!("{{PersistenceRequired:1b,Invulnerable:1b,{brain}}}"))).unwrap()
}

fn activity(t: &Sim, id: i32) -> Option<Activity> {
    t.mobs.list[&id].ai.mind.activity()
}

/// Run until the test holds (at most `ticks`).
pub(super) fn step_until(t: &mut Sim, ticks: u32, mut test: impl FnMut(&Sim) -> bool) -> bool {
    for _ in 0..ticks {
        step(t, 1);
        if test(t) {
            return true;
        }
    }
    false
}

#[test]
fn villagers_ring_the_bell_before_a_raid_and_hide_once_the_raiders_come() {
    let mut t = village("raid-villagers");
    // A house for hiding: a bed 6 blocks off.
    t.set_and_update([-6, -60, 3], st("red_bed", &[("part", "foot"), ("facing", "south")]));
    t.set_and_update([-6, -60, 4], st("red_bed", &[("part", "head"), ("facing", "south")]));
    t.mobs.poi.apply_changes();
    let v = villager(&mut t, [1.5, GROUND, 1.5]);
    let (_p, mut rx, raid) = start_raid(&mut t, 0);
    // A long wait for the first wave, so the bell surely rings before it.
    t.raid_set_cooldown(raid, 2000);
    // (It looks 1 tick in 20.)
    assert!(step_until(&mut t, 1000, |t| activity(t, v) == Some(Activity::PreRaid)), "a raid is coming: {:?} at {:?}, {:?}", activity(&t, v), t.mobs.list[&v].pos, t.raid_infos().iter().map(|r| (r.center, r.active, r.status)).collect::<Vec<_>>());
    let mut rang = false;
    for _ in 0..1000 {
        step(&mut t, 1);
        rang |= events(&mut rx).iter().any(|e| matches!(**e, Event::Sound { java: "block.bell.use", pos, .. } if pos == [0.5, -59.5, 0.5]));
        if rang {
            break;
        }
    }
    assert!(rang, "it rang the bell of its meeting point");
    assert!(t.mobs.list[&v].ai.mind.get(Mem::HeardBellTime).is_some(), "and heard it");
    step(&mut t, 1);
    assert_eq!(activity(&t, v), Some(Activity::PreRaid), "but does not hide from it in a raid");
    assert!(t.raid_infos()[0].groups_spawned == 0, "all before the first wave");
    t.raid_set_cooldown(raid, 5);
    assert!(until_wave(&mut t, raid, 50));
    assert!(step_until(&mut t, 1000, |t| activity(t, v) == Some(Activity::Raid)), "the raiders are here: {:?}", activity(&t, v));
    let hiding = |t: &Sim| match t.mobs.list[&v].ai.mind.get(Mem::HidingPlace) {
        Some(Val::Global(_, p)) => Some(*p),
        _ => None,
    };
    assert!(step_until(&mut t, 300, |t| hiding(t).is_some()), "it looks for a place to hide");
    assert_eq!(hiding(&t), Some([-6, -60, 4]), "the house with the bed");
}

#[test]
fn villagers_celebrate_a_won_raid_with_cheers_and_fireworks() {
    let mut t = village("raid-party");
    t.s.difficulty = 1; // Easy: three waves
    let vs: Vec<i32> = (0..6).map(|i| villager(&mut t, [-5.5 + 2.0 * i as f64, GROUND, -2.5])).collect();
    let (p, mut rx, raid) = start_raid(&mut t, 0);
    for _ in 0..3 {
        t.raid_set_cooldown(raid, 5);
        assert!(until_wave(&mut t, raid, 50));
        for (_, id) in raiders(&t, raid) {
            t.hurt_mob(id, 1000.0, DamageKind::PlayerAttack, Some(p));
        }
    }
    assert!(step_until(&mut t, 60, |t| t.raid_infos()[0].status == Status::Victory), "won");
    // Each looks again 1 tick in 20 (`SetRaidStatus`): the raid's activity, not between waves.
    let in_raid = |t: &Sim| vs.iter().all(|v| activity(t, *v) == Some(Activity::Raid));
    assert!(step_until(&mut t, 300, in_raid), "{:?}", vs.iter().map(|v| activity(&t, *v)).collect::<Vec<_>>());
    events(&mut rx);
    let rocket = |t: &Sim| t.mobs.list.values().find(|m| m.ty == ty::FIREWORK_ROCKET).map(|m| crate::game::mob::projectile::proj(m).unwrap().item.clone());
    let (mut cheered, mut firework) = (false, None);
    for _ in 0..500 {
        step(&mut t, 1);
        cheered |= events(&mut rx).iter().any(|e| matches!(**e, Event::MobSound { java: "entity.villager.celebrate", .. }));
        firework = firework.or_else(|| rocket(&t));
        if cheered && firework.is_some() {
            break;
        }
    }
    assert!(cheered, "villagers cheer");
    let item = firework.expect("and set off fireworks");
    let fw = item.component("fireworks").expect("a rocket with a burst");
    assert!(format!("{fw:?}").contains("burst"), "{fw:?}");
    // Once the raid is over, back to the night's rest, or (as in vanilla) into hiding
    // for a villager that heard the bell ring before the raid.
    assert!(step_until(&mut t, 650, |t| t.raid_infos().is_empty()));
    let done = |t: &Sim| vs.iter().all(|v| matches!(activity(t, *v), Some(Activity::Rest | Activity::Hide)));
    assert!(step_until(&mut t, 400, done), "{:?}", vs.iter().map(|v| activity(&t, *v)).collect::<Vec<_>>());
}

#[test]
fn a_bell_rung_with_raiders_about_makes_them_glow() {
    let mut t = village("raid-glow");
    let far = t.summon_nbt("pillager", [40.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    let (_p, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    // Only a raider 40 blocks off: the bell does not resonate, and nobody glows.
    t.mob_ring_bell(BELL, far);
    step(&mut t, 70);
    assert!(!events(&mut rx).iter().any(|e| matches!(**e, Event::Sound { java: "block.bell.resonate", .. })));
    assert!(t.mobs.list[&far].effect(effect::GLOWING).is_none());
    // With one 20 blocks off it resonates 5 ticks after the ring, and two seconds later
    // every raider within 48 blocks glows for three seconds.
    let near = t.summon_nbt("vindicator", [20.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    t.mob_ring_bell(BELL, far);
    step(&mut t, 4);
    assert!(!events(&mut rx).iter().any(|e| matches!(**e, Event::Sound { java: "block.bell.resonate", .. })));
    step(&mut t, 1);
    assert!(events(&mut rx).iter().any(|e| matches!(**e, Event::Sound { java: "block.bell.resonate", .. })), "it resonates");
    step(&mut t, 39);
    assert!(t.mobs.list[&near].effect(effect::GLOWING).is_none());
    step(&mut t, 1);
    for id in [near, far] {
        let glow = t.mobs.list[&id].effect(effect::GLOWING).expect("raiders glow");
        assert_eq!(glow.duration, 60);
    }
}

#[test]
fn raiders_are_heard_from_further_off_on_bedrock_during_a_raid() {
    let mut t = village("raid-ambient");
    let (_p, mut rx, raid) = start_raid(&mut t, 0);
    t.raid_set_cooldown(raid, 5);
    assert!(until_wave(&mut t, raid, 50));
    events(&mut rx);
    let heard = |rx: &mut Rx| -> Vec<&'static str> {
        let own = |e: &Arc<Event>| match **e {
            Event::MobSound { java: "entity.pillager.ambient" | "entity.vindicator.ambient", bedrock, .. } => Some(bedrock),
            _ => None,
        };
        events(rx).iter().filter_map(own).collect()
    };
    let raiders: Vec<i32> = t.mobs.list.values().filter(|m| m.raider.as_ref().is_some_and(|r| r.raid.is_some())).map(|m| m.id).collect();
    assert!(!raiders.is_empty());
    let mut names = Vec::new();
    for _ in 0..3000 {
        // Close by, so that the player hears them.
        for id in &raiders {
            if let Some(m) = t.mobs.list.get_mut(id) {
                m.pos = [0.5, GROUND, 6.5];
                m.health = m.max_health();
            }
        }
        for p in t.players.values_mut() {
            p.health = 20.0;
        }
        step(&mut t, 1);
        names.extend(heard(&mut rx));
        if names.len() > 2 {
            break;
        }
    }
    assert!(names.len() > 2 && names.iter().all(|n| *n == "ambient.in.raid"), "{names:?}");
}
