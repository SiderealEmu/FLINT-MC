//! What pistons do to the entities around them (sim/pistons.rs, world/movers.rs). The numbers
//! are vanilla 26.4.1's: tools/parity/entities/pistons.txt compares whole runs.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::update::*;
use super::*;

/// A flat world with somebody in it, or nothing moves.
fn level(name: &str) -> TestSim {
    let mut s = sim(name);
    join(&mut s, [12.5, -60.0, 12.5]);
    s
}

fn put(s: &mut Sim, p: P, name: &str) {
    s.set_block_flags(p, registry().block(name).unwrap().default, fl::CLIENTS);
}

fn piston(s: &mut Sim, p: P, kind: &str, facing: &str) {
    s.set_block_flags(p, st(kind, &[("facing", facing)]), fl::CLIENTS);
}

/// Gives a piston power from beside it, or takes it away.
fn power(s: &mut Sim, p: P, on: bool) {
    s.set_block_flags(p, st(if on { "redstone_block" } else { "air" }, &[]), fl::ALL);
}

fn summon(s: &mut Sim, kind: &str, at: [f64; 3], data: &str) -> i32 {
    let c = crate::command::snbt::parse_str(data).ok().unwrap();
    s.summon_nbt(kind, at, c.as_compound().unwrap()).unwrap()
}

fn stick(s: &mut Sim, at: [f64; 3]) -> i32 {
    s.spawn_entity(at, [0.0; 3], Body::Item { stack: stack("stick", 1), pickup_delay: 32767 })
}

/// One tick, in the server's order: what moves on its own, then the pistons.
fn tick(s: &mut Sim) {
    s.tick += 1;
    s.tick_level();
    s.tick_entities();
    s.tick_mobs();
    s.tick_pistons();
}

fn at(s: &Sim, id: i32) -> [f64; 3] {
    s.entities.get(&id).map(|e| e.pos).or_else(|| s.mobs.list.get(&id).map(|m| m.pos)).unwrap()
}

/// Ticks until it has moved, at most four times.
fn until_moved(s: &mut Sim, id: i32) {
    let from = at(s, id);
    for _ in 0..4 {
        tick(s);
        if at(s, id) != from {
            return;
        }
    }
    panic!("nothing moved it from {from:?}");
}

/// What is on a block that is pushed from under it stays up: the block is solid on its way, and
/// so is the arm behind it.
#[test]
fn moving_blocks_carry_what_stands_on_them() {
    let mut s = level("pistons-stand");
    piston(&mut s, [0, -57, 0], "sticky_piston", "east");
    put(&mut s, [1, -57, 0], "stone");
    let tnt = summon(&mut s, "tnt", [1.5, -56.0, 0.5], "{fuse:900s}");
    let pig = summon(&mut s, "pig", [1.5, -56.0, 0.2], "{Silent:1b,NoAI:1b}");
    s.mobs.list.get_mut(&pig).unwrap().no_ai = false;
    for _ in 0..3 {
        tick(&mut s);
    }
    for on in [true, false] {
        power(&mut s, [-1, -57, 0], on);
        for _ in 0..6 {
            tick(&mut s);
            assert_eq!(at(&s, tnt)[1], -56.0, "power {on}");
            assert!(at(&s, pig)[1] >= -56.0, "power {on}");
        }
        assert!(s.world.movers.boxes_at([2, -57, 0]).is_empty(), "nothing is on its way any more");
    }
}

/// Honey takes along what is on it, half a block a tick, there and back.
#[test]
fn honey_carries_there_and_back() {
    let mut s = level("pistons-honey");
    piston(&mut s, [0, -57, 0], "sticky_piston", "east");
    put(&mut s, [1, -57, 0], "honey_block");
    let id = stick(&mut s, [1.5, -56.0625, 0.5]);
    for _ in 0..6 {
        tick(&mut s);
    }
    power(&mut s, [-1, -57, 0], true);
    until_moved(&mut s, id);
    assert_eq!((at(&s, id), s.entities[&id].on_ground), ([2.0, -56.0625, 0.5], false));
    for _ in 0..4 {
        tick(&mut s);
    }
    assert_eq!((at(&s, id), s.entities[&id].on_ground), ([2.5, -56.0625, 0.5], true));
    power(&mut s, [-1, -57, 0], false);
    until_moved(&mut s, id);
    tick(&mut s);
    assert_eq!(at(&s, id), [1.5, -56.0625, 0.5]);
}

