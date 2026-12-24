//! Plugin blocks that take several places, and their seats (sim/whole.rs), with the bench every
//! test build has (`data::blocks::TEST_BENCH`): its own place, the one beside it, and a post on
//! that. On the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::explosion::Interaction;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::data::blocks::TEST_BENCH;
use crate::plugin::content::{
    self,
    tests::{InTest, with_test_blocks},
};
use crate::plugin::{self as pl, Host};

fn bench(facing: &str, part: &str) -> u16 {
    st(TEST_BENCH, &[("facing", facing), ("part", part)])
}

fn world(name: &str) -> (InTest, TestSim, i32, tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) {
    let content = with_test_blocks();
    let mut s = sim(name);
    let (id, rx) = join(&mut s, [0.5, -60.0, 3.5]);
    s.players.get_mut(&id).unwrap().gamemode = 0;
    look(&mut s, id, 180.0);
    (content, s, id, rx)
}

fn look(s: &mut Sim, id: i32, yaw: f32) {
    let p = s.players.get_mut(&id).unwrap();
    (p.snap.pos.yaw, p.snap.pos.pitch) = (yaw, 20.0);
}

/// Benches in the hand.
fn benches(s: &mut Sim, id: i32, n: u8) {
    let c = content::get().unwrap();
    let stack = c.stack(&c.items[c.block(TEST_BENCH).unwrap().item], n);
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, stack);
}

fn left(s: &Sim, id: i32) -> u8 {
    let held = s.players[&id].inv.held();
    if held.is_empty() { 0 } else { held.count }
}

fn at(p: P) -> pl::BlockPos {
    pl::BlockPos { dimension: pl::Dimension::Overworld, x: p[0], y: p[1], z: p[2] }
}

/// All the places of a bench whose first is at `p`, by the way it faces.
fn places(p: P, facing: &str) -> [P; 3] {
    let [x, y, z] = p;
    let side = match facing {
        "north" => [x + 1, y, z],
        "east" => [x, y, z + 1],
        "south" => [x - 1, y, z],
        _ => [x, y, z - 1],
    };
    [p, side, [side[0], y + 1, side[2]]]
}

fn stands(s: &Sim, p: P, facing: &str) -> bool {
    places(p, facing).into_iter().zip(["0", "1", "2"]).all(|(p, part)| s.bs(p) == bench(facing, part))
}

fn gone(s: &Sim, p: P, facing: &str) -> bool {
    places(p, facing).into_iter().all(|p| s.bs(p) == 0)
}

/// How many benches lie around, which are picked up for the next time.
fn dropped(s: &mut Sim) -> u32 {
    let c = content::get().unwrap();
    let mut n = 0;
    s.entities.retain(|_, e| match &e.body {
        // (A blast leaves some of the ground, too.)
        Body::Item { stack, .. } => {
            n += if c.of(stack).is_some_and(|i| i.id == TEST_BENCH) { stack.count as u32 } else { 0 };
            false
        }
        _ => true,
    });
    n
}

fn put(s: &mut Sim, p: P, facing: &str) {
    Host::set_block(s, at(p), &format!("{TEST_BENCH}[facing={facing}]")).unwrap();
    assert!(stands(s, p, facing), "{facing}");
}

