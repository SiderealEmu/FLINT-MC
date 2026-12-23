//! Mobs that think with a brain (mob/brain) on the flat test world (players stand at
//! y = -60 on grass): zoglins (mob/kinds/zoglin.rs) and hoglins (mob/kinds/hoglin.rs).
//! The test world is the Overworld, where a hoglin turns into a zoglin after 15 seconds:
//! the hoglins of most tests are immune to that.

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::brain::{Activity, Mem};
use crate::game::mob::types_gen::id as ty;

/// No wild mobs: a test's own mobs are all there is.
pub(super) fn calm(s: &mut Sim) {
    s.rules.set("spawn_mobs", 0);
}

pub(super) fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

pub(super) fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

/// The velocities a player was sent since the last call.
fn velocities(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::Velocity(v) = *e {
            out.push(v);
        }
    }
    out
}

/// Whether a player was sent the knockback any hit gives somebody standing, and no more.
fn plain_push(sent: &[[f64; 3]]) -> bool {
    matches!(sent, [v] if (v[1] - 0.3608).abs() < 1e-9 && (v[0].hypot(v[2]) - 0.4).abs() < 1e-6)
}

/// Let a zoglin at the origin fight the player `p` standing next to it until it has landed
/// `hits` blows. Returns (tick, damage, velocities sent) of each. The player is healed
/// and put back after every tick, so only the blows differ.
pub(super) fn blows(t: &mut Sim, z: i32, p: i32, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, hits: usize) -> Vec<(u32, f32, Vec<[f64; 3]>)> {
    let mut out = Vec::new();
    velocities(rx);
    let melee = &mut t.players.get_mut(&p).unwrap().melee;
    (melee.server_vel, melee.grounded) = ([0.0, -0.0784, 0.0], true);
    for tick in 0..6000 {
        run(t, 1);
        t.tell_of_players();
        let pl = t.players.get_mut(&p).unwrap();
        (pl.melee.server_vel, pl.melee.grounded) = ([0.0, -0.0784, 0.0], true);
        let lost = 20.0 - pl.health;
        pl.health = 20.0;
        pl.invulnerable = 0;
        let sent = velocities(rx);
        if lost > 0.0 {
            out.push((tick, lost, sent));
            if out.len() >= hits {
                break;
            }
        }
        // The zoglin stays where it is: it only has to turn and hit.
        let m = t.mobs.list.get_mut(&z).unwrap();
        m.pos = [0.5, -60.0, 0.5];
    }
    out
}

#[test]
fn zoglins_hunt_players_and_toss_them() {
    let mut t = sim("zoglin-hunt");
    calm(&mut t);
    t.s.difficulty = 2; // on easy a blow does less
    let (p, mut rx) = join(&mut t, [2.0, -60.0, 0.5]);
    let z = t.summon_nbt("zoglin", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert_eq!(t.mobs.list[&z].max_health(), 40.0);
    assert!(t.mobs.list[&z].ai.mind.is_active(Activity::Idle), "idle until it sees someone");
    let hits = blows(&mut t, z, p, &mut rx, 6);
    assert_eq!(hits.len(), 6, "it kept hitting: {hits:?}");
    let m = &t.mobs.list[&z];
    assert_eq!(m.target, Some(p), "the player is its attack target");
    assert_eq!(m.ai.mind.entity(Mem::AttackTarget), Some(p));
    assert!(m.ai.mind.is_active(Activity::Fight) && !m.ai.mind.is_active(Activity::Idle), "it fights");
    assert!(m.aggressive(), "and shows it");
    for (tick, lost, sent) in &hits {
        // Half the attack damage (6) plus 0 to 5.
        assert!((3.0..=8.0).contains(lost) && lost.fract() == 0.0, "tick {tick}: {lost} damage");
        // The usual knockback of a hit (0.36 up, 0.4 along the ground), and on top of it the
        // toss: up to half a block a tick upwards and 0.2 to 0.7 along the ground, any way
        // (vanilla turns it by up to ten radians).
        assert_eq!(sent.len(), 1, "tick {tick}: tossed: {sent:?}");
        let toss = [sent[0][0] - 0.4, sent[0][1] - 0.3608, sent[0][2]];
        let flat = toss[0].hypot(toss[2]);
        assert!((0.0..0.5).contains(&toss[1]) && (0.2..0.7001).contains(&flat), "tick {tick}: {toss:?}");
    }
    let gaps: Vec<u32> = hits.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.iter().all(|&g| g >= 40), "two seconds between blows: {gaps:?}");
    assert!(gaps.iter().any(|&g| g <= 44), "and not much more when the target stays: {gaps:?}");
}

