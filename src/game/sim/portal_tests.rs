//! Portals between dimensions (portal.rs).

use super::environment_tests::join;
use super::portal::*;
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn change(evs: &[Arc<Event>]) -> Option<(Dim, Pos, bool)> {
    evs.iter().find_map(|e| match &**e {
        Event::ChangeDimension(c) => Some((c.dim, c.pos, c.why == Crossing::Rebirth)),
        _ => None,
    })
}

/// A 2x3 nether portal along x with its obsidian frame, bottom portal block at `at`.
fn build_portal(s: &mut Sim, at: P) {
    let (obsidian, portal) = (st("obsidian", &[]), st("nether_portal", &[("axis", "x")]));
    for w in -1..3 {
        for h in -1..4 {
            let q = [at[0] + w, at[1] + h, at[2]];
            let frame = w == -1 || w == 2 || h == -1 || h == 3;
            s.set_block_flags(q, if frame { obsidian } else { portal }, fl::CLIENTS | fl::KNOWN_SHAPE);
        }
    }
}

/// One game tick of a player as the level runs it (environment, then the portal timer).
fn tick(s: &mut Sim, id: i32, n: u32) {
    for _ in 0..n {
        s.enter_player(id);
        s.player_environment(id);
        s.player_portal_tick(id);
        s.flush();
    }
}

fn move_to(s: &mut Sim, id: i32, at: [f64; 3]) {
    s.enter_player(id);
    let p = s.players[&id].snap.pos;
    s.moved(id, Pos { x: at[0], y: at[1], z: at[2], ..p });
}

#[test]
fn rectangles_and_spirals_like_vanilla() {
    // A 4 wide, 3 tall rectangle with a 1x2 bump on top of its second column.
    let inside = |p: P| (0..4).contains(&p[0]) && (0..3).contains(&p[1]) || p[0] == 1 && (3..5).contains(&p[1]);
    let r = largest_rectangle([2, 1, 0], true, |p| p[2] == 0 && inside(p));
    assert_eq!(r, Rect { min: [0, 0, 0], width: 4, height: 3 });
    // Along z, from a corner.
    let r = largest_rectangle([0, 0, 5], false, |p| p[0] == 0 && (5..7).contains(&p[2]) && (0..3).contains(&p[1]));
    assert_eq!(r, Rect { min: [0, 0, 5], width: 2, height: 3 });

    // `getRelativePosition`: a player in the middle of a 2x3 portal, on its floor.
    let r = Rect { min: [0, 64, 0], width: 2, height: 3 };
    let o = relative_position(&r, true, [1.0, 64.0, 0.7], 0.6, 1.8);
    assert!((o[0] - 0.5).abs() < 1e-9 && o[1] == 0.0 && (o[2] - 0.2).abs() < 1e-9, "{o:?}");
}

