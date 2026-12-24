//! Boats, chest boats and rafts (mob/vehicle/boat.rs, sim/vehicles.rs). The exact numbers
//! come from a vanilla 26.4.1 server (tools/parity/entities/boats*.txt, tools/boat_bot.py).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::mob::data::Value;
use crate::game::mob::vehicle::{self, boat::{self, key}};

const GROUND: f64 = -60.0;

fn pos(s: &Sim, id: i32) -> [f64; 3] {
    s.mobs.list[&id].pos
}

fn near(a: [f64; 3], b: [f64; 3], eps: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < eps)
}

/// Water in place of the top layer of ground.
fn pool(s: &mut Sim, x: std::ops::RangeInclusive<i32>, z: std::ops::RangeInclusive<i32>) {
    let water = st("water", &[]);
    for bx in x {
        for bz in z.clone() {
            s.set_block(bx, -61, bz, water, false);
        }
    }
}

fn ticks(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick_mobs();
    }
}

fn items(s: &Sim, name: &str) -> u32 {
    s.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { if stack.info().name == name { stack.count as u32 } else { 0 } } else { 0 }).sum()
}

fn events(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        out.push(e);
    }
    out
}

fn flag(s: &Sim, id: i32, index: u8) -> bool {
    matches!(s.mobs.list[&id].data.get(index), Value::Bool(true))
}

