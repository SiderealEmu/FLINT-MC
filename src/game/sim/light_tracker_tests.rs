//! What Java clients hear of dropped items and the like (sim/light_tracker.rs).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::mob::track::MobUpdate;

/// What was said of `id` in one tick.
fn said(s: &mut Sim, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, id: i32) -> Vec<MobUpdate> {
    while rx.try_recv().is_ok() {}
    s.run_tick();
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::LightUpdates(l) = &*e {
            out.extend(l.iter().filter(|u| u.id() == id).cloned());
        }
    }
    out
}

#[test]
fn a_dropped_item_is_told_of_now_and_then_and_at_once_when_pushed() {
    let mut s = sim("light-tracker");
    let (_p, mut rx) = join(&mut s, [8.5, -60.0, 0.5]);
    let id = s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("stone", 1), pickup_delay: 32767 });
    let mut at = s.entities[&id].snapshot(id).java.pos;
    let mut quiet = 0;
    for t in 0..100 {
        if t == 47 {
            s.explode([-1.0, -60.0, 0.5], 1.0, false, super::explosion::Interaction::None, None, None);
        }
        let told = said(&mut s, &mut rx, id);
        // (Its weight pulls at it until it moves again, every fourth tick.)
        assert!(t >= 47 || told.iter().all(|u| !matches!(u, MobUpdate::Motion { vel, .. } if vel[0] != 0.0 || vel[1] < -0.2)), "tick {t}: {told:?}");
        quiet += told.is_empty() as i32;
        if t == 47 {
            assert!(told.iter().any(|u| matches!(u, MobUpdate::Motion { vel, .. } if vel[0] > 0.1)), "{told:?}");
        }
        for u in told {
            if let MobUpdate::Move { from, to, pos, sync, .. } = u
                && (pos || sync)
            {
                assert_eq!(from, at, "told from where viewers have it");
                at = to;
            }
        }
        assert_eq!(s.entities[&id].snapshot(id).java.pos, at, "newcomers get it there too");
    }
    assert!(quiet > 80, "clients move it by themselves ({quiet})");
}

#[test]
fn one_put_elsewhere_is_there_at_once() {
    let mut s = sim("light-tracker-tp");
    let (_p, mut rx) = join(&mut s, [8.5, -60.0, 0.5]);
    let id = s.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("stone", 1), pickup_delay: 32767 });
    s.run_tick();
    while rx.try_recv().is_ok() {}
    s.console_command("tp @e[type=item] 3.5 -58 0.5", false);
    let mut put = 0;
    while let Ok(e) = rx.try_recv() {
        if let Event::LightUpdates(l) = &*e {
            put += matches!(&l[..], [MobUpdate::Move { id: i, to, path, .. }] if *i == id && *to == [3.5, -58.0, 0.5] && path.put.is_some()) as i32;
        }
    }
    assert_eq!(put, 1);
}

#[test]
fn a_boat_rocks_on_and_an_eye_of_ender_flies_on_when_their_data_is_merged() {
    use crate::game::mob::types_gen::{id as ty, meta};
    let mut s = sim("merged-data");
    for name in ["oak_boat", "eye_of_ender"] {
        let id = s.summon_nbt(name, [8.5, -57.0, 8.5], &crate::nbt::Compound::new()).unwrap();
        let m = s.mobs.list.get_mut(&id).unwrap();
        if m.ty == ty::EYE_OF_ENDER {
            crate::game::mob::projectile::proj_mut(m).unwrap().life = 33;
        } else {
            m.data.set_int(meta::VEHICLE_ENTITY_ID_HURT, 7);
        }
        let mut c = s.mob_nbt(id).unwrap();
        c.insert("Silent", crate::nbt::Tag::Byte(1));
        assert!(s.load_mob_nbt(id, &c));
        let m = &s.mobs.list[&id];
        assert!(m.silent);
        match m.ty {
            ty::EYE_OF_ENDER => assert_eq!(crate::game::mob::projectile::proj(m).unwrap().life, 33),
            _ => assert_eq!(m.data.int(meta::VEHICLE_ENTITY_ID_HURT), 7),
        }
    }
}

/// Bedrock players hear of every move in the tick it is made, and of what came to rest until a
/// round is over, then no more; Java players never do in that way.
#[test]
fn bedrock_players_hear_of_every_move() {
    use super::light_tracker::ROUND;
    let mut s = sim("light-tracker-bedrock");
    let (_, mut java) = join(&mut s, [8.5, -60.0, 0.5]);
    let (p, mut rx) = join(&mut s, [8.5, -60.0, 2.5]);
    s.players.get_mut(&p).unwrap().snap.edition = crate::game::Edition::Bedrock;
    let id = s.spawn_entity([0.5, -50.0, 0.5], [0.0; 3], Body::Item { stack: stack("stone", 1), pickup_delay: 32767 });
    let (mut falling, mut lying, mut round) = (0, 0, None);
    for t in 0..80 {
        while rx.try_recv().is_ok() || java.try_recv().is_ok() {}
        let was = s.entities[&id].pos;
        s.run_tick();
        let now = s.entities[&id].pos;
        let told: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::ThingsGo { list, at } = &*e { Some((list.clone(), *at)) } else { None }).collect();
        lying = if now == was { lying + 1 } else { 0 };
        falling += (now != was) as i32;
        if lying < ROUND && falling > 0 {
            let [(list, at)] = &told[..] else { panic!("tick {t}: {told:?}") };
            assert_eq!(list.iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(), [(id, now)], "tick {t}");
            assert!(round.is_none_or(|r: u8| (r + 1) % ROUND == *at), "tick {t}: {round:?} {at}");
            round = Some(*at);
        } else {
            assert!(told.is_empty(), "tick {t}: {told:?}");
        }
        assert!(!std::iter::from_fn(|| java.try_recv().ok()).any(|e| matches!(&*e, Event::ThingsGo { .. })));
    }
    assert!(falling > 15 && lying > 20, "{falling} {lying}");
}

/// Whoever is told only when a round comes to their turn, near, far or on the way from the one to the
/// other, has everything where it is within a round of its coming to rest.
#[test]
fn far_players_miss_no_last_place() {
    use super::light_tracker::{ROUND, pace};
    let mut rng = fastrand::Rng::with_seed(12);
    for _ in 0..2000 {
        let rest = rng.u32(1..40);
        let start = rng.u32(1..100);
        let (mut blocks, mut has) = (rng.f64() * 100.0, 0);
        for tick in start..start + rest + ROUND as u32 {
            // (What it did: a new place each tick until it rests.)
            let is = (tick - start + 1).min(rest);
            blocks = (blocks + rng.f64() * 30.0 - 15.0).abs();
            if tick as u8 % ROUND % pace(blocks * blocks) == 0 {
                has = is;
            }
        }
        assert_eq!(has, rest);
    }
}
