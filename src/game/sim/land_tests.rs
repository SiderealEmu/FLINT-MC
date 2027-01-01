//! Waiting for land (land.rs), in a world with a generator: the game loop never does, those
//! who need the land do.

use super::redstone_tests::{sim_of, st};
use super::*;
use crate::world::GenOptions;
use crate::world::dim::Dim;
use tokio::sync::{mpsc, oneshot};

type Rx = mpsc::UnboundedReceiver<Arc<Event>>;

fn new_world(name: &str) -> Option<redstone_tests::TestSim> {
    new_world_by(2, name)
}

fn new_world_by(threads: usize, name: &str) -> Option<redstone_tests::TestSim> {
    new_world_of("12345", threads, name)
}

fn new_world_of(seed: &str, threads: usize, name: &str) -> Option<redstone_tests::TestSim> {
    if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
        eprintln!("skipped: no vanilla data");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("flint-land-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let opts = GenOptions { structures: false, level_type: "normal".into(), seed: seed.into(), threads, far: None, generator_settings: None };
    let mut t = sim_of(World::open_with(&dir, 1, 256, &opts).unwrap(), dir);
    t.eng.tick_all = false;
    t.land.all_wait = false;
    Some(t)
}

/// Everybody's land is looked after once in five seconds, a few players at a time. Turns that were missed are made up
/// for, and nobody has two of them at once.
#[test]
fn land_is_looked_after_in_turns() {
    use super::land::Turns;
    let ms = std::time::Duration::from_millis;
    let (mut turns, mut rng) = (Turns::begin(), fastrand::Rng::with_seed(7));
    let (mut at, mut whole) = (0, Vec::new());
    let mut looked: Vec<Vec<u64>> = vec![Vec::new(); 60];
    while at < 60_000 {
        let due = turns.due_after(ms(at));
        let mut now = 0;
        for (_, l) in looked.iter_mut().enumerate().filter(|(id, _)| Turns::of(*id as i32, &due)) {
            l.push(at);
            now += 1;
        }
        assert!(now <= 9, "{now} of 60 at once");
        if Turns::whole(&due) {
            whole.push(at);
        }
        at += 250 + rng.u64(0..200);
    }
    for l in looked.iter().chain([&whole]) {
        assert!(l[0] <= 5_000 && (11..=12).contains(&l.len()), "{l:?}");
        assert!(l.windows(2).all(|w| (4_400..=5_600).contains(&(w[1] - w[0]))), "{l:?}");
    }
    // Nobody was there for an hour.
    let due = turns.due_after(ms(3_600_000));
    assert!(due.end - due.start == 20 && Turns::whole(&due) && (-30..30).all(|id| Turns::of(id, &due)));
    assert_eq!(turns.due_after(ms(3_600_249)).count(), 0);
    assert_eq!(turns.due_after(ms(3_600_250)).count(), 1);
}

/// Ticks until `done`, and says how many ticks that took. Nothing may wait in them.
fn until(t: &mut Sim, what: &str, mut done: impl FnMut(&Sim) -> bool) -> u32 {
    let (began, waits) = (std::time::Instant::now(), waits(t));
    for n in 0.. {
        t.let_through();
        t.run_tick();
        assert_eq!(self::waits(t), waits, "the game stood still: {what}");
        if done(t) {
            return n;
        }
        assert!(began.elapsed() < Duration::from_secs(300), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
    unreachable!()
}

/// How often anything waited for a chunk so far.
fn waits(t: &Sim) -> u32 {
    Dim::all().filter_map(|d| t.worlds.opened(d)).map(|w| w.waits()).sum()
}

fn join(t: &mut Sim, name: &str) -> (i32, Rx) {
    let (tx, rx) = mpsc::unbounded_channel();
    let (reply, mut answer) = oneshot::channel();
    let uuid = uuid::Uuid::from_u128(name.len() as u128);
    let msg = ToGame::Join {
        uuid,
        name: name.into(),
        edition: Edition::Java,
        properties: Arc::new([]),
        bedrock: None,
        skin: None,
        ip: None,
        saved: None,
        resume: None,
        tx: tx.into(),
        reply,
    };
    assert!(t.hold_back(msg).is_none(), "the land around the spawn is not there yet");
    assert!(t.land.at_the_door() && t.players.nobody());
    let mut id = None;
    until(t, "joining", |_| {
        if let Ok(Ok(info)) = answer.try_recv() {
            id = Some(info.id);
        }
        id.is_some()
    });
    (id.unwrap(), rx)
}

fn say(t: &mut Sim, msg: ToGame) -> bool {
    match t.hold_back(msg) {
        Some(msg) => {
            t.handle(msg);
            true
        }
        None => false,
    }
}

fn at(t: &Sim, id: i32) -> (Dim, [f64; 3]) {
    let p = &t.players[&id].snap;
    (p.dim, [p.pos.x, p.pos.y, p.pos.z])
}

/// Plugins that look at land that is still to be made see air, and have nobody wait for it.
#[test]
fn a_plugin_that_looks_far_away_holds_nobody_up() {
    use crate::plugin::{BlockPos, Dimension, Host};
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    let Some(mut t) = new_world("look") else { return };
    let (_, _rx) = join(&mut t, "someone");
    let far = BlockPos { dimension: Dimension::Overworld, x: 7000, y: -64, z: 7000 };
    let began = waits(&t);
    assert_eq!(Host::get_block(&mut *t, far), "minecraft:air");
    assert_eq!(waits(&t), began);
    // It is on its way then, and there when somebody looks again a little later.
    until(&mut t, "land a plugin looked at", |s| s.world.is_loaded(ChunkPos::of_block(far.x, far.z)));
    assert_eq!(Host::get_block(&mut *t, far), "minecraft:bedrock");
    assert_eq!(waits(&t), began);
}

#[test]
fn nobody_waits_but_who_needs_the_land() {
    // (Players are saved on other threads.)
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    let Some(mut t) = new_world("tp") else { return };
    // (The world spawn was looked for at the start: go where nothing is yet.)
    t.console_command("setworldspawn 5000 80 5000", false);
    let (a, mut ra) = join(&mut t, "someone");
    let (_, [x, _, z]) = at(&t, a);
    assert!((x - 5000.0).abs() < 1.0 && (z - 5000.0).abs() < 1.0, "around the world spawn: {x} {z}");

    // Far away: the player stands still until the land is there, then does what the client said.
    let began = waits(&t);
    t.console_command("tp someone -3000 200 3000", false);
    assert!(!t.has_land(a));
    let age = t.players[&a].age;
    assert!(!say(&mut t, ToGame::Chat { id: a, msg: "here".into(), signed: None }), "said when the land is there");
    assert!(!say(&mut t, ToGame::Sneak { id: a, sneaking: true }), "and everything after it");
    t.run_tick();
    assert_eq!(t.players[&a].age, age, "no turn without land");
    assert_eq!(waits(&t), began);
    let ticks = until(&mut t, "land after /tp", |t| t.players[&a].env.sneaking);
    assert!(ticks > 0, "it took a moment");
    let heard = std::iter::from_fn(|| ra.try_recv().ok()).any(|e| format!("{e:?}").contains("here"));
    assert!(heard, "in the order it was said");

    // Death, and a spawn point far away without a bed.
    t.console_command("setworldspawn 9000 80 -9000", false);
    t.console_command("kill someone", false);
    assert!(!say(&mut t, ToGame::Respawn { id: a }));
    until(&mut t, "respawning", |t| !t.players[&a].dead);
    let (_, [x, _, z]) = at(&t, a);
    assert!((x - 9000.0).abs() < 1.0 && (z + 9000.0).abs() < 1.0, "{x} {z}");
    assert!(t.has_land(a));
}

/// What generation left to do in a chunk (water that starts to flow, shapes at its edge) is done
/// when somebody sees it or it ticks, not because something looked at a block there: what flows
/// out could bring in the next chunk, and so on.
#[test]
fn land_only_looked_at_stays_as_it_was_made() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    let Some(mut t) = new_world("still") else { return };
    // (312, 312) is the chunk in the middle.
    for x in 308..=316 {
        for z in 308..=316 {
            t.world.get_block(x * 16, 60, z * 16);
        }
    }
    let left = |t: &Sim| {
        let mut l: Vec<_> = t.world.here().post_pending.lock().iter().map(|c| (c.x, c.z)).filter(|&(x, z)| (308..=316).contains(&x) && (308..=316).contains(&z)).collect();
        l.sort_unstable();
        l
    };
    let before = left(&t);
    assert!(before.len() > 20, "most land has some: {before:?}");
    for _ in 0..5 {
        t.run_tick();
    }
    assert_eq!(left(&t), before);
    assert!(!t.world.is_loaded(ChunkPos { x: 306, z: 312 }), "nothing went on beyond it");
    // Held by a ticket the chunk ticks, and those right beside it: they are done, no others.
    t.console_command("forceload add 4992 4992", false);
    for _ in 0..5 {
        t.run_tick();
    }
    let after: Vec<_> = before.iter().copied().filter(|&(x, z): &(i32, i32)| (x - 312).abs() > 1 || (z - 312).abs() > 1).collect();
    assert!(after.len() < before.len());
    assert_eq!(left(&t), after);
}

/// The spawn of this seed is on a tree, in vanilla too. Where plugins shape the land nobody
/// appears up there, and nothing waits while the place on the ground is found.
#[test]
fn a_spawn_on_a_tree_is_brought_down() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    // (Made by one worker: with more, whether that tree stands goes by which of two neighbouring
    // chunks is made first.)
    let Some(mut t) = new_world_by(1, "tree") else { return };
    let below = |t: &Sim, [x, y, z]: [i32; 3]| registry().block_of(t.worlds.overworld.get_block(x, y - 1, z)).name;
    let old = t.world.spawn_as_set();
    assert!(below(&t, old.pos).ends_with("_leaves"), "{old:?} on {}", below(&t, old.pos));
    t.world.search_spawn();
    assert_eq!(t.world.spawn_as_set(), old, "vanilla's land, vanilla's spawn");

    t.world.want_safe_spawns(true);
    t.rules.set("respawn_radius", 10);
    let (a, _ra) = join(&mut t, "someone");
    for n in 0..20 {
        let (_, [x, y, z]) = at(&t, a);
        let p = [x, y, z].map(|c| c.floor() as i32);
        let on = below(&t, p);
        assert!(!on.ends_with("_leaves") && !on.ends_with("_log"), "{p:?} on {on}");
        if n % 7 == 3 {
            // Somewhere nothing is made yet.
            t.console_command(&format!("setworldspawn {} 80 -9000", n * 1000), false);
        }
        t.console_command("kill someone", false);
        if say(&mut t, ToGame::Respawn { id: a }) {
            continue;
        }
        until(&mut t, "respawning", |t| !t.players[&a].dead);
    }

    t.world.set_spawn(old);
    t.world.search_spawn();
    let now = t.world.spawn_as_set();
    assert!(now.pos[1] < old.pos[1] && !below(&t, now.pos).ends_with("_leaves"), "{now:?}");
}

#[test]
fn portals_wait_for_the_far_side() {
    let Some(mut t) = new_world("portals") else { return };
    let (a, _ra) = join(&mut t, "traveller");
    t.console_command("gamemode creative traveller", false);
    t.console_command("gamerule players_nether_portal_creative_delay 0", false);
    t.console_command("tp traveller 2000.5 151 2000.5", false);
    until(&mut t, "land for the portal", |t| t.has_land(a));
    // An item and a player in a portal nobody has used yet.
    let frame = |t: &mut Sim, at: [i32; 3]| {
        for y in 0..3 {
            for x in 0..2 {
                t.set_block_flags([at[0] + x, at[1] + y, at[2]], st("nether_portal", &[("axis", "x")]), update::fl::CLIENTS | update::fl::KNOWN_SHAPE);
            }
        }
    };
    frame(&mut t, [2000, 151, 2000]);
    let before = waits(&t);
    let item = t.spawn_entity([2000.5, 151.2, 2000.5], [0.0; 3], Body::Item { stack: crate::game::item::ItemStack::new(1, 1), pickup_delay: NEVER_PICKED_UP });
    t.simple_in_portal(item, crate::game::player::PortalKind::Nether, [2000, 151, 2000]);
    t.player_in_portal(a, crate::game::player::PortalKind::Nether, [2000, 151, 2000]);
    t.player_portal_tick(a);
    assert!(t.players[&a].portal.trip.is_some(), "on the way");
    assert!(t.held_by_portal(item));
    let ticks = until(&mut t, "the far side", |t| at(t, a).0 == Dim::Nether);
    assert!(ticks > 0 && !t.held_by_portal(item));
    until(&mut t, "the land around the exit", |t| t.has_land(a));
    until(&mut t, "the item's turn", |t| t.dim() == Dim::Overworld && !t.entities.contains_key(&item));
    assert_eq!(waits(&t), before);
}

/// The first animals of new land are the same by day, by night and in a storm. Where there is no grass (a polar bear
/// on ice), they look at how bright it is. Seed and place are from a world that vanilla opened at midnight.
#[test]
fn new_land_has_its_animals_at_night_too() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _in = rt.enter();
    let Some(mut t) = new_world_of("-1892638645023506461", 2, "night") else { return };
    for line in ["time set midnight", "weather thunder", "gamerule spawn_mobs true"] {
        t.console_command(line, false);
    }
    until(&mut t, "a dark night", |t| t.sky_darken() == 11);
    // (So that the bear stays where it was put.)
    t.console_command("tick freeze", false);
    t.console_command("forceload add -2960 -3232", false);
    until(&mut t, "a chunk's entities", |t| t.entities_loaded((-185, -202)));
    let bears: Vec<_> = t.mobs.list.values().filter(|m| m.t.name == "polar_bear").map(|m| m.pos).collect();
    assert!(bears.contains(&[-2952.0, 63.0, -3228.0]), "{bears:?}");
}
