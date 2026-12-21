//! Mobs that think with a brain (mob/brain) on the flat test world (players stand at
//! y = -60 on grass): zoglins (mob/kinds/zoglin.rs).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::brain::{Activity, Mem};
use crate::game::mob::types_gen::id as ty;

/// No wild mobs: a test's own mobs are all there is.
fn calm(s: &mut Sim) {
    s.rules.set("spawn_mobs", 0);
}

fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn nbt(s: &str) -> crate::nbt::Compound {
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

/// Let a zoglin at the origin fight the player `p` standing next to it until it has landed
/// `hits` blows. Returns (tick, damage, velocities sent) of each. The player is healed
/// and put back after every tick, so only the blows differ.
fn blows(t: &mut Sim, z: i32, p: i32, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, hits: usize) -> Vec<(u32, f32, Vec<[f64; 3]>)> {
    let mut out = Vec::new();
    velocities(rx);
    for tick in 0..6000 {
        run(t, 1);
        let pl = t.players.get_mut(&p).unwrap();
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
        // The toss (on top of the usual knockback of a hit, which clients work out from
        // the hurt): up to half a block a tick upwards and 0.2 to 0.7 along the ground.
        assert_eq!(sent.len(), 1, "tick {tick}: tossed: {sent:?}");
        let toss = sent[0];
        let flat = (toss[0] * toss[0] + toss[2] * toss[2]).sqrt();
        assert!((0.0..0.5).contains(&toss[1]) && (0.2..0.7001).contains(&flat), "tick {tick}: {toss:?}");
    }
    let gaps: Vec<u32> = hits.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.iter().all(|&g| g >= 40), "two seconds between blows: {gaps:?}");
    assert!(gaps.iter().any(|&g| g <= 44), "and not much more when the target stays: {gaps:?}");
}

#[test]
fn baby_zoglins_nip_often_and_toss_nothing() {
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
        assert!(sent.is_empty(), "tick {tick}: no toss: {sent:?}");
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
            t.set_block(x, y, 4, super::redstone_tests::st("stone", &[]), true);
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
