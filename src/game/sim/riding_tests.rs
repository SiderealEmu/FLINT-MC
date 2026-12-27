//! Riding (riding.rs, mob/ride.rs).

use super::brain_tests::nbt;
use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::mob::{Mob, ride};

pub(super) fn mob_at(s: &mut Sim, name: &str, at: [f64; 3]) -> i32 {
    let id = s.summon(name, at).unwrap();
    let m = s.mobs.list.get_mut(&id).unwrap();
    (m.yaw, m.body_yaw, m.head_yaw) = (0.0, 0.0, 0.0);
    id
}

fn mpos(s: &Sim, id: i32) -> [f64; 3] {
    s.mobs.list[&id].pos
}

fn ppos(s: &Sim, id: i32) -> [f64; 3] {
    let p = s.players[&id].snap.pos;
    [p.x, p.y, p.z]
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
}

#[test]
fn mobs_ride_mobs_on_their_seats() {
    let mut t = sim("riding-mobs");
    let cow = mob_at(&mut t, "cow", [0.5, -60.0, 0.5]);
    let pig = mob_at(&mut t, "pig", [3.5, -60.0, 0.5]);
    assert!(t.start_riding(pig, cow, false));
    assert_eq!(t.vehicle_of(pig), Some(cow));
    assert_eq!(t.passengers_of(cow), vec![pig]);
    // It stays where it is until its first turn on the cow.
    assert_eq!(mpos(&t, pig), [3.5, -60.0, 0.5]);
    t.reseat_riders_of(cow);
    // positionRider: the cow's seat less the pig's attachment point.
    let (ct, pt) = (t.mobs.list[&cow].t, t.mobs.list[&pig].t);
    let y = -60.0 + ct.passenger[0][1] as f64 - pt.vehicle[1] as f64;
    assert!(near(mpos(&t, pig), [0.5, y, 0.5]), "{:?} vs {y}", mpos(&t, pig));
    // (A seat vanilla writes as a point has all of its digits.)
    let wolf = mob_at(&mut t, "wolf", [9.5, -60.0, 0.5]);
    assert_eq!(mob::ride::seat_at(&t.mobs.list[&wolf], 0), [0.0, 0.81875, -0.0625]);
    // Seat offsets for Bedrock are in the cow's frame.
    let seats = t.seat_offsets(cow);
    assert!((seats[0][1] as f64 - (y + 60.0)).abs() < 1e-4);
    // No loops, no riding the same vehicle twice, the cow has room for one.
    assert!(!t.start_riding(cow, pig, true));
    assert!(!t.start_riding(pig, cow, true));
    let sheep = mob_at(&mut t, "sheep", [6.5, -60.0, 0.5]);
    assert!(!t.start_riding(sheep, cow, false));
    // Forced, a second passenger gets on.
    assert!(t.start_riding(sheep, cow, true));
    assert_eq!(t.passengers_of(cow), vec![pig, sheep]);
    // The first passenger is a mob with AI, so it steers.
    assert_eq!(t.mobs.list[&cow].controller, Some(pig));
    // Getting off: a boarding cooldown, and the pig is no longer up there.
    t.stop_riding(pig);
    assert_eq!(t.vehicle_of(pig), None);
    assert_eq!(t.passengers_of(cow), vec![sheep]);
    assert_eq!(t.mobs.list[&pig].boarding_cooldown, 60);
    assert!(!t.start_riding(pig, cow, false));
    assert!(mpos(&t, pig)[1] < y);
}

#[test]
fn turning_the_vehicle_turns_the_seat() {
    let mut t = sim("riding-turn");
    let chicken = mob_at(&mut t, "chicken", [0.5, -60.0, 0.5]);
    let pig = mob_at(&mut t, "pig", [3.5, -60.0, 0.5]);
    assert!(t.start_riding(pig, chicken, true));
    t.reseat_riders_of(chicken);
    // The chicken's seat is 0.1 behind its middle: facing south (yaw 0) that is north.
    let seat = t.mobs.list[&chicken].t.passenger[0];
    assert!(seat[2] < 0.0);
    let p = mpos(&t, pig);
    assert!((p[2] - (0.5 + seat[2] as f64)).abs() < 1e-4, "{p:?}");
    // Facing west (yaw 90) the seat is east of the middle.
    t.mobs.list.get_mut(&chicken).unwrap().yaw = 90.0;
    let at = ride::riding_position(&t.mobs.list[&chicken], 0, [0.0; 3]);
    assert!((at[0] - (0.5 - seat[2] as f64)).abs() < 1e-4, "{at:?}");
}

/// Villagers and wandering traders sit on the floor of a minecart, everybody else on its seat.
#[test]
fn villagers_sit_low_in_minecarts() {
    let mut t = sim("riding-low");
    for (i, (name, y)) in [("villager", 0.0), ("wandering_trader", 0.0), ("cow", 0.1875), ("zombie_villager", 0.1875)].into_iter().enumerate() {
        let at = [i as f64 * 4.0 + 0.5, -60.0, 0.5];
        let cart = mob_at(&mut t, "minecart", at);
        // (Grown: one summoned without data may be a baby.)
        let mob = t.summon_nbt(name, at, &nbt("{NoAI:1b}")).unwrap();
        assert!(t.start_riding(mob, cart, true));
        t.reseat_riders_of(cart);
        let want = y - t.mobs.list[&mob].t.vehicle[1] as f64;
        assert!((mpos(&t, mob)[1] + 60.0 - want).abs() < 1e-6, "{name}: {:?}, not {want}", mpos(&t, mob));
    }
}