#[test]
fn survival_player_crosses_and_comes_back() {
    let mut t = sim("portal-trip");
    build_portal(&mut t, [0, -60, 0]);
    // A portal already in the Nether, within 16 blocks of where the trip lands (0 -60 0).
    t.enter(Dim::Nether);
    build_portal(&mut t, [2, 64, 0]);
    t.enter(Dim::Overworld);
    let (a, mut ra) = join(&mut t, [1.0, -60.0, 0.5]);
    drain(&mut ra);

    // 80 ticks in the portal is not enough (game rule players_nether_portal_default_delay).
    tick(&mut t, a, 80);
    assert_eq!(t.players[&a].snap.dim, Dim::Overworld);
    assert!(change(&drain(&mut ra)).is_none());
    tick(&mut t, a, 1);
    let evs = drain(&mut ra);
    let (dim, pos, respawn) = change(&evs).expect("the 81st tick goes through");
    assert_eq!((dim, respawn), (Dim::Nether, false));
    assert!(evs.iter().any(|e| matches!(**e, Event::PortalTravel)), "the travel sound plays");
    // Out of the existing portal, where the player stood in the old one: its middle, on the
    // floor.
    assert_eq!([pos.x, pos.y, pos.z], [3.0, 64.0, 0.5]);
    assert_eq!(t.worlds.get(Dim::Nether).portal_blocks(ChunkPos { x: 0, z: 0 }).len(), 6, "no portal was built");

    // Standing in the exit portal never sends the player back.
    move_to(&mut t, a, [3.0, 64.0, 0.5]);
    tick(&mut t, a, 200);
    assert_eq!(t.players[&a].snap.dim, Dim::Nether);
    assert!(t.players[&a].portal.timer.is_none(), "the old timer ran down");

    // Out, wait out the cooldown, and back in: home to the portal the trip started from.
    move_to(&mut t, a, [3.0, 64.0, 3.5]);
    tick(&mut t, a, 12);
    move_to(&mut t, a, [2.6, 65.0, 0.5]);
    drain(&mut ra);
    tick(&mut t, a, 81);
    let (dim, pos, _) = change(&drain(&mut ra)).expect("back to the overworld");
    assert_eq!(dim, Dim::Overworld);
    // Part of the way across and up the Nether portal: the same spot in the old portal,
    // which is the nearest one (128 blocks around 20 64 4).
    let right = (2.6 - (2.0 + 0.3)) / 1.4;
    let up = 1.0 / 1.2;
    assert!((pos.x - (0.3 + 1.4 * right)).abs() < 1e-9 && (pos.y - (-60.0 + 1.2 * up)).abs() < 1e-9 && pos.z == 0.5, "{pos:?}");
    assert_eq!(t.worlds.overworld.portal_blocks(ChunkPos { x: 0, z: 0 }).len(), 6, "no second portal was built");
}

#[test]
fn creative_players_and_items_go_at_once() {
    let mut t = sim("portal-fast");
    build_portal(&mut t, [0, -60, 0]);
    let (a, mut ra) = join(&mut t, [1.0, -60.0, 0.5]);
    t.players.get_mut(&a).unwrap().gamemode = 1;
    drain(&mut ra);
    tick(&mut t, a, 1);
    let (dim, pos, _) = change(&drain(&mut ra)).expect("creative players have no delay");
    assert_eq!(dim, Dim::Nether);
    // No portal there yet: one is built where the Nether has room (the test world generates
    // the Nether), and the player comes out in its middle, on its floor.
    let nether = t.worlds.get(Dim::Nether);
    let portal_x = st("nether_portal", &[("axis", "x")]);
    let at = [pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32];
    assert_eq!(nether.get_block(at[0], at[1], at[2]), portal_x, "inside the new portal at {pos:?}");
    let exit = largest_rectangle(at, true, |q| nether.get_block(q[0], q[1], q[2]) == portal_x);
    assert_eq!((exit.width, exit.height), (2, 3));
    assert_eq!([pos.x, pos.y, pos.z], [exit.min[0] as f64 + 1.0, exit.min[1] as f64, exit.min[2] as f64 + 0.5]);
    for w in -1..3 {
        for h in [-1, 3] {
            assert_eq!(nether.get_block(exit.min[0] + w, exit.min[1] + h, exit.min[2]), st("obsidian", &[]), "frame");
        }
    }
    let mut chunks = vec![ChunkPos::of_block(exit.min[0], exit.min[2]), ChunkPos::of_block(exit.min[0] + 1, exit.min[2])];
    chunks.dedup();
    assert_eq!(chunks.iter().map(|&c| nether.portal_blocks(c).len()).sum::<usize>(), 6, "indexed");

    // An item dropped in the portal goes through on its next tick, into the same Nether
    // portal, and waits 300 ticks before it could go again.
    t.enter(Dim::Overworld);
    let item = t.spawn_entity([1.0, -59.5, 0.5], [0.0; 3], Body::Item { stack: crate::game::item::ItemStack::new(1, 1), pickup_delay: 10 });
    let uuid = t.entities[&item].uuid;
    t.tick_entities();
    assert!(t.entities.contains_key(&item), "it is in the portal now");
    t.tick_entities();
    assert!(!t.entities.contains_key(&item), "the item left the overworld");
    t.enter(Dim::Nether);
    let (&item, e) = t.entities.iter().find(|(_, e)| e.uuid == uuid).expect("the item is in the Nether");
    assert_eq!(e.portal.cooldown, super::travel::ENTITY_COOLDOWN);
    let at = e.pos.map(|v| v.floor() as i32);
    assert_eq!(t.world.get_block(at[0], at[1], at[2]), st("nether_portal", &[("axis", "x")]), "in the Nether portal: {:?}", e.pos);
    t.tick_entities();
    t.tick_entities();
    assert!(t.entities.contains_key(&item), "cooldown: it stays");
}

