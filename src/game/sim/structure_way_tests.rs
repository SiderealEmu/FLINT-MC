//! Mobs that find their way on moving structures, and aboard (`mob::ways`). On the flat test world
//! (feet at y = -60).

use super::brain_tests::calm;
use super::environment_tests::join;
use super::push_tests::{join_team, team};
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::mob::decor::moving;
use crate::game::mob::decor::solid::Ship;
use crate::plugin::{self as pl, Host};

type P3 = [f64; 3];

fn world(name: &str) -> (TestSim, impl Sized) {
    let mut s = sim(name);
    calm(&mut s);
    // (Where nobody is near, mobs do not stroll.)
    let (p, rx) = join(&mut s, [0.5, -40.0, 0.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    (s, rx)
}

/// A deck of planks, `r` blocks to each side of the middle, with a wall across it at x = 2 that leaves
/// only its two southernmost blocks open.
fn deck(s: &mut Sim, at: P3, r: i32, yaw: f64) -> i32 {
    walled(s, at, r, yaw, &|z| z > r - 2)
}

/// The same with the wall open where it is said.
fn walled(s: &mut Sim, at: P3, r: i32, yaw: f64, open: &dyn Fn(i32) -> bool) -> i32 {
    let block = |x, y, z, b: &str| pl::StructureBlock { x, y, z, block: format!("minecraft:{b}") };
    let mut b: Vec<_> = (-r..=r).flat_map(|x| (-r..=r).map(move |z| block(x, 0, z, "oak_planks"))).collect();
    b.extend((-r..=r).filter(|&z| !open(z)).flat_map(|z| [block(2, 1, z, "stone_bricks"), block(2, 2, z, "stone_bricks")]));
    let id = s.spawn_structure(&b, pl::Location { dimension: pl::Dimension::Overworld, x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0 }).unwrap();
    s.set_structure_solid(id, true).unwrap();
    if yaw != 0.0 {
        go(s, id, [0.0; 3], yaw);
        tick(s);
        go(s, id, [0.0; 3], 0.0);
    }
    id
}

fn go(s: &mut Sim, id: i32, v: P3, degrees: f64) {
    let vec = |v: P3| pl::Vec3 { x: v[0], y: v[1], z: v[2] };
    s.drive_structure(id, pl::StructureMotion { velocity: vec(v), axis: vec([0.0, 1.0, 0.0]), degrees }).unwrap();
}

/// A tick of everything that is no player.
fn tick(s: &mut Sim) {
    let g = s.world.game_time() + 1;
    s.world.set_game_time(g);
    s.tick += 1;
    s.tick_mobs();
    s.structures_tick();
    s.mobs.list.retain(|_, m| !m.removed);
}

fn ship(s: &Sim, id: i32) -> Ship {
    let m = &s.mobs.list[&id];
    let of = moving::of(m).unwrap();
    Ship::new(id, of.solid().unwrap().clone(), m.pos, of.turn)
}

/// Where a mob is for who is on the ship: the deck's top is at 1.
fn aboard(s: &Sim, on: i32, id: i32) -> P3 {
    ship(s, on).inside(s.mobs.list[&id].pos)
}

fn put(s: &mut Sim, kind: &str, at: P3) -> i32 {
    let at = pl::Location { dimension: pl::Dimension::Overworld, x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0 };
    // (Grown up, and nobody burns in the sun.)
    let data = r#"{IsBaby:0b,equipment:{head:{id:"minecraft:iron_helmet"}}}"#;
    Host::spawn_entity(&mut *s, kind, at, Some(data)).unwrap()
}

fn vec3([x, y, z]: P3) -> pl::Vec3 {
    pl::Vec3 { x, y, z }
}

fn apart(a: P3, b: P3) -> f64 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

/// However the ship stands and goes: they walk round the wall on it, to where they were sent on it.
#[test]
fn they_walk_round_a_wall_on_a_ship_that_goes() {
    for (kind, yaw, v, degrees) in [
        ("minecraft:cow", 0.0, [0.0; 3], 0.0),
        ("minecraft:cow", 30.0, [0.0; 3], 0.0),
        ("minecraft:cow", 45.0, [0.2, 0.0, 0.1], 0.0),
        ("minecraft:villager", 20.0, [0.1, 0.05, -0.15], 0.0),
        ("minecraft:zombie", 0.0, [0.1, 0.0, 0.0], 0.6),
    ] {
        let what = format!("{kind} {yaw} {v:?} {degrees}");
        let (mut s, _rx) = world("ways-ship");
        let on = deck(&mut s, [0.5, -50.3, 0.5], 5, yaw);
        let at = ship(&s, on).outside([-1.5, 1.0, -0.5]);
        let id = put(&mut s, kind, at);
        (0..5).for_each(|_| tick(&mut s));
        assert!(s.mobs.list[&id].on_ground, "{what}");
        let to = [4.5, 1.0, -0.5];
        let there = ship(&s, on).outside(to);
        let all = Host::walk_to(&mut *s, id, vec3(there), 1.0).unwrap();
        assert!(all, "{what}: a way all the way");
        go(&mut s, on, v, degrees);
        let mut south = f64::MIN;
        let mut took = 0;
        while Host::is_walking(&mut *s, id) && took < 400 {
            // (To and fro: farther away nothing ticks.)
            if took % 120 == 60 {
                let way = if took % 240 == 60 { -1.0 } else { 1.0 };
                go(&mut s, on, v.map(|c| c * way), degrees);
            }
            tick(&mut s);
            took += 1;
            let at = aboard(&s, on, id);
            south = south.max(at[2]);
            assert!((0.9..2.3).contains(&at[1]), "{what}: at {at:?} after {took}");
        }
        let at = aboard(&s, on, id);
        assert!(apart(at, to) < 1.2, "{what}: at {at:?} after {took}");
        assert!(south > 3.9, "{what}: round the wall, not through it ({south})");
    }
}

/// On a ship that lies there askew nobody gets caught at a wall they walk along, and who fits through a
/// doorway one block wide does so however it stands.
#[test]
fn they_make_their_rounds_on_a_ship_that_lies_askew() {
    for yaw in [0.0, 8.0, 24.0, 45.0, 70.0] {
        for (kind, door) in [("minecraft:pig", false), ("minecraft:cow", false), ("minecraft:villager", true), ("minecraft:zombie", true)] {
            let (mut s, _rx) = world("ways-askew");
            let at = [0.5, -50.3, 0.5];
            let on = if door { walled(&mut s, at, 5, yaw, &|z| z == 1) } else { deck(&mut s, at, 5, yaw) };
            let ends = [[-0.5, 1.0, -1.5], [4.5, 1.0, -1.5]];
            let start = ship(&s, on).outside(ends[0]);
            let id = put(&mut s, kind, start);
            let places = ends.map(|e| vec3(ship(&s, on).outside(e))).to_vec();
            Host::set_task(&mut *s, id, Some(&pl::MobTask::Patrol(pl::PatrolTask { places, rest: 0, back_and_forth: true, speed: 1.0 }))).unwrap();
            let (mut over, mut side) = (0, false);
            for _ in 0..1000 {
                tick(&mut s);
                let x = aboard(&s, on, id)[0];
                if side && x < 1.5 || !side && x > 3.5 {
                    side = !side;
                    over += 1;
                }
            }
            assert!(over >= 4, "a {kind} at {yaw} degrees was on the other side {over} times, now at {:?}", aboard(&s, on, id));
        }
    }
}

/// The way round a wall may be three times as far as straight through it.
#[test]
fn they_go_a_long_way_round() {
    let (mut s, _rx) = world("ways-long");
    let on = deck(&mut s, [0.5, -50.3, 0.5], 8, 24.0);
    let start = ship(&s, on).outside([-1.5, 1.0, -7.0]);
    let id = put(&mut s, "minecraft:cow", start);
    (0..5).for_each(|_| tick(&mut s));
    let to = ship(&s, on).outside([6.5, 1.0, -7.0]);
    assert!(Host::walk_to(&mut *s, id, vec3(to), 1.0).unwrap(), "a way all the way");
    let took = (0..700).find(|_| {
        tick(&mut s);
        !Host::is_walking(&mut *s, id)
    });
    let at = s.mobs.list[&id].pos;
    assert!(took.is_some() && apart(at, to) < 1.2, "at {at:?}, not {to:?}, after {took:?}");
}

/// Left alone they stroll about on it, and nobody walks off into the air.
#[test]
fn they_stroll_about_on_board() {
    let (mut s, _rx) = world("ways-stroll");
    let on = deck(&mut s, [0.5, -50.3, 0.5], 5, 25.0);
    let now = ship(&s, on);
    let place = |i: i32| now.outside([(i % 3) as f64 * 2.5 - 3.5, 1.0, (i / 3) as f64 * 3.0 - 2.5]);
    let all: Vec<i32> = (0..6).map(|i| put(&mut s, "minecraft:pig", place(i))).collect();
    // (They do push each other overboard, as pigs on any raft do. That is not what this is about.)
    team(&mut s, "crew", "never");
    all.iter().for_each(|&id| join_team(&mut s, "crew", id));
    go(&mut s, on, [0.05, 0.0, -0.08], 0.2);
    let mut gone = vec![0.0; all.len()];
    let mut last: Vec<P3> = all.iter().map(|&id| aboard(&s, on, id)).collect();
    // (How soon they feel like it is chance: a minute is enough for four of them most times only.)
    let strolled = |gone: &[f64]| gone.iter().filter(|&&far| far > 4.0).count() >= 4;
    for t in 0..12_000 {
        if strolled(&gone) {
            break;
        }
        // (To and fro: farther away nothing ticks.)
        if t % 200 == 100 {
            let way = if t % 400 == 100 { -1.0 } else { 1.0 };
            go(&mut s, on, [0.05 * way, 0.0, -0.08 * way], 0.2 * way);
        }
        tick(&mut s);
        for (i, &id) in all.iter().enumerate() {
            let at = aboard(&s, on, id);
            assert!(at[1] > 0.9 && at.iter().all(|c| c.abs() < 7.0), "a pig is at {at:?} after {t}");
            // Not even their way leads along the very edge, half over it.
            let way = s.mobs.list[&id].ai.nav.path.as_ref().filter(|p| p.deck.is_some());
            for to in way.iter().flat_map(|p| (0..p.nodes.len()).map(|i| p.entity_pos_at(0.9, i))) {
                assert!([to[0], to[2]].iter().all(|c| (-4.5..=5.5).contains(c)), "a pig's way goes to {to:?}");
            }
            gone[i] += apart(at, last[i]);
            last[i] = at;
        }
    }
    assert!(strolled(&gone), "they went {gone:?}");
}

/// The shortest way along a side of the deck would have half of them over the edge.
#[test]
fn they_keep_off_the_edge() {
    let (mut s, _rx) = world("ways-edge");
    let on = deck(&mut s, [0.5, -50.3, 0.5], 5, 25.0);
    for z in [-3.6, 4.6] {
        let from = ship(&s, on).outside([-3.5, 1.0, z]);
        let id = put(&mut s, "minecraft:pig", from);
        tick(&mut s);
        let to = ship(&s, on).outside([0.5, 1.0, z]);
        assert!(Host::walk_to(&mut *s, id, vec3(to), 1.0).unwrap(), "a way ({z})");
        while Host::is_walking(&mut *s, id) {
            tick(&mut s);
            let at = aboard(&s, on, id);
            assert!((-4.3..=5.3).contains(&at[2]), "at {at:?} ({z})");
        }
        let at = aboard(&s, on, id);
        assert!(apart(at, [0.5, 1.0, z]) < 1.5, "at {at:?} ({z})");
    }
}

/// From land onto a deck that is less than half a block higher, round the wall on it, and back.
#[test]
fn they_come_aboard_and_go_ashore() {
    for yaw in [0.0, 35.0] {
        let (mut s, _rx) = world("ways-aboard");
        let on = deck(&mut s, [0.5, -60.1, 0.5], 5, yaw);
        let id = put(&mut s, "minecraft:cow", [-10.5, -60.0, 0.5]);
        (0..5).for_each(|_| tick(&mut s));
        let (aboard_at, ashore) = (ship(&s, on).outside([4.5, 1.0, -2.5]), [-10.5, -60.0, 3.5]);
        for to in [aboard_at, ashore] {
            assert!(Host::walk_to(&mut *s, id, vec3(to), 1.0).unwrap(), "a way all the way to {to:?} ({yaw})");
            let took = (0..600).find(|_| {
                tick(&mut s);
                !Host::is_walking(&mut *s, id)
            });
            let at = s.mobs.list[&id].pos;
            assert!(took.is_some() && apart(at, to) < 1.2 && (at[1] - to[1]).abs() < 0.1, "at {at:?}, not {to:?} ({yaw})");
        }
    }
}

/// Who follows somebody closely jumps after them onto a ship high up. Rounds on a deck go along with it.
#[test]
fn they_follow_onto_ships_and_make_their_rounds_there() {
    let (mut s, _rx) = world("ways-follow");
    let on = deck(&mut s, [0.5, -45.2, 0.5], 6, 10.0);
    let id = put(&mut s, "minecraft:cow", [0.5, -60.0, 0.5]);
    let beside = ship(&s, on).outside([-2.5, 1.0, 0.5]);
    let (p, _rx) = join(&mut s, beside);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let whom = s.players[&p].snap.uuid.to_string();
    Host::set_task(&mut *s, id, Some(&pl::MobTask::Follow(pl::FollowTask { whom, near: 3.0, far: 6.0, jumps_after: Some(8.0), speed: 1.0 }))).unwrap();
    (0..60).for_each(|_| tick(&mut s));
    assert!((aboard(&s, on, id)[1] - 1.0).abs() < 0.05, "it stands on the deck: {:?}", aboard(&s, on, id));

    let ends = [[-4.5, 1.0, -4.5], [-4.5, 1.0, 4.5]];
    let places = ends.map(|e| vec3(ship(&s, on).outside(e))).to_vec();
    Host::set_task(&mut *s, id, Some(&pl::MobTask::Patrol(pl::PatrolTask { places, rest: 0, back_and_forth: false, speed: 1.0 }))).unwrap();
    go(&mut s, on, [0.15, 0.0, 0.1], 0.5);
    let mut been = [0; 2];
    let mut next = 0;
    for t in 0..900 {
        // (To and fro: farther away nothing ticks.)
        if t % 100 == 50 {
            let way = if t % 200 == 50 { -1.0 } else { 1.0 };
            go(&mut s, on, [0.15 * way, 0.0, 0.1 * way], 0.5 * way);
        }
        tick(&mut s);
        let at = aboard(&s, on, id);
        assert!(at[1] > 0.9, "it fell off");
        if apart(at, ends[next]) < 1.0 {
            been[next] += 1;
            next = 1 - next;
        }
    }
    assert!(been[1] >= 3, "it was there {been:?} times");
}
