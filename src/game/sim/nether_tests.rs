//! Nether mobs (mob/kinds/blaze.rs, ghast.rs) on the flat test world (players stand at
//! y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::kinds::{blaze, ghast};
use crate::game::mob::projectile as pj;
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

fn of_type(t: &Sim, ty: u16) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty && !m.dead && !m.removed).map(|m| m.id).collect()
}

fn wrap(deg: f32) -> f32 {
    let d = deg % 360.0;
    if d >= 180.0 {
        d - 360.0
    } else if d < -180.0 {
        d + 360.0
    } else {
        d
    }
}

#[test]
fn blazes_charge_then_shoot_three_fireballs() {
    let mut t = sim("blaze-shoot");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    let b = t.summon_nbt("blaze", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert_eq!(t.mobs.list[&b].max_health(), 20.0);
    let uuid = t.mobs.list[&b].uuid;
    // The shots scatter widely, so it shoots until two volleys were seen and one fireball
    // has landed (the player's health is topped up meanwhile).
    let (mut balls, mut shot_at, mut burning, mut hit) = (Vec::new(), Vec::new(), Vec::new(), false);
    let mut charged_at = None;
    for tick in 0..6000 {
        let charged = blaze::is_charged(&t.mobs.list[&b]);
        if charged && charged_at.is_none() {
            charged_at = Some(tick);
        }
        run(&mut t, 1);
        for id in of_type(&t, ty::SMALL_FIREBALL) {
            if !balls.contains(&id) {
                assert_eq!(pj::proj(&t.mobs.list[&id]).unwrap().owner, Some(uuid), "the blaze's own");
                balls.push(id);
                shot_at.push(tick);
                burning.push(charged);
            }
        }
        let pl = t.players.get_mut(&p).unwrap();
        hit |= pl.health < 20.0;
        pl.health = 20.0;
        if balls.len() >= 6 && hit {
            break;
        }
    }
    assert_eq!(t.mobs.list[&b].target, Some(p), "it is after the player");
    assert!(balls.len() >= 6, "two volleys: {shot_at:?}");
    assert!(burning.iter().all(|&c| c), "it burns while it shoots: {burning:?}");
    assert!(shot_at[0] - charged_at.unwrap() >= 59, "three seconds of charging first: {charged_at:?} {shot_at:?}");
    let gaps: Vec<i32> = shot_at.windows(2).map(|w| w[1] - w[0]).collect();
    // Three shots six ticks apart, then five seconds of rest and three of charging.
    assert_eq!(&gaps[..2], &[6, 6], "{shot_at:?}");
    assert!(gaps[2] >= 166, "{shot_at:?}");
    assert_eq!(&gaps[3..5], &[6, 6], "{shot_at:?}");
    assert!(hit, "a fireball landed");
}

#[test]
fn blazes_rise_to_a_target_above_them_and_sink_slowly() {
    let mut t = sim("blaze-rise");
    calm(&mut t);
    // A player well above it: higher than the allowance it rerolls can ever be.
    let (p, _rp) = join(&mut t, [8.5, -48.0, 0.5]);
    let b = t.summon_nbt("blaze", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let mut top = -60.0_f64;
    for _ in 0..600 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        top = top.max(t.mobs.list[&b].pos[1]);
        if top > -57.0 {
            break;
        }
    }
    assert!(top > -57.0, "it lifted itself towards the player: {top}");
    // Nothing to attack: it sinks, far slower than a fall, and lands unhurt.
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let (mut fastest, mut landed) = (0.0_f64, false);
    for _ in 0..1200 {
        run(&mut t, 1);
        let m = &t.mobs.list[&b];
        fastest = fastest.min(m.vel[1]);
        if m.on_ground && m.target.is_none() {
            landed = true;
            break;
        }
    }
    let m = &t.mobs.list[&b];
    assert!(landed, "back on the ground: {:?}", m.pos);
    assert!(fastest > -0.25, "sinking, not falling: {fastest}");
    assert_eq!(m.health, 20.0, "no fall damage");
}

#[test]
fn water_hurts_blazes() {
    let mut t = sim("blaze-water");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let water = st("water", &[("level", "0")]);
    for x in -2..=2 {
        for z in -2..=2 {
            t.set_block(x, -60, z, water, false);
        }
    }
    let b = t.summon_nbt("blaze", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let mut hurt = false;
    for _ in 0..40 {
        run(&mut t, 1);
        if t.mobs.list[&b].health < 20.0 {
            hurt = true;
            break;
        }
    }
    assert!(hurt, "water hurts it");
    // Fire and lava never do.
    let before = t.mobs.list[&b].health;
    assert!(!t.hurt_mob(b, 4.0, DamageKind::Lava, None));
    assert!(!t.hurt_mob(b, 1.0, DamageKind::OnFire, None));
    assert_eq!(t.mobs.list[&b].health, before);
}

#[test]
fn ghasts_drift_about_facing_where_they_go() {
    let mut t = sim("ghast-drift");
    calm(&mut t);
    // A creative player keeps it ticking without being a target.
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let g = t.summon_nbt("ghast", [0.5, -30.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert_eq!(t.mobs.list[&g].max_health(), 10.0);
    let (mut way, mut faced, mut checked) = (0.0, 0, 0);
    for _ in 0..400 {
        let (before, drift) = (t.mobs.list[&g].pos, t.mobs.list[&g].vel);
        run(&mut t, 1);
        let m = &t.mobs.list[&g];
        way += ((m.pos[0] - before[0]).powi(2) + (m.pos[1] - before[1]).powi(2) + (m.pos[2] - before[2]).powi(2)).sqrt();
        // Its heading follows the motion it had when the tick began (less what a tick
        // rounds off: motion under 0.003 on an axis stops).
        let drift = drift.map(|v| if v.abs() < 0.003 { 0.0 } else { v });
        if drift[0].hypot(drift[2]) > 0.05 {
            checked += 1;
            let heading = -(drift[0].atan2(drift[2]) as f32).to_degrees();
            if wrap(m.yaw - heading).abs() < 0.5 {
                faced += 1;
            }
        }
        // Mobs far from every player stand still: put it back before it floats that far.
        if (m.pos[0] - 0.5).hypot(m.pos[2] - 0.5) > 24.0 {
            let m = t.mobs.list.get_mut(&g).unwrap();
            m.pos = [0.5, -30.0, 0.5];
        }
    }
    let m = &t.mobs.list[&g];
    assert!(m.target.is_none());
    assert!(way > 20.0, "it floats about: {way}");
    assert!(checked > 100 && faced == checked, "facing the way it drifts: {faced} of {checked}");
    assert_eq!(m.health, 10.0);
}

#[test]
fn ghasts_cry_then_spit_fireballs_at_a_player_in_sight() {
    let mut t = sim("ghast-shoot");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [0.5, -60.0, 0.5]);
    let home = [24.5, -58.0, 0.5];
    let g = t.summon_nbt("ghast", home, &nbt("{PersistenceRequired:1b}")).unwrap();
    let uuid = t.mobs.list[&g].uuid;
    while rp.try_recv().is_ok() {}
    let (mut balls, mut shot_at, mut open, mut cries, mut shots) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut was_at = home;
    for tick in 0..4000 {
        let charging = ghast::is_charging(&t.mobs.list[&g]);
        was_at = t.mobs.list[&g].pos;
        run(&mut t, 1);
        let mut fresh = false;
        for id in of_type(&t, ty::FIREBALL) {
            if !balls.contains(&id) {
                let ball = &t.mobs.list[&id];
                let pr = pj::proj(ball).unwrap();
                assert_eq!(pr.owner, Some(uuid), "the ghast's own");
                assert_eq!(pr.explosion_power, 1);
                let to_player = [0.5 - ball.pos[0], -59.0 - ball.pos[1], 0.5 - ball.pos[2]];
                let along = (0..3).map(|a| to_player[a] * ball.vel[a]).sum::<f64>() / to_player.iter().map(|v| v * v).sum::<f64>().sqrt();
                let speed = ball.vel.iter().map(|v| v * v).sum::<f64>().sqrt();
                assert!(along > 0.99 * speed, "straight at the player: {:?} from {:?}", ball.vel, ball.pos);
                balls.push(id);
                shot_at.push(tick);
                open.push(charging);
                fresh = true;
            }
        }
        while let Ok(e) = rp.try_recv() {
            match *e {
                Event::LevelEvent { java: 1015, .. } => cries.push(tick),
                Event::LevelEvent { java: 1016, .. } => shots.push(tick),
                _ => {}
            }
        }
        t.players.get_mut(&p).unwrap().health = 20.0;
        if balls.len() >= 3 {
            break;
        }
        let m = t.mobs.list.get_mut(&g).unwrap();
        if fresh || m.target.is_none() {
            // Back to its place: left to drift it floats out of range, or too far up or
            // down to take the player as a target at all.
            m.pos = home;
            m.vel = [0.0; 3];
        }
    }
    let m = &t.mobs.list[&g];
    assert_eq!(m.target, Some(p), "it is after the player");
    assert_eq!(balls.len(), 3, "{shot_at:?}");
    assert!(open.iter().all(|&c| c), "its mouth is open before each shot: {open:?}");
    assert!(shot_at.windows(2).all(|w| w[1] - w[0] >= 60), "a second to charge and two to rest: {shot_at:?}");
    assert_eq!(shots, shot_at, "each shot is heard");
    assert!(cries.len() >= 3 && cries[0] < shots[0], "the warning cry comes first: {cries:?} {shots:?}");
    // It faces its target (from where it was when the tick began).
    let heading = -((0.5 - was_at[0]).atan2(0.5 - was_at[2]) as f32).to_degrees();
    assert!(wrap(m.yaw - heading).abs() < 0.5, "{} {heading}", m.yaw);
}

#[test]
fn ghasts_only_take_players_near_their_own_height() {
    let mut t = sim("ghast-height");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    // Ten blocks higher than the player: no target, however long it looks.
    let g = t.summon_nbt("ghast", [20.5, -50.0, 0.5], &nbt("{NoGravity:1b,PersistenceRequired:1b}")).unwrap();
    for _ in 0..200 {
        run(&mut t, 1);
        let m = t.mobs.list.get_mut(&g).unwrap();
        assert!(m.target.is_none());
        m.pos = [20.5, -50.0, 0.5];
        m.vel = [0.0; 3];
    }
    // Level with the player it has them soon enough.
    let mut found = false;
    for _ in 0..400 {
        let m = t.mobs.list.get_mut(&g).unwrap();
        m.pos = [20.5, -58.0, 0.5];
        m.vel = [0.0; 3];
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        if t.mobs.list[&g].target == Some(p) {
            found = true;
            break;
        }
    }
    assert!(found, "a player within four blocks of its height is a target");
}

#[test]
fn a_fireball_batted_back_kills_a_ghast() {
    let mut t = sim("ghast-return");
    calm(&mut t);
    // The player faces south (yaw 0), the ghast hangs in front of them.
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    let g = t.summon_nbt("ghast", [0.5, -60.0, 12.5], &nbt("{NoAI:1b,PersistenceRequired:1b,ExplosionPower:3b}")).unwrap();
    assert_eq!(ghast::explosion_power(&t.mobs.list[&g]), 3);
    assert_eq!(t.mob_nbt(g).unwrap().int("ExplosionPower"), Some(3));
    // Fire never hurts it, nor does a fireball that is nobody's or a player's own blow.
    assert!(!t.hurt_mob(g, 4.0, DamageKind::OnFire, None));
    assert!(!t.hurt_mob(g, 6.0, DamageKind::UnattributedFireball, None));
    assert!(!t.hurt_mob(g, 6.0, DamageKind::Fireball, Some(p)), "the player is no fireball");
    assert_eq!(t.mobs.list[&g].health, 10.0);
    // Its own fireball on the way to the player, punched back.
    let mut ball = pj::large_fireball(&pj::Shooter::of_mob(&t.mobs.list[&g]), [0.0, 0.0, -1.0], 3);
    ball.pos = [0.5, -58.5, 3.5];
    ball.old_pos = ball.pos;
    let ball = t.add_mob(ball);
    run(&mut t, 2);
    t.attack(p, ball);
    assert!(t.mobs.list[&ball].vel[2] > 0.0, "it flies back");
    let mut dead = false;
    for _ in 0..200 {
        run(&mut t, 1);
        if t.mobs.list.get(&g).is_none_or(|m| m.dead) {
            dead = true;
            break;
        }
    }
    assert!(dead, "its own fireball kills it");
}