#[test]
fn baby_zoglins_nip_often_and_toss_nobody() {
    let mut t = sim("zoglin-baby");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [1.6, -60.0, 0.5]);
    let z = t.summon_nbt("zoglin", [0.5, -60.0, 0.5], &nbt("{IsBaby:1b,PersistenceRequired:1b}")).unwrap();
    let m = &t.mobs.list[&z];
    assert!(m.is_baby());
    assert!((m.width() - 0.75).abs() < 1e-6 && (m.height() - 0.85).abs() < 1e-6, "its own small size: {} x {}", m.width(), m.height());
    let hits = blows(&mut t, z, p, &mut rx, 6);
    assert_eq!(hits.len(), 6, "{hits:?}");
    for (tick, lost, sent) in &hits {
        // Half a point of attack damage.
        assert_eq!(*lost, 0.5, "tick {tick}");
        assert!(plain_push(sent), "tick {tick}: no toss: {sent:?}");
    }
    let gaps: Vec<u32> = hits.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.iter().all(|&g| g >= 15), "three quarters of a second between nips: {gaps:?}");
    assert!(gaps.iter().any(|&g| g < 40), "much sooner than a grown one: {gaps:?}");
    // The save keeps what it is.
    let c = crate::game::mob::save::save(&t.mobs.list[&z]);
    assert_eq!(c.int("IsBaby"), Some(1));
}