#[test]
fn end_portal_platform_credits_and_respawn() {
    let mut t = sim("portal-end");
    t.set_block_flags([5, -60, 5], st("end_portal", &[]), fl::CLIENTS);
    let (a, mut ra) = join(&mut t, [5.5, -60.0, 5.5]);
    drain(&mut ra);
    tick(&mut t, a, 1);
    let (dim, pos, _) = change(&drain(&mut ra)).expect("end portals have no delay");
    assert_eq!(dim, Dim::End);
    assert_eq!(([pos.x, pos.y, pos.z], pos.yaw), ([100.5, 49.0, 0.5], 90.0), "on the platform, facing west");
    let end = t.worlds.get(Dim::End);
    for x in 98..=102 {
        for z in -2..=2 {
            assert_eq!(end.get_block(x, 48, z), st("obsidian", &[]));
            assert_eq!(end.get_block(x, 49, z), ids::AIR);
        }
    }

    // The first way out of the End shows the credits; leaving them respawns the player.
    t.enter(Dim::End);
    t.set_block_flags([100, 49, 0], st("end_portal", &[]), fl::CLIENTS);
    move_to(&mut t, a, [100.5, 49.0, 0.5]);
    tick(&mut t, a, 12);
    let evs = drain(&mut ra);
    assert!(evs.iter().any(|e| matches!(**e, Event::ShowCredits)));
    assert!(change(&evs).is_none(), "the player waits for the credits");
    assert_eq!(t.players[&a].extra.int("seenCredits"), Some(1));
    t.respawn(a);
    let (dim, pos, respawn) = change(&drain(&mut ra)).expect("respawned after the credits");
    let (sx, sy, sz) = t.worlds.overworld.spawn();
    assert_eq!((dim, [pos.x, pos.y, pos.z], respawn), (Dim::Overworld, [sx, sy, sz], false));
    assert!(!t.players[&a].portal.won_game);

    // With the credits seen, end portals in the End lead straight to the respawn point.
    t.console_command(&format!("execute in minecraft:the_end run tp p{a} 100.5 49 0.5"), false);
    drain(&mut ra);
    tick(&mut t, a, 12);
    let evs = drain(&mut ra);
    assert_eq!(change(&evs).map(|c| c.0), Some(Dim::Overworld));
    assert!(!evs.iter().any(|e| matches!(**e, Event::PortalTravel | Event::ShowCredits)), "no sound or credits this time");
}