#[test]
fn it_is_placed_where_there_is_room_for_all_of_it() {
    let (_content, mut s, id, _rx) = world("whole_place");
    benches(&mut s, id, 20);
    // Looking north: its front is to the south, and its second place to the west.
    s.use_item_on(id, 0, 0, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert!(stands(&s, [0, -60, 0], "south"));
    assert_eq!(left(&s, id), 19);
    // From the east, looking west.
    look(&mut s, id, 90.0);
    s.use_item_on(id, 0, 2, -61, 2, 1, [0.5, 1.0, 0.5], false);
    assert!(stands(&s, [2, -60, 2], "east"));
    assert_eq!(left(&s, id), 18);
    // Something is where its second place would be: it moves over, so that that is clicked.
    look(&mut s, id, 180.0);
    s.set_and_update([-4, -60, 3], st("stone", &[]));
    s.use_item_on(id, 0, -3, -61, 3, 1, [0.5, 1.0, 0.5], false);
    assert!(stands(&s, [-2, -60, 3], "south"));
    assert_eq!(left(&s, id), 17);
    // On both sides: there is no room.
    s.set_and_update([1, -60, 5], st("stone", &[]));
    s.set_and_update([3, -60, 5], st("stone", &[]));
    s.use_item_on(id, 0, 2, -61, 5, 1, [0.5, 1.0, 0.5], false);
    assert_eq!((s.bs([2, -60, 5]), left(&s, id)), (0, 17));
    // Nor under a ceiling that its post would be in, and none of it goes where somebody stands.
    s.set_and_update([-1, -59, 7], st("stone", &[]));
    s.set_and_update([1, -60, 7], st("stone", &[]));
    s.use_item_on(id, 0, 0, -61, 7, 1, [0.5, 1.0, 0.5], false);
    s.use_item_on(id, 0, 1, -61, 3, 1, [0.5, 1.0, 0.5], false);
    assert_eq!((s.bs([0, -60, 7]), s.bs([1, -60, 3]), left(&s, id)), (0, 0, 17));
    // It hangs from what was clicked from below with the highest of its places.
    s.set_and_update([-4, -57, 0], st("stone", &[]));
    s.use_item_on(id, 0, -4, -57, 0, 0, [0.5, 0.0, 0.5], false);
    assert!(stands(&s, [-3, -59, 0], "south"));
    // Grass gives way, and water stays where it was.
    s.players.get_mut(&id).unwrap().snap.pos.z = -5.5;
    s.set_and_update([-1, -60, -3], st("short_grass", &[]));
    s.set_and_update([0, -60, -3], st("water", &[]));
    for wall in [[1, -60, -3], [0, -60, -4], [0, -60, -2]] {
        s.set_and_update(wall, st("glass", &[]));
    }
    s.set_and_update([-1, -60, -3], st("glass", &[]));
    s.set_and_update([-1, -60, -3], st("short_grass", &[]));
    s.use_item_on(id, 0, 0, -61, -3, 1, [0.5, 1.0, 0.5], false);
    let wet = |p: P| (kind::block(s.bs(p)) == kind::block(bench("south", "0"))).then(|| kind::get_bool(s.bs(p), "waterlogged"));
    assert_eq!(places([0, -60, -3], "south").map(wet), [Some(true), Some(false), Some(false)]);
}

#[test]
fn it_goes_as_a_whole_and_drops_once() {
    let (_content, mut s, id, mut rx) = world("whole_break");
    let first = [0, -60, 0];
    for facing in ["north", "east", "south", "west"] {
        for i in 0..3 {
            let p = places(first, facing)[i];
            // Dug, whichever place it was dug at.
            put(&mut s, first, facing);
            while rx.try_recv().is_ok() {}
            s.destroy_block(id, p[0], p[1], p[2]);
            assert!(gone(&s, first, facing), "{facing} {i}");
            assert_eq!(dropped(&mut s), 1, "{facing} {i}");
            let mut seen = Vec::new();
            while let Ok(e) = rx.try_recv() {
                if let Event::BlockBroken { x, y, z, state, .. } = &*e {
                    seen.push([*x, *y, *z]);
                    assert_eq!(*state, bench(facing, "0"));
                }
            }
            seen.sort_unstable();
            let mut all = places(first, facing);
            all.sort_unstable();
            assert_eq!(seen, all, "each of its places is seen to break");
            // A plugin has it broken, with a drop or without.
            for drops in [true, false] {
                put(&mut s, first, facing);
                assert!(Host::break_block(&mut *s, at(p), drops));
                assert_eq!((gone(&s, first, facing), dropped(&mut s)), (true, drops as u32), "{facing} {i} {drops}");
            }
            // It is replaced by something else.
            put(&mut s, first, facing);
            Host::set_block(&mut *s, at(p), "minecraft:stone").unwrap();
            assert_eq!(places(first, facing).map(|q| s.bs(q)), std::array::from_fn(|j| if i == j { 1 } else { 0 }));
            Host::set_block(&mut *s, at(p), "minecraft:air").unwrap();
            assert_eq!(dropped(&mut s), 0);
            // A command: as with a door, the rest falls off.
            put(&mut s, first, facing);
            s.console_command(&format!("setblock {} {} {} minecraft:air", p[0], p[1], p[2]), false);
            assert_eq!((gone(&s, first, facing), dropped(&mut s)), (true, (i != 0) as u32), "{facing} {i}");
        }
    }
    // In creative mode it drops nothing.
    s.players.get_mut(&id).unwrap().gamemode = 1;
    put(&mut s, first, "west");
    let p = places(first, "west")[2];
    s.destroy_block(id, p[0], p[1], p[2]);
    assert_eq!((gone(&s, first, "west"), dropped(&mut s)), (true, 0));
    // A blast.
    for _ in 0..10 {
        put(&mut s, first, "east");
        s.explode([0.5, -58.5, 2.5], 2.0, false, Interaction::Tnt, None, None);
        assert_eq!((gone(&s, first, "east"), dropped(&mut s)), (true, 1));
        for x in -6..=6 {
            for z in -6..=6 {
                s.set_and_update([x, -61, z], st("grass_block", &[]));
            }
        }
    }
}

#[test]
fn nothing_takes_a_part_of_it() {
    let (_content, mut s, _id, _rx) = world("whole_parts");
    let first = [0, -60, 0];
    put(&mut s, first, "north");
    // A piston neither pushes nor pulls it.
    for (piston, p) in [([-1, -60, 0], "east"), ([1, -60, 1], "north"), ([2, -59, 0], "west")] {
        s.set_and_update(piston, st("sticky_piston", &[("facing", p)]));
        s.set_and_update([piston[0], piston[1] + 1, piston[2]], st("redstone_block", &[]));
        for _ in 0..6 {
            s.tick += 1;
            s.tick_level();
        }
        assert!(stands(&s, first, "north") && registry().block_of(s.bs(piston)).name == "sticky_piston", "{p}");
        s.set_and_update([piston[0], piston[1] + 1, piston[2]], 0);
        s.set_and_update(piston, 0);
    }
    // A piece that goes without a word takes the rest along once its neighbours hear.
    s.set_block_flags([1, -60, 0], 0, fl::CLIENTS | fl::KNOWN_SHAPE);
    s.update_neighbour_shapes(0, [1, -60, 0], fl::ALL, 512);
    assert_eq!((gone(&s, first, "north"), dropped(&mut s)), (true, 1));
    // It takes the place of others of its kind, which go as a whole.
    put(&mut s, first, "north");
    put(&mut s, [1, -60, 0], "north");
    assert_eq!((s.bs(first), dropped(&mut s)), (0, 0));
    // Commands put it down whole, too.
    s.console_command(&format!("setblock 5 -60 5 {TEST_BENCH}[facing=west]"), false);
    assert!(stands(&s, [5, -60, 5], "west"));
    // Not at the end of the world.
    let top = s.dim().max_y() - 1;
    assert!(Host::set_block(&mut *s, at([5, top, 5]), TEST_BENCH).is_err());
    assert_eq!(s.bs([5, top, 5]), 0);
}

#[test]
fn what_belongs_to_it_is_in_its_first_place() {
    let (_content, mut s, _id, _rx) = world("whole_data");
    let first = [0, -60, 0];
    put(&mut s, first, "east");
    let all = places(first, "east");
    for (i, p) in all.into_iter().enumerate() {
        assert_eq!(Host::whole_block(&mut *s, at(p)).iter().map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>(), all);
        let on = || pl::DataHolder::Block(at(p));
        Host::set_data(&mut *s, "flint_test", on(), "n", Some(&i.to_string())).unwrap();
        let there = pl::DataHolder::Block(at(first));
        assert_eq!(Host::get_data(&mut *s, "flint_test", there, "n"), Some(i.to_string()));
        assert_eq!(Host::get_data(&mut *s, "flint_test", on(), "n"), Some(i.to_string()));
        // A value of its own is that of all its places.
        let value = if i % 2 == 0 { "true" } else { "false" };
        Host::set_block_property(&mut *s, at(p), "used", value).unwrap();
        for (q, part) in all.into_iter().zip(["0", "1", "2"]) {
            assert_eq!(s.bs(q), kind::set_str(bench("east", part), "used", value), "{i} {part}");
        }
        assert_eq!(Host::get_data(&mut *s, "flint_test", on(), "n"), Some(i.to_string()), "it is the same block still");
    }
    assert_eq!(Host::whole_block(&mut *s, at([5, -61, 5])).len(), 1);
}

fn seat_of(s: &Sim, id: i32) -> Option<[f64; 3]> {
    s.vehicle_of(id).and_then(|v| s.mobs.list.get(&v)).map(|m| m.pos)
}

fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level_entities();
    }
}