#[test]
fn zoglins_attack_any_mob_but_zoglins_and_creepers() {
    let mut t = sim("zoglin-mobs");
    calm(&mut t);
    // A creative player keeps the area ticking without being prey.
    let (p, _rx) = join(&mut t, [0.5, -60.0, 12.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let z = t.summon_nbt("zoglin", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let other = t.summon_nbt("zoglin", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let creeper = t.summon_nbt("creeper", [0.5, -60.0, 2.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    for _ in 0..100 {
        run(&mut t, 1);
        for id in [z, other] {
            assert_eq!(t.mobs.list[&id].target, None, "nothing here is prey");
        }
    }
    assert_eq!(t.mobs.list[&creeper].health, 20.0);
    // A pig further away than both: both zoglins go for it at once (sensors look once a
    // second) and it is dead soon after.
    let pig = t.summon_nbt("pig", [6.5, -60.0, 4.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    let mut hunted = false;
    for _ in 0..600 {
        run(&mut t, 1);
        hunted |= t.mobs.list.get(&z).is_some_and(|m| m.target == Some(pig)) && t.mobs.list.get(&other).is_some_and(|m| m.target == Some(pig));
        if !t.mobs.list.contains_key(&pig) {
            break;
        }
    }
    assert!(hunted, "both went for the pig");
    assert!(!t.mobs.list.contains_key(&pig), "and killed it");
    // With the prey gone they calm down again.
    run(&mut t, 40);
    for id in [z, other] {
        let m = &t.mobs.list[&id];
        assert_eq!(m.target, None);
        assert!(m.ai.mind.is_active(Activity::Idle) && !m.aggressive(), "back to idling");
    }
    assert_eq!(t.mobs.list[&creeper].health, 20.0, "the creeper was never touched");
    assert!(t.mobs.list.values().filter(|m| m.ty == ty::ZOGLIN).all(|m| m.health == 40.0), "nor did they fight each other");
}

#[test]
fn a_zoglin_turns_on_what_hurts_it_for_ten_seconds() {
    let mut t = sim("zoglin-revenge");
    calm(&mut t);
    // The player stands behind a wall: the zoglin cannot see it, so only pain points at it.
    let (p, _rx) = join(&mut t, [0.5, -60.0, 6.5]);
    for x in -3..=3 {
        for y in -60..=-57 {
            t.set_block(x, y, 4, st("stone", &[]), true);
        }
    }
    let z = t.summon_nbt("zoglin", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 60);
    assert_eq!(t.mobs.list[&z].target, None, "out of sight, out of mind");
    t.hurt_mob(z, 1.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 1);
    let m = &t.mobs.list[&z];
    assert_eq!(m.target, Some(p), "whoever hurt it is its target");
    assert!(m.ai.mind.ttl(Mem::AttackTarget) <= 200, "for ten seconds: {}", m.ai.mind.ttl(Mem::AttackTarget));
    assert!(m.ai.mind.is_active(Activity::Fight));
    // It never gets to see the player (kept healthy and out of reach): the memory runs out.
    let mut forgot = None;
    for tick in 0..260 {
        run(&mut t, 1);
        let pl = t.players.get_mut(&p).unwrap();
        pl.health = 20.0;
        let m = t.mobs.list.get_mut(&z).unwrap();
        m.pos = [0.5, -60.0, 0.5];
        if m.target.is_none() {
            forgot = Some(tick);
            break;
        }
    }
    let forgot = forgot.expect("it gave up");
    assert!((190..=205).contains(&forgot), "after ten seconds: {forgot}");
}

#[test]
fn idle_zoglins_stroll_about() {
    let mut t = sim("zoglin-stroll");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, -60.0, 8.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let z = t.summon_nbt("zoglin", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let (mut walked, mut last) = (0.0, t.mobs.list[&z].pos);
    for _ in 0..6000 {
        run(&mut t, 1);
        let m = t.mobs.list.get_mut(&z).unwrap();
        walked += ((m.pos[0] - last[0]).powi(2) + (m.pos[2] - last[2]).powi(2)).sqrt();
        // Kept near the player, where mobs are ticked.
        if m.pos[0].abs() > 12.0 || m.pos[2].abs() > 12.0 {
            m.pos = [0.5, -60.0, 0.5];
        }
        last = m.pos;
        if walked > 6.0 {
            break;
        }
    }
    assert!(walked > 6.0, "it wandered: {walked}");
    assert_eq!(t.mobs.list[&z].target, None, "a creative player is no prey");
}

#[test]
fn one_zoglin_in_five_starts_as_a_baby() {
    let mut t = sim("zoglin-babies");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let mut babies = 0;
    for i in 0..400 {
        let z = t.summon("zoglin", [(i % 20) as f64 + 0.5, -60.0, (i / 20) as f64 + 3.5]).unwrap();
        let m = &t.mobs.list[&z];
        if m.is_baby() {
            babies += 1;
            assert_eq!(m.attr(crate::game::mob::types_gen::attr::ATTACK_DAMAGE), 0.5);
        }
    }
    // 80 expected, with a standard deviation of 8.
    assert!((40..=120).contains(&babies), "{babies} of 400");
}

// ----- hoglins -----

/// A hoglin that stays a hoglin in the Overworld.
const HOGLIN: &str = "{IsImmuneToZombification:1b,PersistenceRequired:1b}";

pub(super) fn flat_dist(t: &Sim, id: i32, to: [f64; 3]) -> f64 {
    let p = t.mobs.list[&id].pos;
    ((p[0] - to[0]).powi(2) + (p[2] - to[2]).powi(2)).sqrt()
}

pub(super) fn of_type(t: &Sim, ty: u16) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty).map(|m| m.id).collect()
}

#[test]
fn hoglins_charge_players_and_toss_them() {
    let mut t = sim("hoglin-charge");
    calm(&mut t);
    t.s.difficulty = 2; // on easy a blow does less
    let (p, mut rx) = join(&mut t, [2.0, -60.0, 0.5]);
    let h = t.summon_nbt("hoglin", [0.5, -60.0, 0.5], &nbt(HOGLIN)).unwrap();
    assert_eq!(t.mobs.list[&h].max_health(), 40.0);
    let hits = blows(&mut t, h, p, &mut rx, 5);
    assert_eq!(hits.len(), 5, "it kept hitting: {hits:?}");
    let m = &t.mobs.list[&h];
    assert_eq!(m.target, Some(p), "the player is its attack target");
    assert!(m.ai.mind.is_active(Activity::Fight) && m.aggressive(), "it fights and shows it");
    for (tick, lost, sent) in &hits {
        assert!((3.0..=8.0).contains(lost) && lost.fract() == 0.0, "tick {tick}: {lost} damage");
        assert_eq!(sent.len(), 1, "tick {tick}: tossed: {sent:?}");
    }
    let gaps: Vec<u32> = hits.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.iter().all(|&g| g >= 40), "two seconds between blows: {gaps:?}");
    // A baby's bite is half a point and tosses nobody.
    let mut t = sim("hoglin-charge-baby");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [1.6, -60.0, 0.5]);
    let b = t.summon_nbt("hoglin", [0.5, -60.0, 0.5], &nbt("{Age:-24000,IsImmuneToZombification:1b,PersistenceRequired:1b}")).unwrap();
    let m = &t.mobs.list[&b];
    assert!(m.is_baby() && (m.width() - 0.75).abs() < 1e-6 && (m.height() - 0.85).abs() < 1e-6, "a baby of its own size");
    assert_eq!(m.attr(crate::game::mob::types_gen::attr::ATTACK_DAMAGE), 0.5);
    let nips = blows(&mut t, b, p, &mut rx, 3);
    assert_eq!(nips.len(), 3, "{nips:?}");
    assert!(nips.iter().all(|(_, lost, sent)| *lost == 0.5 && plain_push(sent)), "{nips:?}");
}

#[test]
fn a_hurt_hoglin_strikes_back_and_the_hoglins_it_sees_join_in() {
    let mut t = sim("hoglin-revenge");
    calm(&mut t);
    // A creative player keeps the area ticking without being prey.
    let (p, _rx) = join(&mut t, [0.5, -60.0, 10.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let a = t.summon_nbt("hoglin", [0.5, -60.0, 0.5], &nbt(HOGLIN)).unwrap();
    let b = t.summon_nbt("hoglin", [3.5, -60.0, 0.5], &nbt(HOGLIN)).unwrap();
    let pig = t.summon_nbt("pig", [-3.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    // Long enough for every sensor to have looked at what the others found (each looks
    // once a second, starting at a random tick).
    run(&mut t, 45);
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert_eq!(m.target, None, "a pig is no prey");
        assert!(m.ai.mind.is_active(Activity::Idle));
    }
    assert_eq!(t.mobs.list[&a].ai.mind.entities(Mem::NearestVisibleAdultHoglins), &[b], "it sees the other");
    assert_eq!(t.mobs.list[&a].ai.mind.int(Mem::VisibleAdultHoglinCount), Some(1));
    t.hurt_mob(a, 1.0, DamageKind::MobAttack, Some(pig));
    assert_eq!(t.mobs.list[&a].ai.mind.entity(Mem::AttackTarget), Some(pig), "it turns on what hurt it");
    assert_eq!(t.mobs.list[&b].ai.mind.entity(Mem::AttackTarget), Some(pig), "and so does the hoglin it sees");
    assert!(t.mobs.list[&b].ai.mind.ttl(Mem::AttackTarget) <= 200, "for ten seconds");
    run(&mut t, 1);
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert!(m.target == Some(pig) && m.ai.mind.is_active(Activity::Fight) && m.aggressive(), "both fight");
    }
    for _ in 0..600 {
        run(&mut t, 1);
        if !t.mobs.list.contains_key(&pig) {
            break;
        }
    }
    assert!(!t.mobs.list.contains_key(&pig), "the pig is dead");
    run(&mut t, 40);
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert!(m.target.is_none() && m.ai.mind.is_active(Activity::Idle) && !m.aggressive(), "back to idling");
    }
    // Only the blow that started it shows.
    assert_eq!((t.mobs.list[&a].health, t.mobs.list[&b].health), (39.0, 40.0), "they never hit each other");
    // Hoglins do not turn on each other either.
    t.hurt_mob(a, 1.0, DamageKind::MobAttack, Some(b));
    run(&mut t, 2);
    assert_eq!(t.mobs.list[&a].target, None, "no revenge on a hoglin");
}

#[test]
fn a_hurt_baby_hoglin_runs_away() {
    let mut t = sim("hoglin-baby-flees");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, -60.0, 8.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let baby = t.summon_nbt("hoglin", [0.5, -60.0, 0.5], &nbt("{Age:-24000,IsImmuneToZombification:1b,PersistenceRequired:1b}")).unwrap();
    let pig = t.summon_nbt("pig", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    run(&mut t, 30);
    t.hurt_mob(baby, 0.5, DamageKind::MobAttack, Some(pig));
    let m = &t.mobs.list[&baby];
    assert_eq!(m.ai.mind.entity(Mem::AvoidTarget), Some(pig), "it flees what hurt it");
    let ttl = m.ai.mind.ttl(Mem::AvoidTarget);
    assert!((100..=400).contains(&ttl), "for 5 to 20 seconds: {ttl}");
    assert_eq!(m.ai.mind.entity(Mem::AttackTarget), None, "and does not fight");
    let mut furthest: f64 = 0.0;
    let mut fled = 0;
    for _ in 0..ttl - 1 {
        run(&mut t, 1);
        fled += t.mobs.list[&baby].ai.mind.is_active(Activity::Avoid) as i64;
        furthest = furthest.max(flat_dist(&t, baby, [2.5, -60.0, 0.5]));
    }
    assert!(fled >= ttl - 3, "fleeing all that time: {fled} of {ttl}");
    assert!(furthest > 9.0, "it ran: {furthest}");
    run(&mut t, 5);
    let m = &t.mobs.list[&baby];
    assert!(m.ai.mind.is_active(Activity::Idle) && !m.ai.mind.has(Mem::AvoidTarget), "then it calms down");
    assert_eq!(t.mobs.list[&pig].health, 10.0, "the pig was never touched");
}

#[test]
fn warped_fungus_keeps_hoglins_away() {
    let mut t = sim("hoglin-repellent");
    calm(&mut t);
    // The player stands by a warped fungus: prey a hoglin never gets to.
    let (p, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    t.set_block(1, -60, 0, st("warped_fungus", &[]), true);
    let h = t.summon_nbt("hoglin", [5.5, -60.0, 0.5], &nbt(HOGLIN)).unwrap();
    let (mut pacified, mut away, mut hunted) = (false, false, 0);
    for _ in 0..1200 {
        run(&mut t, 1);
        let m = &t.mobs.list[&h];
        let near = flat_dist(&t, h, [1.5, -60.0, 0.5]);
        pacified |= m.ai.mind.has(Mem::Pacified) && m.ai.mind.pos(Mem::NearestRepellent) == Some([1, -60, 0]);
        away |= pacified && near > 8.0;
        if m.ai.mind.has(Mem::Pacified) {
            assert_eq!(m.target, None, "a pacified hoglin has no target");
        }
        hunted += m.target.is_some() as u32;
        assert_eq!(t.players[&p].health, 20.0, "it never reached the player");
        // Kept where mobs are ticked.
        let m = t.mobs.list.get_mut(&h).unwrap();
        if m.pos[0].abs() > 20.0 || m.pos[2].abs() > 20.0 {
            m.pos = [12.5, -60.0, 0.5];
        }
    }
    assert!(pacified, "the fungus pacified it");
    assert!(away, "and it walked away from it");
    // Without the fungus the player is prey like any other (once the hoglin, put back in
    // sight, has forgotten the fungus).
    t.set_block(1, -60, 0, 0, true);
    t.mobs.list.get_mut(&h).unwrap().pos = [6.5, -60.0, 0.5];
    for _ in 0..1200 {
        run(&mut t, 1);
        if t.players[&p].health < 20.0 {
            break;
        }
        let m = t.mobs.list.get_mut(&h).unwrap();
        if m.pos[0].abs() > 12.0 || m.pos[2].abs() > 12.0 {
            m.pos = [6.5, -60.0, 0.5];
        }
    }
    assert!(t.players[&p].health < 20.0, "with the fungus gone it attacks (it had a target for {hunted} ticks before)");
}

#[test]
fn hoglins_breed_on_crimson_fungus() {
    let mut t = sim("hoglin-breed");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let a = t.summon_nbt("hoglin", [-2.5, -60.0, 0.5], &nbt("{IsImmuneToZombification:1b}")).unwrap();
    let b = t.summon_nbt("hoglin", [2.5, -60.0, 0.5], &nbt("{IsImmuneToZombification:1b}")).unwrap();
    for id in [a, b] {
        let pl = t.players.get_mut(&p).unwrap();
        let sel = pl.inv.selected;
        pl.inv.set(sel, stack("crimson_fungus", 1));
        assert!(!t.mobs.list[&id].persistent);
        t.interact_mob(p, id, 0);
        let m = &t.mobs.list[&id];
        assert_eq!(m.in_love, 600, "fed, it is in love");
        assert!(m.persistent, "and stays for good");
    }
    let mut together = false;
    for _ in 0..600 {
        run(&mut t, 1);
        together |= t.mobs.list[&a].ai.mind.entity(Mem::BreedTarget) == Some(b) && t.mobs.list[&b].ai.mind.entity(Mem::BreedTarget) == Some(a);
        if of_type(&t, ty::HOGLIN).len() > 2 {
            break;
        }
    }
    assert!(together, "each was the other's breed target");
    let babies: Vec<i32> = of_type(&t, ty::HOGLIN).into_iter().filter(|id| ![a, b].contains(id)).collect();
    assert_eq!(babies.len(), 1, "one baby");
    let baby = &t.mobs.list[&babies[0]];
    assert!(baby.is_baby() && baby.persistent, "a baby that stays for good");
    assert_eq!(baby.attr(crate::game::mob::types_gen::attr::ATTACK_DAMAGE), 0.5);
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert_eq!(m.in_love, 0);
        // (Whoever's turn ended after they bred has rested for a tick.)
        assert!([5999, 6000].contains(&m.baby_age), "no more breeding for five minutes: {}", m.baby_age);
    }
    run(&mut t, 3);
    for id in [a, b] {
        assert!(!t.mobs.list[&id].ai.mind.has(Mem::BreedTarget), "the breed targets are forgotten");
    }
    // The baby keeps to the grown ones: put far off, it comes back within five blocks.
    // (Unlike its parents it is not immune: left as it is, it would be a zoglin in 15 seconds.)
    let id = babies[0];
    let m = t.mobs.list.get_mut(&id).unwrap();
    assert!(!crate::game::mob::kinds::hoglin::immune_to_zombification(m));
    m.data.set_bool(crate::game::mob::types_gen::meta::HOGLIN_IMMUNE_TO_ZOMBIFICATION, true);
    m.pos = [0.5, -60.0, 13.5];
    let mut close = false;
    for _ in 0..1200 {
        run(&mut t, 1);
        let at = t.mobs.list[&id].pos;
        close = [a, b].iter().any(|&g| flat_dist(&t, g, at) < 5.0);
        if close {
            break;
        }
        for g in [a, b] {
            let m = t.mobs.list.get_mut(&g).unwrap();
            if m.pos[0].abs() > 6.0 || m.pos[2].abs() > 6.0 {
                m.pos = [0.5, -60.0, 0.5];
            }
        }
    }
    assert!(close, "the baby followed the adults");
}

#[test]
fn outnumbered_hoglins_flee_piglins() {
    let mut t = sim("hoglin-outnumbered");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, -60.0, 10.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let h = t.summon_nbt("hoglin", [0.5, -60.0, 0.5], &nbt(HOGLIN)).unwrap();
    let piglins: Vec<i32> = (0..3)
        .map(|i| t.summon_nbt("piglin", [2.5, -60.0, i as f64 - 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b,IsImmuneToZombification:1b}")).unwrap())
        .collect();
    run(&mut t, 45);
    let m = &t.mobs.list[&h];
    assert_eq!(m.ai.mind.int(Mem::VisibleAdultPiglinCount), Some(3), "it counts the piglins");
    assert!(m.ai.mind.entity(Mem::NearestVisibleAdultPiglin).is_some());
    assert_eq!(m.target, None, "and leaves them alone");
    // Hurt by one, it hits back once, then thinks better of it.
    let m = t.mobs.list.get_mut(&h).unwrap();
    m.pos = [0.5, -60.0, 0.5];
    t.hurt_mob(h, 1.0, DamageKind::MobAttack, Some(piglins[1]));
    assert_eq!(t.mobs.list[&h].ai.mind.entity(Mem::AttackTarget), Some(piglins[1]));
    let mut fled = false;
    for _ in 0..200 {
        run(&mut t, 1);
        if t.mobs.list[&h].ai.mind.is_active(Activity::Avoid) {
            fled = true;
            break;
        }
    }
    assert!(fled, "outnumbered, it flees after its blow");
    let m = &t.mobs.list[&h];
    assert_eq!(m.ai.mind.entity(Mem::AvoidTarget), Some(piglins[1]));
    assert_eq!(m.ai.mind.entity(Mem::AttackTarget), None);
    assert!(t.mobs.list[&piglins[1]].health < 16.0, "the blow landed");
    let mut furthest: f64 = 0.0;
    for _ in 0..100 {
        run(&mut t, 1);
        furthest = furthest.max(flat_dist(&t, h, [2.5, -60.0, 0.5]));
    }
    assert!(furthest > 8.0, "it ran from them: {furthest}");
}

#[test]
fn hoglins_turn_into_zoglins_outside_the_nether() {
    let zombify = |d| Now::on_day(d, 0).at(Attr::PIGLINS_ZOMBIFY, || 0).as_bool();
    assert!(zombify(Dim::Overworld) && zombify(Dim::End) && !zombify(Dim::Nether));
    let mut t = sim("hoglin-zombify");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, -60.0, 6.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let h = t.summon_nbt("hoglin", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,CustomName:\"Hamlet\"}")).unwrap();
    let baby = t.summon_nbt("hoglin", [3.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,Age:-24000}")).unwrap();
    let immune = t.summon_nbt("hoglin", [-3.5, -60.0, 0.5], &nbt(HOGLIN)).unwrap();
    run(&mut t, 1);
    assert!(t.mobs.list[&h].data.snapshot().shaking, "Bedrock is told it shakes");
    assert!(!t.mobs.list[&immune].data.snapshot().shaking);
    let c = crate::game::mob::save::save(&t.mobs.list[&h]);
    assert_eq!((c.int("TimeInOverworld"), c.int("IsImmuneToZombification"), c.int("CannotBeHunted")), (Some(1), Some(0), Some(0)));
    run(&mut t, 299);
    assert_eq!(of_type(&t, ty::HOGLIN).len(), 3, "fifteen seconds as hoglins");
    run(&mut t, 2);
    assert_eq!(of_type(&t, ty::HOGLIN), vec![immune], "only the immune one is left");
    let zoglins = of_type(&t, ty::ZOGLIN);
    assert_eq!(zoglins.len(), 2);
    let grown = zoglins.iter().map(|id| &t.mobs.list[id]).find(|m| !m.is_baby()).expect("a grown zoglin");
    assert!(grown.custom_name.is_some(), "it keeps its name");
    assert!(grown.has_effect(crate::game::effect::NAUSEA), "and is dizzy");
    assert!(grown.persistent);
    let small = zoglins.iter().map(|id| &t.mobs.list[id]).find(|m| m.is_baby()).expect("a baby zoglin");
    assert_eq!(small.attr(crate::game::mob::types_gen::attr::ATTACK_DAMAGE), 0.5);
    let _ = baby;
}

#[test]
fn one_hoglin_in_five_starts_as_a_baby() {
    let mut t = sim("hoglin-babies");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let mut babies = 0;
    for i in 0..400 {
        let h = t.summon("hoglin", [(i % 20) as f64 + 0.5, -60.0, (i / 20) as f64 + 3.5]).unwrap();
        babies += t.mobs.list[&h].is_baby() as i32;
    }
    // A fifth, plus the twentieth of the rest every later animal of a group may be.
    assert!((45..=135).contains(&babies), "{babies} of 400");
}
