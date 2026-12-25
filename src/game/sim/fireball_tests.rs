//! Fireballs, wither skulls and dragon fireballs (vanilla `AbstractHurtingProjectile` and its
//! subclasses), and batting projectiles back, on the flat test world (grass top at y = -61,
//! so players stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::{id as ty, meta};

/// Projectile ticks, clearing what was removed.
fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

/// A tick in which players are told of what flies, too.
fn turn(s: &mut Sim) {
    s.tick_projectiles();
    super::decor_tests::step(s, 1);
}

fn speed(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn name_at(s: &Sim, p: [i32; 3]) -> &'static str {
    registry().block_of(s.world.get_block(p[0], p[1], p[2])).name
}

/// A player as a shooter, for projectiles that are theirs.
fn player_shooter(s: &Sim, id: i32) -> pj::Shooter {
    let p = &s.players[&id];
    pj::Shooter {
        id,
        uuid: p.snap.uuid,
        player: true,
        pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z],
        eye_height: 1.62,
        vel: [0.0; 3],
        on_ground: true,
        yaw: p.snap.pos.yaw,
        pitch: p.snap.pos.pitch,
    }
}

/// A hurting projectile of a shooter's, moved to `at`.
fn shot_from(s: &mut Sim, mut m: crate::game::mob::Mob, at: [f64; 3]) -> i32 {
    m.pos = at;
    m.old_pos = at;
    s.add_mob(m)
}

#[test]
fn large_fireballs_speed_up_and_blow_up_what_they_hit_with_mob_griefing() {
    let mut s = sim("fb_large");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    for x in [0, 6] {
        s.command_setblock([x, -60, 8], "dirt");
    }
    let a = s.add_mob(pj::hurting_at(ty::FIREBALL, [0.5, -59.5, 0.5], [0.0, 0.0, 1.0]));
    assert!((s.mobs.list[&a].vel[2] - 0.1).abs() < 1e-12, "starts at its acceleration power");
    assert_eq!(pj::proj(&s.mobs.list[&a]).unwrap().item.info().name, "fire_charge", "shows a fire charge");
    // (v + 0.1 along v) * 0.95 each tick.
    fly(&mut s, 1);
    assert!((s.mobs.list[&a].vel[2] - 0.2 * 0.95_f32 as f64).abs() < 1e-9, "{:?}", s.mobs.list[&a].vel);
    fly(&mut s, 1);
    assert!((s.mobs.list[&a].vel[2] - (0.2 * 0.95_f32 as f64 + 0.1) * 0.95_f32 as f64).abs() < 1e-9);
    fly(&mut s, 20);
    assert!(!s.mobs.list.contains_key(&a), "gone after hitting the dirt");
    // (And now and then left a fire there.)
    assert!(matches!(name_at(&s, [0, -60, 8]), "air" | "fire"), "the blast broke the dirt");
    // Without mob griefing the blast breaks nothing.
    s.rules.set("mob_griefing", 0);
    let b = s.add_mob(pj::hurting_at(ty::FIREBALL, [6.5, -59.5, 0.5], [0.0, 0.0, 1.0]));
    fly(&mut s, 22);
    assert!(!s.mobs.list.contains_key(&b), "exploded");
    assert_eq!(name_at(&s, [6, -60, 8]), "dirt", "no griefing, no crater");
}

#[test]
fn fireballs_hurt_and_small_ones_set_on_fire() {
    let mut s = sim("fb_hurt");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 6.5]);
    s.add_mob(pj::hurting_at(ty::SMALL_FIREBALL, [0.5, -59.0, 0.5], [0.0, 0.0, 1.0]));
    fly(&mut s, 20);
    let p = &s.players[&id];
    assert_eq!(p.health, 15.0, "5 damage");
    assert!(p.env.fire >= 90, "on fire for 5 seconds: {}", p.env.fire);
    // A large one does 6 and then the blast.
    let cow = s.summon("cow", [6.5, -60.0, 6.5]).unwrap();
    s.mobs.list.get_mut(&cow).unwrap().no_ai = true;
    s.add_mob(pj::hurting_at(ty::FIREBALL, [6.5, -59.5, 0.5], [0.0, 0.0, 1.0]));
    fly(&mut s, 20);
    assert!(s.mobs.list.get(&cow).is_none_or(|c| c.health <= 4.0), "6 and more for the cow");
}

