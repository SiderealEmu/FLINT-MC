//! Players in several dimensions at once (levels.rs).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn changes(evs: &[Arc<Event>]) -> Vec<(Dim, bool)> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::ChangeDimension(c) => Some((c.dim, c.respawn)),
            _ => None,
        })
        .collect()
}

fn block_changes(evs: &[Arc<Event>]) -> usize {
    evs.iter().filter(|e| matches!(***e, Event::BlockChanged { .. })).count()
}

#[test]
fn players_in_two_dimensions() {
    let mut t = sim("dims");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    drain(&mut ra);
    drain(&mut rb);

    // `a` goes to the Nether.
    t.change_dimension(a, Dim::Nether, Pos { x: 8.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    let ea = drain(&mut ra);
    assert_eq!(changes(&ea), vec![(Dim::Nether, false)], "the traveller's client changes dimension");
    let Some(Event::ChangeDimension(c)) = ea.iter().map(|e| &**e).find(|e| matches!(e, Event::ChangeDimension(_))) else { unreachable!() };
    assert_eq!(c.world.dim(), Dim::Nether, "chunks now come from the Nether's world");
    assert!(c.others.is_empty(), "nobody else is in the Nether");
    let eb = drain(&mut rb);
    assert!(eb.iter().any(|e| matches!(&**e, Event::PlayerDimension(p) if p.id == a && p.dim == Dim::Nether)), "others hear the player left");
    assert_eq!(t.players[&a].snap.dim, Dim::Nether);

    // Each level only sees its own players; everyone is still online.
    t.enter(Dim::Overworld);
    assert_eq!(t.players.keys().copied().collect::<Vec<_>>(), vec![b]);
    assert_eq!(t.players.total(), 2);
    t.enter(Dim::Nether);
    assert_eq!(t.players.keys().copied().collect::<Vec<_>>(), vec![a]);

    // A block change in the Nether reaches only the player there, and goes into the
    // Nether's world, not the overworld's.
    t.set_block_flags([8, 64, 8], st("netherrack", &[]), 3);
    t.flush();
    assert_eq!(block_changes(&drain(&mut ra)), 1);
    assert_eq!(block_changes(&drain(&mut rb)), 0);
    assert_eq!(t.worlds.get(Dim::Nether).get_block(8, 64, 8), st("netherrack", &[]));
    assert_eq!(t.worlds.overworld.get_block(8, 64, 8), ids::AIR);

    // Chat reaches every dimension.
    t.broadcast(Event::Chat("hi".into()));
    assert!(drain(&mut ra).iter().any(|e| matches!(**e, Event::Chat(_))));
    assert!(drain(&mut rb).iter().any(|e| matches!(**e, Event::Chat(_))));

    // `execute in` runs in another dimension; `/tp` from there brings `b` along.
    let out = t.console_command("execute in minecraft:the_nether run setblock 1 64 1 minecraft:glowstone", false);
    assert!(out.iter().any(|l| l.contains("Changed the block")), "{out:?}");
    assert_eq!(t.worlds.get(Dim::Nether).get_block(1, 64, 1), st("glowstone", &[]));
    assert_eq!(t.worlds.overworld.get_block(1, 64, 1), ids::AIR);
    t.console_command(&format!("execute in minecraft:the_nether run tp p{b} 3.5 65 3.5"), false);
    assert_eq!(changes(&drain(&mut rb)), vec![(Dim::Nether, false)]);
    assert_eq!(t.players[&b].snap.dim, Dim::Nether);
    // `a` sees `b` arrive.
    assert!(drain(&mut ra).iter().any(|e| matches!(&**e, Event::PlayerDimension(p) if p.id == b && p.dim == Dim::Nether)));
    // Selectors without a position see every dimension; the console's `/tp` (overworld)
    // brings a player back.
    t.console_command(&format!("tp p{a} 0.5 -60 0.5"), false);
    assert_eq!(changes(&drain(&mut ra)), vec![(Dim::Overworld, false)]);
    let out = t.console_command("execute if entity @a[name=p1000]", false);
    assert!(out.iter().any(|l| l.contains("passed")), "{out:?}");

    // Saved with its dimension, and a player who dies in the Nether respawns in the overworld.
    assert_eq!(t.players[&b].to_nbt().str("Dimension"), Some("minecraft:the_nether"));
    t.enter(Dim::Nether);
    t.players.get_mut(&b).unwrap().dead = true;
    t.respawn(b);
    assert_eq!(changes(&drain(&mut rb)), vec![(Dim::Overworld, true)]);
    assert_eq!(t.players[&b].snap.dim, Dim::Overworld);
    t.enter(Dim::Nether);
    assert_eq!(t.players.keys().count(), 0, "the Nether is empty again");

    // Ticking every level with players in different ones works.
    t.change_dimension(a, Dim::End, Pos { x: 100.5, y: 49.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    for _ in 0..3 {
        t.run_tick();
    }
    assert_eq!(t.worlds.get(Dim::End).game_time(), t.worlds.overworld.game_time(), "the End follows the overworld's game time");
}

#[test]
fn a_new_skin_reaches_every_dimension() {
    let mut t = sim("skins");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    t.change_dimension(b, Dim::Nether, Pos { x: 8.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    t.enter(Dim::Overworld);
    drain(&mut ra);
    drain(&mut rb);

    // The Bedrock form of a skin: others on Bedrock are told, Java players need not be.
    let skin: Arc<[u8]> = Arc::from(&b"pixels"[..]);
    t.set_skin(a, Some(skin.clone()), None);
    t.flush();
    let seen = |evs: Vec<Arc<Event>>| -> Vec<(bool, bool)> {
        evs.iter()
            .filter_map(|e| match &**e {
                Event::PlayerSkin { player, java, bedrock } if player.id == a => Some((*java, *bedrock)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(seen(drain(&mut rb)), vec![(false, true)], "a player in the Nether hears about it too");
    assert_eq!(seen(drain(&mut ra)), vec![(false, true)]);
    assert_eq!(t.players[&a].snap.skin.as_deref(), Some(&skin[..]), "later joiners get the new skin");

    // The signed Java form arrives later and leaves the Bedrock form alone.
    let signed: Arc<[crate::java::auth::Property]> = Arc::new([crate::java::auth::Property { name: "textures".into(), value: "v".into(), signature: Some("s".into()) }]);
    t.set_skin(a, None, Some(signed));
    t.flush();
    assert_eq!(seen(drain(&mut rb)), vec![(true, false)]);
    assert_eq!(t.players[&a].snap.properties.len(), 1);
    assert_eq!(t.players[&a].snap.skin.as_deref(), Some(&skin[..]));

    // Someone who left in the meantime is simply skipped.
    t.set_skin(9999, Some(skin), None);
    t.flush();
    assert!(seen(drain(&mut rb)).is_empty());
}