/// The arm lifts by half a block a tick; what it leaves in the air comes down on it.
#[test]
fn a_piston_lifts_and_leaves_in_the_air() {
    let mut s = level("pistons-lift");
    piston(&mut s, [0, -60, 0], "sticky_piston", "up");
    let id = stick(&mut s, [0.5, -59.0, 0.5]);
    for _ in 0..6 {
        tick(&mut s);
    }
    power(&mut s, [1, -60, 0], true);
    until_moved(&mut s, id);
    assert_eq!(at(&s, id), [0.5, -58.49, 0.5], "0.51 a tick at the most");
    tick(&mut s);
    assert_eq!(at(&s, id), [0.5, -57.99, 0.5]);
    for _ in 0..3 {
        tick(&mut s);
    }
    assert_eq!((at(&s, id), s.entities[&id].on_ground), ([0.5, -58.0, 0.5], true));
}

/// A push counts as a move: what it goes into does what it does at once, also to something that
/// does not move by itself.
#[test]
fn being_pushed_into_fire_burns() {
    let mut s = level("pistons-fire");
    piston(&mut s, [0, -60, 0], "piston", "east");
    put(&mut s, [2, -61, 0], "soul_sand");
    put(&mut s, [2, -60, 0], "soul_fire");
    let pig = summon(&mut s, "pig", [1.5, -60.0, 0.5], "{NoAI:1b,Silent:1b}");
    for _ in 0..3 {
        tick(&mut s);
    }
    assert!(s.mobs.list[&pig].fire_ticks <= 0);
    power(&mut s, [-1, -60, 0], true);
    until_moved(&mut s, pig);
    assert!((at(&s, pig)[0] - 1.96).abs() < 1.0e-6);
    assert_eq!(s.mobs.list[&pig].fire_ticks, 160);
}

/// `AbstractMinecart.move` counts the fall, and so does the piston.
#[test]
fn a_cart_pressed_down_falls_twice() {
    let mut s = level("pistons-cart");
    piston(&mut s, [0, -57, 0], "piston", "down");
    let cart = summon(&mut s, "minecart", [0.5, -57.6, 0.5], "{NoGravity:1b}");
    tick(&mut s);
    power(&mut s, [1, -57, 0], true);
    until_moved(&mut s, cart);
    assert_eq!(at(&s, cart)[1], -58.11);
    assert!((s.mobs.list[&cart].fall_distance - 1.02).abs() < 1.0e-9);
}

/// What is inside a shape already stops at the next line of its grid: quarters along the arm.
#[test]
fn a_cart_in_an_arm_stops_at_its_lines() {
    let mut s = level("pistons-arm");
    for x in [0, 4] {
        put(&mut s, [x, -59, 0], "redstone_block");
        s.set_block_flags([x, -58, 0], st("piston", &[("facing", "up"), ("extended", "true")]), fl::CLIENTS);
        s.set_block_flags([x, -57, 0], st("piston_head", &[("facing", "up")]), fl::CLIENTS);
    }
    let cart = summon(&mut s, "minecart", [0.5, -56.9, 0.5], "{}");
    let boat = summon(&mut s, "oak_boat", [4.5, -56.55, 0.5], "{}");
    (0..20).for_each(|_| tick(&mut s));
    assert_eq!((at(&s, cart)[1], s.mobs.list[&cart].on_ground), (-57.0, true));
    assert_eq!(at(&s, boat)[1], -56.75);
    // The way up is barred just the same.
    let m = s.mobs.list.get_mut(&cart).unwrap();
    (m.pos, m.vel, m.on_ground) = ([0.5, -57.1, 0.5], [0.0, 0.3, 0.0], false);
    tick(&mut s);
    assert!((at(&s, cart)[1] - (-56.25 - 0.7)).abs() < 1.0e-6, "{:?}", at(&s, cart));
}

/// `Shulker.setPos`: it goes from the middle of one block to the middle of the next.
#[test]
fn shulkers_are_pushed_by_whole_blocks() {
    let mut s = level("pistons-shulker");
    piston(&mut s, [0, -60, 0], "sticky_piston", "east");
    put(&mut s, [1, -60, 0], "stone");
    let id = summon(&mut s, "shulker", [2.5, -60.0, 0.5], "{NoAI:1b,Silent:1b}");
    tick(&mut s);
    power(&mut s, [-1, -60, 0], true);
    until_moved(&mut s, id);
    assert_eq!(at(&s, id), [3.5, -60.0, 0.5]);
}