#[test]
fn every_boat_item_has_its_boat() {
    for wood in ["oak", "spruce", "birch", "jungle", "acacia", "cherry", "dark_oak", "pale_oak", "mangrove"] {
        for kind in ["boat", "chest_boat"] {
            let name = format!("{wood}_{kind}");
            let ty = Sim::boat_of_item(&name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(mob::types::get(ty).name, name);
            assert!(boat::is_boat(ty));
        }
    }
    for name in ["bamboo_raft", "bamboo_chest_raft"] {
        assert_eq!(mob::types::get(Sim::boat_of_item(name).unwrap()).name, name);
    }
    assert!(Sim::boat_of_item("oak_planks").is_none());
}

#[test]
fn boats_settle_on_water_and_sink_under_it() {
    let mut t = sim("boat-float");
    pool(&mut t, 0..=4, 0..=4);
    let _watcher = join(&mut t, [8.5, GROUND, 8.5]);
    let b = t.summon("oak_boat", [2.5, GROUND, 2.5]).unwrap();
    ticks(&mut t, 130);
    // Vanilla's resting height on still water.
    let p = pos(&t, b);
    assert!((p[1] - -60.4769).abs() < 1e-3 && t.mobs.list[&b].vel[1].abs() < 1e-3, "{p:?}");
    assert_eq!(boat::boat(&t.mobs.list[&b]).unwrap().status, Some(boat::Status::InWater));
    // With still water over it the boat goes down to the bottom and stays there.
    let water = st("water", &[]);
    for x in 0..=4 {
        for z in 0..=4 {
            for y in -60..=-59 {
                t.set_block(x, y, z, water, false);
            }
        }
    }
    for x in -1..=5 {
        for z in -1..=5 {
            if !(0..=4).contains(&x) || !(0..=4).contains(&z) {
                for y in -60..=-59 {
                    t.set_block(x, y, z, st("glass", &[]), false);
                }
            }
        }
    }
    ticks(&mut t, 100);
    let p = pos(&t, b);
    assert_eq!(p[1], -61.0, "{p:?}");
    assert_eq!(boat::boat(&t.mobs.list[&b]).unwrap().status, Some(boat::Status::UnderWater));
}

#[test]
fn boats_slide_on_land_and_far_on_ice() {
    let mut t = sim("boat-slide");
    // The friction is the mean of the blocks under the hull, so the ice is as wide as the boat.
    for x in 0..40 {
        for z in 7..=9 {
            t.set_block(x, -61, z, st("blue_ice", &[]), false);
        }
    }
    let _watcher = join(&mut t, [8.5, GROUND, 14.5]);
    let grass = t.summon("oak_boat", [2.5, GROUND, 2.5]).unwrap();
    let ice = t.summon("oak_boat", [2.5, GROUND, 8.5]).unwrap();
    for id in [grass, ice] {
        t.mobs.list.get_mut(&id).unwrap().vel = [0.4, 0.0, 0.0];
    }
    ticks(&mut t, 60);
    let (g, i) = (pos(&t, grass)[0] - 2.5, pos(&t, ice)[0] - 2.5);
    // Grass has friction 0.6: 0.4 * (0.6 + 0.36 + ...) = 0.6 blocks.
    assert!((g - 0.6).abs() < 0.01, "{g}");
    assert!(i > 15.0, "{i}");
    assert_eq!(boat::boat(&t.mobs.list[&grass]).unwrap().status, Some(boat::Status::OnLand));
}

#[test]
fn touching_boats_shove_each_other_at_once() {
    // Vanilla's numbers (boats2.txt: x at 3050.5 22.5, y at 3051.2 22.7). The first boat's
    // shove reaches the second before its own move, so the second moves in the first tick.
    let mut t = sim("boat-shove");
    let _watcher = join(&mut t, [8.5, GROUND, 14.5]);
    let x = t.summon("oak_boat", [2.5, GROUND, 2.5]).unwrap();
    let y = t.summon("oak_boat", [3.2, GROUND, 2.7]).unwrap();
    ticks(&mut t, 1);
    assert!(near(pos(&t, x), [2.5, GROUND, 2.5], 1e-9), "{:?}", pos(&t, x));
    assert!(near(pos(&t, y), [3.2250998021673, GROUND, 2.70717137204783], 1e-9), "{:?}", pos(&t, y));
    ticks(&mut t, 2);
    assert!(near(pos(&t, x), [2.3650032442933, GROUND, 2.46142949836957], 1e-9), "{:?}", pos(&t, x));
    assert!(near(pos(&t, y), [3.388772661206, GROUND, 2.75393504605891], 1e-9), "{:?}", pos(&t, y));
}

/// `MovementEmission.EVENTS`: a boat that is rowed makes no swimming or walking sounds.
#[test]
fn boats_move_without_steps_or_strokes() {
    let mut t = sim("boat-quiet");
    let (_, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    pool(&mut t, 0..=8, 0..=30);
    let b = t.summon("oak_boat", [4.5, GROUND, 4.5]).unwrap();
    ticks(&mut t, 20);
    events(&mut rx);
    for _ in 0..60 {
        t.mobs.list.get_mut(&b).unwrap().vel[2] = 0.3;
        ticks(&mut t, 1);
    }
    assert!(pos(&t, b)[2] > 12.0);
    let seen = events(&mut rx);
    let heard = seen.iter().filter_map(|e| match &**e {
        Event::MobSound { java, entity, .. } if entity.contains("boat") => Some(*java),
        _ => None,
    });
    assert_eq!(heard.collect::<Vec<_>>(), Vec::<&str>::new());
}

#[test]
fn hits_break_a_boat_into_its_item() {
    let mut t = sim("boat-break");
    let b = t.summon("spruce_boat", [2.5, GROUND, 2.5]).unwrap();
    let (a, _rx) = join(&mut t, [0.5, GROUND, 2.5]);
    let mut hits = 0;
    while !t.mobs.list[&b].removed && hits < 20 {
        t.players.get_mut(&a).unwrap().attack_ticker = 100;
        t.attack(a, b);
        hits += 1;
    }
    // A punch is 1 damage, counted tenfold; the boat goes when that passes 40.
    assert_eq!(hits, 5);
    assert_eq!(items(&t, "spruce_boat"), 1);
    // The count of hits falls off again with time.
    let b = t.summon("spruce_boat", [2.5, GROUND, 2.5]).unwrap();
    t.players.get_mut(&a).unwrap().attack_ticker = 100;
    t.attack(a, b);
    assert!(matches!(t.mobs.list[&b].data.get(10), Value::Float(d) if *d == 10.0));
    ticks(&mut t, 4);
    assert!(matches!(t.mobs.list[&b].data.get(10), Value::Float(d) if *d == 6.0));
    // A creative player removes it with one hit and gets nothing.
    t.players.get_mut(&a).unwrap().gamemode = 1;
    t.players.get_mut(&a).unwrap().attack_ticker = 100;
    t.attack(a, b);
    assert!(t.mobs.list[&b].removed);
    assert_eq!(items(&t, "spruce_boat"), 1);
    // Not when the rule says entities drop nothing.
    t.players.get_mut(&a).unwrap().gamemode = 0;
    t.rules.set("entity_drops", 0);
    let b = t.summon("spruce_boat", [2.5, GROUND, 2.5]).unwrap();
    for _ in 0..5 {
        t.players.get_mut(&a).unwrap().attack_ticker = 100;
        t.attack(a, b);
    }
    assert!(t.mobs.list[&b].removed);
    assert_eq!(items(&t, "spruce_boat"), 1);
}

#[test]
fn a_chest_boat_keeps_its_chest_and_spills_it() {
    let mut t = sim("boat-chest");
    let c = crate::command::snbt::parse_str(r#"{Items:[{Slot:5b,id:"minecraft:diamond",count:3},{Slot:26b,id:"minecraft:stone",count:64}]}"#).ok().unwrap();
    let b = t.summon_nbt("oak_chest_boat", [2.5, GROUND, 2.5], c.as_compound().unwrap()).unwrap();
    let chest = vehicle::chest(&t.mobs.list[&b]).unwrap();
    assert_eq!(chest.items.len(), 27);
    assert_eq!((chest.items[5].info().name, chest.items[5].count), ("diamond", 3));
    assert_eq!(chest.items[26].count, 64);
    // Saved the way it was read.
    let saved = t.mob_nbt(b).unwrap();
    let list = saved.list("Items").unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].as_compound().unwrap().str("id"), Some("minecraft:diamond"));
    // A plain boat has no chest.
    let plain = t.summon("oak_boat", [8.5, GROUND, 2.5]).unwrap();
    assert!(vehicle::chest(&t.mobs.list[&plain]).is_none());
    assert!(t.mob_nbt(plain).unwrap().list("Items").is_none());
    // Sneak-clicking opens it; a click without sneaking gets in, and then the click opens it.
    let (a, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    t.players.get_mut(&a).unwrap().env.sneaking = true;
    t.interact_mob(a, b, 0);
    assert!(matches!(t.players[&a].menu.sources[..], [menu::Store::Entity(e)] if e == b));
    assert!(events(&mut rx).iter().any(|e| matches!(&**e, Event::OpenScreen { entity: Some(e), block: None, .. } if *e == b)));
    assert_eq!(t.players[&a].vehicle, None);
    t.close_screen(a, false);
    t.players.get_mut(&a).unwrap().env.sneaking = false;
    t.interact_mob(a, b, 0);
    assert_eq!(t.players[&a].vehicle, Some(b));
    // One seat only: the next one to click it gets the chest.
    let (c2, mut rx2) = join(&mut t, [0.5, GROUND, 3.5]);
    t.interact_mob(c2, b, 0);
    assert_eq!(t.players[&c2].vehicle, None);
    assert!(events(&mut rx2).iter().any(|e| matches!(&**e, Event::OpenScreen { entity: Some(_), .. })));
    // The screen closes when the boat is gone, and the chest lies on the ground.
    t.players.get_mut(&c2).unwrap().gamemode = 1;
    t.players.get_mut(&c2).unwrap().attack_ticker = 100;
    t.attack(c2, b);
    assert!(t.mobs.list[&b].removed);
    assert_eq!((items(&t, "diamond"), items(&t, "stone"), items(&t, "oak_chest_boat")), (3, 64, 0));
    ticks(&mut t, 1);
    assert_eq!(t.players[&a].vehicle, None);
}

#[test]
fn mobs_are_pulled_aboard_and_players_sit_in_front() {
    let mut t = sim("boat-board");
    let (a, _rx) = join(&mut t, [0.5, GROUND, 2.5]);
    let b = t.summon("oak_boat", [2.5, GROUND, 2.5]).unwrap();
    let pig = t.summon("pig", [3.4, GROUND, 2.5]).unwrap();
    t.mobs.list.get_mut(&pig).unwrap().no_ai = true;
    ticks(&mut t, 2);
    assert_eq!(t.passengers_of(b), vec![pig]);
    // Alone in the boat it sits a little ahead of the middle, down in the hull.
    let p = pos(&t, pig);
    assert!(p[1] > GROUND && p[1] < GROUND + 0.6, "{p:?}");
    // A player goes in front of it; the boat is then theirs to drive.
    t.interact_mob(a, b, 0);
    assert_eq!(t.passengers_of(b), vec![a, pig]);
    assert_eq!(t.mobs.list[&b].controller, Some(a));
    // The seat is a third of the boat's height up (less the player's 0.6).
    let pp = t.players[&a].snap.pos;
    assert!((pp.y - (GROUND + 0.5625 / 3.0 - 0.6)).abs() < 1e-6, "{}", pp.y);
    // Two seats: a second pig stays out, and so does a second player.
    let pig2 = t.summon("pig", [2.5, GROUND, 3.4]).unwrap();
    t.mobs.list.get_mut(&pig2).unwrap().no_ai = true;
    ticks(&mut t, 2);
    assert_eq!(t.vehicle_of(pig2), None);
    let (c, _rc) = join(&mut t, [0.5, GROUND, 3.5]);
    t.interact_mob(c, b, 0);
    assert_eq!(t.players[&c].vehicle, None);
    // Sneaking gets out, past the side the rider looks at, and straight back in works.
    t.players.get_mut(&a).unwrap().env.sneaking = true;
    ticks(&mut t, 1);
    assert_eq!(t.passengers_of(b), vec![pig]);
    let pp = t.players[&a].snap.pos;
    let side = (1.375 * std::f32::consts::SQRT_2 as f64 + 0.6 + 1e-5) / 2.0;
    assert!(near([pp.x, pp.y, pp.z], [2.5, GROUND, 2.5 + side], 1e-4), "{pp:?}");
    t.players.get_mut(&a).unwrap().env.sneaking = false;
    t.interact_mob(a, b, 0);
    assert_eq!(t.passengers_of(b), vec![a, pig]);
    // Players and water creatures are never pulled in.
    let empty = t.summon("oak_boat", [12.5, GROUND, 2.5]).unwrap();
    let cod = t.summon("cod", [13.2, GROUND, 2.5]).unwrap();
    t.mobs.list.get_mut(&cod).unwrap().no_ai = true;
    let (d, _rd) = join(&mut t, [12.5, GROUND, 3.2]);
    ticks(&mut t, 2);
    assert!(t.passengers_of(empty).is_empty());
    assert_eq!(t.players[&d].vehicle, None);
}

#[test]
fn the_rider_drives_and_bad_moves_are_sent_back() {
    let mut t = sim("boat-drive");
    let b = t.summon("oak_boat", [2.5, GROUND, 2.5]).unwrap();
    let (a, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    t.interact_mob(a, b, 0);
    // Not before its next turn is over.
    t.move_vehicle(a, [2.7, GROUND, 2.5], 30.0, 0.0, Some(true));
    assert_eq!(pos(&t, b), [2.5, GROUND, 2.5]);
    t.count_floating(a);
    events(&mut rx);
    for i in 1..=10 {
        t.move_vehicle(a, [2.5 + 0.2 * i as f64, GROUND, 2.5], 30.0, 0.0, Some(true));
        assert!(near(pos(&t, b), [2.5 + 0.2 * i as f64, GROUND, 2.5], 1e-9), "at once: {:?}", pos(&t, b));
        ticks(&mut t, 1);
        t.count_floating(a);
    }
    assert!(near(pos(&t, b), [4.5, GROUND, 2.5], 1e-9), "{:?}", pos(&t, b));
    assert_eq!(t.mobs.list[&b].yaw, 30.0);
    assert!(!events(&mut rx).iter().any(|e| matches!(&**e, Event::VehicleMove { .. })));
    // The rider goes along.
    let pp = t.players[&a].snap.pos;
    assert!((pp.x - 4.5).abs() < 0.3 && (pp.z - 2.5).abs() < 0.3, "{pp:?}");
    // Into a wall, or across the map in one step: the boat stays and the client is told where.
    for y in -60..=-59 {
        for z in 1..=3 {
            t.set_block(6, y, z, st("stone", &[]), false);
        }
    }
    for to in [[6.2, GROUND, 2.5], [44.5, GROUND, 2.5]] {
        t.move_vehicle(a, to, 30.0, 0.0, Some(true));
        ticks(&mut t, 1);
        assert!(near(pos(&t, b), [4.5, GROUND, 2.5], 1e-9), "{:?}", pos(&t, b));
        let back: Vec<_> = events(&mut rx).into_iter().filter(|e| matches!(&**e, Event::VehicleMove { id, pos, .. } if *id == b && near(*pos, [4.5, GROUND, 2.5], 1e-9))).collect();
        assert_eq!(back.len(), 1);
    }
    // Paddles show to everyone.
    t.paddle_boat(a, true, false);
    assert!(flag(&t, b, 11) && !flag(&t, b, 12));
    // Someone who is not driving moves nothing.
    let (c, _rc) = join(&mut t, [0.5, GROUND, 3.5]);
    t.move_vehicle(c, [3.0, GROUND, 2.5], 0.0, 0.0, Some(true));
    t.paddle_boat(c, true, true);
    ticks(&mut t, 1);
    assert!(near(pos(&t, b), [4.5, GROUND, 2.5], 1e-9));
    assert!(!flag(&t, b, 12));
}

#[test]
fn a_plugin_throws_a_boat_whoever_moves_it() {
    let mut t = sim("boat-thrown");
    let (a, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    let b = t.summon("oak_boat", [2.5, GROUND, 2.5]).unwrap();
    ticks(&mut t, 2);
    t.throw_entity(b, [0.0, 0.4, 0.0]);
    ticks(&mut t, 1);
    assert!(pos(&t, b)[1] > GROUND + 0.3, "nobody steers it: {:?}", pos(&t, b));
    t.interact_mob(a, b, 0);
    let mut thrown = |own: bool| {
        t.players.get_mut(&a).unwrap().server_steers = !own;
        t.mobs.list.get_mut(&b).unwrap().vel = [0.0; 3];
        events(&mut rx);
        t.throw_entity(b, [0.0, 0.4, 0.1]);
        let told = events(&mut rx).iter().any(|e| matches!(**e, Event::MountVelocity { id, vel } if id == b && vel == [0.0, 0.4, 0.1]));
        (told, t.mobs.list[&b].vel[1] == 0.4)
    };
    assert_eq!(thrown(true), (true, false), "the rider's own client moves it");
    assert_eq!(thrown(false), (false, true), "the server moves it for the rider");
    // Added to what it has.
    t.players.get_mut(&a).unwrap().server_steers = false;
    events(&mut rx);
    t.add_entity_velocity(b, [0.0, 0.2, 0.0]);
    assert!(events(&mut rx).iter().any(|e| matches!(**e, Event::MountImpulse { id, push, .. } if id == b && push == [0.0, 0.2, 0.0])));
}

/// After a slow frame the client makes up to ten moves at once: 36 blocks on blue ice.
#[test]
fn moves_made_up_after_a_slow_frame_are_believed() {
    let mut t = sim("boat-made-up");
    let b = t.summon("oak_boat", [2.5, GROUND, 2.5]).unwrap();
    let (a, _rx) = join(&mut t, [0.5, GROUND, 2.5]);
    t.interact_mob(a, b, 0);
    t.count_floating(a);
    for i in 1..=10 {
        let to = [2.5 + 3.6 * i as f64, GROUND, 2.5];
        t.move_vehicle(a, to, 30.0, 0.0, Some(true));
        assert!(near(pos(&t, b), to, 1e-9), "move {i}: {:?}", pos(&t, b));
    }
}

#[test]
fn steering_keys_row_the_boat() {
    // A client that leaves the boat to the server (Bedrock without vehicle prediction) sends
    // its keys, and the server runs the client's side of `controlBoat`.
    let mut t = sim("boat-keys");
    pool(&mut t, -8..=8, -8..=8);
    let b = t.summon("oak_boat", [0.5, -60.47, 0.5]).unwrap();
    let (a, _rx) = join(&mut t, [0.5, GROUND, 2.5]);
    t.start_riding(a, b, true);
    ticks(&mut t, 20);
    let start = pos(&t, b);
    t.steer_boat(a, key::UP);
    ticks(&mut t, 40);
    // Yaw 0 faces south (+z).
    let p = pos(&t, b);
    assert!(p[2] - start[2] > 2.0 && (p[0] - start[0]).abs() < 1e-6, "{start:?} -> {p:?}");
    assert!(flag(&t, b, 11) && flag(&t, b, 12));
    // Left turns it anticlockwise from above (yaw falls) with only the right paddle.
    t.steer_boat(a, key::LEFT);
    ticks(&mut t, 10);
    assert!(t.mobs.list[&b].yaw < -5.0, "{}", t.mobs.list[&b].yaw);
    assert!(!flag(&t, b, 11) && flag(&t, b, 12));
    // No keys: it coasts to a stop and the paddles rest.
    t.steer_boat(a, 0);
    ticks(&mut t, 200);
    let v = t.mobs.list[&b].vel;
    assert!(v[0].abs() < 1e-3 && v[2].abs() < 1e-3, "{v:?}");
    assert!(!flag(&t, b, 11) && !flag(&t, b, 12));
    // Once the rider is out the boat is nobody's.
    t.stop_riding(a);
    ticks(&mut t, 2);
    assert!(boat::boat(&t.mobs.list[&b]).unwrap().steer.is_none());
}

#[test]
fn dispensers_launch_boats_onto_water() {
    let mut t = sim("boat-dispense");
    pool(&mut t, 1..=3, 0..=0);
    let stack = ItemStack::new(items::item_id("oak_boat").unwrap(), 1);
    // Water straight ahead: the boat goes a block up from the dispenser's middle.
    assert!(t.dispense_boat([0, -61, 0], update::EAST, &stack));
    let b = *t.mobs.list.keys().next_back().unwrap();
    assert!(near(pos(&t, b), [0.5 + 0.5625 + 1.375 / 2.0, -60.5 + 1.0, 0.5], 1e-9), "{:?}", pos(&t, b));
    assert_eq!(t.mobs.list[&b].yaw, 270.0);
    assert_eq!(t.mobs.list[&b].t.name, "oak_boat");
    // Air ahead with water under it: level with the dispenser's middle.
    assert!(t.dispense_boat([0, -60, 0], update::EAST, &stack));
    let b = *t.mobs.list.keys().next_back().unwrap();
    assert!(near(pos(&t, b), [0.5 + 0.5625 + 1.375 / 2.0, -59.5, 0.5], 1e-9), "{:?}", pos(&t, b));
    // No water: nothing (the item is thrown out like any other).
    let n = t.mobs.list.len();
    assert!(!t.dispense_boat([0, -60, 5], update::EAST, &stack));
    assert_eq!(t.mobs.list.len(), n);
    // The entity_data component can make it another boat.
    let raft = ItemStack::new(items::item_id("bamboo_chest_raft").unwrap(), 1);
    assert!(t.dispense_boat([0, -61, 0], update::EAST, &raft));
    let b = *t.mobs.list.keys().next_back().unwrap();
    assert_eq!(t.mobs.list[&b].t.name, "bamboo_chest_raft");
    assert!(vehicle::chest(&t.mobs.list[&b]).is_some());
}

/// `modifyPassengerFluidInteractionBox`: only what is above the sides of a boat gets wet,
/// everything once the boat is under water.
#[test]
fn who_sits_in_a_boat_stays_dry() {
    let mut t = sim("boat-dry");
    pool(&mut t, -4..=4, -4..=4);
    let b = t.summon("oak_boat", [0.5, -60.47, 0.5]).unwrap();
    let c = t.summon("oak_boat", [3.5, -60.47, 0.5]).unwrap();
    let pig = t.summon("pig", [3.5, GROUND, 0.5]).unwrap();
    let (a, _rx) = join(&mut t, [0.5, GROUND, 2.5]);
    t.start_riding(a, b, true);
    t.start_riding(pig, c, true);
    for _ in 0..20 {
        t.tick_mobs();
        t.player_environment(a);
    }
    let feet = t.players[&a].snap.pos.y;
    assert!(feet < -60.12, "the feet are below the surface: {feet}");
    assert!(!t.players[&a].env.in_water && t.mobs.list[&pig].water.height == 0.0);
    for y in -60..=-57 {
        t.set_block(0, y, 0, st("water", &[]), false);
        t.set_block(3, y, 0, st("water", &[]), false);
    }
    t.tick_mobs();
    t.player_environment(a);
    assert!(t.players[&a].env.in_water, "the head gets wet, and all of one in a sunken boat");
    assert!(t.mobs.list[&pig].water.height > 0.0);
}

#[test]
fn boats_and_carts_far_from_everybody_stay() {
    let mut t = sim("boat-far");
    let _watcher = join(&mut t, [8.5, GROUND, 8.5]);
    t.console_command("forceload add 200 8", false);
    let at = |i: usize| [196.5 + 3.0 * i as f64, GROUND, 8.5];
    let far = ["oak_boat", "minecart", "armor_stand", "zombie"];
    let ids: Vec<i32> = far.iter().enumerate().map(|(i, n)| t.summon(n, at(i)).unwrap()).collect();
    ticks(&mut t, 5);
    // `Entity.checkDespawn` does nothing: only a mob goes.
    let left: Vec<&str> = far.iter().zip(&ids).filter(|(_, id)| t.mobs.list.get(id).is_some_and(|m| !m.removed)).map(|(n, _)| *n).collect();
    assert_eq!(left, ["oak_boat", "minecart", "armor_stand"]);
}

#[test]
fn what_is_not_alive_does_not_step_down() {
    let mut t = sim("boat-off-boat");
    let _near = join(&mut t, [8.5, GROUND, 8.5]);
    let below = t.summon("oak_chest_boat", [0.5, GROUND, 0.5]).unwrap();
    let above = t.summon("oak_boat", [0.5, GROUND, 4.5]).unwrap();
    assert!(t.start_riding(above, below, true));
    ticks(&mut t, 2);
    let sat = t.mobs.list[&above].pos;
    assert!(sat[1] > GROUND && sat[1] < GROUND + 0.5, "{sat:?}");
    t.stop_riding(above);
    assert_eq!(t.mobs.list[&above].pos, sat, "a boat stays where it sat");
    ticks(&mut t, 5);
    // They were inside each other: it falls, and they shove each other away.
    assert_eq!(t.mobs.list[&above].pos[1], GROUND);
}

#[test]
fn what_has_no_updates_is_put_there_at_once() {
    let mut t = sim("cushion-put");
    let (_a, mut rx) = join(&mut t, [4.5, GROUND, 0.5]);
    let c = t.summon("cushion", [0.5, GROUND, 0.5]).unwrap();
    ticks(&mut t, 2);
    while rx.try_recv().is_ok() {}
    t.console_command("tp @e[type=cushion] ~ ~ ~1", false);
    let mut put = 0;
    while let Ok(e) = rx.try_recv() {
        if let Event::MobUpdates(l) = &*e {
            put += l.iter().filter(|u| matches!(u, crate::game::mob::track::MobUpdate::Move { id, path, .. } if *id == c && path.put.is_some())).count();
        }
    }
    assert_eq!(put, 1);
}