/// The young have seats of their own, and small fish low ones.
#[test]
fn seats_of_the_young() {
    let mut t = sim("riding-young");
    let seats = [
        ("cow", [0.0, 0.75, 0.0]),
        ("cat", [0.0, 0.3125, 0.0]),
        ("turtle", [0.0, 0.12, -0.075]),
        ("nautilus", [0.0, 0.5, 0.0]),
        ("happy_ghast", [0.0, 0.95, 0.40375]),
        ("armadillo", [0.0, 0.39, 0.0]),
        ("rabbit", [0.0, 0.4, 0.0]),
        ("villager", [0.0, 0.98, 0.0]),
        ("zombie", [0.0, 0.98, 0.0]),
        ("horse", [0.0, 1.0325, 0.0]),
        ("llama", [0.0, 0.81, -0.15]),
        ("squid", [0.0, 0.5, 0.0]),
        ("sulfur_cube", [0.0, 0.4821875, 0.0]),
    ];
    for (name, want) in seats {
        let id = t.summon_nbt(name, [0.5, -60.0, 0.5], &nbt("{IsBaby:1b,Age:-24000,Size:0}")).unwrap();
        let m = &t.mobs.list[&id];
        let turned = ride::rotate(want, m.yaw);
        assert!(near(m.b.seat(m, 0), turned), "{name}: {:?}, not {turned:?}", m.b.seat(m, 0));
    }
    let puffer = mob_at(&mut t, "pufferfish", [0.5, -60.0, 0.5]);
    let m = &t.mobs.list[&puffer];
    assert!(near(m.b.seat(m, 0), [0.0, 0.35, 0.0]), "{:?}", m.b.seat(m, 0));
    // And they sit lower themselves.
    let zombie = t.summon_nbt("husk", [0.5, -60.0, 0.5], &nbt("{IsBaby:1b}")).unwrap();
    let m = &t.mobs.list[&zombie];
    assert!(near(m.b.vehicle_point(m, 1.0), [0.0, 0.1875, 0.0]));
}

/// `/ride` puts anything on a chest cart, which picks up nothing by itself.
#[test]
fn chest_carts_carry_who_is_put_on_them() {
    let mut t = sim("riding-chest-cart");
    let (cart, cow) = (mob_at(&mut t, "chest_minecart", [0.5, -60.0, 0.5]), mob_at(&mut t, "cow", [3.5, -60.0, 0.5]));
    assert!(t.start_riding(cow, cart, true));
    t.reseat_riders_of(cart);
    assert!(near(mpos(&t, cow), [0.5, -59.8125, 0.5]), "{:?}", mpos(&t, cow));
}