/// Whoever reads the End's poem is in no level: nobody sees them, they see nobody, and nothing can
/// happen to them (`ServerPlayer.showEndCredits`). Then they are back whole.
#[test]
fn who_reads_the_poem_is_out_of_the_world() {
    let mut t = sim("portal-poem");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    let cow = super::riding_tests::mob_at(&mut t, "cow", [4.5, -60.0, 0.5]);
    // The spawn point is close by, so that they come back to the same level.
    t.console_command(&format!("spawnpoint p{a} 6 -60 6"), false);
    let p = t.players.get_mut(&a).unwrap();
    (p.health, p.food, p.view, p.age) = (15.0, 12, 10, 100);
    p.inv.slots[0] = ItemStack::new(items::item_id("dirt").unwrap(), 5);
    t.track_players();
    t.track_mobs();
    drain(&mut ra);
    drain(&mut rb);
    t.show_credits(a);
    let evs = drain(&mut ra);
    let hidden = |evs: &[Arc<Event>], who: i32| evs.iter().any(|e| matches!(&**e, Event::PlayersHidden(l) if l.contains(&who)));
    assert!(hidden(&evs, b) && evs.iter().any(|e| matches!(&**e, Event::MobsHidden(l) if l[..] == [cow])));
    assert!(matches!(**evs.last().unwrap(), Event::ShowCredits));
    t.track_players();
    t.track_mobs();
    let evs = drain(&mut rb);
    assert!(hidden(&evs, a) && !evs.iter().any(|e| matches!(**e, Event::Poof { .. })));
    assert!(t.players[&a].sees.is_empty() && !t.mobs.seen.contains_key(&a));
    // Nothing hurts them, nobody finds them near, and what lies there stays.
    assert!(!t.hurt(a, 5.0, DamageKind::Generic, None, 0.0) && !t.hurt(a, 1000.0, DamageKind::Kill, None, 0.0));
    let orb = t.spawn_entity([0.5, -60.0, 0.5], [0.0; 3], Body::Xp { value: 7, count: 1 });
    t.tick += 1;
    t.tick_one_level(true);
    assert!(t.entities.contains_key(&orb), "nobody takes the orb");
    assert_eq!((t.players[&a].xp_total, t.players[&a].health), (0, 15.0));
    t.console_command("execute positioned 0 -60 0 run tag @e[type=player,limit=1,sort=nearest] add near", false);
    t.console_command("tag @a add here", false);
    let tags = |t: &Sim, id: i32| format!("{:?}", t.players[&id].extra.get("Tags"));
    assert!(tags(&t, b).contains("near") && !tags(&t, a).contains("near") && tags(&t, a).contains("here"));
    // Showing them again changes nothing.
    drain(&mut ra);
    t.show_credits(a);
    assert!(!drain(&mut ra).iter().any(|e| matches!(**e, Event::ShowCredits)));
    drain(&mut rb);
    t.respawn(a);
    t.track_players();
    t.track_mobs();
    let evs = drain(&mut ra);
    assert!(evs.iter().any(|e| matches!(**e, Event::YouRespawned { why: Crossing::Poem, .. })) && change(&evs).is_none());
    assert!(drain(&mut rb).iter().any(|e| matches!(&**e, Event::PlayerShown(p, _) if p.id == a)));
    let p = &t.players[&a];
    assert_eq!((p.feet(), p.health, p.food, p.inv.slots[0].count), ([6.5, -59.9, 6.5], 15.0, 12, 5));
    assert!(p.alive() && p.sees[..] == [b] && t.mobs.seen[&a].contains(&cow));
    assert!(t.hurt(b, 1.0, DamageKind::Generic, None, 0.0));
    // From another dimension: the client keeps their attributes, and hears anew how they look.
    t.console_command(&format!("execute in minecraft:the_end run tp p{a} 100 60 0"), false);
    let own_look = |evs: &[Arc<Event>]| evs.iter().any(|e| matches!(&**e, Event::Look { id, .. } if *id == a));
    let crossing = |evs: &[Arc<Event>]| evs.iter().find_map(|e| if let Event::ChangeDimension(c) = &**e { Some(c.why) } else { None });
    let evs = drain(&mut ra);
    assert_eq!((crossing(&evs), own_look(&evs)), (Some(Crossing::Journey), false));
    t.show_credits(a);
    drain(&mut ra);
    t.respawn(a);
    let evs = drain(&mut ra);
    assert_eq!((crossing(&evs), own_look(&evs), Crossing::Poem.java_keeps()), (Some(Crossing::Poem), true, 1));
}

