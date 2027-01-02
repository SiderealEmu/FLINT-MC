//! Moving structures seen from afar (`structure_shades.rs`).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::plugin as pl;
use crate::plugin::Host;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// What a client was told of structures: the places of their blocks (none: gone) and whether it
/// has the entities.
fn shades(rx: &mut Rx) -> Vec<(Option<Vec<[i32; 3]>>, bool)> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::Shade(s) = &*e {
            out.push((s.cells.as_ref().map(|c| c.iter().map(|c| c.0).collect()), s.near));
        }
    }
    out
}

fn bar(s: &mut Sim, x: f64, blocks: i32) -> i32 {
    let list: Vec<_> = (0..blocks).map(|x| pl::StructureBlock { x: x % 260, y: 0, z: x / 260, block: "minecraft:stone".into() }).collect();
    let loc = pl::Location { dimension: pl::Dimension::Overworld, x, y: -50.5, z: 0.5, yaw: 0.0, pitch: 0.0 };
    Host::spawn_structure(s, &list, loc).unwrap()
}

fn ticks(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.structures_tick();
        s.track_mobs();
    }
}

#[test]
fn structures_are_seen_from_afar() {
    let mut s = sim("shades");
    let (_a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let id = bar(&mut s, 0.5, 2);
    ticks(&mut s, 1);
    assert_eq!(shades(&mut rx), [(Some(vec![[0, -51, 0], [1, -51, 0]]), true)]);
    // Nothing is said of one that stands still.
    ticks(&mut s, 50);
    assert!(shades(&mut rx).is_empty());
    // One that moves is looked at every second.
    let v = |x: f64| pl::Vec3 { x, y: 0.0, z: 0.0 };
    Host::drive_structure(&mut *s, id, pl::StructureMotion { velocity: v(0.05), axis: v(0.0), degrees: 0.0 }).unwrap();
    ticks(&mut s, 60);
    let told = shades(&mut rx);
    assert!((2..=4).contains(&told.len()), "{told:?}");
    Host::drive_structure(&mut *s, id, pl::StructureMotion { velocity: v(0.0), axis: v(0.0), degrees: 0.0 }).unwrap();
    ticks(&mut s, 30);
    shades(&mut rx);
    // Gone: so are its blocks.
    assert!(Host::remove_entity(&mut *s, id));
    ticks(&mut s, 1);
    assert_eq!(shades(&mut rx), [(None, false)]);
}

/// What is put away with its chunk stays in sight, and in the file; what is lost does not.
#[test]
fn structures_put_away_stay_in_sight() {
    let mut s = sim("shades_away");
    let (_a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let id = bar(&mut s, 0.5, 3);
    ticks(&mut s, 1);
    let uuid = s.mobs.list[&id].uuid;
    shades(&mut rx);
    s.save_shades();
    s.remove_with_passengers(id);
    ticks(&mut s, 1);
    assert_eq!(shades(&mut rx), [(Some(vec![[0, -51, 0], [1, -51, 0], [2, -51, 0]]), false)]);
    // Another start of the server.
    s.mobs.shades = Default::default();
    ticks(&mut s, 1);
    let told = shades(&mut rx);
    assert_eq!(told, [(Some(vec![[0, -51, 0], [1, -51, 0], [2, -51, 0]]), false)]);
    assert!(s.mobs.shades.knows(uuid));
    // Its chunk is in the world, and it is not there.
    s.mobs.all_in_play((0, 0));
    ticks(&mut s, 250);
    assert_eq!(shades(&mut rx), [(None, false)]);
}

/// Bedrock clients get the entities of near ones alone.
#[test]
fn bedrock_gets_blocks_sooner() {
    let mut s = sim("shades_bedrock");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&a).unwrap().snap.edition = Edition::Bedrock;
    bar(&mut s, 40.5, 2);
    let mut stand = |x: f64| {
        s.players.get_mut(&a).unwrap().snap.pos.x = x;
        ticks(&mut s, 2);
        (s.mobs.seen[&a].len(), shades(&mut rx).last().map(|l| l.1))
    };
    assert_eq!(stand(-29.5), (1, Some(true)));
    // It keeps them a little longer when it walks away than it takes to get them.
    assert_eq!(stand(-50.5), (1, None));
    assert_eq!(stand(-70.5), (0, Some(false)));
    assert_eq!(stand(-50.5), (0, None));
    assert_eq!(stand(-29.5), (1, Some(true)));
}

/// While one moves, and where it stands askew, a client that has its entities is told so at once: the
/// blocks would be seen beside them.
#[test]
fn what_moves_or_stands_askew_is_told() {
    let mut s = sim("shades_moving");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&a).unwrap().snap.edition = Edition::Bedrock;
    // (So many that they are looked at only every two seconds.)
    let id = bar(&mut s, 20.5, 520);
    let mut go = |s: &mut Sim, x: f64, degrees: f64, n: u32| {
        let v = |x, y| pl::Vec3 { x, y, z: 0.0 };
        Host::drive_structure(s, id, pl::StructureMotion { velocity: v(x, 0.0), axis: v(0.0, 1.0), degrees }).unwrap();
        ticks(s, n);
        let mut told = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::Shade(s) = &*e {
                told.push((s.near, s.moves));
            }
        }
        told
    };
    assert_eq!(go(&mut s, 0.0, 0.0, 5), [(true, false)]);
    assert_eq!(go(&mut s, 0.25, 0.0, 2), [(true, true)], "at once");
    // Two whole blocks on it stops, and rests after a second.
    go(&mut s, 0.25, 0.0, 6);
    assert!(go(&mut s, 0.0, 0.0, 10).iter().all(|t| t.1));
    assert_eq!(go(&mut s, 0.0, 0.0, 15).last(), Some(&(true, false)));
    // Turned by half of a quarter it stands as no blocks can.
    go(&mut s, 0.0, 4.5, 10);
    assert!(go(&mut s, 0.0, 0.0, 60).iter().all(|t| t.1));
}

/// A ship of two structures is two halves of one thing: both glide, or neither does.
#[test]
fn halves_of_a_ship_change_together() {
    let mut s = sim("shades_halves");
    let (a, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&a).unwrap().snap.edition = Edition::Bedrock;
    let halves = [0, 20].map(|from| {
        let list: Vec<_> = (from..from + 20).map(|x| pl::StructureBlock { x, y: 0, z: 0, block: "minecraft:stone".into() }).collect();
        let loc = pl::Location { dimension: pl::Dimension::Overworld, x: 30.5, y: -50.5, z: 0.5, yaw: 0.0, pitch: 0.0 };
        Host::spawn_structure(&mut *s, &list, loc).unwrap()
    });
    let mut counts = Vec::new();
    // It comes nearer from behind the one half, while she sways where she is.
    for n in 0..200 {
        s.players.get_mut(&a).unwrap().snap.pos.x = -69.5 + f64::from(n) / 2.0;
        let v = |x, y| pl::Vec3 { x, y, z: 0.0 };
        let motion = pl::StructureMotion { velocity: v(if n % 2 == 0 { 0.25 } else { -0.25 }, 0.0), axis: v(0.0, 1.0), degrees: 0.0 };
        for id in halves {
            Host::drive_structure(&mut *s, id, motion).unwrap();
        }
        ticks(&mut s, 1);
        // (In its first tick nobody knows yet how far a structure goes.)
        if n > 0 {
            counts.push(halves.iter().filter(|id| s.mobs.seen[&a].contains(id)).count());
        }
    }
    counts.dedup();
    assert_eq!(counts, [0, 2]);
}
