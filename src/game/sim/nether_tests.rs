//! Nether mobs (mob/kinds/blaze.rs, ghast.rs, strider.rs) on the flat test world (players
//! stand at y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::kinds::{blaze, ghast, strider};
use crate::game::mob::projectile as pj;
use crate::game::mob::slot;
use crate::game::mob::types_gen::{attr, id as ty};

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

/// A pool of lava sources in place of the grass, one block deep.
/// A lava pool two blocks deep with its surface at ground level.
fn lava_pool(t: &mut Sim, x: std::ops::RangeInclusive<i32>, z: std::ops::RangeInclusive<i32>) {
    let lava = st("lava", &[("level", "0")]);
    for x in x {
        for z in z.clone() {
            t.set_block(x, -62, z, lava, false);
            t.set_block(x, -61, z, lava, false);
        }
    }
}

fn name_at(t: &Sim, x: i32, y: i32, z: i32) -> &'static str {
    registry().block_of(t.world.get_block(x, y, z)).name
}

fn hold(t: &mut Sim, p: i32, item: &str) {
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, if item.is_empty() { ItemStack::EMPTY } else { stack(item, 1) });
}

#[test]
fn striders_stand_and_walk_on_lava() {
    let mut t = sim("strider-lava");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [-4.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    lava_pool(&mut t, 0..=16, -8..=8);
    let s = t.summon_nbt("strider", [8.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 40);
    let m = &t.mobs.list[&s];
    assert!((m.pos[1] + 60.5).abs() < 1.0e-6 && m.on_ground, "it stands on the lower half of the lava: {:?}", m.pos);
    assert!(m.in_lava() && !strider::is_suffocating(m), "warm in the lava");
    assert_eq!(m.health, 20.0, "lava does not burn it");
    // It wanders about on the lava and never sinks in or leaves it. A stroll only starts when
    // one of ten random spots is lava (a strider in lava takes no other), so most tries fail
    // on a small pool, as in vanilla: wait for the walks instead of counting ticks.
    let (mut way, mut lowest) = (0.0, 0.0_f64);
    for _ in 0..12000 {
        let before = t.mobs.list[&s].pos;
        run(&mut t, 1);
        let m = &t.mobs.list[&s];
        way += (m.pos[0] - before[0]).hypot(m.pos[2] - before[2]);
        lowest = lowest.min(m.pos[1] + 60.5);
        assert_eq!(name_at(&t, m.pos[0].floor() as i32, -61, m.pos[2].floor() as i32), "lava", "it stays on the lava: {:?}", m.pos);
        if way > 6.0 {
            break;
        }
    }
    assert!(way > 6.0, "it walks about: {way}");
    assert!(lowest > -1.0e-6, "without sinking in: {lowest}");
    assert_eq!(t.mobs.list[&s].health, 20.0);
}

#[test]
fn cold_striders_shiver_and_head_for_lava() {
    let mut t = sim("strider-cold");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [-4.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    lava_pool(&mut t, 4..=8, -2..=2);
    let s = t.summon_nbt("strider", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 2);
    let m = &t.mobs.list[&s];
    assert!(strider::is_suffocating(m), "cold on the grass");
    let slow = m.attr(attr::MOVEMENT_SPEED);
    assert!((slow - 0.175_f32 as f64 * (1.0 - 0.34_f32 as f64)).abs() < 1.0e-9, "a third slower: {slow}");
    // It finds the lava within eight blocks and walks in.
    let mut warm = false;
    for _ in 0..900 {
        run(&mut t, 1);
        if t.mobs.list[&s].in_lava() {
            warm = true;
            break;
        }
    }
    assert!(warm, "it went into the lava: {:?}", t.mobs.list[&s].pos);
    run(&mut t, 2);
    let m = &t.mobs.list[&s];
    assert!(!strider::is_suffocating(m), "and warmed up");
    assert!((m.attr(attr::MOVEMENT_SPEED) - 0.175_f32 as f64).abs() < 1.0e-9, "at its own speed again");
    // Water hurts it.
    let water = st("water", &[("level", "0")]);
    let at = t.mobs.list[&s].block_pos();
    for x in -1..=1 {
        for z in -1..=1 {
            t.set_block(at[0] + x, -60, at[2] + z, water, false);
        }
    }
    let mut hurt = false;
    for _ in 0..40 {
        run(&mut t, 1);
        if t.mobs.list[&s].health < 20.0 {
            hurt = true;
            break;
        }
    }
    assert!(hurt, "water hurts a strider");
}

#[test]
fn striders_follow_fungus_on_a_stick_and_take_riders_when_saddled() {
    let mut t = sim("strider-ride");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let s = t.summon_nbt("strider", [7.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    // A warped fungus on a stick draws it over.
    hold(&mut t, p, "warped_fungus_on_a_stick");
    let mut came = false;
    for _ in 0..600 {
        run(&mut t, 1);
        if t.mobs.list[&s].dist_sqr([0.5, -60.0, 0.5]) < 3.5 * 3.5 {
            came = true;
            break;
        }
    }
    assert!(came, "it follows the fungus: {:?}", t.mobs.list[&s].pos);
    // Unsaddled, a click with an empty hand does nothing.
    hold(&mut t, p, "");
    t.interact_mob(p, s, 0);
    assert_eq!(t.players[&p].vehicle, None);
    // Saddled: fed, it falls in love instead; sneaking, nothing; else the player gets on.
    t.mobs.list.get_mut(&s).unwrap().set_item(slot::SADDLE, stack("saddle", 1));
    hold(&mut t, p, "warped_fungus");
    t.interact_mob(p, s, 0);
    assert!(t.mobs.list[&s].in_love > 0, "warped fungus is its food");
    assert_eq!(t.players[&p].vehicle, None);
    hold(&mut t, p, "");
    t.players.get_mut(&p).unwrap().env.sneaking = true;
    t.interact_mob(p, s, 0);
    assert_eq!(t.players[&p].vehicle, None, "not while sneaking");
    t.players.get_mut(&p).unwrap().env.sneaking = false;
    t.interact_mob(p, s, 0);
    assert_eq!(t.players[&p].vehicle, Some(s), "a saddled strider takes a rider");
}

#[test]
fn some_striders_come_with_a_rider() {
    let mut t = sim("strider-jockeys");
    let (_p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    let (mut piglins, mut babies, mut alone) = (0, 0, 0);
    for _ in 0..600 {
        let s = t.summon("strider", [4.5, -60.0, 0.5]).unwrap();
        let m = &t.mobs.list[&s];
        assert!(!m.is_baby(), "the strider itself is grown");
        match m.passengers[..] {
            [] => {
                alone += 1;
                assert!(m.equipment[slot::SADDLE].is_empty());
            }
            [r] => {
                let rider = &t.mobs.list[&r];
                assert_eq!(rider.vehicle, Some(s));
                if rider.ty == ty::ZOMBIFIED_PIGLIN {
                    piglins += 1;
                    assert_eq!(rider.equipment[slot::MAINHAND].info().name, "warped_fungus_on_a_stick");
                    assert_eq!(m.equipment[slot::SADDLE].info().name, "saddle");
                    assert_eq!(m.drop_chances[slot::SADDLE], 2.0, "the saddle always drops");
                } else {
                    babies += 1;
                    assert!(rider.ty == ty::STRIDER && rider.is_baby(), "a baby strider on its back");
                    assert!(m.equipment[slot::SADDLE].is_empty());
                }
            }
            _ => panic!("one rider at most: {:?}", m.passengers),
        }
        t.mobs.list.clear();
    }
    // One in thirty carries a zombified piglin, one in ten of the rest a baby.
    assert!(piglins >= 1 && piglins < 80, "{piglins}");
    assert!(babies >= 15 && babies < 150, "{babies}");
    assert!(alone > 400, "{alone}");
}

#[test]
fn saddles_go_on_grown_striders_and_pigs() {
    let mut t = sim("strider-saddle");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    for (name, baby_age) in [("strider", "{Age:-24000,NoAI:1b}"), ("pig", "{Age:-24000,NoAI:1b}")] {
        // A baby takes none.
        let baby = t.summon_nbt(name, [2.5, -60.0, 0.5], &nbt(baby_age)).unwrap();
        hold(&mut t, p, "saddle");
        t.interact_mob(p, baby, 0);
        assert!(t.mobs.list[&baby].equipment[slot::SADDLE].is_empty(), "no saddle on a baby {name}");
        assert_eq!(t.players[&p].inv.held().info().name, "saddle");
        t.mobs.list.get_mut(&baby).unwrap().removed = true;
        // A grown one wears it, keeps it for good (it always drops), and the player's is gone.
        let s = t.summon_nbt(name, [2.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
        t.interact_mob(p, s, 0);
        let m = &t.mobs.list[&s];
        assert_eq!(m.equipment[slot::SADDLE].info().name, "saddle", "{name}");
        assert_eq!(m.drop_chances[slot::SADDLE], 2.0);
        assert!(t.players[&p].inv.held().is_empty(), "the saddle is used up");
        assert_eq!(t.players[&p].vehicle, None, "saddling is not mounting");
        run(&mut t, 2);
        assert!(t.mobs.list[&s].data.snapshot().saddled, "Bedrock is told it is saddled");
        // A second saddle does nothing but get the player on.
        hold(&mut t, p, "saddle");
        t.interact_mob(p, s, 0);
        assert_eq!(t.players[&p].inv.held().info().name, "saddle");
        assert_eq!(t.players[&p].vehicle, Some(s), "a saddled {name} takes a rider");
        t.stop_riding(p);
        t.mobs.list.get_mut(&s).unwrap().removed = true;
        run(&mut t, 1);
    }
}

#[test]
fn getting_off_a_strider_never_lands_in_lava() {
    let mut t = sim("strider-dismount");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [-1.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    lava_pool(&mut t, 0..=12, -6..=6);
    // In the middle of the pool there is only lava around: off onto the strider's back.
    let s = t.summon_nbt("strider", [6.5, -60.0, 0.5], &nbt("{NoAI:1b,PersistenceRequired:1b}")).unwrap();
    t.mobs.list.get_mut(&s).unwrap().set_item(slot::SADDLE, stack("saddle", 1));
    run(&mut t, 20);
    assert!(t.start_riding(p, s, true));
    t.stop_riding(p);
    let (m, at) = (&t.mobs.list[&s], t.players[&p].snap.pos);
    assert!((at.x - m.pos[0]).abs() < 1.0e-6 && (at.z - m.pos[2]).abs() < 1.0e-6, "on top of it: {:?}", (at.x, at.y, at.z));
    assert!((at.y - m.bb().max[1]).abs() < 1.0e-6, "at its head: {} vs {}", at.y, m.bb().max[1]);
    // At the shore, looking at the land, the rider steps onto the land.
    let edge = t.summon_nbt("strider", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,PersistenceRequired:1b}")).unwrap();
    run(&mut t, 20);
    assert!(t.start_riding(p, edge, true));
    t.players.get_mut(&p).unwrap().snap.pos.yaw = 90.0; // west, towards the shore
    t.stop_riding(p);
    let at = t.players[&p].snap.pos;
    assert_eq!((at.x, at.y, at.z), (-0.5, -60.0, 0.5), "onto the grass");
    // Looking out over the lava, it is the strider's back again.
    assert!(t.start_riding(p, edge, true));
    t.players.get_mut(&p).unwrap().snap.pos.yaw = -90.0;
    t.stop_riding(p);
    let (m, at) = (&t.mobs.list[&edge], t.players[&p].snap.pos);
    assert!((at.x - m.pos[0]).abs() < 1.0e-6 && (at.y - m.bb().max[1]).abs() < 1.0e-6, "on top of it: {:?}", (at.x, at.y, at.z));
}

#[test]
fn a_piglin_rider_steers_its_strider_across_lava() {
    let mut t = sim("strider-piglin");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [-1.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    lava_pool(&mut t, 0..=16, -8..=8);
    let s = t
        .summon_nbt("strider", [8.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,Passengers:[{id:\"minecraft:zombified_piglin\",PersistenceRequired:1b}]}"))
        .unwrap();
    let rider = t.mobs.list[&s].passengers[0];
    assert_eq!(t.mobs.list[&rider].ty, ty::ZOMBIFIED_PIGLIN);
    run(&mut t, 40);
    assert_eq!(t.mobs.list[&s].controller, Some(rider), "the piglin steers");
    // The rider picks where to go by the strider's rules: lava is fine, so they wander the
    // pool together (a strider's own strolls are off while it is steered).
    let mut way = 0.0;
    for _ in 0..12000 {
        let before = t.mobs.list[&s].pos;
        run(&mut t, 1);
        let m = &t.mobs.list[&s];
        way += (m.pos[0] - before[0]).hypot(m.pos[2] - before[2]);
        assert_eq!(name_at(&t, m.pos[0].floor() as i32, -61, m.pos[2].floor() as i32), "lava", "they stay on the lava: {:?}", m.pos);
        assert_eq!(t.mobs.list[&rider].vehicle, Some(s));
        if way > 6.0 {
            break;
        }
    }
    assert!(way > 6.0, "they walk about: {way}");
    assert_eq!(t.mobs.list[&rider].health, 20.0, "the rider stays out of the lava");
}
