//! Levels that tick side by side (apart.rs): the same worlds with one thread and with many.

use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::world::dim::Dim;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const DIMS: [Dim; 3] = [Dim::Overworld, Dim::Nether, Dim::End];

/// Somebody in level `d`.
fn join(s: &mut Sim, d: Dim, at: [f64; 3]) -> (i32, Rx) {
    s.enter(d);
    let before = s.players.total();
    s.enter(Dim::Overworld);
    let (id, rx) = super::environment_tests::join(s, at);
    assert_eq!(s.players.total(), before + 1, "somebody has their number");
    if d != Dim::Overworld {
        s.change_dimension(id, d, Pos { x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    }
    (id, rx)
}

/// (They are made up anew each time.)
fn without_uuids(s: &str) -> String {
    s.split_inclusive(|c: char| !c.is_ascii_hexdigit() && c != '-').map(|w| if w.len() >= 36 && w.matches('-').count() == 4 { "uuid," } else { w }).collect()
}

/// What a tick has come to, in lines.
fn picture(s: &mut Sim, tick: usize, heard: &mut [Rx], out: &mut Vec<String>) {
    out.push(format!("tick {tick} next id {} ({} times side by side, {} times the whole server)", s.next_id, s.sides.ticks, s.sides.reached));
    for d in DIMS {
        s.enter(d);
        let mut blocks = 0u64;
        for x in -24..24 {
            for z in -24..24 {
                for y in FLOOR - 2..FLOOR + 6 {
                    blocks = (blocks ^ s.world.get_block(x, y, z) as u64).wrapping_mul(0x100_0000_01b3).rotate_left(23);
                }
            }
        }
        out.push(format!("{d:?} dice {} blocks {blocks:x} time {}", fastrand::get_seed(), s.world.game_time()));
        for m in s.mobs.list.values() {
            out.push(format!("{d:?} {} {} {:?} {:?} {:?} {} {:?}", m.id, m.t.name, m.pos, m.vel, m.rng, m.health, m.target));
        }
        let mut rest: Vec<_> = s.entities.iter().map(|(id, e)| (*id, format!("{d:?} {id} {:?} {:?}", e.pos, e.vel))).collect();
        rest.sort();
        out.extend(rest.into_iter().map(|e| e.1));
    }
    s.enter(Dim::Overworld);
    let mut all: Vec<_> = s.players.all().map(|p| (p.snap.id, format!("{} {:?} {:?} {} {}", p.snap.id, p.snap.dim, p.snap.pos, p.health, p.xp_total))).collect();
    all.sort();
    out.extend(all.into_iter().map(|p| p.1));
    for (i, rx) in heard.iter_mut().enumerate() {
        while let Ok(e) = rx.try_recv() {
            let mut e = without_uuids(&format!("{e:?}"));
            if let Some((at, _)) = e.char_indices().nth(160) {
                e.truncate(at);
            }
            out.push(format!("player {i} hears {e}"));
        }
    }
}

const TICKS: usize = 120;

/// The floor that all three levels get here.
const FLOOR: i32 = 60;

struct Outcome {
    lines: Vec<String>,
    ticks: u64,
    reached: u64,
    died: usize,
}

/// Three levels where a bit of everything goes on.
fn three_worlds(name: &str, seed: u64, alone: bool, plugins: &[&str]) -> Option<Outcome> {
    const KINDS: [&str; 20] = [
        "pig", "cow", "sheep", "chicken", "zombie", "skeleton", "creeper", "spider", "villager", "iron_golem", "wolf", "bee", "wolf", "llama", "slime", "enderman", "wolf", "armor_stand", "blaze", "piglin",
    ];
    fastrand::seed(seed);
    let mut s: TestSim = sim(name);
    if !plugins.is_empty() {
        s.plugins = crate::plugin::Plugins::load(&crate::plugin::runtime_tests::settings_with(name, plugins)?).into();
        s.with_plugins(|rt, h| rt.enable_all(h));
    }
    let history = crate::history::open(&s.dir.join("history/test.db"), &crate::history::Settings::default()).unwrap();
    history.begin(None);
    s.handle(ToGame::KeepHistory(history.pen()));
    s.sides.alone = alone;
    s.sides.restless = true;
    s.blocks.never = alone;
    s.s.simulation_distance = 3;
    // (When mobs begin to spawn in a chunk depends on how fast the disk is.)
    s.rules.set("spawn_mobs", 0);
    s.rules.set("random_tick_speed", 20);
    s.rules.set("allow_entering_nether_using_portals", 1);
    let mut rng = mob::Rng::seeded(seed as i64 as _);
    let mut heard = Vec::new();
    let mut players = Vec::new();
    for d in DIMS {
        s.enter(d);
        s.eng.tick_all = false;
        // (Nobody waits for the disk or for new land: when it is there decides what goes on in it.)
        for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
            s.mobs.all_in_play((x, z));
            while !s.world.load_if_ready(crate::world::ChunkPos { x, z }) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        s.mobs.luck.never = alone;
        for x in -24..24i32 {
            for z in -24..24i32 {
                for y in FLOOR..FLOOR + 12 {
                    s.world.set_block(x, y, z, 0);
                }
                let edge = x == -24 || z == -24 || x == 23 || z == 23;
                s.world.set_block(x, FLOOR - 1, z, if edge { st("bedrock", &[]) } else { st("grass_block", &[]) });
                s.world.set_block(x, FLOOR - 2, z, st("bedrock", &[]));
                let state = match rng.int(50) {
                    _ if edge => "stone",
                    0 => "stone",
                    1 => "oak_fence",
                    2 => "water",
                    3 => "short_grass",
                    4 => "wheat",
                    _ => continue,
                };
                s.world.set_block(x, FLOOR, z, st(state, &[]));
            }
        }
    }
    for (i, d) in DIMS.into_iter().chain([Dim::Nether]).enumerate() {
        let (id, rx) = join(&mut s, d, [i as f64 * 3.0 - 4.5, FLOOR as f64, 0.5]);
        players.push((id, s.players.get(&id).unwrap().snap.uuid));
        heard.push(rx);
    }
    for d in DIMS {
        s.enter(d);
        for i in 0..40 {
            let at = [rng.int(40) as f64 - 19.5, FLOOR as f64 + 1.0, rng.int(40) as f64 - 19.5];
            let Some(id) = s.summon_nbt(KINDS[(i + seed as usize) % KINDS.len()], at, &Default::default()) else { continue };
            let m = s.mobs.list.get_mut(&id).unwrap();
            m.rng = mob::Rng::seeded(i as u64);
            if m.t.name == "wolf" && i % 3 > 0 {
                // Theirs, wherever they are.
                m.owner = Some(players[rng.int(4) as usize].1);
            }
        }
    }
    if seed % 2 == 0 {
        for line in ["team add red", "team add blue", "team modify red friendlyFire false", "team modify blue collisionRule never", "team join red @a[limit=2,sort=arbitrary]", "team join red @e[type=zombie]", "team join blue @e[type=pig]", "team join blue @e[type=skeleton]"] {
            s.console_command(line, false);
        }
        s.enter(Dim::Overworld);
        assert!(!s.no_teams());
    }
    let mut out = Outcome { lines: Vec::new(), ticks: 0, reached: 0, died: 0 };
    for tick in 0..TICKS {
        for d in DIMS {
            s.enter(d);
            let p = [rng.int(44) - 22, FLOOR + rng.int(2), rng.int(44) - 22];
            let at = [p[0] as f64 + 0.5, p[1] as f64 + 1.0, p[2] as f64 + 0.5];
            match rng.int(if (tick / 20) % 3 == 0 { 24 } else { 6 }) {
                0 => drop(s.set_block_flags(p, st("stone", &[]), 3)),
                1 => drop(s.set_block_flags(p, 0, 3)),
                2 => drop(s.set_block_flags(p, st("lava", &[]), 3)),
                3 => drop(s.set_block_flags(p, st("sand", &[]), 3)),
                4 => {
                    // It burns, and whoever owns it hears of its end.
                    if let Some(id) = s.mobs.list.values().find(|m| m.t.name == "wolf" && m.health > 1.0).map(|m| m.id) {
                        let m = s.mobs.list.get_mut(&id).unwrap();
                        (m.health, m.pos) = (1.0, m.pos);
                        let q = m.pos.map(|c| c.floor() as i32);
                        s.set_block_flags(q, st("lava", &[]), 3);
                    }
                }
                5 => {
                    // (Whose it is may well be in another level: the history has their name.)
                    let by = players[rng.int(4) as usize].0;
                    s.spawn_primed_tnt(at, Some(by), Some(20));
                }
                6 if tick > 60 => {
                    s.set_block_flags(p, st("nether_portal", &[]), 2);
                }
                7 if tick > 60 && d != Dim::End => {
                    s.set_block_flags(p, st("end_portal", &[]), 2);
                }
                8 => {
                    let owner = players[rng.int(4) as usize].1;
                    if let Some(id) = s.summon_nbt("ender_pearl", at, &Default::default()) {
                        let m = s.mobs.list.get_mut(&id).unwrap();
                        m.vel = [0.3, 0.4, 0.1];
                        if let Some(p) = mob::projectile::proj_mut(m) {
                            p.owner = Some(owner);
                        }
                    }
                }
                9 => {
                    let [x, y, z] = p;
                    s.console_command(&format!("execute in {} run setblock {x} {y} {z} minecraft:repeating_command_block{{auto:1b,Command:\"say I am here\"}}", d.key()), false);
                    s.enter(d);
                }
                10 => {
                    s.set_block_flags(p, st("redstone_block", &[]), 3);
                }
                11 => {
                    if let Some(id) = s.mobs.list.values().find(|m| m.health > 0.0 && m.t.name != "armor_stand").map(|m| m.id) {
                        s.mobs.list.get_mut(&id).unwrap().health = 0.5;
                    }
                }
                12 => {
                    let (by, owner) = players[rng.int(4) as usize];
                    if let Some(id) = s.summon_nbt("arrow", [at[0], at[1] + 2.0, at[2]], &Default::default()) {
                        let m = s.mobs.list.get_mut(&id).unwrap();
                        m.vel = [0.8, -0.1, 0.3];
                        if let Some(p) = mob::projectile::proj_mut(m) {
                            (p.owner, p.owner_id, p.owner_player) = (Some(owner), by, true);
                        }
                    }
                }
                13 if tick > 80 => {
                    // (Everybody online hears of it.)
                    let _ = s.summon_nbt("wither", at, &crate::nbt::Compound::of(vec![("Invul".into(), crate::nbt::Tag::Int(4))]));
                }
                14 => drop(s.set_block_flags(p, st("sculk_shrieker", &[("can_summon", "true")]), 3)),
                15 => drop(s.set_block_flags(p, st("sculk_sensor", &[]), 3)),
                16 => {
                    // Somebody who is far away by now has hit them.
                    let (by, uuid) = players[rng.int(4) as usize];
                    let now = s.world.game_time();
                    if let Some(id) = s.players.iter().map(|p| *p.0).min() {
                        s.players.get_mut(&id).unwrap().hurt_by_player = Some((by, now));
                    }
                    for m in s.mobs.list.values_mut().filter(|m| m.t.name == "pig" || m.t.name == "zombie") {
                        (m.last_hurt_by_player, m.last_hurt_by_player_time, m.health) = (Some((by, uuid)), 100, m.health.min(1.0));
                    }
                }
                _ => {}
            }
            // (No longer than a few ticks at a time.)
            if tick % 20 == 19 {
                for x in -22..22 {
                    for z in -22..22 {
                        for y in FLOOR..FLOOR + 3 {
                            let n = registry().block_of(s.world.get_block(x, y, z)).name;
                            if n.ends_with("command_block") || n.ends_with("_portal") {
                                s.set_block_flags([x, y, z], 0, 2);
                            }
                        }
                    }
                }
            }
        }
        for &(id, _) in &players {
            let step = [rng.int(5) - 2, rng.int(5) - 2];
            let Some(p) = s.players.get_mut(&id) else { continue };
            let pos = &mut p.snap.pos;
            (pos.x, pos.z) = ((pos.x + step[0] as f64 * 0.3).clamp(-21.0, 21.0), (pos.z + step[1] as f64 * 0.3).clamp(-21.0, 21.0));
        }
        s.run_tick();
        // (What was put away comes back when the disk has it: always in the next tick here.)
        for d in DIMS {
            s.enter(d);
            s.mob_store().wait_read();
        }
        picture(&mut s, tick, &mut heard, &mut out.lines);
    }
    // What the history has of it, in its order.
    let (tell, told) = std::sync::mpsc::channel();
    history.pen().ask(move |log| _ = tell.send(log.look(&Default::default(), 0, 1 << 20).map(|l| l.0)));
    let noted = told.recv().unwrap().unwrap();
    assert!(noted.iter().any(|l| l.with == "tnt"), "{} notes", noted.len());
    out.lines.extend(noted.iter().map(|l| format!("noted {} {} {} {} {:?} {} {} {}", l.id, l.who, l.with, l.dim, l.pos, l.kind, l.old, l.new)));
    (out.ticks, out.reached) = (s.sides.ticks, s.sides.reached);
    out.died = out.lines.iter().filter(|l| l.contains("Dies") || l.contains("Death")).count();
    Some(out)
}

fn same(seed: u64, a: &[String], b: &[String]) {
    let Some(at) = a.iter().zip(b).position(|(a, b)| a != b) else {
        assert_eq!(a.len(), b.len(), "seed {seed}");
        return;
    };
    let tick = a[..=at].iter().rfind(|l| l.starts_with("tick")).unwrap();
    panic!("seed {seed}, {tick}:\n{}\nagainst\n{}", a[at..].iter().take(4).cloned().collect::<Vec<_>>().join("\n"), b[at..].iter().take(4).cloned().collect::<Vec<_>>().join("\n"));
}

/// Three levels ticked by one thread and by many are the same three levels, and everybody hears
/// the same in the same order.
#[test]
fn levels_side_by_side_come_to_the_same_as_on_one_thread() {
    let (mut ticks, mut reached) = (0, 0);
    for seed in std::env::var("APART").map_or(1..3, |s| s.parse::<u64>().map_or(1..3, |n| n..n + 20)) {
        let one = three_worlds("apart-one", seed, true, &[]).unwrap();
        if std::env::var("AGAIN").is_ok() {
            same(seed, &one.lines, &three_worlds("apart-again", seed, true, &[]).unwrap().lines);
        }
        let many = three_worlds("apart-many", seed, false, &[]).unwrap();
        same(seed, &one.lines, &many.lines);
        eprintln!("seed {seed}: {} of {TICKS} ticks side by side, {} times a level took the whole server, {} lines", many.ticks, many.reached, many.lines.len());
        ticks += many.ticks;
        reached += many.reached;
    }
    assert!(ticks > 60, "only {ticks} ticks went side by side");
    assert!(reached > 0, "no level ever needed the whole server");
}

/// The same with plugins, which every level can only have in its turn.
#[test]
fn levels_with_plugins_come_to_the_same_as_on_one_thread() {
    let all = std::env::var("APART_PLUGINS").unwrap_or("hello,graves,masks".into());
    let all: Vec<&str> = all.split(',').collect();
    let Some(one) = three_worlds("apart-plugins-one", 5, true, &all) else { return };
    let many = three_worlds("apart-plugins-many", 5, false, &all).unwrap();
    same(5, &one.lines, &many.lines);
    eprintln!("{} of {TICKS} ticks side by side, {} times a level took the whole server", many.ticks, many.reached);
    assert!(many.ticks > 0);
}