#[test]
fn small_fireballs_light_the_face_they_hit_unless_a_mob_may_not_grief() {
    let mut s = sim("fb_small");
    let (id, _rx) = join(&mut s, [4.5, -60.0, -3.5]);
    for x in [0, 4, 8] {
        s.command_setblock([x, -60, 6], "stone");
    }
    s.rules.set("mob_griefing", 0);
    // No owner: lights.
    s.add_mob(pj::hurting_at(ty::SMALL_FIREBALL, [0.5, -59.5, 0.5], [0.0, 0.0, 1.0]));
    // A blaze's, without mob griefing: no fire.
    let blaze = s.summon("blaze", [4.5, -60.0, -1.5]).unwrap();
    s.mobs.list.get_mut(&blaze).unwrap().no_ai = true;
    let shooter = pj::Shooter::of_mob(&s.mobs.list[&blaze]);
    shot_from(&mut s, pj::small_fireball(&shooter, [0.0, 0.0, 1.0]), [4.5, -59.5, 0.5]);
    // A player's: lights.
    let shooter = player_shooter(&s, id);
    shot_from(&mut s, pj::small_fireball(&shooter, [0.0, 0.0, 1.0]), [8.5, -59.5, 0.5]);
    fly(&mut s, 30);
    assert_eq!(name_at(&s, [0, -60, 5]), "fire", "in front of the face it hit");
    assert_eq!(name_at(&s, [4, -60, 5]), "air", "a mob may not grief");
    assert_eq!(name_at(&s, [8, -60, 5]), "fire", "players may");
}

#[test]
fn punching_a_fireball_sends_it_back_as_yours() {
    let mut s = sim("fb_punch");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let uuid = s.players[&id].snap.uuid;
    let fb = s.add_mob(pj::hurting_at(ty::FIREBALL, [0.5, -59.0, 3.5], [0.0, 0.0, -1.0]));
    fly(&mut s, 2);
    while rx.try_recv().is_ok() {}
    s.attack(id, fb);
    let m = &s.mobs.list[&fb];
    // Facing south (yaw 0): the look vector at power 1.
    assert!(m.vel[2] > 0.999 && m.vel[0].abs() < 1e-6 && m.vel[1].abs() < 1e-6, "back the way the player looks: {:?}", m.vel);
    let p = pj::proj(m).unwrap();
    assert_eq!(p.owner, Some(uuid), "the player's now");
    assert!((p.acceleration - 0.1).abs() < 1e-12, "batted back: acceleration 0.1 again");
    assert!(m.tracker.force, "clients learn the new motion");
    let mut sounds = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::Sound { java, .. } = *e {
            sounds.push(java);
        }
    }
    assert!(sounds.contains(&"entity.player.attack.nodamage"), "{sounds:?}");
    // A wind charge refuses for its first 5 ticks.
    let wc = s.add_mob(pj::hurting_at(ty::WIND_CHARGE, [0.5, -59.0, 2.5], [0.0, 0.0, -1.0]));
    let before = s.mobs.list[&wc].vel;
    s.attack(id, wc);
    assert_eq!(s.mobs.list[&wc].vel, before, "too young to deflect");
    pj::proj_mut(s.mobs.list.get_mut(&wc).unwrap()).unwrap().no_deflect = 0;
    s.attack(id, wc);
    assert!(s.mobs.list[&wc].vel[2] > 0.999, "deflected once old enough");
}

