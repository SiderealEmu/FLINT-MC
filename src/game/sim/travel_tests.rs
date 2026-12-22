//! Mobs, vehicles, items and projectiles going to other dimensions (travel.rs, pearl.rs,
//! mob/portal.rs), and `/tp`. Whole game ticks on the flat test world (grass top at -60);
//! an end portal at 5 -60 5 leads to the obsidian platform around 100.5 49 0.5.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::mob::{Leash, Mob, projectile as pj};
use crate::world::dim::Dim;

const PORTAL: [i32; 3] = [5, -60, 5];

fn world(name: &str) -> TestSim {
    let mut t = sim(name);
    for rule in ["spawn_mobs", "advance_time"] {
        t.rules.set(rule, 0);
    }
    t.set_block_flags(PORTAL, st("end_portal", &[]), fl::CLIENTS);
    t
}

fn cmd(t: &mut Sim, c: &str) -> String {
    t.console_command(c, false).join("\n")
}

/// Each level's mobs of a type.
fn found(t: &mut Sim, name: &str) -> Vec<(Dim, i32)> {
    let mut v = Vec::new();
    t.each_level(|s| {
        let d = s.dim();
        let mut ids: Vec<i32> = s.mobs.list.iter().filter(|(_, m)| m.t.name == name && !m.removed).map(|(&id, _)| id).collect();
        ids.sort_unstable();
        v.extend(ids.into_iter().map(|id| (d, id)));
    });
    v
}

fn mob<'a>(t: &'a mut Sim, (d, id): (Dim, i32)) -> &'a mut Mob {
    t.enter(d);
    t.mobs.list.get_mut(&id).unwrap()
}

fn items(t: &mut Sim) -> Vec<(Dim, i32)> {
    let mut v = Vec::new();
    t.each_level(|s| {
        let d = s.dim();
        v.extend(s.entities.keys().map(|&id| (d, id)));
    });
    v.sort_unstable_by_key(|e| e.1);
    v
}

fn run(t: &mut Sim, n: u32) {
    for _ in 0..n {
        t.run_tick();
    }
}