/// A mob between two boats gets into the first of them and stays there.
#[test]
fn the_first_boat_has_the_mob() {
    let mut t = sim("riding-two-boats");
    super::brain_tests::calm(&mut t);
    let (_p, _rx) = join(&mut t, [8.5, -60.0, 0.5]);
    let boats = ["oak_boat", "oak_boat"].map(|b| mob_at(&mut t, b, [0.5, -60.0, 0.5]));
    let cow = t.summon_nbt("cow", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    super::shulker_tests::run(&mut t, 3);
    assert_eq!(t.mobs.list[&cow].vehicle, Some(boats[0]));
}

/// A cart that rides a wolf is not turned by it, although the wolf stands in its box.
#[test]
fn a_cart_on_a_wolf_keeps_its_heading() {
    let mut t = sim("riding-cart-wolf");
    super::brain_tests::calm(&mut t);
    let (_p, _rx) = join(&mut t, [8.5, -60.0, 0.5]);
    let wolf = t.summon_nbt("wolf", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,Rotation:[40f,0f]}")).unwrap();
    let cart = t.summon_nbt("chest_minecart", [0.5, -60.0, 0.5], &nbt("{Rotation:[40f,0f]}")).unwrap();
    assert!(t.start_riding(cart, wolf, true));
    super::shulker_tests::run(&mut t, 5);
    assert_eq!(t.mobs.list[&cart].yaw, 40.0);
}

/// `AbstractHorse.addPassenger`: a rider looks where the horse's head did before this tick.
#[test]
fn riders_look_where_the_horse_looks() {
    let mut t = sim("riding-looks");
    let (horse, cow) = (mob_at(&mut t, "horse", [0.5, -60.0, 0.5]), mob_at(&mut t, "cow", [0.5, -60.0, 0.5]));
    {
        let h = t.mobs.list.get_mut(&horse).unwrap();
        (h.yaw, h.head_yaw, h.pitch, h.old_look) = (10.0, 36.0, 5.0, [35.0, 5.0]);
    }
    assert!(t.start_riding(cow, horse, true));
    assert_eq!((t.mobs.list[&cow].yaw, t.mobs.list[&cow].pitch), (35.0, 5.0));
}

#[test]
fn players_ride_and_step_off_beside() {
    let mut t = sim("riding-players");
    let cow = mob_at(&mut t, "cow", [0.5, -60.0, 0.5]);
    let (a, _ra) = join(&mut t, [4.5, -60.0, 0.5]);
    assert!(t.start_riding(a, cow, false));
    assert_eq!(t.players[&a].vehicle, Some(cow));
    let ct = t.mobs.list[&cow].t;
    let y = -60.0 + ct.passenger[0][1] as f64 - ride::PLAYER_VEHICLE[1];
    assert!(near(ppos(&t, a), [0.5, y, 0.5]), "{:?}", ppos(&t, a));
    // A player goes first, so the cow is not steered by a mob.
    assert_eq!(t.mobs.list[&cow].controller, None);
    // Moves from the client only turn the player while riding.
    let mut to = t.players[&a].snap.pos;
    (to.x, to.yaw) = (9.0, 45.0);
    t.moved(a, to);
    assert_eq!(t.players[&a].snap.pos.x, 0.5);
    assert_eq!(t.players[&a].snap.pos.yaw, 45.0);
    // Sneaking gets the player off, next to the cow on the ground (Animal dismount search).
    t.players.get_mut(&a).unwrap().env.sneaking = true;
    t.tick_mobs();
    assert_eq!(t.players[&a].vehicle, None);
    assert!(t.passengers_of(cow).is_empty());
    let p = ppos(&t, a);
    assert_eq!(p[1], -60.0, "{p:?}");
    let d = ((p[0] - 0.5).powi(2) + (p[2] - 0.5).powi(2)).sqrt();
    assert!((0.9..1.5).contains(&d), "{p:?}");
    // Player.removeVehicle: a player can get straight back on (no boarding cooldown).
    assert_eq!(t.players[&a].boarding_cooldown, 0);
    // Sneaking players can't get on.
    assert!(!t.start_riding(a, cow, false));
}

#[test]
fn passengers_are_saved_with_their_vehicle() {
    let mut t = sim("riding-save");
    let cow = mob_at(&mut t, "cow", [0.5, -60.0, 0.5]);
    let pig = mob_at(&mut t, "pig", [3.5, -60.0, 0.5]);
    assert!(t.start_riding(pig, cow, true));
    let (cow_uuid, pig_uuid) = (t.mobs.list[&cow].uuid, t.mobs.list[&pig].uuid);
    let saved = t.save_with_passengers(cow).unwrap();
    let list = saved.list("Passengers").unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].as_compound().unwrap().str("id"), Some("minecraft:pig"));
    // The passenger itself is not written on its own.
    assert!(!t.saves_as_root(pig));
    t.remove_with_passengers(cow);
    assert!(t.mobs.list[&pig].removed);
    t.track_mobs();
    let back = t.load_with_passengers(&saved).unwrap();
    assert_eq!(t.mobs.list[&back].uuid, cow_uuid);
    let rider = t.passengers_of(back);
    assert_eq!(rider.len(), 1);
    assert_eq!(t.mobs.list[&rider[0]].uuid, pig_uuid);
    assert_eq!(t.vehicle_of(rider[0]), Some(back));
}