/// An arrow in a block that is lifted goes up with it: the block is around it all the way.
#[test]
fn arrows_and_blocks_on_their_way() {
    let mut s = level("pistons-arrow");
    piston(&mut s, [0, -57, 0], "piston", "up");
    put(&mut s, [0, -56, 0], "stone");
    let id = summon(&mut s, "arrow", [0.5, -53.0, 0.5], "{Motion:[0.0,-1.0,0.0],pickup:0b}");
    for _ in 0..12 {
        tick(&mut s);
    }
    let y = at(&s, id)[1];
    assert!((y + 54.95).abs() < 1.0e-6, "in the top of the stone: {y}");
    power(&mut s, [1, -57, 0], true);
    for _ in 0..8 {
        tick(&mut s);
    }
    let y = at(&s, id)[1];
    assert!(y > -54.0, "lifted with the stone: {y}");
}

/// What is stuck in a block looks for a way out, and a block that is being moved there closes it.
#[test]
fn moving_blocks_are_no_way_out() {
    let mut s = level("pistons-out");
    let mover = |off| crate::world::movers::Mover { way: Some(5), still: None, moving: Some((st("stone", &[]), 5, off)), holds: None };
    let mut way = |s: &mut Sim, off| {
        put(s, [0, -57, 0], "stone");
        s.world.movers.put([1, -57, 0], mover(off));
        // Nearest to the east side, then to the top.
        let id = stick(s, [0.9, -56.5, 0.5]);
        tick(s);
        let v = s.entities[&id].vel;
        s.remove_light(id);
        s.world.movers.remove([1, -57, 0]);
        v
    };
    let v = way(&mut s, 0.0);
    assert!(v[0] == 0.0 && v[1] > 0.0, "up: {v:?}");
    let v = way(&mut s, -0.5);
    assert!(v[0] > 0.0, "east: {v:?}");
}

/// Vanilla saves the way a moving block goes as a byte; older Flint worlds have an int.
#[test]
fn a_moving_block_from_disk_keeps_its_way() {
    let mut s = level("moving-from-disk");
    for (z, way) in [(0, crate::nbt::Tag::Byte(5)), (2, crate::nbt::Tag::Int(5))] {
        let p = [4, -60, z];
        s.set_block_flags(p, st("moving_piston", &[("facing", "east")]), fl::CLIENTS);
        let mut c = crate::nbt::Compound::new();
        c.insert("blockState", crate::world::chunk::state_tag(st("stone", &[])));
        c.insert("facing", way);
        s.world.set_block_entity(p[0], p[1], p[2], "piston", c);
        s.adopt_moving(p);
        assert_eq!(s.eng.pistons.map[&p].dir, 5);
    }
}

/// The base of a piston holds up what stands on it until its arm is back: then the two are one whole
/// block, and what stood there is inside it.
#[test]
fn an_arm_that_is_back_leaves_no_ledge() {
    let mut s = level("pistons-no-ledge");
    let p = [4, 100, 4];
    piston(&mut s, p, "piston", "up");
    power(&mut s, [5, 100, 4], true);
    (0..4).for_each(|_| tick(&mut s));
    power(&mut s, [5, 100, 4], false);
    tick(&mut s);
    assert!(s.world.movers.boxes_at(p).iter().any(|b| b[4] == 0.75), "the base alone");
    tick(&mut s);
    assert_eq!(s.world.movers.boxes_at(p), [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]);
    tick(&mut s);
    assert!(s.world.movers.boxes_at(p).is_empty());
}

/// What a piston has pushed is told where it is then, not a tick later.
#[test]
fn what_a_piston_pushes_is_seen_in_place() {
    use crate::game::mob::track::MobUpdate;
    let mut s = sim("piston_told");
    let (_, mut rx) = super::environment_tests::join(&mut s, [4.5, -60.0, 4.5]);
    s.put([0, -60, 0], st("piston", &[("facing", "up")]));
    let id = super::minecart_tests::cart(&mut s, "minecart", [0.5, -59.0, 0.5], 0.0, "");
    for _ in 0..8 {
        s.run_tick();
    }
    while rx.try_recv().is_ok() {}
    s.put([-1, -60, 0], st("redstone_block", &[]));
    let mut pushed = 0;
    for _ in 0..6 {
        let before = s.mobs.list[&id].pos[1];
        s.run_tick();
        let now = s.mobs.list[&id].pos[1];
        while let Ok(e) = rx.try_recv() {
            let Event::MobUpdates(l) = &*e else { continue };
            for u in l.iter() {
                if let MobUpdate::Move { id: i, to, pos: true, .. } = u
                    && *i == id
                {
                    assert_eq!(to[1], now);
                    pushed += (now > before) as i32;
                }
            }
        }
    }
    assert!(pushed > 0, "it was told while the piston moved it");
}