#[test]
fn a_cow_walks_into_an_end_portal() {
    let mut t = world("travel-cow");
    let (_a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    cmd(&mut t, "summon cow 5.5 -60 5.5 {Tags:[\"moo\"],NoAI:1b,Health:7f,Rotation:[30f,0f]}");
    cmd(&mut t, "scoreboard objectives add n dummy");
    cmd(&mut t, "scoreboard players set @e[tag=moo] n 5");
    let old = found(&mut t, "cow")[0];
    let uuid = mob(&mut t, old).uuid;
    // Its own tick finds the portal, the next one takes it through.
    run(&mut t, 1);
    assert_eq!(found(&mut t, "cow"), [old]);
    run(&mut t, 1);
    let now = found(&mut t, "cow");
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!(now[0].0, Dim::End);
    assert_ne!(now[0].1, old.1, "a new entity");
    let m = mob(&mut t, now[0]);
    assert_eq!((m.uuid, m.health, m.pos[0], m.pos[2], m.yaw), (uuid, 7.0, 100.5, 0.5, 90.0));
    assert!(m.portal.cooldown >= 299, "{}", m.portal.cooldown);
    // The chunks there keep going without anybody around, and its score stayed.
    t.enter(Dim::End);
    assert!(t.level_ticks(Dim::End) && t.cmd.forced.entities_tick((6, 0)) && !t.cmd.forced.entities_tick((8, 0)));
    assert!(cmd(&mut t, "execute in the_end run scoreboard players get @e[tag=moo,limit=1] n").contains("has 5"));
    // 15 seconds: then nothing is left to do there.
    run(&mut t, 302);
    assert!(!t.level_ticks(Dim::End));
    // It is saved with its chunk and out of the world, until somebody needs the chunk.
    run(&mut t, 10);
    assert_eq!(found(&mut t, "cow"), []);
    assert!(!t.level_unsettled(Dim::End));
    cmd(&mut t, "execute in the_end run forceload add 100 0");
    // (Its chunk is read by a worker, which can take seconds on a busy machine.)
    for _ in 0..4000 {
        run(&mut t, 1);
        if !found(&mut t, "cow").is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let back = found(&mut t, "cow");
    t.enter(Dim::End);
    assert_eq!(back.len(), 1, "ticks {}, chunk {}", t.level_ticks(Dim::End), t.world.is_loaded(ChunkPos { x: 6, z: 0 }));
    let m = mob(&mut t, back[0]);
    assert_eq!((m.uuid, m.health), (uuid, 7.0));
    assert!(cmd(&mut t, "execute in the_end run scoreboard players get @e[tag=moo,limit=1] n").contains("has 5"));
}

#[test]
fn a_piglin_out_of_a_portal_stays_a_while() {
    let mut t = world("travel-piglin");
    let (_a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.rules.set("spawn_mobs", 1);
    let portal = st("nether_portal", &[("axis", "x")]);
    t.set_block_flags([12, -60, 5], portal, fl::CLIENTS);
    for _ in 0..200_000 {
        t.portal_random_tick(portal, [12, -60, 5]);
        if !found(&mut t, "zombified_piglin").is_empty() {
            break;
        }
    }
    let p = found(&mut t, "zombified_piglin")[0];
    assert_eq!(mob(&mut t, p).portal.cooldown, 300);
    t.rules.set("spawn_mobs", 0);
    run(&mut t, 5);
    assert_eq!(found(&mut t, "zombified_piglin"), [p], "standing in the portal it came from");
}

#[test]
fn a_boat_takes_its_player_and_passenger_along() {
    let mut t = world("travel-boat");
    let (a, _ra) = join(&mut t, [3.5, -60.0, 5.5]);
    t.players.get_mut(&a).unwrap().extra.insert("seenCredits", crate::nbt::Tag::Byte(1));
    cmd(&mut t, "summon oak_boat 5.5 -60 5.5 {Passengers:[{id:pig,NoAI:1b}]}");
    cmd(&mut t, &format!("ride p{a} mount @e[type=oak_boat,limit=1]"));
    run(&mut t, 2);
    assert_eq!(t.players[&a].snap.dim, Dim::End);
    let (boat, pig) = (found(&mut t, "oak_boat"), found(&mut t, "pig"));
    assert_eq!((boat.len(), pig.len(), boat[0].0, pig[0].0), (1, 1, Dim::End, Dim::End));
    assert_eq!(t.players[&a].vehicle, Some(boat[0].1));
    // Whoever was in front still is, and the boat waits only 10 ticks.
    let m = mob(&mut t, boat[0]);
    assert_eq!(m.passengers.len(), 2);
    assert!(m.passengers.contains(&a) && m.passengers.contains(&pig[0].1));
    assert!((8..=10).contains(&m.portal.cooldown), "{}", m.portal.cooldown);
    let y = m.pos[1];
    let p = t.players[&a].snap.pos;
    assert!((p.x - 100.5).abs() < 1.0 && (p.y - y).abs() < 1.0, "on its seat: {p:?} on {y}");
}

#[test]
fn nobody_leaves_the_end_on_a_horse_before_the_credits() {
    let mut t = world("travel-credits");
    let (a, _ra) = join(&mut t, [3.5, -60.0, 5.5]);
    cmd(&mut t, &format!("execute in the_end run tp p{a} 100.5 49 0.5"));
    t.enter(Dim::End);
    for x in 98..=102 {
        for z in -2..=2 {
            t.set_block_flags([x, 48, z], st("obsidian", &[]), fl::CLIENTS);
        }
    }
    cmd(&mut t, "execute in the_end run summon horse 100.5 49 0.5 {NoAI:1b,Tame:1b}");
    cmd(&mut t, &format!("ride p{a} mount @e[type=horse,limit=1]"));
    t.enter(Dim::End);
    t.set_block_flags([100, 49, 0], st("end_portal", &[]), fl::CLIENTS);
    run(&mut t, 4);
    assert_eq!((found(&mut t, "horse")[0].0, t.players[&a].snap.dim), (Dim::End, Dim::End));
    t.players.get_mut(&a).unwrap().extra.insert("seenCredits", crate::nbt::Tag::Byte(1));
    // The first try started the cooldown of something a player rides: 10 ticks, but only
    // once it is out of the portal.
    let h = found(&mut t, "horse")[0];
    mob(&mut t, h).portal.cooldown = 0;
    run(&mut t, 2);
    assert_eq!((found(&mut t, "horse")[0].0, t.players[&a].snap.dim), (Dim::Overworld, Dim::Overworld));
    assert!(t.players[&a].vehicle.is_some());
}

#[test]
fn a_lead_waits_for_its_holder_on_the_other_side() {
    let mut t = world("travel-lead");
    let (a, _ra) = join(&mut t, [3.5, -60.0, 5.5]);
    cmd(&mut t, "summon cow 5.5 -60 5.5 {NoAI:1b}");
    let cow = found(&mut t, "cow")[0];
    let uuid = t.players[&a].snap.uuid;
    mob(&mut t, cow).leash = Some(Leash::Entity(a, uuid));
    run(&mut t, 2);
    let now = found(&mut t, "cow");
    assert_eq!(now[0].0, Dim::End);
    assert!(matches!(mob(&mut t, now[0]).leash, Some(Leash::Uuid(u)) if u == uuid), "{:?}", mob(&mut t, now[0]).leash);
    assert!(items(&mut t).is_empty(), "no lead dropped");
    // The holder follows in time.
    cmd(&mut t, &format!("tp p{a} @e[type=cow,limit=1]"));
    run(&mut t, 2);
    assert!(matches!(mob(&mut t, now[0]).leash, Some(Leash::Entity(p, _)) if p == a));
}

#[test]
fn sand_through_an_end_portal_comes_out_twice() {
    let mut t = world("travel-sand");
    let (_a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    cmd(&mut t, "summon falling_block 5.5 -58 5.5 {BlockState:{Name:sand}}");
    run(&mut t, 40);
    // Vanilla's old entity ends its tick after its copy went to the End.
    t.enter(Dim::End);
    let sand = st("sand", &[]);
    let end = (98..=102).any(|x| (-2..=2).any(|z| t.world.get_block(x, 49, z) == sand));
    assert!(end, "it landed on the platform: {:?}", items(&mut t));
}

#[test]
fn lit_tnt_out_of_a_portal_spares_portals() {
    let mut t = world("travel-tnt");
    let (_a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    cmd(&mut t, "summon tnt 5.5 -60 5.5 {fuse:60,Tags:[\"t\"]}");
    run(&mut t, 3);
    let now = items(&mut t);
    assert_eq!((now.len(), now[0].0), (1, Dim::End));
    t.enter(Dim::End);
    let Body::Tnt(b) = &t.entities[&now[0].1].body else { panic!("TNT") };
    assert_eq!(t.ent_tags(now[0].1).len(), 1, "it keeps its tags");
    assert!(b.used_portal && (55..60).contains(&b.fuse), "{}", b.fuse);
}

#[test]
fn an_arrow_flies_on_in_the_end() {
    let mut t = world("travel-arrow");
    let (_a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    // Straight down into the portal: on the other side it keeps its speed.
    cmd(&mut t, "summon arrow 5.5 -58.8 5.5 {Motion:[0d,-0.5d,0d]}");
    run(&mut t, 3);
    let now = found(&mut t, "arrow");
    assert_eq!((now.len(), now[0].0), (1, Dim::End), "{now:?}");
}

#[test]
fn tp_takes_entities_to_other_dimensions() {
    let mut t = world("travel-tp");
    let (_a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    cmd(&mut t, "summon pig 2.5 -60 2.5 {Tags:[\"p\"],NoAI:1b,CustomName:\"Bob\",Motion:[0.3d,0.2d,0.1d]}");
    let old = found(&mut t, "pig")[0];
    let uuid = mob(&mut t, old).uuid;
    assert_eq!(cmd(&mut t, "execute in the_end run tp @e[tag=p] 100.5 60 ~0.5 45 10"), "Teleported Bob to 100.500000, 60.000000, 0.500000");
    let now = found(&mut t, "pig");
    assert_eq!((now.len(), now[0].0), (1, Dim::End));
    let m = mob(&mut t, now[0]);
    // Only the relative coordinate keeps its speed, and the pig falls on.
    assert_eq!((m.uuid, m.pos, m.yaw, m.pitch, m.vel, m.on_ground), (uuid, [100.5, 60.0, 0.5], 45.0, 10.0, [0.0, 0.0, 0.1], false));
    // No ticket for a command.
    t.enter(Dim::End);
    assert!(!t.cmd.forced.entities_tick((6, 0)));
    // Back to an entity: it faces as that does.
    cmd(&mut t, "summon cow 1.5 -60 1.5 {Tags:[\"c\"],NoAI:1b,Rotation:[90f,0f]}");
    assert_eq!(cmd(&mut t, "tp @e[tag=p] @e[tag=c,limit=1]"), "Teleported Bob to Cow");
    let now = found(&mut t, "pig")[0];
    let m = mob(&mut t, now);
    assert_eq!((now.0, m.pos, m.yaw, m.vel), (Dim::Overworld, [1.5, -60.0, 1.5], 90.0, [0.0; 3]));

    // In its own dimension it stands still on the ground, keeps its id, and looks where told
    // from its feet, or its eyes if the source is anchored there.
    mob(&mut t, now).vel = [0.3, 0.2, 0.1];
    cmd(&mut t, "tp @e[tag=p] ~3 -50 4.0 facing 3.0 -50 14.0");
    let m = mob(&mut t, now);
    assert_eq!((m.pos, m.vel, m.on_ground, m.pitch), ([3.0, -50.0, 4.0], [0.3, 0.0, 0.0], true, 0.0));
    assert!(m.yaw.abs() < 1.0e-3);
    cmd(&mut t, "execute anchored eyes run rotate @e[tag=p,limit=1] facing 3.0 -50 14.0");
    assert!(mob(&mut t, now).pitch > 1.0);

    // An item goes too.
    cmd(&mut t, "summon item 2.5 -60 2.5 {Tags:[\"i\"],Item:{id:stone},Motion:[0.1d,0.1d,0.1d]}");
    cmd(&mut t, "execute in the_end run tp @e[tag=i] 100.5 60 0.5");
    let now = items(&mut t);
    assert_eq!((now.len(), now[0].0), (1, Dim::End));
    t.enter(Dim::End);
    assert_eq!((t.entities[&now[0].1].pos, t.entities[&now[0].1].vel), ([100.5, 60.0, 0.5], [0.0; 3]));
}

#[test]
fn plugins_teleport_mobs_to_other_dimensions() {
    use crate::plugin::{Dimension, Host, Location};
    let mut t = world("travel-plugin");
    let (_a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    cmd(&mut t, "summon cow 2.5 -60 2.5 {NoAI:1b}");
    let old = found(&mut t, "cow")[0];
    let uuid = mob(&mut t, old).uuid;
    t.enter(Dim::Overworld);
    let to = Location { dimension: Dimension::Nether, x: 4.5, y: 90.0, z: -3.5, yaw: 90.0, pitch: 0.0 };
    Host::teleport(&mut *t, old.1, to);
    let now = found(&mut t, "cow");
    assert_eq!((now.len(), now[0].0), (1, Dim::Nether));
    let m = mob(&mut t, now[0]);
    assert_eq!((m.uuid, m.pos, m.yaw), (uuid, [4.5, 90.0, -3.5], 90.0));
}

#[test]
fn tp_tells_java_players_what_is_relative() {
    let mut t = world("travel-tp-player");
    let (a, mut ra) = join(&mut t, [2.0, -60.0, 0.5]);
    t.players.get_mut(&a).unwrap().snap.pos.yaw = 30.0;
    while ra.try_recv().is_ok() {}
    let mut sent = |t: &mut Sim, c: String| {
        cmd(t, &c);
        std::iter::from_fn(|| ra.try_recv().ok()).find(|e| matches!(**e, Event::TeleportBy { .. } | Event::Turned { .. } | Event::LookAt { .. })).unwrap()
    };
    // `~` counts from the source, so as the player: 5 up, everything else as it is.
    let e = sent(&mut t, format!("execute as p{a} at @s run tp @s ~ ~5 7.5"));
    let Event::TeleportBy { pos, by, rel } = &*e else { panic!("{e:?}") };
    assert_eq!((pos.x, pos.y, pos.z, pos.yaw), (2.0, -55.0, 7.5, 30.0));
    assert_eq!((by.x, by.y, by.z, by.yaw, by.pitch, *rel), (0.0, 5.0, 7.5, 0.0, 0.0, 0b0_0111_1011));
    let e = sent(&mut t, format!("execute as p{a} at @s run tp @s 1 2 3 ~10 20"));
    let Event::TeleportBy { pos, by, rel } = &*e else { panic!("{e:?}") };
    assert_eq!((pos.yaw, pos.pitch, by.yaw, by.pitch, *rel), (40.0, 20.0, 10.0, 20.0, 0b0_0000_1000));
    let e = sent(&mut t, format!("rotate p{a} -90 5"));
    let Event::Turned { pos, by, rel } = &*e else { panic!("{e:?}") };
    assert_eq!((pos.yaw, *by, *rel), (-90.0, [-90.0, 5.0], [false, false]));
}

/// A pearl of player `a`'s in the active level.
fn pearl(t: &mut Sim, a: i32, at: [f64; 3], vel: [f64; 3]) -> i32 {
    let uuid = t.players[&a].snap.uuid;
    let id = t.alloc_id();
    let mut m = Mob::new(crate::game::mob::types::by_name("ender_pearl").unwrap(), id, at, crate::game::mob::SpawnReason::Command);
    pj::set_owner(&mut m, Some((a, uuid, true)));
    m.vel = vel;
    t.add_mob(m)
}

#[test]
fn a_pearl_brings_its_thrower_from_another_dimension() {
    let mut t = world("travel-pearl");
    let (a, _ra) = join(&mut t, [5.5, -60.0, 0.5]);
    // Dropped into the end portal, it goes on over the platform, with nobody in the End.
    pearl(&mut t, a, [5.5, -58.5, 5.5], [0.0, -0.4, 0.0]);
    for _ in 0..60 {
        run(&mut t, 1);
        if t.players[&a].snap.dim == Dim::End {
            break;
        }
    }
    let p = &t.players[&a];
    assert_eq!(p.snap.dim, Dim::End);
    assert!((p.snap.pos.x - 100.5).abs() < 0.5 && (49.0..50.5).contains(&p.snap.pos.y), "{:?}", p.snap.pos);
    assert_eq!(p.health, 15.0, "five damage");
    assert!(found(&mut t, "ender_pearl").is_empty());
}

#[test]
fn pearls_keep_their_chunks_and_leave_with_their_player() {
    let mut t = world("travel-pearl-save");
    let (a, _ra) = join(&mut t, [5.5, -60.0, 0.5]);
    // High up and far from the player, in chunks nobody else keeps.
    t.enter(Dim::End);
    t.world.get_block(1000, 100, 0);
    pearl(&mut t, a, [1000.5, 250.0, 0.5], [0.0, 0.5, 0.0]);
    run(&mut t, 1);
    t.enter(Dim::End);
    assert!(!t.cmd.forced.entities_tick((62, 0)), "it has not ticked: nothing kept the End going");
    t.place_ticket(super::commands::Ticket::EnderPearl, [1000, 0, 0]);
    run(&mut t, 60);
    t.enter(Dim::End);
    assert!(t.cmd.forced.entities_tick((62, 0)), "it renews its own ticket");
    let here = found(&mut t, "ender_pearl");
    let (uuid, at) = (mob(&mut t, here[0]).uuid, mob(&mut t, here[0]).pos);
    t.leave_pearls_on_quit(a);
    assert!(found(&mut t, "ender_pearl").is_empty());
    let c = t.players[&a].to_nbt();
    let list = c.list("ender_pearls").unwrap().to_vec();
    assert_eq!((list.len(), list[0].as_compound().unwrap().str("ender_pearl_dimension")), (1, Some("minecraft:the_end")));
    t.enter(Dim::Overworld);
    t.restore_pearls(&list);
    let back = found(&mut t, "ender_pearl");
    assert_eq!((back.len(), back[0].0), (1, Dim::End));
    let owner = t.players[&a].snap.uuid;
    let m = mob(&mut t, back[0]);
    assert_eq!((m.uuid, m.pos, pj::proj(m).unwrap().owner), (uuid, at, Some(owner)));
}

#[test]
fn portal_tickets_are_saved() {
    let mut t = world("travel-tickets");
    t.enter(Dim::Nether);
    t.place_ticket(super::commands::Ticket::Portal, [40, 70, 8]);
    t.place_ticket(super::commands::Ticket::EnderPearl, [400, 70, 8]);
    run(&mut t, 11);
    t.cmd.forced.save();
    let dir = t.dir.clone();
    let mut f = super::commands::ForcedLevels::load(&dir);
    f.active = Dim::Nether.index();
    assert!(f.entities_tick((2, 0)) && f.entities_tick((3, 1)) && !f.entities_tick((4, 0)) && f.blocks_tick((4, 0)));
    assert!(!f.entities_tick((25, 0)), "a pearl's is not");
}