#[test]
fn spawn_points_in_other_dimensions() {
    let mut t = sim("portal-spawn");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.console_command(&format!("execute in minecraft:the_nether run tp p{a} 3.5 65 3.5"), false);
    t.console_command(&format!("execute in minecraft:the_nether run spawnpoint p{a} 3 65 3"), false);
    let cfg = t.players[&a].extra.compound("respawn").cloned().unwrap();
    assert_eq!(cfg.str("dimension"), Some("minecraft:the_nether"));
    // Dying in the overworld respawns in the Nether.
    t.console_command(&format!("tp p{a} 0.5 -60 0.5"), false);
    drain(&mut ra);
    t.players.get_mut(&a).unwrap().dead = true;
    t.respawn(a);
    let (dim, pos, respawn) = change(&drain(&mut ra)).expect("to the Nether");
    assert_eq!((dim, [pos.x, pos.y, pos.z], respawn), (Dim::Nether, [3.5, 65.1, 3.5], true));
    // Dying there respawns there, without changing dimension.
    t.players.get_mut(&a).unwrap().dead = true;
    t.respawn(a);
    let evs = drain(&mut ra);
    assert!(change(&evs).is_none());
    assert!(evs.iter().any(|e| matches!(**e, Event::YouRespawned { .. })));
    assert_eq!(t.players[&a].snap.dim, Dim::Nether);
}

#[test]
fn portal_built_in_empty_space() {
    // Nowhere to stand (the End's void between the islands): vanilla carves a platform at
    // y 70, one block back along the axis.
    let mut t = sim("portal-void");
    t.enter(Dim::End);
    let r = t.create_portal(Dim::End, [600, 20, 0], true).unwrap();
    assert_eq!(r, Rect { min: [599, 70, 0], width: 2, height: 3 });
    for (x, y) in [(599, 70), (600, 72)] {
        assert_eq!(t.bs([x, y, 0]), st("nether_portal", &[("axis", "x")]));
    }
    for (x, y) in [(598, 69), (601, 73), (599, 69), (600, 73)] {
        assert_eq!(t.bs([x, y, 0]), st("obsidian", &[]), "frame at {x} {y}");
    }
    assert_eq!(t.bs([600, 69, 1]), st("obsidian", &[]), "platform beside the frame");
    assert_eq!(t.bs([600, 70, -1]), ids::AIR);
}