/// A wall goes up to the base of a piston above it as long as that is all there is, and to the
/// whole piston when its arm is back.
#[test]
fn a_wall_under_a_piston_whose_arm_comes_back() {
    let mut s = level("pistons-wall");
    let p = [4, 100, 4];
    put(&mut s, [4, 99, 3], "stone");
    s.command_setblock([4, 99, 4], "cobblestone_wall[north=low,up=true]");
    s.command_setblock(p, "sticky_piston[facing=south]");
    let wall = |s: &Sim| registry().prop(s.bs([4, 99, 4]), "north").unwrap();
    assert_eq!(wall(&s), "tall");
    power(&mut s, [5, 100, 4], true);
    (0..4).for_each(|_| tick(&mut s));
    power(&mut s, [5, 100, 4], false);
    for t in 0..4 {
        assert_eq!(wall(&s), "tall", "{t}");
        tick(&mut s);
    }
}

/// A chunk keeps a moving block as numbers until somebody looks at it, and then it is as vanilla
/// writes it.
#[test]
fn a_moving_block_is_written_down_when_it_is_looked_at() {
    let mut s = level("pistons-later");
    let stairs = st("oak_stairs", &[("facing", "west")]);
    s.set_block_flags([1, -60, 0], st("moving_piston", &[("facing", "west")]), fl::CLIENTS);
    s.new_moving([1, -60, 0], stairs, 4, true, false);
    let be = s.world.block_entity(1, -60, 0).unwrap();
    let is = |k: &str, t: crate::nbt::Tag| assert_eq!(be.get(k), Some(&t), "{k}");
    is("id", crate::nbt::Tag::String("minecraft:piston".into()));
    is("blockState", crate::world::chunk::state_tag(stairs));
    is("facing", crate::nbt::Tag::Byte(4));
    is("extending", crate::nbt::Tag::Byte(1));
    is("source", crate::nbt::Tag::Byte(0));
    is("progress", crate::nbt::Tag::Float(0.0));
    is("x", crate::nbt::Tag::Int(1));
    // A copy that is changed is one of its own.
    let mut other = be.clone();
    other.insert("progress", crate::nbt::Tag::Float(1.0));
    is("progress", crate::nbt::Tag::Float(0.0));
    assert_eq!(other.0.len(), be.0.len());
}

/// A Java client hears that a push is over in the third tick after it heard of the piston, not in
/// the second: it needs two ticks of its own to move its player along. Bedrock's hears at once.
#[test]
fn java_hears_of_the_end_a_tick_later() {
    for edition in [Edition::Java, Edition::Bedrock] {
        let mut s = sim(&format!("pistons-told-{edition:?}"));
        let (id, mut rx) = join(&mut s, [12.5, -60.0, 12.5]);
        s.players.get_mut(&id).unwrap().snap.edition = edition;
        piston(&mut s, [0, -57, 0], "piston", "up");
        put(&mut s, [0, -56, 0], "stone");
        s.run_tick();
        while rx.try_recv().is_ok() {}
        power(&mut s, [-1, -57, 0], true);
        let (mut began, mut over) = (None, None);
        for t in 0..8 {
            s.run_tick();
            while let Ok(ev) = rx.try_recv() {
                match &*ev {
                    Event::BlockAction { .. } => began = began.or(Some(t)),
                    Event::BlockChanged { y: -55, state, .. } if *state == st("stone", &[]) => over = Some(t),
                    Event::BlocksChanged(c) => {
                        if c.blocks.iter().any(|&(at, state, _)| c.pos(at)[1] == -55 && state == st("stone", &[])) {
                            over = Some(t);
                        }
                    }
                    _ => {}
                }
            }
        }
        let ticks = over.unwrap() - began.unwrap();
        assert_eq!(ticks, if edition == Edition::Java { 3 } else { 2 }, "{edition:?}");
        assert!(s.eng.arrived.is_empty());
    }
}