#[test]
fn arrows_redirect_fireballs_the_way_their_shooter_looks() {
    let mut s = sim("fb_redirect");
    let (id, _rx) = join(&mut s, [0.5, -60.0, -1.5]);
    // Looking west.
    s.players.get_mut(&id).unwrap().snap.pos.yaw = 90.0;
    let uuid = s.players[&id].snap.uuid;
    let fb = s.add_mob(pj::hurting_at(ty::FIREBALL, [0.5, -60.0, 6.5], [0.0, 0.0, 1.0]));
    let shooter = player_shooter(&s, id);
    let mut a = pj::from_shooter(ty::ARROW, &shooter, crate::game::ItemStack::EMPTY, None);
    a.pos = [0.5, -59.5, 0.5];
    a.no_gravity = true;
    pj::shoot(&mut a, [0.0, 0.0, 1.0], 1.5, 0.0);
    let arrow = s.add_mob(a);
    // The arrow catches up with it on the fifth tick (from outside its box: arrows starting
    // inside a box don't hit it).
    fly(&mut s, 5);
    let m = &s.mobs.list[&fb];
    assert_eq!(pj::proj(m).unwrap().owner, Some(uuid), "the archer's now");
    assert!(m.vel[0] < -0.9, "sent west, the way the archer looks: {:?}", m.vel);
    // The arrow did not hurt it, so it bounced back.
    assert!(s.mobs.list.get(&arrow).is_none_or(|a| a.vel[2] < 0.0), "the arrow bounced");
}

#[test]
fn wither_skulls_wither_and_blue_ones_break_what_withers_can() {
    let mut s = sim("fb_skull");
    let _p = join(&mut s, [4.5, -60.0, -3.5]);
    s.s.difficulty = 2;
    let golem = s.summon("iron_golem", [8.5, -60.0, 5.5]).unwrap();
    s.mobs.list.get_mut(&golem).unwrap().no_ai = true;
    for x in [0, 4] {
        s.command_setblock([x, -60, 5], "obsidian");
    }
    let blue = s.add_mob(pj::hurting_at(ty::WITHER_SKULL, [0.5, -59.5, 0.5], [0.0, 0.0, 1.0]));
    pj::set_dangerous(s.mobs.list.get_mut(&blue).unwrap(), true);
    s.add_mob(pj::hurting_at(ty::WITHER_SKULL, [4.5, -59.5, 0.5], [0.0, 0.0, 1.0]));
    s.add_mob(pj::hurting_at(ty::WITHER_SKULL, [8.5, -59.0, 0.5], [0.0, 0.0, 1.0]));
    fly(&mut s, 1);
    assert!((s.mobs.list[&blue].vel[2] - 0.2 * 0.73_f32 as f64).abs() < 1e-9, "blue skulls slow down faster");
    fly(&mut s, 40);
    assert_eq!(name_at(&s, [0, -60, 5]), "air", "a blue skull breaks obsidian");
    assert_eq!(name_at(&s, [4, -60, 5]), "obsidian", "a black one does not");
    let g = &s.mobs.list[&golem];
    assert!(g.health < 100.0, "hurt: {}", g.health);
    let w = g.effects.iter().find(|e| e.id == crate::game::effect::WITHER).expect("withered");
    assert_eq!((w.amplifier, w.duration > 190), (1, true), "Wither II for 10 seconds on normal");
}

#[test]
fn dragon_fireballs_leave_a_growing_cloud_of_breath_on_whoever_is_near() {
    let mut s = sim("fb_dragon");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    s.add_mob(pj::hurting_at(ty::DRAGON_FIREBALL, [0.5, -57.0, 0.5], [0.0, -1.0, 0.0]));
    fly(&mut s, 10);
    let clouds: Vec<_> = s.mobs.list.values().filter(|m| m.ty == ty::AREA_EFFECT_CLOUD).collect();
    assert_eq!(clouds.len(), 1, "a cloud");
    let c = clouds[0];
    let p = &s.players[&id].snap.pos;
    assert!((c.pos[0] - p.x).abs() < 1e-9 && (c.pos[2] - p.z).abs() < 1e-9, "on the player within 4 blocks: {:?}", c.pos);
    assert!((crate::game::mob::cloud::radius(c) - 3.0).abs() < 0.1, "radius 3: {}", crate::game::mob::cloud::radius(c));
    let cl = crate::game::mob::cloud::cloud(c).unwrap();
    assert!(cl.duration == 600 && (cl.radius_per_tick - 4.0 / 600.0).abs() < 1e-6, "grows to 7 over 30 seconds");
    let effects = crate::game::effect::potion_effects(cl.potion.as_ref(), cl.duration_scale);
    assert_eq!(effects.len(), 1);
    assert_eq!((effects[0].id, effects[0].amplifier), (crate::game::effect::INSTANT_DAMAGE, 1), "instant damage II");
    // Java clients see dragon's breath at power 1.
    let dragon_breath = crate::game::particle::by_name("minecraft:dragon_breath").unwrap() as i32;
    match c.data.get(meta::AREA_EFFECT_CLOUD_PARTICLE) {
        crate::game::mob::data::Value::Particle(p) => assert_eq!((p.ty, f32::from_bits(p.color as u32)), (dragon_breath, 1.0)),
        v => panic!("{v:?}"),
    }
}