/// Where nobody holds the land yet, the first column looked at in each chunk seems to be empty (`Level.getHeight`): on
/// flat land the new portal stands one block further east than where somebody is near.
#[test]
fn a_portal_far_from_everybody_stands_one_further() {
    let mut t = sim("portal-far");
    let (_id, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    t.run_tick();
    t.enter(Dim::Overworld);
    assert_eq!(t.create_portal(Dim::Overworld, [24, 0, 4], false).unwrap().min, [24, -60, 4]);
    assert_eq!(t.create_portal(Dim::Overworld, [5004, 0, 4], false).unwrap().min, [5005, -60, 4]);
}

#[test]
fn portal_search_and_index() {
    let mut t = sim("portal-search");
    // On flat ground the nearest spot is the target itself.
    t.enter(Dim::Overworld);
    build_portal(&mut t, [40, -60, 0]);
    build_portal(&mut t, [40, -50, 0]);
    let w = t.world.clone();
    assert_eq!(w.portal_blocks(ChunkPos { x: 2, z: 0 }).len(), 12);
    // A block that goes leaves the index (without shape updates, which would break the
    // rest of that portal).
    t.set_block_flags([40, -50, 0], ids::AIR, fl::CLIENTS | fl::KNOWN_SHAPE);
    assert_eq!(w.portal_blocks(ChunkPos { x: 2, z: 0 }).len(), 11);
    // After an unload, loading the chunk again finds the portals from its palettes.
    t.near.forget(); // (as at the end of each turn)
    w.save_all();
    let pos = ChunkPos { x: 2, z: 0 };
    let mut gone = false;
    for _ in 0..3 {
        w.unload_idle(0);
        if w.chunk_if_loaded(pos).is_none() {
            gone = true;
            break;
        }
    }
    assert!(gone, "the chunk unloaded");
    assert!(w.portal_blocks(pos).is_empty());
    w.load_existing(&[pos]);
    assert_eq!(w.portal_blocks(pos).len(), 11);
    // Once looked for they stay known: nothing changes in an unloaded chunk, and mobs
    // streaming through a portal don't load the chunks around it again each time.
    for _ in 0..3 {
        w.unload_idle(0);
    }
    assert!(w.chunk_if_loaded(pos).is_none());
    assert_eq!(w.portal_blocks(pos).len(), 11);
    w.load_existing(&[pos]);
    assert!(w.chunk_if_loaded(pos).is_none(), "not loaded to look again");
}

/// Recovery compasses point to where the player died last (vanilla `LastDeathLocation`).
#[test]
fn a_death_place_is_told_and_kept() {
    let mut t = sim("death_place");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    assert_eq!(t.players[&a].last_death, None);
    t.console_command(&format!("execute in minecraft:the_nether run tp p{a} -3.5 65 3.5"), false);
    drain(&mut ra);
    t.console_command(&format!("kill p{a}"), false);
    let there = (Dim::Nether, [-4, 65, 3]);
    let told = drain(&mut ra).iter().find_map(|e| if let Event::YouDied { at, .. } = &**e { Some(*at) } else { None });
    assert_eq!(told, Some(there));
    let saved = t.players[&a].to_nbt().compound("LastDeathLocation").cloned().unwrap();
    assert_eq!(saved.str("dimension"), Some("minecraft:the_nether"));
    assert_eq!(saved.get("pos"), Some(&crate::nbt::Tag::IntArray(vec![-4, 65, 3])));
    t.respawn(a);
    assert_eq!(t.players[&a].spawn_info().death_place(), Some(there), "kept after the respawn");
}

/// `ServerPlayerGameMode.useItemOn`: a click takes a spectator through a portal, wherever they
/// are; they build nothing on the far side.
#[test]
fn spectators_click_on_portals() {
    let mut t = sim("portal-click");
    build_portal(&mut t, [8, -59, 8]);
    t.set_block_flags([12, -59, 8], st("end_portal", &[]), fl::CLIENTS);
    let (a, mut ra) = join(&mut t, [10.5, -58.0, 6.5]);
    t.players.get_mut(&a).unwrap().gamemode = 3;
    let click = |t: &mut Sim, x: i32| {
        t.enter_player(a);
        t.handle(ToGame::UseItemOn { id: a, hand: 0, x, y: -59, z: 8, face: 2, cursor: [0.5; 3], sneaking: false, seq: 1 });
        // (The far side takes a moment to be there.)
        for _ in 0..200 {
            if t.players[&a].portal.trip.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            t.enter_player(a);
            t.trip_goes_on(a);
        }
        t.flush();
    };
    let told = |evs: &[Arc<Event>]| evs.iter().find_map(|e| match &**e {
        Event::Message { text, overlay: true } => Some(text.to_plain()),
        _ => None,
    });
    drain(&mut ra);
    click(&mut t, 8);
    let evs = drain(&mut ra);
    assert!(change(&evs).is_none(), "there is no portal in the Nether yet, and a spectator makes none");
    // (Without vanilla's language file the words are their key.)
    assert!(told(&evs).is_some_and(|t| t == "spectator.cannot_teleport" || t.starts_with("Unable to teleport")));
    // Not inside, not even beside it: a click is enough.
    // (The End has its platform from the start. A hole in it stays: a spectator makes none anew.)
    let end = t.worlds.get(Dim::End).clone();
    end.set_block(98, 48, 2, ids::AIR);
    click(&mut t, 12);
    let evs = drain(&mut ra);
    assert_eq!(change(&evs).map(|c| c.0), Some(Dim::End));
    assert_eq!(told(&evs), None);
    assert_eq!(end.get_block(98, 48, 2), ids::AIR, "no platform for a spectator");
    // Everybody else has to walk in.
    let (b, mut rb) = join(&mut t, [10.5, -59.0, 6.5]);
    drain(&mut rb);
    t.enter_player(b);
    t.handle(ToGame::UseItemOn { id: b, hand: 0, x: 12, y: -59, z: 8, face: 2, cursor: [0.5; 3], sneaking: false, seq: 1 });
    assert!(change(&drain(&mut rb)).is_none());
}