#[test]
fn summon_with_passengers() {
    let mut t = sim("riding-summon");
    let c = crate::command::snbt::parse_str(r#"{Passengers:[{id:"minecraft:pig",Passengers:[{id:"minecraft:chicken"}]}]}"#).ok().unwrap();
    let c = c.as_compound().unwrap().clone();
    let cow = t.summon_nbt("cow", [0.5, -60.0, 0.5], &c).unwrap();
    let pig = t.passengers_of(cow)[0];
    let chicken = t.passengers_of(pig)[0];
    assert_eq!(t.mobs.list[&pig].t.name, "pig");
    assert_eq!(t.mobs.list[&chicken].t.name, "chicken");
    assert_eq!(t.root_vehicle(chicken), cow);
    assert_eq!(t.indirect_passengers(cow), vec![pig, chicken]);
    // They all start at the same place and are on their seats a tick later.
    assert_eq!(mpos(&t, chicken), mpos(&t, cow));
    join(&mut t, [8.5, -60.0, 0.5]);
    t.tick_mobs();
    assert!(mpos(&t, chicken)[1] > mpos(&t, pig)[1] && mpos(&t, pig)[1] > mpos(&t, cow)[1]);
}

/// The parts of a model grow older with what carries them and are on their seats, whether it stands
/// or was moved; so are those behind one that carries somebody itself.
#[test]
fn the_parts_of_a_model_go_with_it() {
    let mut t = sim("riding-model");
    join(&mut t, [8.5, -60.0, 0.5]);
    let part = r#"{id:"minecraft:item_display"},{id:"minecraft:text_display"},{id:"minecraft:interaction"}"#;
    let all = format!(r#"{{NoAI:1b,Passengers:[{part},{{id:"minecraft:block_display",Passengers:[{{id:"minecraft:marker"}},{{id:"minecraft:pig"}}]}},{part}]}}"#);
    for base in ["block_display", "cow"] {
        let base = t.summon_nbt(base, [0.5, -60.0, 0.5], &nbt(&all)).unwrap();
        let parts = t.indirect_passengers(base);
        assert_eq!(parts.len(), 9);
        for at in [[0.5, -60.0, 0.5], [3.5, -60.0, 2.5]] {
            t.mobs.list.get_mut(&base).unwrap().pos = at;
            for _ in 0..3 {
                t.tick_mobs();
            }
            let age = t.mobs.list[&base].age;
            for p in &parts {
                let m = &t.mobs.list[p];
                let v = &t.mobs.list[&m.vehicle.unwrap()];
                let seat = v.passengers.iter().position(|q| q == p).unwrap();
                let place = ride::riding_position_of(v, seat, m.b.vehicle_point(m, v.width()), m.ty);
                assert!(near(m.pos, place) && m.tracker.base == m.pos && m.age == age, "{}: {:?} for {place:?}, {} ticks for {age}", m.t.name, m.pos, m.age);
                assert!(near([place[0], at[1], place[2]], at));
                assert!(t.mobs.list.near(&m.bb().inflate(0.1, 0.1, 0.1)).iter().any(|n| n.id == *p), "{} is not found where it is", m.t.name);
            }
        }
        t.remove_with_passengers(base);
    }
}

/// Bedrock clients hear where the displays are that ride something, when that changed.
#[test]
fn displays_that_ride_tell_bedrock_of_their_place() {
    use crate::game::mob::track::MobUpdate;
    let mut t = sim("riding-told");
    join(&mut t, [8.5, -60.0, 0.5]);
    let all = nbt(r#"{Passengers:[{id:"minecraft:block_display"},{id:"minecraft:text_display"},{id:"minecraft:item_display"}]}"#);
    let base = t.summon_nbt("item_display", [0.5, -60.0, 0.5], &all).unwrap();
    let parts = t.indirect_passengers(base);
    let told = |t: &mut Sim| {
        t.tick_mobs();
        let mut out = Vec::new();
        for id in std::iter::once(base).chain(parts.clone()) {
            crate::game::mob::far::tick(t.mobs.list.get_mut(&id).unwrap(), &mut out, 0);
        }
        out.iter()
            .map(|u| match u {
                MobUpdate::Flight { id, pos, .. } => (*id, *pos),
                u => panic!("{u:?}"),
            })
            .collect::<Vec<_>>()
    };
    let both = |at: [f64; 3]| vec![(parts[0], at), (parts[2], at)];
    assert_eq!(told(&mut t), both([0.5, -60.0, 0.5]));
    assert_eq!(told(&mut t), []);
    t.mobs.list.get_mut(&base).unwrap().pos = [3.5, -60.0, 0.5];
    assert_eq!(told(&mut t), both([3.5, -60.0, 0.5]));
    // One that got off goes where everybody is told, and is told anew when it gets on again.
    t.stop_riding(parts[2]);
    assert_eq!(told(&mut t), []);
    assert!(t.start_riding(parts[2], base, true));
    assert_eq!(told(&mut t), [(parts[2], [3.5, -60.0, 0.5])]);
}

/// Nothing rides a marker: what is saved on one does not come into the world.
#[test]
fn a_marker_comes_without_its_passengers() {
    let mut t = sim("riding-marker");
    let c = crate::command::snbt::parse_str(r#"{Passengers:[{id:"minecraft:marker"},{id:"minecraft:pig",Passengers:[{id:"minecraft:chicken"}]}]}"#).ok().unwrap();
    let marker = t.summon_nbt("marker", [0.5, -60.0, 0.5], c.as_compound().unwrap()).unwrap();
    let there: Vec<i32> = t.mobs.list.iter().filter(|(_, m)| !m.removed).map(|(id, _)| *id).collect();
    assert_eq!(there, [marker]);
}

/// Turning into a spectator gets a player off; one that is put on something stays there.
#[test]
fn a_spectator_rides_what_a_command_puts_it_on() {
    let mut t = sim("riding-spectator");
    let cow = mob_at(&mut t, "cow", [0.5, -60.0, 0.5]);
    let (a, _ra) = join(&mut t, [4.5, -60.0, 0.5]);
    assert!(t.start_riding(a, cow, true));
    t.set_gamemode(a, 3);
    assert_eq!(t.players[&a].vehicle, None);
    assert!(t.start_riding(a, cow, true));
    for _ in 0..3 {
        t.tick_mobs();
    }
    assert_eq!(t.players[&a].vehicle, Some(cow));
}

#[test]
fn a_player_takes_their_mount_when_leaving() {
    let mut t = sim("riding-leave");
    let cow = mob_at(&mut t, "cow", [0.5, -60.0, 0.5]);
    let pig = mob_at(&mut t, "pig", [3.5, -60.0, 0.5]);
    let (a, _ra) = join(&mut t, [4.5, -60.0, 0.5]);
    assert!(t.start_riding(pig, cow, true));
    assert!(t.start_riding(a, cow, true));
    let cow_uuid = t.mobs.list[&cow].uuid;
    // `/data get entity` shows it all along.
    let said = t.console_command("data get entity @p RootVehicle.Entity.Passengers[0].id", false);
    assert!(said.iter().any(|l| l.contains("minecraft:pig")), "{said:?}");
    t.leave_vehicle_on_quit(a);
    let rv = t.players[&a].root_vehicle.clone().unwrap();
    assert_eq!(rv.get("Attach").and_then(crate::game::mob::save::uuid_of), Some(cow_uuid));
    let entity = rv.compound("Entity").unwrap();
    assert_eq!(entity.list("Passengers").unwrap().len(), 1); // the pig, not the player
    assert!(t.mobs.list[&cow].removed && t.mobs.list[&pig].removed);
    assert_eq!(t.players[&a].vehicle, None);
    // Saved with the player and back on the next join.
    let nbt = t.players[&a].to_nbt();
    assert!(nbt.compound("RootVehicle").is_some());
    t.track_mobs();
    let (b, _rb) = join(&mut t, [20.5, -60.0, 0.5]);
    let rv = {
        let p = t.players.get_mut(&b).unwrap();
        p.load_nbt(nbt);
        p.root_vehicle.take().unwrap()
    };
    t.restore_root_vehicle(b, &rv);
    let v = t.players[&b].vehicle.unwrap();
    assert_eq!(t.mobs.list[&v].uuid, cow_uuid);
    // The player got on first, ahead of the pig.
    assert_eq!(t.passengers_of(v)[0], b);
    assert_eq!(t.passengers_of(v).len(), 2);
}

#[test]
fn dead_passengers_and_vehicles() {
    let mut t = sim("riding-dead");
    let (_a, _ra) = join(&mut t, [8.5, -60.0, 0.5]);
    let cow = mob_at(&mut t, "cow", [0.5, -60.0, 0.5]);
    let pig = mob_at(&mut t, "pig", [3.5, -60.0, 0.5]);
    assert!(t.start_riding(pig, cow, true));
    // The cow goes: the pig gets off.
    t.mobs.list.get_mut(&cow).unwrap().removed = true;
    t.tick_mobs();
    assert_eq!(t.vehicle_of(pig), None);
    // A passenger that went away leaves no stale seat.
    let cow2 = mob_at(&mut t, "cow", [0.5, -60.0, 4.5]);
    assert!(t.start_riding(pig, cow2, true));
    t.mobs.list.get_mut(&pig).unwrap().removed = true;
    t.tick_mobs();
    t.tick_mobs();
    assert!(t.passengers_of(cow2).is_empty());
}

#[test]
fn summoning_entities_that_are_not_mobs() {
    // Vanilla runs finalizeSpawn only for mobs: a marker has no mob flags to set.
    let mut t = sim("summon-marker");
    for name in ["marker", "armor_stand", "item_display", "interaction"] {
        if crate::game::mob::types::by_name(name).is_some_and(|ty| crate::game::mob::types::get(ty).has(crate::game::mob::MobType::SUMMON)) {
            assert!(t.summon(name, [0.5, -60.0, 0.5]).is_some(), "{name}");
        }
    }
}

#[test]
fn a_jockey_steers_its_mount() {
    // A baby zombie on a chicken goes for a survival player: its attack goal plans with the
    // chicken's navigation, so the chicken walks it over (vanilla Mob.getNavigation).
    let mut t = sim("riding-jockey");
    let (a, _ra) = join(&mut t, [10.5, -60.0, 0.5]);
    let c = crate::command::snbt::parse_str(r#"{Passengers:[{id:"minecraft:zombie",IsBaby:1b,equipment:{head:{id:"minecraft:leather_helmet",count:1}}}]}"#)
        .ok()
        .unwrap();
    let chicken = t.summon_nbt("chicken", [0.5, -60.0, 0.5], c.as_compound().unwrap()).unwrap();
    let zombie = t.passengers_of(chicken)[0];
    assert_eq!(t.mobs.list[&chicken].controller, Some(zombie));
    let start = mpos(&t, chicken);
    let mut closest = f64::MAX;
    for _ in 0..200 {
        let g = t.world.game_time() + 1; // goals look at game time
        t.world.set_game_time(g);
        t.tick_mobs();
        let p = mpos(&t, chicken);
        closest = closest.min(((p[0] - 10.5).powi(2) + (p[2] - 0.5).powi(2)).sqrt());
    }
    assert!(closest < 3.0, "the chicken carried the zombie to the player: from {start:?}, closest {closest}");
    // The rider stays on its seat and keeps the target.
    assert_eq!(t.vehicle_of(zombie), Some(chicken));
    assert_eq!(t.mobs.list[&zombie].target, Some(a));
    // Its reach covers the chicken's box too: the player got hit.
    assert!(t.players[&a].health < 20.0, "health {}", t.players[&a].health);
}

/// Rolls a baby zombie's `finalizeSpawn` at `at` until it picks a mount that passes `want`
/// (at most `tries` times), returning the zombie still waiting to join.
fn roll_jockey(t: &Sim, at: [f64; 3], tries: usize, want: impl Fn(&mob::Jockey) -> bool) -> Option<Mob> {
    use crate::game::mob::spawn::Group;
    use crate::game::mob::view::Region;
    let (env, scene, world) = (t.mob_env(), t.mob_scene(), t.world.clone());
    let region = Region::new(&world);
    let mut out = Vec::new();
    let mut cx = env.cx(&region, &scene, &mut out);
    for _ in 0..tries {
        let mut m = Mob::new(mob::types_gen::id::ZOMBIE, 0, at, mob::SpawnReason::Natural);
        let b = m.b;
        b.finalize_spawn(&mut m, &mut cx, &mut Group { started: true, baby: true, flag: true, ..Group::default() });
        if m.jockey.as_ref().is_some_and(&want) {
            return Some(m);
        }
    }
    None
}

#[test]
fn baby_zombies_spawn_as_chicken_jockeys() {
    use crate::game::mob::{Jockey, SpawnReason, kinds::animal::chicken_jockey, types_gen::id as ty};
    let mut t = sim("riding-jockey-spawn");
    // Nothing nearby: about 5% of babies bring a chicken of their own.
    let m = roll_jockey(&t, [0.5, -60.0, 0.5], 2000, |j| matches!(j, Jockey::RideNew(_))).expect("a baby brought a chicken");
    let zombie = t.add_mob(m);
    let chicken = t.vehicle_of(zombie).expect("riding its chicken");
    let c = &t.mobs.list[&chicken];
    assert_eq!((c.ty, c.spawn_reason), (ty::CHICKEN, SpawnReason::Jockey));
    assert!(chicken_jockey(c) && chicken < zombie, "a jockey chicken, added first");
    assert_eq!(t.mobs.list[&chicken].controller, Some(zombie));
    // A free chicken within 5 blocks: 5% of babies take it.
    let free = mob_at(&mut t, "chicken", [20.5, -60.0, 0.5]);
    let m = roll_jockey(&t, [24.0, -60.0, 0.5], 2000, |j| matches!(j, Jockey::Ride(_))).expect("a baby took a chicken");
    assert!(matches!(m.jockey, Some(Jockey::Ride(c)) if c == free));
    let zombie = t.add_mob(m);
    assert_eq!(t.vehicle_of(zombie), Some(free));
    assert!(chicken_jockey(&t.mobs.list[&free]));
    // Ridden chickens and chickens out of reach are not picked.
    mob_at(&mut t, "chicken", [40.5, -60.0, 0.5]);
    assert!(roll_jockey(&t, [20.5, -60.0, 0.5], 1000, |j| matches!(j, Jockey::Ride(_))).is_none());
    assert!(roll_jockey(&t, [46.5, -60.0, 0.5], 1000, |j| matches!(j, Jockey::Ride(_))).is_none());
}

#[test]
fn markers_carry_nobody_but_can_ride() {
    let mut t = sim("riding-marker-seat");
    let marker = t.summon("marker", [0.5, -60.0, 0.5]).unwrap();
    let cow = t.summon("cow", [2.5, -60.0, 0.5]).unwrap();
    assert!(!t.start_riding(cow, marker, true), "Marker.couldAcceptPassenger is false");
    assert!(t.start_riding(marker, cow, true), "a marker can ride a cow");
    assert_eq!(t.vehicle_of(marker), Some(cow));
}


/// `LivingEntity.dismountVehicle` when the vehicle is gone: nobody ends up below its feet,
/// where a boat's seat puts a player, or in a block.
#[test]
fn riders_of_a_broken_boat_stand_on_the_ground() {
    let mut t = sim("riding-broken");
    let (id, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let boat = mob_at(&mut t, "oak_boat", [2.5, -60.0, 0.5]);
    assert!(t.start_riding(id, boat, true));
    t.tick_mobs();
    assert!(ppos(&t, id)[1] < -60.3, "{:?}", ppos(&t, id));
    t.mobs.list.get_mut(&boat).unwrap().removed = true;
    t.tick_mobs();
    assert_eq!((t.vehicle_of(id), ppos(&t, id)), (None, [2.5, -60.0, 0.5]));
    // A pig on an item in the corner of two walls: out of both.
    for p in [[11, -60, 0], [10, -60, 1]] {
        t.set_block_flags(p, registry().block("stone").unwrap().default, 2);
    }
    let pig = mob_at(&mut t, "pig", [10.5, -60.0, 0.5]);
    let item = t.spawn_entity([10.8, -60.0, 0.8], [0.0; 3], Body::Item { stack: super::redstone_tests::stack("stick", 1), pickup_delay: 32767 });
    assert!(t.start_riding(pig, item, true));
    t.reseat_riders_of(item);
    t.remove_light(item);
    let half = t.mobs.list[&pig].width() / 2.0;
    assert_eq!(t.vehicle_of(pig), None);
    assert!(near(mpos(&t, pig), [11.0 - half, -59.75, 1.0 - half]), "{:?}", mpos(&t, pig));
}

/// Water around a boat touches who sits in it only above the boat's sides
/// (`getFluidInteractionBox`).
#[test]
fn a_boat_keeps_its_riders_dry() {
    for (deep, wet) in [(1, false), (3, true)] {
        let mut t = sim(&format!("riding-dry-{deep}"));
        let (id, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            for y in 0..deep {
                t.set_block_flags([x, -61 + y, z], registry().block("water").unwrap().default, 2);
            }
        }
        let boat = mob_at(&mut t, "oak_boat", [0.5, -60.4, 0.5]);
        let pig = mob_at(&mut t, "pig", [0.5, -60.4, 0.5]);
        assert!(t.start_riding(id, boat, true) && t.start_riding(pig, boat, true));
        for _ in 0..3 {
            t.tick_mobs();
            t.player_environment(id);
        }
        assert_eq!((t.mobs.list[&pig].in_water(), t.players[&id].env.in_water), (wet, wet), "{deep} deep");
    }
}

/// A Java client puts itself nowhere while it rides: the word that it got off comes before the
/// teleport that sets it down, the word that it got on after the one to the seat. The effects
/// of its mount come along (`ServerPlayer.startRiding`, `removeVehicle`).
#[test]
fn a_java_rider_hears_of_the_ride_in_order() {
    let mut t = sim("riding-news");
    let (me, mut rx) = join(&mut t, [2.5, -60.0, 0.5]);
    let pig = mob_at(&mut t, "pig", [0.5, -60.0, 0.5]);
    t.console_command("effect give @e[type=pig] speed 100 1", false);
    let mut heard = || {
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::TeleportBy { .. } => out.push("put".to_string()),
                Event::Riders { vehicle, riders } if *vehicle == pig => out.push(format!("riders {riders:?}")),
                Event::MountEffect { mount, effect, now } if *mount == pig => out.push(format!("effect {effect} {now:?}")),
                _ => {}
            }
        }
        out
    };
    heard();
    assert!(t.start_riding(me, pig, false));
    assert_eq!(heard(), ["put", "effect 0 Some((1, 2000, 6))", &format!("riders [{me}]")]);
    // It runs down by itself; what changes is told.
    t.tick_mobs();
    assert_eq!(heard(), [""; 0]);
    t.console_command("effect give @e[type=pig] jump_boost infinite 0 true", false);
    t.tick_mobs();
    assert_eq!(heard(), ["effect 7 Some((0, -1, 0))"]);
    t.console_command("effect clear @e[type=pig] speed", false);
    t.tick_mobs();
    assert_eq!(heard(), ["effect 0 None"]);
    t.stop_riding(me);
    assert_eq!(heard(), ["effect 7 None", "riders []", "put"]);
}

/// Who sits down on what came in this very tick is told that it is new: their client hears of it
/// only at the end of the tick (`java/conn/new_mount.rs`). Nobody can sit on a marker.
#[test]
fn a_seat_that_only_just_came_is_told_as_new() {
    let mut t = sim("riding-new-seat");
    let (_me, mut rx) = join(&mut t, [2.5, -60.0, 0.5]);
    t.run_tick();
    let mut new = |t: &mut Sim| {
        while rx.try_recv().is_ok() {}
        t.console_command("ride @p mount @e[tag=seat,limit=1]", false);
        let (mut new, mut told) = (false, false);
        while let Ok(e) = rx.try_recv() {
            new |= matches!(&*e, Event::SitsOnNew(_));
            told |= matches!(&*e, Event::Riders { riders, .. } if !riders.is_empty());
        }
        t.console_command("ride @p dismount", false);
        (told, new)
    };
    for (kind, sits) in [("item_display", true), ("pig", true), ("marker", false)] {
        t.console_command(&format!("summon {kind} 2 -60 2 {{Tags:[\"seat\"]}}"), false);
        assert_eq!(new(&mut t), (sits, sits), "{kind}");
        t.run_tick();
        assert_eq!(new(&mut t), (sits, false), "{kind}");
        t.console_command("kill @e[tag=seat]", false);
        t.run_tick();
    }
}

/// Who is put on something while they sneak is off again in the same tick, and others see
/// them stand up beside it for that tick.
#[test]
fn a_sneaker_put_on_a_pig_is_off_at_once() {
    let mut t = sim("riding-sneaker");
    let (a, _rx) = join(&mut t, [3.5, -60.0, 0.5]);
    let (_b, mut seen) = join(&mut t, [6.5, -60.0, 0.5]);
    let pig = mob_at(&mut t, "pig", [0.5, -60.0, 0.5]);
    t.mobs.list.get_mut(&pig).unwrap().no_ai = true;
    t.players.get_mut(&a).unwrap().env.sneaking = true;
    (0..5).for_each(|_| t.run_tick());
    let crouches = crate::game::stance::pose::CROUCHING;
    assert_eq!(t.players[&a].stance.pose, crouches);
    while seen.try_recv().is_ok() {}
    assert!(t.start_riding(a, pig, true));
    t.run_tick();
    assert_eq!(t.players[&a].vehicle, None);
    let (mut poses, mut told) = (Vec::new(), Vec::new());
    while let Ok(e) = seen.try_recv() {
        match &*e {
            Event::Look { id, look } if *id == a => poses.push(look.stance.pose),
            Event::Moves { java, .. } => told.extend(java.iter().filter_map(|u| if let mob::track::MobUpdate::Move { id, to, .. } = u { (*id == a).then_some(to[0]) } else { None })),
            _ => {}
        }
    }
    assert_eq!(poses, [crate::game::stance::pose::STANDING]);
    assert!(told.len() == 1 && told[0] < 2.0, "{told:?}");
}

/// Who sits in a boat cannot look behind (`AbstractBoat.clampRotation`), and has no motion of
/// their own.
#[test]
fn a_boat_keeps_players_from_looking_behind() {
    let mut t = sim("riding-boat-look");
    let (a, _rx) = join(&mut t, [3.5, -60.0, 0.5]);
    let boat = mob_at(&mut t, "oak_boat", [0.5, -60.0, 0.5]);
    t.players.get_mut(&a).unwrap().snap.pos.yaw = 150.0;
    assert!(t.start_riding(a, boat, true));
    t.tell_of_players();
    let p = &t.players[&a];
    assert_eq!((p.snap.pos.yaw, p.tracker.facing), (105.0, 105.0));
    let p = t.players.get_mut(&a).unwrap();
    (p.snap.pos.yaw, p.melee.server_vel) = (-170.0, [0.3, 0.2, 0.1]);
    t.tell_of_players();
    t.run_tick();
    assert_eq!(t.players[&a].snap.pos.yaw, -105.0);
    assert_eq!(t.players[&a].melee.server_vel[0], 0.0);
}

#[test]
fn who_sits_on_a_mount_is_told_once_to_those_who_see_it() {
    use crate::game::mob::track::{MobSpawn, last_riders, say_once};
    use crate::replay::stage::Stage;
    let mut t = sim("riding-once");
    t.console_command("summon item_display 4.5 -60 0.5 {Passengers:[{id:block_display},{id:block_display},{id:block_display}]}", false);
    let (_, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.track_mobs();
    let mut list: Vec<MobSpawn> = std::iter::from_fn(|| ra.try_recv().ok()).find_map(|e| if let Event::MobsShown(l) = &*e { Some(l.clone()) } else { None }).unwrap();
    let root = list.iter().find(|m| m.passengers.len() == 3).unwrap().clone();
    let last = *root.passengers.iter().max().unwrap();
    // All who sit there have the same list, and the last of them tells it.
    let riders: Vec<&MobSpawn> = list.iter().filter(|m| m.vehicle == Some(root.id)).collect();
    assert_eq!((riders.len(), riders[0].vehicle_seats.len()), (3, 3));
    assert!(riders.iter().all(|r| r.vehicle_passengers[..] == root.passengers[..] && Arc::ptr_eq(&r.vehicle_passengers, &riders[0].vehicle_passengers)));
    let who = last_riders(&list);
    assert_eq!((who.len(), who[&root.id]), (1, last));
    let told = |l: &[MobSpawn]| -> Vec<i32> {
        let who = last_riders(l);
        let lists = |m: &MobSpawn| crate::java::mobs::pairing(m, who.get(&root.id) == Some(&m.id)).iter().filter(|p| p.0 == crate::java::mobs::id::SET_PASSENGERS).count();
        l.iter().map(|m| lists(m) as i32).collect()
    };
    assert_eq!(told(&list), [1, 0, 0, 1]);
    // In a recording it is written once. If the one who has it goes, somebody else tells it.
    say_once(&mut list);
    assert_eq!(told(&list), [1, 0, 0, 1]);
    assert_eq!(list.iter().filter(|m| !m.vehicle_passengers.is_empty()).count(), 1);
    let mut stage = Stage::default();
    stage.take(&Event::MobsShown(list));
    stage.take(&Event::MobsHidden(vec![last]));
    let shown = stage.show();
    let Some(Event::MobsShown(l)) = shown.iter().find(|e| matches!(e, Event::MobsShown(_))) else { panic!("nobody is shown") };
    assert_eq!(told(l), [1, 0, 1]);
    assert_eq!(l[2].vehicle_passengers[..], root.passengers[..]);
}

#[test]
fn a_rider_is_first_shown_where_it_came_into_the_world() {
    let mut t = sim("riding-first-shown");
    let zombie = mob_at(&mut t, "zombie", [4.5, -60.0, 0.5]);
    let (_, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let shown = |r: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, id: i32| {
        let all = std::iter::from_fn(|| r.try_recv().ok());
        all.filter_map(|e| if let Event::MobsShown(l) = &*e { l.iter().find(|m| m.id == id).map(|m| m.pos) } else { None }).last()
    };
    t.run_tick();
    // Summoned and seated in one tick, as a pack's functions do: the zombie's turn puts it on its seat,
    // but it is shown where it was summoned, as on vanilla.
    let stand = mob_at(&mut t, "armor_stand", [4.5, -60.0, 0.5]);
    assert!(t.start_riding(stand, zombie, false));
    t.run_tick();
    let seat = mpos(&t, stand);
    // (A small zombie, one of twenty, has its seat a little below -59.)
    assert!(seat[1] > -59.5, "{seat:?}");
    assert_eq!(shown(&mut ra, stand).unwrap()[1], -60.0);
    // Whoever comes later sees it on the seat.
    t.run_tick();
    let (_, mut rb) = join(&mut t, [1.5, -60.0, 0.5]);
    t.track_mobs();
    assert_eq!(shown(&mut rb, stand).unwrap()[1], mpos(&t, stand)[1]);
}