/// What `summon` would make of `what`, flying at `vel`.
fn summoned(s: &mut Sim, what: &str, at: [f64; 3], vel: [f64; 3], more: &str) -> i32 {
    let nbt = format!("{{Motion:[{}d,{}d,{}d]{more}}}", vel[0], vel[1], vel[2]);
    let nbt = crate::command::snbt::parse_str(&nbt).ok().unwrap().as_compound().unwrap().clone();
    s.summon_nbt(what, at, &nbt).unwrap()
}

#[test]
fn a_shot_nobody_fired_answers_for_itself_or_nobody() {
    let mut s = sim("fb_nobody");
    let (_id, mut rx) = join(&mut s, [0.5, -60.0, -3.5]);
    for (x, what, cause, direct) in [(0.5, "small_fireball", true, true), (10.5, "wither_skull", false, false), (20.5, "arrow", true, true)] {
        let cow = s.summon("cow", [x, -60.0, 5.5]).unwrap();
        s.mobs.list.get_mut(&cow).unwrap().no_ai = true;
        turn(&mut s); // (The player sees the cow.)
        let shot = summoned(&mut s, what, [x, -59.5, 2.5], [0.0, 0.0, 1.0], "");
        let mut first = None;
        for _ in 0..6 {
            turn(&mut s);
            // (The skull blows up beside it right after.)
            let hurts = |e: &Event| match e {
                Event::MobUpdates(l) => l.iter().find_map(|u| if let MobUpdate::Damage { id, attacker, direct, .. } = u { (*id == cow).then_some((*attacker, *direct)) } else { None }),
                _ => None,
            };
            first = first.or_else(|| std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| hurts(&e)));
        }
        assert_eq!(first, Some((cause.then_some(shot), direct.then_some(shot))), "{what}");
    }
}

#[test]
fn a_dragon_fireball_that_reaches_its_owner_leaves_its_cloud() {
    let mut s = sim("fb_dragon_own");
    let _p = join(&mut s, [0.5, -60.0, -8.5]);
    let cow = s.summon("cow", [0.5, -60.0, 5.5]).unwrap();
    let m = s.mobs.list.get_mut(&cow).unwrap();
    m.no_ai = true;
    let uuid = m.uuid;
    let ball = summoned(&mut s, "dragon_fireball", [0.5, -59.5, 0.9], [0.0, 0.0, 1.0], "");
    pj::set_owner(s.mobs.list.get_mut(&ball).unwrap(), Some((cow, uuid, false)));
    fly(&mut s, 10);
    assert_eq!(s.mobs.list.values().filter(|m| m.ty == ty::AREA_EFFECT_CLOUD).count(), 1);
}

#[test]
fn fire_that_burns_a_shot_has_its_motion_told() {
    let mut s = sim("fb_burns");
    let _p = join(&mut s, [0.5, -60.0, -3.5]);
    let ball = summoned(&mut s, "snowball", [0.5, -58.5, 1.5], [0.0, 0.0, 0.2], ",Fire:41s");
    // (`markHurt`, once a second.)
    let told = [0; 3].map(|_| {
        fly(&mut s, 1);
        std::mem::take(&mut s.mobs.list.get_mut(&ball).unwrap().tracker.sync_velocity)
    });
    assert_eq!(told, [false, true, false]);
}