/// A piston moves Java's players on the server too. A client that got only half of the way before
/// the block was there is put on top of it, as vanilla does; one that kept up is left alone.
#[test]
fn a_slow_client_is_put_where_the_piston_has_it() {
    let lift = |name: &str, edition: Edition, steps: &[(u32, f64)]| {
        let mut s = sim(&format!("pistons-slow-{name}"));
        let (id, mut rx) = join(&mut s, [0.5, -55.0, 0.5]);
        s.players.get_mut(&id).unwrap().snap.edition = edition;
        piston(&mut s, [0, -57, 0], "piston", "up");
        put(&mut s, [0, -56, 0], "stone");
        for _ in 0..5 {
            s.run_tick();
        }
        power(&mut s, [-1, -57, 0], true);
        let (mut began, mut put) = (None, None);
        for t in 0..8 {
            while let Ok(ev) = rx.try_recv() {
                match &*ev {
                    Event::BlockAction { .. } => began = began.or(Some(t)),
                    Event::Teleport(to) if began.is_some() => put = Some(to.y),
                    _ => {}
                }
            }
            for &(after, y) in steps {
                if began == Some(t - after as i32) && put.is_none() {
                    let pos = Pos { y, on_ground: false, ..s.players[&id].snap.pos };
                    s.moved(id, pos);
                }
            }
            s.run_tick();
        }
        (s.players[&id].snap.pos.y, put)
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1.0e-6;
    // (It heard of the piston in time for one step, which arrives when the block is all the way up.)
    let (y, put) = lift("half", Edition::Java, &[(1, -54.49)]);
    assert!(near(y, -53.99) && put.is_some_and(|to| near(to, -53.99)), "{y} {put:?}");
    let (y, put) = lift("whole", Edition::Java, &[(1, -53.99), (2, -54.0)]);
    assert!(near(y, -54.0) && put.is_none(), "{y} {put:?}");
    let (y, put) = lift("bedrock", Edition::Bedrock, &[]);
    assert!(near(y, -55.0) && put.is_none(), "Bedrock's client does it all: {y} {put:?}");
}

/// Where the server has a Java player after each tick of a push, as Mojang's server has it: up on
/// a block, up against a ceiling, along with honey, pushed aside, and not at all on slime that
/// goes away from under it.
#[test]
fn players_go_as_far_as_vanilla_takes_them() {
    let went = |name: &str, facing: &str, block: &str, stone: Option<P>, at: [f64; 3], gamemode: u8| {
        let mut s = sim(&format!("pistons-players-{name}"));
        let (id, _rx) = join(&mut s, at);
        s.players.get_mut(&id).unwrap().gamemode = gamemode;
        piston(&mut s, [0, -57, 0], "piston", facing);
        let ahead = if facing == "up" { [0, -56, 0] } else { [1, -57, 0] };
        put(&mut s, ahead, block);
        if let Some(p) = stone {
            put(&mut s, p, "stone");
        }
        for _ in 0..5 {
            s.run_tick();
        }
        power(&mut s, [-1, -57, 0], true);
        let mut path = Vec::new();
        for _ in 0..6 {
            s.run_tick();
            let to = s.players[&id].feet();
            let by: [i32; 3] = std::array::from_fn(|a| ((to[a] - at[a]) * 100.0).round() as i32);
            if path.last().unwrap_or(&[0; 3]) != &by {
                path.push(by);
            }
        }
        path
    };
    assert_eq!(went("lift", "up", "stone", None, [0.5, -55.0, 0.5], 0), [[0, 51, 0], [0, 101, 0]]);
    assert_eq!(went("honey", "east", "honey_block", None, [1.5, -56.0625, 0.5], 0), [[50, 0, 0], [100, 0, 0]]);
    assert_eq!(went("aside", "east", "stone", None, [2.31, -57.0, 0.5], 0), [[50, 0, 0], [100, 0, 0]]);
    assert_eq!(went("ceiling", "up", "stone", Some([0, -53, 0]), [0.5, -55.0, 0.5], 0), [[0, 20, 0]]);
    assert!(went("ghost", "up", "stone", None, [0.5, -55.0, 0.5], 3).is_empty(), "nothing touches a spectator");
}