fn feet(s: &Sim, id: i32) -> [f64; 3] {
    s.entity_position(id).unwrap()
}

/// Whether the player or mob stands next to the block, on the ground and not in it.
fn stands_beside(s: &Sim, id: i32, first: P, facing: &str) -> bool {
    let [x, y, z] = feet(s, id);
    let cell = [x.floor() as i32, y.floor() as i32, z.floor() as i32];
    let all = places(first, facing);
    y == -60.0 && !all.contains(&cell) && all.iter().any(|p| (p[0] - cell[0]).abs() + (p[2] - cell[2]).abs() == 1)
}

#[test]
fn players_sit_down_on_it() {
    let (_content, mut s, id, _rx) = world("whole_sit");
    let (other, _rx2) = join(&mut s, [2.5, -60.0, 2.5]);
    let (third, _rx3) = join(&mut s, [2.5, -60.0, 0.5]);
    let first = [0, -60, 0];
    put(&mut s, first, "south");
    // The seat nearest to the click: x 0.5 and -0.5 for one that faces south.
    s.use_item_on(id, 0, -1, -60, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(seat_of(&s, id), Some([-0.5, -59.5, 0.5]));
    let sits = feet(&s, id);
    assert!(sits[0] == -0.5 && (sits[1] + 60.1).abs() < 1e-6, "on it with what one sits on, {sits:?}");
    assert_eq!(Host::sitters(&mut *s, at([-1, -59, 0])), [None, Some(id)]);
    // They look where the seat does: this one a quarter turn from the front, which is to the south.
    assert_eq!((s.players[&id].snap.pos.yaw, s.players[&id].snap.pos.pitch), (90.0, 0.0));
    // Taken: the other one is left, and then there is none.
    s.use_item_on(other, 0, -1, -60, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(seat_of(&s, other), Some([0.5, -59.5, 0.5]));
    s.use_item_on(third, 0, -1, -60, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!((seat_of(&s, third), s.eng.seats.len()), (None, 2));
    // Another click where they sit changes nothing, and they stay.
    s.use_item_on(id, 0, -1, -60, 0, 1, [0.5, 1.0, 0.5], false);
    run(&mut s, 5);
    assert_eq!((seat_of(&s, id), s.eng.seats.len()), (Some([-0.5, -59.5, 0.5]), 2));
    // They get up by sneaking: before the block, and the seat is free again.
    s.players.get_mut(&id).unwrap().env.sneaking = true;
    run(&mut s, 2);
    assert_eq!((s.vehicle_of(id), feet(&s, id)), (None, [-0.5, -60.0, 1.5]));
    assert_eq!((Host::sitters(&mut *s, at(first)), s.eng.seats.len()), (vec![Some(other), None], 1));
    // Who sneaks does not sit down.
    s.use_item_on(id, 0, -1, -60, 0, 1, [0.5, 1.0, 0.5], true);
    assert_eq!(s.vehicle_of(id), None);
    // No room before it: beside it.
    s.set_and_update([0, -60, 1], st("stone", &[]));
    s.players.get_mut(&other).unwrap().env.sneaking = true;
    run(&mut s, 1);
    assert_eq!(feet(&s, other), [1.5, -60.0, 0.5]);
    s.set_and_update([0, -60, 1], 0);
    // The block goes, and they stand.
    s.players.get_mut(&id).unwrap().env.sneaking = false;
    s.use_item_on(id, 0, 0, -60, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(seat_of(&s, id), Some([0.5, -59.5, 0.5]));
    Host::set_block(&mut *s, at([-1, -60, 0]), "minecraft:air").unwrap();
    run(&mut s, 1);
    assert_eq!((s.vehicle_of(id), feet(&s, id)[1]), (None, -60.0));
    run(&mut s, 1);
    assert!(s.eng.seats.is_empty());
    assert!(s.mobs.list.values().all(|m| m.removed || m.t.name != "interaction"));
    // Whoever leaves the game comes back beside it.
    put(&mut s, first, "south");
    s.use_item_on(id, 0, 0, -60, 0, 1, [0.5, 1.0, 0.5], false);
    s.leave_vehicle_on_quit(id);
    assert!(s.players[&id].root_vehicle.is_none() && stands_beside(&s, id, first, "south"), "{:?}", feet(&s, id));
}

#[test]
fn plugins_seat_anybody() {
    let (_content, mut s, id, _rx) = world("whole_seat");
    let first = [0, -60, 0];
    put(&mut s, first, "north");
    let cow = s.summon("minecraft:cow", [4.5, -60.0, 4.5]).unwrap();
    assert!(Host::sit_down(&mut *s, cow, at([1, -59, 0]), 2).unwrap_err().contains("2 seats"));
    assert!(Host::sit_down(&mut *s, cow, at([5, -61, 5]), 0).unwrap_err().contains("0 seats"));
    Host::sit_down(&mut *s, cow, at([1, -59, 0]), 1).unwrap();
    Host::sit_down(&mut *s, cow, at(first), 1).unwrap();
    assert_eq!(Host::sitters(&mut *s, at(first)), [None, Some(cow)]);
    let m = &s.mobs.list[&cow];
    assert_eq!((m.yaw, m.head_yaw, m.body_yaw), (-90.0, -90.0, -90.0));
    assert!(Host::sit_down(&mut *s, id, at(first), 1).unwrap_err().contains("somebody"));
    Host::sit_down(&mut *s, id, at(first), 0).unwrap();
    // From one seat to the other.
    assert!(Host::dismount(&mut *s, cow));
    assert!(stands_beside(&s, cow, first, "north"), "{:?}", feet(&s, cow));
    Host::sit_down(&mut *s, id, at(first), 1).unwrap();
    run(&mut s, 2);
    assert_eq!((Host::sitters(&mut *s, at(first)), s.eng.seats.len()), (vec![None, Some(id)], 1));
    // It is saved as standing beside it, and without the seat.
    Host::sit_down(&mut *s, cow, at(first), 0).unwrap();
    run(&mut s, 1);
    let seat = s.vehicle_of(cow).unwrap();
    assert!(s.saves_as_root(cow));
    let saved = s.save_with_passengers(cow).unwrap();
    let pos = match saved.get("Pos") {
        Some(crate::nbt::Tag::List(_, l)) => l.iter().map(|t| t.as_f64().unwrap()).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(pos, [0.5, -60.0, -0.5]);
    assert_eq!(s.save_with_passengers(seat).and_then(|c| c.str("id").map(String::from)).as_deref(), Some("minecraft:interaction"));
}