#[test]
fn what_is_shot_into_shallow_water_splashes_where_it_ends() {
    let mut s = sim("fb_splash");
    let (_id, mut rx) = join(&mut s, [0.5, -60.0, -3.5]);
    for x in [0, 10] {
        // (A sheet of water an eighth of a block high before a wall.)
        s.command_setblock([x, -60, 5], "water[level=7]");
        s.command_setblock([x, -60, 6], "stone");
    }
    // A wind charge's box reaches below where it is, a spent arrow still ends its turn.
    let cow = s.summon("cow", [10.5, -60.0, 5.5]).unwrap();
    s.mobs.list.get_mut(&cow).unwrap().no_ai = true;
    while rx.try_recv().is_ok() {}
    for (x, what, at, vel) in [(0.5, "wind_charge", -59.8, 1.0), (10.5, "arrow", -59.95, 2.0)] {
        summoned(&mut s, what, [x, at, 1.5], [0.0, 0.0, vel], ",NoGravity:1b");
        fly(&mut s, 6);
        let mut n = 0;
        while let Ok(e) = rx.try_recv() {
            n += matches!(&*e, Event::MobSound { java: "entity.generic.splash", source: 6, .. }) as i32;
        }
        assert_eq!(n, 1, "{what}");
    }
}

#[test]
fn a_rocket_along_a_wall_is_heard_walking_and_told_of_each_tick() {
    let mut s = sim("fb_rocket_walks");
    let (_id, mut rx) = join(&mut s, [0.5, -60.0, -3.5]);
    for x in 0..12 {
        s.command_setblock([x, -60, 5], "stone");
    }
    let r = summoned(&mut s, "firework_rocket", [0.5, -59.99, 4.5], [0.4, -0.1, 0.5], ",LifeTime:40,ShotAtAngle:1b");
    fly(&mut s, 3);
    while rx.try_recv().is_ok() {}
    s.mobs.list.get_mut(&r).unwrap().tracker.force = false;
    fly(&mut s, 10);
    let m = &s.mobs.list[&r];
    assert!(m.on_ground && m.h_collision && m.tracker.force, "it pushes against floor and wall");
    let mut steps = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::MobSound { java, bedrock, source, .. } = &*e {
            steps.push((*java, *bedrock, *source));
        }
    }
    assert!(steps.len() >= 2 && steps.iter().all(|s| s.0.ends_with(".step") && s.1.is_empty() && s.2 == 6), "{steps:?}");
}

/// Java shows the flames alone; Mojang's Bedrock server also lets one hear it.
#[test]
fn a_campfire_lit_by_a_shot_is_heard_on_bedrock() {
    let mut s = sim("fb_campfire");
    let (_id, mut rx) = join(&mut s, [0.5, -60.0, -3.5]);
    s.command_setblock([0, -60, 4], "campfire[lit=false]");
    summoned(&mut s, "small_fireball", [0.5, -59.8, 2.5], [0.0, 0.0, 1.0], "");
    fly(&mut s, 5);
    assert_eq!(registry().prop(s.bs([0, -60, 4]), "lit"), Some("true"));
    let heard = std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::LevelSound { name: "ignite", pos: [0.0, -60.0, 4.0], .. })).count();
    assert_eq!(heard, 1);
}

/// A pack may write any number: no tick may take for ever, and a speed without an end is not
/// taken (`Entity.setDeltaMovement`).
#[test]
fn fireballs_faster_than_anything_end_like_others() {
    let mut s = sim("fb_endless");
    let (_id, _rx) = join(&mut s, [0.5, -60.0, -3.5]);
    for power in [f64::INFINITY, f64::NEG_INFINITY, 1.0e300, 1.0e18, 1.0e9] {
        let shot = summoned(&mut s, "fireball", [0.5, -50.0, 2.5], [0.1, 0.0, 0.0], "");
        pj::proj_mut(s.mobs.list.get_mut(&shot).unwrap()).unwrap().acceleration = power;
        fly(&mut s, 3);
        match s.mobs.list.get(&shot) {
            Some(m) => assert!(m.vel == [0.1, 0.0, 0.0] && (m.pos[0] - 0.8).abs() < 1.0e-9, "{power}: {:?} {:?}", m.vel, m.pos),
            None => assert!(power.is_finite(), "{power}"),
        }
    }
}
