//! Levels that tick side by side (apart.rs): the same worlds with one thread and with many.

use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::world::dim::Dim;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A place where a bit of everything goes on: its level, and its middle.
type Place = (Dim, [i32; 2]);

/// One in each level.
const LEVELS: &[Place] = &[(Dim::Overworld, [0, 0]), (Dim::Nether, [0, 0]), (Dim::End, [0, 0])];

/// Far from each other in one level, and one in another (areas.rs).
const AREAS: &[Place] = &[(Dim::Overworld, [0, 0]), (Dim::Overworld, [1200, 64]), (Dim::Overworld, [-320, -1600]), (Dim::Nether, [0, 0]), (Dim::Overworld, [16, 1040])];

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

/// How a world is ticked.
#[derive(Clone, Copy, PartialEq)]
struct Way {
    /// On one thread.
    alone: bool,
    /// Levels stay in their areas between two ticks, as they do in the game. (Else they are put
    /// together each time.)
    stays: bool,
    /// An advancement asks about everybody every tick.
    asks: bool,
}

/// All of a level becomes the active one, or only the area that has a place.
fn go(s: &mut Sim, (d, [mx, mz]): Place, way: Way) {
    if !way.stays || !s.scattered(d) {
        return s.enter(d);
    }
    let split = s.worlds.get(d).split().unwrap();
    let of = |x: i32, z: i32| split.area(crate::world::ChunkPos::of_block(mx + x, mz + z));
    let area = of(0, 0);
    // (All that is done there goes on within 32 blocks of its middle.)
    if [(-32, -32), (-32, 32), (32, -32), (32, 32)].iter().all(|c| of(c.0, c.1) == area) { s.enter_area(d, area) } else { s.enter(d) }
}

/// Something is done to a level from outside: the dice for it are not those of the level or area.
fn by_itself<R>(s: &mut Sim, dice: u64, f: impl FnOnce(&mut Sim) -> R) -> R {
    let (at, scattered) = (s.place(), s.scattered(s.dim()));
    let was = (fastrand::get_seed(), std::mem::replace(&mut s.mobs.rng, mob::Rng::seeded(dice as i64 as _)));
    fastrand::seed(dice);
    let r = f(s);
    // (What it changed is told right away.)
    s.flush();
    let joined = scattered != s.scattered(at.0);
    assert!(!joined || s.plugins.running() || !s.all_at_home(at.0), "the level was put together for it");
    s.go_back(at);
    fastrand::seed(was.0);
    // (The dice of a level are those of its first area.)
    if !joined || at.1 == 0 {
        s.mobs.rng = was.1;
    }
    r
}

/// What was done between two ticks may have been told to all of a level or to those near it:
/// connections pass over what is too far away.
fn hear_no_more(s: &Sim, d: Dim, at: [f64; 3], players: &[(i32, Uuid)], heard: &mut [Rx]) {
    for ((id, _), rx) in players.iter().zip(heard) {
        let near = s.players.get(id).is_some_and(|p| p.snap.dim == d && (p.feet()[0] - at[0]).abs().max((p.feet()[2] - at[2]).abs()) < 200.0);
        while !near && rx.try_recv().is_ok() {}
    }
}

/// Furnaces and the hoppers over and under them.
fn machines([mx, mz]: [i32; 2]) -> impl Iterator<Item = [i32; 3]> {
    (0..4).flat_map(move |i| (0..3).map(move |y| [mx - 20 + 2 * i, FLOOR + 6 + y, mz - 20]))
}

/// What a tick has come to, in lines.
fn picture(s: &mut Sim, places: &[Place], way: Way, tick: usize, heard: &mut [Rx], out: &mut Vec<String>) {
    out.push(format!("tick {tick} next id {} ({} times side by side, {} times the whole server)", s.next_id, s.sides.ticks, s.sides.reached));
    // (`BLOCKS=<tick>`: which ones.)
    let all_blocks = std::env::var("BLOCKS").is_ok_and(|t| t.parse() == Ok(tick));
    for &(d, [mx, mz]) in places {
        go(s, (d, [mx, mz]), way);
        let mut blocks = 0u64;
        for x in mx - 24..mx + 24 {
            for z in mz - 24..mz + 24 {
                for y in FLOOR - 2..FLOOR + 6 {
                    blocks = (blocks ^ s.world.get_block(x, y, z) as u64).wrapping_mul(0x100_0000_01b3).rotate_left(23);
                    if all_blocks {
                        out.push(format!("{d:?} {x} {y} {z} {}", super::redstone_tests::state_string(s.world.get_block(x, y, z))));
                    }
                }
            }
        }
        out.push(format!("{d:?} {mx} {mz} blocks {blocks:x} time {}", s.world.game_time()));
        for p in machines([mx, mz]) {
            out.push(format!("{d:?} {p:?} holds {:?}", s.block_entity_view(p)));
        }
    }
    for d in Dim::all().filter(|d| places.iter().any(|p| p.0 == *d)) {
        if !way.stays {
            s.enter(d);
        }
        let mut dice = Vec::new();
        s.in_each_area(d, |_| dice.push(fastrand::get_seed()));
        if let Some(Some(a)) = s.areas.get(d.index()) {
            if a.here.is_none() {
                dice.extend(a.parts.iter().flatten().map(|l| l.dice));
            }
            out.push(format!("{d:?} areas {:?} dice {dice:?}", a.taken()));
        } else {
            out.push(format!("{d:?} dice {dice:?}"));
        }
        let mut rest = Vec::new();
        for (mobs, others) in s.lists_of(d) {
            rest.extend(mobs.values().map(|m| (m.id, format!("{d:?} {} {} {:?} {:?} {:?} {} {:?}", m.id, m.t.name, m.pos, m.vel, m.rng, m.health, m.target))));
            rest.extend(others.keys().map(|&id| (id, others.as_now(id).unwrap())).map(|(id, e)| (id, format!("{d:?} {id} {:?} {:?}", e.pos, e.vel))));
        }
        rest.sort();
        out.extend(rest.into_iter().map(|e| e.1));
    }
    s.enter_lightly(Dim::Overworld);
    let mut all: Vec<_> = s.players.all().map(|p| (p.snap.id, format!("{} {:?} {:?} {} {}", p.snap.id, p.snap.dim, p.snap.pos, p.health, p.xp_total))).collect();
    all.sort();
    out.extend(all.into_iter().map(|p| p.1));
    for (i, rx) in heard.iter_mut().enumerate() {
        // (Told in the order of the structures' UUIDs.)
        let mut shades = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if matches!(&*e, Event::Shade(_)) {
                shades.push(format!("player {i} hears {}", without_uuids(&format!("{e:?}"))));
                continue;
            }
            let mut e = without_uuids(&format!("{e:?}"));
            if e.starts_with("Cmd(Advancements") {
                // (The time of day at which something was earned.)
                e.truncate(e.find(", progress: ").unwrap_or(e.len()));
            }
            if let Some((at, _)) = e.char_indices().nth(160) {
                e.truncate(at);
            }
            out.push(format!("player {i} hears {e}"));
        }
        shades.sort();
        out.append(&mut shades);
    }
}

const TICKS: usize = 120;

/// The floor that all three levels get here.
const FLOOR: i32 = 60;

struct Outcome {
    lines: Vec<String>,
    ticks: u64,
    reached: u64,
    /// The most areas that a level was in.
    areas: usize,
    died: usize,
}

/// Places where a bit of everything goes on.
fn places(places: &[Place], name: &str, seed: u64, way: Way, plugins: &[&str]) -> Option<Outcome> {
    let alone = way.alone;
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
    (s.sides.split_small, s.sides.restless) = (true, true);
    s.land.looks_up_at_once = true;
    // (Players have numbers from 1000 on here.)
    s.next_id = 5000;
    if way.asks {
        s.run_tick();
        let every = r#"{"criteria": {"x": {"trigger": "tick"}}, "rewards": {"function": "a:again"}}"#;
        let again = "advancement revoke @s only a:every\nscoreboard players add @s asked 1\nexecute as @e[type=pig,distance=..9] run effect give @s speed 1\n";
        super::tag_tests::write_pack(&s, "p", &[("a/advancement/every.json", every), ("a/function/again.mcfunction", again)]);
        for line in ["scoreboard objectives add asked dummy", "datapack list", "datapack enable \"file/p\""] {
            s.console_command(line, false);
        }
    }
    s.blocks.never = alone;
    s.s.simulation_distance = 3;
    // (Nobody looks past the land that is loaded here.)
    s.s.view_distance = 5;
    // (When mobs begin to spawn in a chunk depends on how fast the disk is.)
    s.rules.set("spawn_mobs", 0);
    s.rules.set("random_tick_speed", 20);
    s.rules.set("allow_entering_nether_using_portals", 1);
    let mut rng = mob::Rng::seeded(seed as i64 as _);
    let mut heard = Vec::new();
    let mut players = Vec::new();
    for &(d, [mx, mz]) in places {
        s.enter(d);
        s.eng.tick_all = false;
        // (Nobody waits for the disk or for new land: when it is there decides what goes on in it.)
        for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x + (mx >> 4), z + (mz >> 4)))) {
            s.mobs.all_in_play((x, z));
            while !s.world.load_if_ready(crate::world::ChunkPos { x, z }) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        s.mobs.luck.never = alone;
        for (x, z) in (-24..24).flat_map(|x| (-24..24).map(move |z| (x, z))) {
            {
                let edge = x == -24 || z == -24 || x == 23 || z == 23;
                let (x, z) = (x + mx, z + mz);
                for y in FLOOR..FLOOR + 12 {
                    s.world.set_block(x, y, z, 0);
                }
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
        for (p, spec) in machines([mx, mz]).zip([
            "hopper{Items:[]}",
            r#"furnace{Items:[{Slot:1b,id:"minecraft:stick",count:9}]}"#,
            r#"hopper{Items:[{Slot:0b,id:"minecraft:raw_iron",count:40}]}"#,
        ].into_iter().cycle()) {
            s.command_setblock(p, spec);
        }
    }
    for (i, &(d, [mx, mz])) in places.iter().chain([&places[1]]).enumerate() {
        let (id, rx) = join(&mut s, d, [i as f64 * 3.0 - 4.5 + mx as f64, FLOOR as f64, 0.5 + mz as f64]);
        let p = s.players.get_mut(&id).unwrap();
        for (slot, (what, n)) in [("oak_planks", 64), ("iron_sword", 1), ("lever", 16), ("bone_meal", 64), ("bow", 1), ("arrow", 64), ("snowball", 16), ("bread", 8), ("hopper", 9)].into_iter().enumerate() {
            p.inv.set(slot, ItemStack::new(items::item_id(what).unwrap(), n));
        }
        players.push((id, p.snap.uuid));
        heard.push(rx);
        if way.asks {
            s.adv_join(id);
        }
    }
    let who = players.len() as i32;
    for &(d, [mx, mz]) in places {
        s.enter(d);
        for i in 0..40 {
            let at = [(rng.int(40) + mx) as f64 - 19.5, FLOOR as f64 + 1.0, (rng.int(40) + mz) as f64 - 19.5];
            let Some(id) = s.summon_nbt(KINDS[(i + seed as usize) % KINDS.len()], at, &Default::default()) else { continue };
            let m = s.mobs.list.get_mut(&id).unwrap();
            m.rng = mob::Rng::seeded(i as u64);
            if m.t.name == "wolf" && i % 3 > 0 {
                // Theirs, wherever they are.
                m.owner = Some(players[rng.int(who) as usize].1);
            }
        }
        // What a plugin shows to everybody, to nobody, or to one player, wherever they are.
        for i in 0..12 {
            let at = [mx as f64 - 17.5 + 3.0 * i as f64, FLOOR as f64 + 3.0, mz as f64 + 9.5];
            let id = s.summon_nbt("item_display", at, &Default::default()).unwrap();
            let only = players.get(i % (players.len() + 1)).map(|p| p.1).filter(|_| i != 3);
            if i > 0 {
                s.mobs.list.get_mut(&id).unwrap().seen_by = Some(only.into_iter().collect());
            }
        }
    }
    if seed % 2 == 1 {
        // A floor that comes up under whoever is there, with one that nobody can stand on.
        use crate::plugin::{Host, Location, StructureBlock, StructureMotion, Vec3};
        for &(d, [mx, mz]) in places {
            let v = |y: f64| Vec3 { x: 0.0, y, z: 0.0 };
            for (i, solid) in [true, false].into_iter().enumerate() {
                let blocks: Vec<_> = (0..25).map(|i| StructureBlock { x: i % 5, y: 0, z: i / 5, block: "minecraft:oak_planks".into() }).collect();
                let at = Location { dimension: super::plugins::api_dim(d), x: mx as f64 - 1.5, y: FLOOR as f64 - 0.5 + 6.0 * i as f64, z: mz as f64 - 1.5, yaw: 0.0, pitch: 0.0 };
                let id = Host::spawn_structure(&mut *s, &blocks, at).unwrap();
                Host::set_structure_solid(&mut *s, id, solid).unwrap();
                Host::drive_structure(&mut *s, id, StructureMotion { velocity: v(0.02), axis: v(1.0), degrees: 0.5 }).unwrap();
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
    let mut out = Outcome { lines: Vec::new(), ticks: 0, reached: 0, areas: 0, died: 0 };
    for tick in 0..TICKS {
        for &(d, [mx, mz]) in places {
            let dice = rng.int(1 << 30) as u64;
            let what = rng.int(if (tick / 20) % 3 == 0 { 24 } else { 6 });
            if what == 9 {
                // (Commands have all of a level.)
                s.all_whole();
            }
            go(&mut s, (d, [mx, mz]), way);
            by_itself(&mut s, dice, |s| {
            // (The first of a kind within the place.)
            let first = |s: &Sim, f: &dyn Fn(&mob::Mob) -> bool| s.mobs.list.values().filter(|m| (m.pos[0] - mx as f64).abs().max((m.pos[2] - mz as f64).abs()) < 30.0 && f(m)).map(|m| m.id).min();
            let p = [rng.int(44) - 22 + mx, FLOOR + rng.int(2), rng.int(44) - 22 + mz];
            let at = [p[0] as f64 + 0.5, p[1] as f64 + 1.0, p[2] as f64 + 0.5];
            match what {
                0 => drop(s.set_block_flags(p, st("stone", &[]), 3)),
                1 => drop(s.set_block_flags(p, 0, 3)),
                2 => drop(s.set_block_flags(p, st("lava", &[]), 3)),
                3 => drop(s.set_block_flags(p, st("sand", &[]), 3)),
                4 => {
                    // It burns, and whoever owns it hears of its end.
                    if let Some(id) = first(s, &|m| m.t.name == "wolf" && m.health > 1.0) {
                        let m = s.mobs.list.get_mut(&id).unwrap();
                        (m.health, m.pos) = (1.0, m.pos);
                        let q = m.pos.map(|c| c.floor() as i32);
                        s.set_block_flags(q, st("lava", &[]), 3);
                    }
                }
                5 => {
                    // (Whose it is may well be in another level: the history has their name.)
                    let by = players[rng.int(who) as usize].0;
                    s.spawn_primed_tnt(at, Some(by), Some(20));
                }
                // (Only to land that is there: new land comes when it is done.)
                6 if tick > 60 && [mx, mz] == [0, 0] => {
                    s.set_block_flags(p, st("nether_portal", &[]), 2);
                }
                7 if tick > 60 && d != Dim::End && places.iter().any(|p| p.0 == Dim::End) => {
                    s.set_block_flags(p, st("end_portal", &[]), 2);
                }
                8 => {
                    let owner = players[rng.int(who) as usize].1;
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
                }
                10 => {
                    s.set_block_flags(p, st("redstone_block", &[]), 3);
                }
                11 => {
                    if let Some(id) = first(s, &|m| m.health > 0.0 && m.t.name != "armor_stand") {
                        s.mobs.list.get_mut(&id).unwrap().health = 0.5;
                    }
                }
                12 => {
                    let (by, owner) = players[rng.int(who) as usize];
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
                    let (by, uuid) = players[rng.int(who) as usize];
                    if let Some(id) = s.players.within_reach().filter(|p| p.snap.dim == d).map(|p| p.snap.id).min() {
                        s.players.get_mut(&id).unwrap().hurt_by_player = Some((uuid, 100));
                    }
                    for m in s.mobs.list.values_mut().filter(|m| (m.t.name == "pig" || m.t.name == "zombie") && (m.pos[0] - mx as f64).abs().max((m.pos[2] - mz as f64).abs()) < 30.0) {
                        (m.last_hurt_by_player, m.last_hurt_by_player_time, m.health) = (Some((by, uuid)), 100, m.health.min(1.0));
                    }
                }
                // Land as it was the first time. (When it is made is up to other threads, and in the Nether
                // also which chunk is the first to put its plants beside those of the next.)
                17 if s.plugins.running() && d != Dim::Nether => {
                    let corner = |y: i32, side: i32| plugins::api_pos([p[0] + side, FLOOR + y, p[2] + side], d);
                    s.plug_renew_land("hello", corner(-1, -12), corner(8, 12), false).unwrap();
                    let new = s.plugins.renewals.last().unwrap();
                    while !new.left.iter().all(|c| new.land.has(*c)) {
                        assert_eq!(new.land.failed(), None);
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                _ => {}
            }
            // (No longer than a few ticks at a time.)
            if tick % 20 == 19 {
                for x in mx - 22..mx + 22 {
                    for z in mz - 22..mz + 22 {
                        for y in FLOOR..FLOOR + 3 {
                            let n = registry().block_of(s.world.get_block(x, y, z)).name;
                            if n.ends_with("command_block") || n.ends_with("_portal") {
                                s.set_block_flags([x, y, z], 0, 2);
                            }
                        }
                    }
                }
            }
            });
            hear_no_more(&s, d, [mx as f64, 0.0, mz as f64], &players, &mut heard);
        }
        // What players do themselves.
        for &(id, _) in &players {
            let (what, dice) = (rng.int(40), rng.int(1 << 30) as u64);
            let off = [rng.int(5) - 2, rng.int(3) - 1, rng.int(5) - 2];
            let (slot, face, near) = (rng.int(9) as u8, rng.int(6) as u8, rng.int(4) as usize);
            let Some(p) = s.players.get(&id) else { continue };
            let (d, at) = (p.snap.dim, p.feet());
            let b: [i32; 3] = std::array::from_fn(|i| at[i].floor() as i32 + off[i]);
            if s.scattered(d) && s.home_of(id).is_none() {
                s.enter(d);
            } else if way.stays {
                s.enter_player(id);
            } else {
                s.enter(d);
            }
            let mut mobs: Vec<(i64, i32)> = s.mobs.list.values().map(|m| ((0..3).map(|i| ((m.pos[i] - at[i]) * 16.0) as i64).map(|v| v * v).sum(), m.id)).filter(|m| m.0 < 1024).collect();
            mobs.sort_unstable();
            let target = mobs.get(near).map(|m| m.1);
            let seq = tick as i32;
            let [x, y, z] = b;
            let msg = match (what, target) {
                (0..4, _) => ToGame::SelectSlot { id, slot },
                (4, _) => ToGame::DropHeld { id, all: false },
                (5 | 6, _) => ToGame::Dig { id, action: Dig::Start, x, y, z, face, seq },
                (7 | 8, _) => ToGame::Dig { id, action: Dig::Finish, x, y, z, face, seq },
                (9..14, _) => ToGame::UseItemOn { id, hand: 0, x, y: y - 1, z, face: 1, cursor: [0.5, 1.0, 0.5], sneaking: what == 9, seq },
                (14..17, _) => ToGame::UseItem { id, hand: 0, seq },
                (17, _) => ToGame::ReleaseUse { id },
                (18..23, Some(target)) => ToGame::Attack { id, target },
                (23..25, Some(target)) => ToGame::InteractEntity { id, target, hand: 0, at: [0.0; 3] },
                (25, _) => ToGame::Swing { id, reset: false },
                (26, _) => ToGame::Sneak { id, sneaking: near > 1 },
                (27, _) => ToGame::Click { id, window: 0, state_id: 0, slot: 36 + slot as i16, button: 0, mode: 0 },
                (28, _) => ToGame::Chat { id, msg: format!("tick {tick}"), signed: None },
                (29, _) => ToGame::CloseScreen { id },
                (30 | 31, _) if s.players.get(&id).is_some_and(|p| p.dead) => ToGame::Respawn { id },
                _ => continue,
            };
            if matches!(msg, ToGame::Respawn { .. }) {
                s.all_whole();
            }
            by_itself(&mut s, dice, |s| s.handle(msg));
            hear_no_more(&s, d, at, &players, &mut heard);
        }
        for &(id, _) in &players {
            let step = [rng.int(5) - 2, rng.int(5) - 2];
            let far = rng.int(160) as usize;
            let Some(p) = s.players.get_mut(&id) else { continue };
            let pos = &mut p.snap.pos;
            let away = |m: [i32; 2]| (m[0] as f64 - pos.x).abs().max((m[1] as f64 - pos.z).abs());
            let mut there: Vec<[i32; 2]> = places.iter().filter(|a| a.0 == p.snap.dim).map(|a| a.1).collect();
            there.sort_by(|a, b| away(*a).total_cmp(&away(*b)));
            // (Now and then somebody goes where others are.)
            let m = there.get(far).filter(|_| tick > 20).unwrap_or(&there[0]).map(|v| v as f64);
            (pos.x, pos.z) = ((pos.x + step[0] as f64 * 0.3).clamp(m[0] - 21.0, m[0] + 21.0), (pos.z + step[1] as f64 * 0.3).clamp(m[1] - 21.0, m[1] + 21.0));
            s.may_have_left_home(id);
        }
        // (Nor is it up to the disk when mobs come back that were put away.)
        for d in Dim::all() {
            if !way.stays {
                s.enter(d);
            }
            s.in_each_area(d, |s| {
                if let Some(store) = &s.mobs.store {
                    store.wait_read();
                }
            });
            // (What a pearl or a portal keeps going, as well.)
            for c in s.forced_in(d).flat_map(|f| f.held()).collect::<Vec<_>>() {
                for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (c.0 + x, c.1 + z))) {
                    while !s.worlds.get(d).load_if_ready(crate::world::ChunkPos { x, z }) {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
            }
        }
        s.run_tick();
        out.areas = s.areas.iter().flatten().map(|a| a.taken().len()).max().unwrap_or(0).max(out.areas);
        picture(&mut s, places, way, tick, &mut heard, &mut out.lines);
    }
    // What the history has of it, in its order.
    let (tell, told) = std::sync::mpsc::channel();
    history.pen().ask(move |log| _ = tell.send(log.look(&Default::default(), 0, 1 << 20).map(|l| l.0)));
    let noted = told.recv().unwrap().unwrap();
    // (A plugin may keep the peace.)
    assert!(s.plugins.running() || noted.iter().any(|l| l.with == "tnt"), "{} notes", noted.len());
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
    if let Ok(name) = std::env::var("KEEP") {
        // (To be looked at side by side.)
        std::fs::write(format!("{name}-one"), a.join("\n")).and_then(|()| std::fs::write(format!("{name}-many"), b.join("\n"))).unwrap();
    }
    if std::env::var("BLOCKS").is_ok() {
        a.iter().zip(b).filter(|(a, b)| a != b).take(40).for_each(|(a, b)| eprintln!("ONE {a}\nMANY {b}"));
    }
    panic!("seed {seed}, {tick}:\n{}\nagainst\n{}", a[at..].iter().take(4).cloned().collect::<Vec<_>>().join("\n"), b[at..].iter().take(4).cloned().collect::<Vec<_>>().join("\n"));
}

const ONE: Way = Way { alone: true, stays: false, asks: false };
const MANY: Way = Way { alone: false, stays: false, asks: false };
const STAYS: Way = Way { alone: false, stays: true, asks: false };

/// Three levels ticked by one thread and by many are the same three levels, and everybody hears
/// the same in the same order.
#[test]
fn levels_side_by_side_come_to_the_same_as_on_one_thread() {
    let (mut ticks, mut reached) = (0, 0);
    for seed in std::env::var("APART").map_or(1..3, |s| s.parse::<u64>().map_or(1..3, |n| n..n + 20)) {
        let one = places(LEVELS, "apart-one", seed, ONE, &[]).unwrap();
        if std::env::var("AGAIN").is_ok() {
            same(seed, &one.lines, &places(LEVELS, "apart-again", seed, ONE, &[]).unwrap().lines);
        }
        let many = places(LEVELS, "apart-many", seed, MANY, &[]).unwrap();
        same(seed, &one.lines, &many.lines);
        eprintln!("seed {seed}: {} of {TICKS} ticks side by side, {} times a level took the whole server, {} lines", many.ticks, many.reached, many.lines.len());
        ticks += many.ticks;
        reached += many.reached;
    }
    assert!(ticks > 60, "only {ticks} ticks went side by side");
    assert!(reached > 0, "no level ever needed the whole server");
}

/// The same with places far from each other in one level, which has them in areas of their own.
#[test]
fn areas_side_by_side_come_to_the_same_as_on_one_thread() {
    let (mut ticks, mut areas) = (0, 0);
    for seed in std::env::var("AREAS").map_or(1..3, |s| s.parse::<u64>().map_or(1..3, |n| n..n + 20)) {
        let one = places(AREAS, "areas-one", seed, ONE, &[]).unwrap();
        if std::env::var("AGAIN").is_ok() {
            same(seed, &one.lines, &places(AREAS, "areas-again", seed, ONE, &[]).unwrap().lines);
        }
        // (Whether levels are put together between two ticks or not makes no difference either.)
        let many = places(AREAS, "areas-many", seed, if std::env::var("JOINED").is_ok() { MANY } else { STAYS }, &[]).unwrap();
        same(seed, &one.lines, &many.lines);
        eprintln!("seed {seed}: {} of {TICKS} ticks side by side, {} areas, {} times an area took the whole server, {} lines", many.ticks, many.areas, many.reached, many.lines.len());
        ticks += many.ticks;
        areas = areas.max(many.areas);
    }
    assert!(ticks > 60, "only {ticks} ticks went side by side");
    assert!(areas > 3, "at most {areas} areas in a level");
}

/// And when an advancement asks every tick: its function has its turn between those of the levels and
/// those of the players, which then have theirs on one thread.
#[test]
fn areas_whose_players_are_asked_every_tick_come_to_the_same() {
    let Some(_) = super::commands::start_packs::own_process(module_path!(), "areas_whose_players_are_asked_every_tick_come_to_the_same") else { return };
    for (name, places_) in [("levels", LEVELS), ("areas", AREAS)] {
        let one = places(places_, &format!("asked-{name}-one"), 3, Way { asks: true, ..ONE }, &[]).unwrap();
        let many = places(places_, &format!("asked-{name}-many"), 3, Way { asks: true, ..STAYS }, &[]).unwrap();
        same(3, &one.lines, &many.lines);
        eprintln!("{name}: {} of {TICKS} ticks side by side, {} areas, {} lines", many.ticks, many.areas, many.lines.len());
        assert!(many.ticks > 30, "only {} ticks went side by side", many.ticks);
    }
}

/// The same with plugins, which every level can only have in its turn.
#[test]
fn levels_with_plugins_come_to_the_same_as_on_one_thread() {
    let all = std::env::var("APART_PLUGINS").unwrap_or("hello,graves,masks".into());
    let all: Vec<&str> = all.split(',').collect();
    let Some(one) = places(LEVELS, "apart-plugins-one", 5, ONE, &all) else { return };
    let many = places(LEVELS, "apart-plugins-many", 5, MANY, &all).unwrap();
    same(5, &one.lines, &many.lines);
    eprintln!("{} of {TICKS} ticks side by side, {} times a level took the whole server", many.ticks, many.reached);
    assert!(many.ticks > 0);
}

/// And every area.
#[test]
fn areas_with_plugins_come_to_the_same_as_on_one_thread() {
    let all = std::env::var("APART_PLUGINS").unwrap_or("hello,graves,masks".into());
    let all: Vec<&str> = all.split(',').collect();
    let (mut ticks, mut areas) = (0, 0);
    for seed in std::env::var("AREAS").map_or(5..6, |s| s.parse::<u64>().map_or(5..6, |n| n..n + 20)) {
        // (Plugins put levels together when they look at them. So what is done between two ticks finds
        // other dice than where levels are whole all the time.)
        let Some(one) = places(AREAS, "areas-plugins-one", seed, Way { alone: true, ..STAYS }, &all) else { return };
        let many = places(AREAS, "areas-plugins-many", seed, STAYS, &all).unwrap();
        same(seed, &one.lines, &many.lines);
        eprintln!("seed {seed}: {} of {TICKS} ticks side by side, {} areas, {} times an area took the whole server", many.ticks, many.areas, many.reached);
        ticks += many.ticks;
        areas = areas.max(many.areas);
    }
    assert!(ticks > 0 && areas > 1, "{ticks} ticks, {areas} areas");
}

/// Everybody in a level counts for its nights, whichever area they are in.
#[test]
fn sleepers_are_counted_over_all_areas() {
    let mut s = sim("areas-sleepers");
    (s.sides.split_small, s.sides.restless) = (true, true);
    (s.s.simulation_distance, s.s.view_distance) = (3, 5);
    s.rules.set("spawn_mobs", 0);
    s.next_id = 5000;
    let mut told: Vec<(i32, Rx)> = Vec::new();
    for (n, x) in [0.5, 1200.5, -1600.5].into_iter().enumerate() {
        let (id, rx) = join(&mut s, Dim::Overworld, [x, -60.0, 0.5]);
        s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
        told.push((id, rx));
        // (What the test's players are told as they come: they were no Bedrock players yet.)
        s.update_sleeping_list();
        for _ in 0..3 {
            s.run_tick();
        }
        for (id, rx) in &mut told {
            let heard: Vec<u32> = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::BedrockSleepers { needed, sleeping: 0, .. } = *e { Some(needed) } else { None }).collect();
            assert!(heard.iter().all(|&all| all == n as u32 + 1), "{id} hears {heard:?}, there are {}", n + 1);
            assert!(heard.len() <= 1, "once: {heard:?}");
        }
    }
    let areas = s.areas.iter().flatten().map(|a| a.taken().len()).max().unwrap_or(0);
    assert!(areas >= 3, "{areas} areas");
    // Someone lies down in one of them.
    let (id, _) = told[1];
    s.enter_player(id);
    s.players.get_mut(&id).unwrap().sleep.bed = Some([1200, -60, 0]);
    s.update_sleeping_list();
    for (id, rx) in &mut told {
        let heard = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| if let Event::BedrockSleepers { needed, sleeping, .. } = *e { Some((needed, sleeping)) } else { None });
        assert_eq!(heard, Some((3, 1)), "{id}");
    }
}

/// Whoever goes to another level, or far away in the same one, is rid of the bar of what is fought where they
/// were. `waits`: how many ticks after it came they leave.
fn bar_goes_from_who_leaves(mut s: TestSim, what: &str, d: Dim, at: [f64; 3], join_in: impl FnOnce(&mut Sim) -> (i32, Rx), waits: std::ops::Range<usize>) {
    use crate::game::command_out::{BossOp, CmdEvent};
    (s.sides.split_small, s.sides.restless) = (true, true);
    (s.s.simulation_distance, s.s.view_distance, s.s.difficulty) = (3, 5, 2);
    s.rules.set("spawn_mobs", 0);
    // (Somebody stays.)
    join(&mut s, d, [at[0] + 4.0, at[1], at[2]]);
    let (id, mut rx) = join_in(&mut s);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let mut shown = Vec::new();
    let mut ticks = |s: &mut Sim, n: usize| {
        for _ in 0..n {
            s.run_tick();
        }
        for ev in std::iter::from_fn(|| rx.try_recv().ok()) {
            let Event::Cmd(c) = &*ev else { continue };
            match &**c {
                CmdEvent::BossBar { uuid, op: BossOp::Add { .. } } => shown.push(*uuid),
                CmdEvent::BossBar { uuid, op: BossOp::Remove } => shown.retain(|u| u != uuid),
                _ => {}
            }
        }
        shown.len()
    };
    let [x, y, z] = at;
    let home = d.key();
    for wait in waits {
        for (there, to) in [("the_nether", "0 90 0".to_string()), (home, format!("1200 {y} 0"))] {
            assert!((0..60).any(|_| ticks(&mut s, 1) == 1), "{what}: no bar");
            ticks(&mut s, wait);
            let before = s.sides.ticks;
            s.console_command(&format!("execute in {there} run tp p{id} {to}"), false);
            assert_eq!(ticks(&mut s, 22), 0, "the bar of {what} stays, {wait} ticks later, in {there} at {to}");
            assert!(s.sides.ticks > before, "{what}: not side by side");
            s.console_command(&format!("execute in {home} run tp p{id} {x} {y} {z}"), false);
        }
    }
}

#[test]
fn a_withers_bar_goes_from_who_leaves() {
    let at = [0.5, -60.0, 0.5];
    let come = |s: &mut Sim| {
        s.console_command("summon wither 0 -58 9 {NoAI:1b}", false);
        join(s, Dim::Overworld, at)
    };
    bar_goes_from_who_leaves(sim("bars-wither"), "a wither", Dim::Overworld, at, come, 0..1);
}

#[test]
fn a_raids_bar_goes_from_who_leaves() {
    let s = super::raid_tests::village("bars-raid");
    let start = |s: &mut Sim| {
        let (id, rx, _) = super::raid_tests::start_raid(s, 0);
        (id, rx)
    };
    bar_goes_from_who_leaves(s, "a raid", Dim::Overworld, [0.5, -60.0, 2.5], start, 0..1);
}

/// (Whether somebody is still in the level is looked at in every tick, who is near in every twentieth.)
#[test]
fn the_dragons_bar_goes_from_who_leaves() {
    let at = [0.5, 70.0, 0.5];
    bar_goes_from_who_leaves(sim("bars-dragon"), "the dragon", Dim::End, at, |s| join(s, Dim::End, at), 0..20);
}

/// A plugin that moves something a few steps leaves the areas as they are, and what it moves into the
/// land of others gets there too.
#[test]
fn short_moves_by_plugins_keep_the_areas() {
    use crate::plugin::{Host, Location};
    let mut s = sim("areas-moves");
    (s.sides.split_small, s.sides.restless) = (true, true);
    (s.s.simulation_distance, s.s.view_distance) = (3, 5);
    s.rules.set("spawn_mobs", 0);
    s.next_id = 5000;
    let told: Vec<(i32, Rx)> = [0.5, 1200.5].map(|x| join(&mut s, Dim::Overworld, [x, -60.0, 0.5])).into();
    let to = |x: f64| Location { dimension: crate::plugin::Dimension::Overworld, x, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 };
    let made = ["armor_stand", "text_display"].map(|kind| Host::spawn_entity(&mut *s, &format!("minecraft:{kind}"), to(8.5), Some("{NoGravity:1b}")).unwrap());
    let split = |s: &mut Sim| {
        for _ in 0..3 {
            s.run_tick();
        }
        assert!(s.scattered(Dim::Overworld), "no areas");
    };
    let moves = |s: &mut Sim, id: i32, x: f64| {
        s.about_to_move(id, to(x));
        Host::teleport(s, id, to(x)).unwrap();
        s.has_looked();
        let apart = s.scattered(Dim::Overworld);
        assert!(s.goes_to(id), "{id} is gone");
        let pos = s.mobs.list.get(&id).map(|m| m.pos).or(s.entities.get(&id).map(|e| e.pos));
        assert_eq!(pos.unwrap()[0], x);
        apart
    };
    for id in made {
        split(&mut s);
        assert!(moves(&mut s, id, 12.5), "a few steps put the level together");
        split(&mut s);
        assert!(!moves(&mut s, id, 1208.5), "into another area");
        split(&mut s);
        assert!(moves(&mut s, id, 1204.5), "it belongs to the other area now");
        split(&mut s);
    }
    // Whoever rides comes along, a player too.
    let [stand, sign] = made;
    s.enter(Dim::Overworld);
    assert!(s.start_riding(sign, stand, true));
    split(&mut s);
    assert!(moves(&mut s, stand, 1206.5));
    split(&mut s);
    assert!(!moves(&mut s, stand, 8.5), "into another area");
    s.stop_riding(sign);
    let rider = told[0].0;
    assert!(s.start_riding(rider, stand, true));
    split(&mut s);
    assert!(moves(&mut s, stand, 12.5));
    s.enter_player(rider);
    assert_eq!(s.players[&rider].snap.pos.x, 12.5);
}

/// Whoever walks off the land of their area gets other land and leaves behind what is on the old, and the
/// areas of the others stay as they are.
#[test]
fn who_leaves_their_land_takes_nobody_elses_apart() {
    use crate::plugin::{Dimension, Host, Location};
    let d = Dim::Overworld;
    let mut s = sim("areas-walks");
    (s.sides.split_small, s.sides.restless) = (true, true);
    (s.s.simulation_distance, s.s.view_distance) = (3, 5);
    s.rules.set("spawn_mobs", 0);
    s.next_id = 5000;
    let told: Vec<(i32, Rx)> = [0.5, 1200.5, 2400.5].map(|x| join(&mut s, d, [x, -60.0, 0.5])).into();
    let stands = [8.5, 1208.5, 2408.5].map(|x| {
        let at = Location { dimension: Dimension::Overworld, x, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 };
        Host::spawn_entity(&mut *s, "minecraft:armor_stand", at, Some("{NoGravity:1b}")).unwrap()
    });
    for _ in 0..3 {
        s.run_tick();
    }
    let walker = told[1].0;
    let area_of = |s: &mut Sim, id: i32| {
        let mut at = None;
        let mut n = 0;
        s.in_each_area(d, |s| {
            at = at.or(s.mobs.list.contains_key(&id).then_some(n));
            n += 1;
        });
        at
    };
    let of = |s: &Sim, id: i32| s.players.get_near(&id).expect("they are here").area as usize;
    assert_eq!(stands.map(|id| area_of(&mut s, id)), [0, 1, 2].map(|i: usize| Some(of(&s, told[i].0))), "each is with the one beside it");
    // Room that the level needed once goes back, and does not come to another area with each trade.
    s.enter_area(d, 0);
    s.eng.listeners.blocks.reserve(1 << 14);
    let mut trades = 0;
    for step in 1..=80 {
        assert!(s.scattered(d), "step {step}: no areas");
        let others: Vec<(usize, _)> = [stands[0], stands[2]].map(|id| area_of(&mut s, id).expect("it is there")).map(|a| (a, { s.enter_area(d, a); s.mobs.list.touched.mark() })).into();
        s.enter_player(walker);
        s.players.get_mut(&walker).unwrap().snap.pos.x = 1200.5 + 4.0 * step as f64;
        trades += s.home_of(walker).is_none() as u32;
        s.may_have_left_home(walker);
        assert!(s.scattered(d) && s.home_of(walker).is_some(), "step {step}: put together");
        for (a, mark) in others {
            s.enter_area(d, a);
            assert!(s.mobs.list.touched.since(mark).is_some_and(<[i32]>::is_empty), "step {step}: area {a} had nothing to do with it");
        }
        s.run_tick();
    }
    assert!((2..50).contains(&trades), "{trades} times off their land");
    let mut room = Vec::new();
    s.in_each_area(d, |s| room.push(s.eng.listeners.blocks.capacity()));
    assert!(room.iter().all(|&r| r < 1000), "{room:?}");
    assert_eq!([0, 2].map(|i| area_of(&mut s, stands[i])), [0, 2].map(|i: usize| Some(of(&s, told[i].0))));
    // (Its chunk may have been put away in the meantime.)
    assert!(area_of(&mut s, stands[1]).is_none_or(|a| a == 0), "nobody is near it any more");
}

/// What plugins show and do in one area leaves the others alone, and comes to the same as in a level that is whole.
#[test]
fn what_plugins_show_keeps_the_areas() {
    use crate::game::command_out::CmdEvent;
    use crate::plugin::{AreaPlacing, BlockArea, BlockPos, Dimension, Host, Location, Mark, MarkPlace, MobTask, StayTask, TemplateMirror, TemplateTurn, Vec3};
    let _content = crate::plugin::content::tests::with_test_blocks();
    let end = [true, false].map(|whole| {
        let mut s = sim("areas-shows");
        (s.sides.whole, s.sides.split_small) = (whole, true);
        (s.s.simulation_distance, s.s.view_distance) = (3, 5);
        s.rules.set("spawn_mobs", 0);
        s.next_id = 5000;
        let mut told: Vec<(i32, Rx)> = [0.5, 1200.5].map(|x| join(&mut s, Dim::Overworld, [x, -60.0, 0.5])).into();
        let to = |x: f64| Location { dimension: Dimension::Overworld, x, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 };
        let block = |x: i32| BlockPos { dimension: Dimension::Overworld, x, y: -60, z: 3 };
        for x in [2, 1202] {
            s.set_block_flags([x, -60, 3], st("stone", &[]), super::update::fl::ALL);
        }
        let [stand, cow, zombie] = [("armor_stand", 1204.5), ("cow", 1206.5), ("zombie", 1207.5)]
            .map(|(kind, x)| Host::spawn_entity(&mut *s, &format!("minecraft:{kind}"), to(x), Some("{NoGravity:1b,Silent:1b,PersistenceRequired:1b}")).unwrap());
        let uuid = Host::entity(&mut *s, cow).unwrap().uuid;
        for _ in 0..3 {
            s.run_tick();
        }
        // Of each player: marks, cracks and what bodies play.
        let mut heard = Vec::new();
        let mut run = |s: &mut Sim, told: &mut Vec<(i32, Rx)>, n: u32| {
            for t in 0..n {
                s.run_tick();
                assert_eq!(s.scattered(Dim::Overworld), !whole, "tick {t}");
                for (i, (_, rx)) in told.iter_mut().enumerate() {
                    while let Ok(e) = rx.try_recv() {
                        match &*e {
                            Event::BreakProgress { x, stage, .. } => heard.push(format!("{i} cracks {x} {stage}")),
                            // (Who does not have that body there does nothing with it.)
                            Event::PlayerMove { id, play } if i == 1 => heard.push(format!("{i} body {id} {}", play.is_some())),
                            Event::Cmd(e) => {
                                if let CmdEvent::Waypoints { batch, picks } = &**e {
                                    // (Which place, and whether it is new, moved or gone. Its id is another each time.)
                                    heard.extend(picks.iter().map(|&p| &batch.msgs[p as usize]).map(|m| format!("{i} mark {} {:?}", m.op, m.body)));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            heard.push("-".into());
        };
        run(&mut s, &mut told, 2);
        // Marks on a place, on a thing far away and on the other player, all on the first one's bar.
        let (a, b) = (told[0].0, told[1].0);
        for (name, at) in [("place", MarkPlace::Block(block(7))), ("stand", MarkPlace::Entity(stand)), ("friend", MarkPlace::Entity(b))] {
            s.set_mark("quests", a, name, &Mark { at, color: None, icon: None }).unwrap();
        }
        run(&mut s, &mut told, 3);
        s.about_to_move(stand, to(1209.5));
        Host::teleport(&mut *s, stand, to(1209.5)).unwrap();
        s.has_looked();
        run(&mut s, &mut told, 3);
        s.about_to_touch(stand);
        assert!(Host::remove_entity(&mut *s, stand));
        s.has_looked();
        run(&mut s, &mut told, 3);
        // A machine at work beside each of them.
        for (x, p) in [(2, 0.25), (1202, 0.55)] {
            s.about_to_look_around(Dimension::Overworld, [x as f64 - 48.0, -45.0], [x as f64 + 48.0, 51.0]);
            s.show_cracks(block(x), Some(p)).unwrap();
            s.has_looked();
        }
        run(&mut s, &mut told, 120);
        s.about_to_look_around(Dimension::Overworld, [1154.0, -45.0], [1250.0, 51.0]);
        s.show_cracks(block(1202), None).unwrap();
        s.has_looked();
        s.enter(Dim::Overworld);
        s.set_block_flags([2, -60, 3], 0, super::update::fl::ALL);
        run(&mut s, &mut told, 3);
        // Bodies that play something until it is over.
        s.about_to_touch(b);
        Host::play_animation(&mut *s, b, Some("flint_test:bow")).unwrap();
        s.has_looked();
        run(&mut s, &mut told, 10);
        // One hurts the other, one is sent somewhere, and somebody asks who has a UUID.
        s.about_to_touch_both(cow, zombie);
        assert!(Host::damage(&mut *s, cow, 3.0, Some(zombie), None).unwrap());
        s.has_looked();
        s.about_to_touch_both(zombie, cow);
        Host::set_attack_target(&mut *s, zombie, Some(cow)).unwrap();
        s.has_looked();
        s.about_to_touch(cow);
        Host::set_task(&mut *s, cow, Some(&MobTask::StayNear(StayTask { at: Vec3 { x: 1206.5, y: -60.0, z: 8.5 }, radius: 0.5, speed: 1.0 }))).unwrap();
        s.has_looked();
        s.about_to_list();
        let found = Host::entity_by_uuid(&mut *s, &uuid).unwrap();
        s.has_looked();
        assert_eq!(s.scattered(Dim::Overworld), !whole);
        // What blocks beside each of them hold changed, and something goes off beside the second one.
        for x in [4, 1202] {
            s.plugins.contents.insert((Dim::Overworld, [x, -60, 3]));
        }
        run(&mut s, &mut told, 2);
        assert!(s.plugins.contents.is_empty());
        s.about_to_look_around(Dimension::Overworld, [1195.5, -2.5], [1217.5, 19.5]);
        Host::explode(&mut *s, to(1208.5), 1.5, false, false, None).unwrap();
        s.has_looked();
        assert_eq!(s.scattered(Dim::Overworld), !whole);
        s.about_to_touch(zombie);
        let hurt = Host::entity(&mut *s, zombie).unwrap().health;
        s.has_looked();
        // (How much depends on where it walked.)
        assert!(hurt < 20.0);
        // Many blocks at once beside each of them, then across all that is between.
        for x in [8, 1192] {
            s.about_to_look_around(Dimension::Overworld, [x as f64 - 48.0, -39.0], [x as f64 + 52.0, 61.0]);
            while !s.world.load_if_ready(crate::world::ChunkPos { x: x >> 4, z: 0 }) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let quiet = AreaPlacing { turn: TemplateTurn::None, mirror: TemplateMirror::None, updates: false };
            let area = BlockArea { width: 4, height: 1, depth: 2, palette: vec!["minecraft:stone".into()], blocks: vec![0; 8], data: vec![] };
            assert_eq!(Host::set_blocks(&mut *s, BlockPos { x, z: 9, ..block(0) }, &area, quiet), Ok(8));
            assert_eq!(Host::fill_blocks(&mut *s, BlockPos { x, z: 11, ..block(0) }, BlockPos { x: x + 3, z: 12, ..block(0) }, "minecraft:dirt"), Ok(8));
            s.has_looked();
        }
        run(&mut s, &mut told, 2);
        heard.push(format!("{} {}", found.id == cow, found.health));
        // (These two are in two areas.)
        s.about_to_touch_both(cow, a);
        assert!(Host::damage(&mut *s, cow, 9.0, Some(a), None).is_ok());
        s.has_looked();
        assert!(!s.scattered(Dim::Overworld));
        heard
    });
    assert!(end[0].iter().any(|l| l.contains("mark")) && end[0].iter().any(|l| l.contains("cracks")) && end[0].iter().any(|l| l.contains("body")), "{:?}", end[0]);
    assert_eq!(end[0], end[1]);
}

/// A plugin may name places as far from each other as it likes: whose land that is, is not looked up piece by piece.
#[test]
fn half_a_world_is_not_looked_through() {
    use crate::plugin::{Dimension, Host};
    let mut s = sim("areas-wide");
    (s.sides.split_small, s.sides.restless) = (true, true);
    (s.s.simulation_distance, s.s.view_distance) = (3, 5);
    let _told: Vec<(i32, Rx)> = [0.5, 1200.5].map(|x| join(&mut s, Dim::Overworld, [x, -60.0, 0.5])).into();
    (0..3).for_each(|_| s.run_tick());
    assert!(s.scattered(Dim::Overworld));
    let began = std::time::Instant::now();
    s.about_to_look_around(Dimension::Overworld, [-3.0e7; 2], [3.0e7; 2]);
    s.has_looked();
    assert!(!s.scattered(Dim::Overworld) && began.elapsed().as_secs() < 10);
}

/// In the middle of a tick, once it has everybody at hand, a plugin does something to a player in another area of the
/// level: the players around them see and hear it, whichever area has its turn.
#[test]
fn what_plugins_do_to_players_in_other_areas_is_felt_there() {
    use crate::plugin::{Dimension, Host, ItemStack, Location, Shot, Vec3};
    use std::sync::Mutex;
    /// In which tick somebody has whom do what to whom, and whether the level is put together for it.
    static WHAT: Mutex<(u64, i32, i32, bool)> = Mutex::new((0, 0, 0, false));
    fn at_turn(s: &mut Sim) {
        let (tick, by, whom, whole) = *WHAT.lock().unwrap();
        if s.tick != tick || !s.mobs.list.contains_key(&by) {
            return;
        }
        assert!(s.apart.is_some(), "the areas tick side by side");
        let place = s.place();
        s.plugins_may_look(|s| {
            let about = |s: &mut Sim, other: Option<i32>| {
                // (As after a question about the server.)
                s.about_to_ask();
                match other {
                    _ if whole => s.about_to_look(),
                    Some(other) => s.about_to_touch_both(whom, other),
                    None => s.about_to_touch(whom),
                }
            };
            about(s, Some(by));
            assert!(Host::damage(s, whom, 3.0, Some(by), None).unwrap());
            about(s, None);
            let up = Some(Vec3 { x: 0.0, y: 1.0, z: 0.0 });
            Host::shoot(s, whom, &Shot { kind: "minecraft:snowball".into(), speed: 0.5, spread: 0.0, direction: up, damage: None, critical: false, item: None, pickup: false }).unwrap();
            about(s, None);
            // (More than anybody has room for.)
            let stone = ItemStack { id: "minecraft:stone".into(), count: 255, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
            (0..10).for_each(|_| Host::give_item(s, whom, &stone).unwrap());
            s.has_looked();
            if s.place() != place {
                s.go_back(place);
            }
        });
    }
    // (Whoever does it has its turn before the other area, or after it.)
    for (at, whom) in [(6.5, 2), (1206.5, 0)] {
        let [whole, light] = [true, false].map(|whole| {
            let mut s = sim("areas-next-door");
            (s.sides.split_small, s.sides.restless) = (true, true);
            (s.s.simulation_distance, s.s.view_distance) = (3, 5);
            s.rules.set("spawn_mobs", 0);
            s.next_id = 5000;
            let mut told: Vec<(i32, Rx)> = [0.5, 4.5, 1200.5, 1204.5].map(|x| join(&mut s, Dim::Overworld, [x, -60.0, 0.5])).into();
            let to = Location { dimension: Dimension::Overworld, x: at, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 };
            let cow = Host::spawn_entity(&mut *s, "minecraft:cow", to, Some("{NoAI:1b,Silent:1b,PersistenceRequired:1b}")).unwrap();
            // (Until nobody is safe any more because they have just come.)
            for _ in 0..80 {
                s.run_tick();
            }
            told.iter_mut().for_each(|(_, rx)| while rx.try_recv().is_ok() {});
            *WHAT.lock().unwrap() = (s.tick + 1, cow, told[whom].0, whole);
            s.looks.at_turn = Some(at_turn);
            let mut heard = Vec::new();
            for t in 0..3 {
                s.run_tick();
                assert!(s.scattered(Dim::Overworld));
                for (i, (_, rx)) in told.iter_mut().enumerate() {
                    while let Ok(e) = rx.try_recv() {
                        let e = match &*e {
                            Event::Hurt { id, .. } => format!("hurt {id}"),
                            Event::MobSound { java, .. } => format!("sound {java}"),
                            Event::MobsShown(all) => format!("{} shown", all.len()),
                            Event::EntitySpawned(_) => "an item".into(),
                            _ => continue,
                        };
                        heard.push(format!("{t} {i} {e}"));
                    }
                }
            }
            heard
        });
        assert!(["hurt", "sound", "shown", "item"].iter().all(|w| light.iter().any(|l| l.contains(w))), "{light:?}");
        assert_eq!(whole, light);
    }
}

/// Moving structures go with their areas; players in others see them from afar as before.
#[test]
fn structures_leave_the_areas_as_they_are() {
    use crate::plugin::{Dimension, Host, Location, StructureBlock, Turn, Vec3};
    let mut s = sim("areas-structures");
    (s.sides.split_small, s.sides.restless) = (true, true);
    (s.s.simulation_distance, s.s.view_distance) = (3, 5);
    s.rules.set("spawn_mobs", 0);
    s.next_id = 5000;
    let mut told: Vec<(i32, Rx)> = [0.5, 1200.5].map(|x| join(&mut s, Dim::Overworld, [x, -60.0, 0.5])).into();
    for (x, z) in [0, 75].into_iter().flat_map(|c| (-1..=2).flat_map(move |x| (-1..=1).map(move |z| (c + x, z)))) {
        while !s.world.load_if_ready(crate::world::ChunkPos { x, z }) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let made = [0.5, 1200.5].map(|x| {
        let blocks: Vec<_> = (0..9).map(|i| StructureBlock { x: i % 3 - 1, y: 0, z: i / 3 - 1, block: "minecraft:stone".into() }).collect();
        let id = Host::spawn_structure(&mut *s, &blocks, Location { dimension: Dimension::Overworld, x, y: -60.5, z: 0.5, yaw: 0.0, pitch: 0.0 }).unwrap();
        Host::set_structure_solid(&mut *s, id, true).unwrap();
        id
    });
    let split = |s: &mut Sim| {
        for _ in 0..3 {
            s.run_tick();
        }
        assert!(s.scattered(Dim::Overworld), "no areas");
    };
    // What of structures a player has been told of since: how many look like something, and like nothing.
    let mut heard = |i: usize| {
        let (mut there, mut gone) = (0, 0);
        while let Ok(e) = told[i].1.try_recv() {
            if let Event::Shade(s) = &*e {
                *(if s.cells.is_some() { &mut there } else { &mut gone }) += 1;
            }
        }
        (there, gone)
    };
    split(&mut s);
    for i in [0, 1] {
        assert!(heard(i).0 >= 2, "each hears of both");
        assert!(s.goes_to(made[i]));
        let near = &s.mobs.solids.feet;
        assert_eq!(near.len(), 1, "who is near it has something to stand on");
    }
    // One that is on its way, as plugins see to it.
    let turn = Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
    let to = |x: f64| Vec3 { x, y: -56.0, z: 0.5 };
    s.about_to_touch(made[0]);
    Host::move_structure(&mut *s, made[0], to(4.5), turn, 30).unwrap();
    s.has_looked();
    assert!(s.scattered(Dim::Overworld), "a structure on its way put the level together");
    for _ in 0..70 {
        s.run_tick();
        assert!(s.scattered(Dim::Overworld));
    }
    assert!(heard(0).0 > 0 && heard(1).0 > 0, "both see it from afar where it went");
    // It is in the other area at once: whoever is on it would be, too.
    s.about_to_look();
    Host::move_structure(&mut *s, made[0], to(1210.5), turn, 0).unwrap();
    s.has_looked();
    s.run_tick();
    assert!(!s.scattered(Dim::Overworld), "it leapt");
    split(&mut s);
    assert!(s.goes_to(made[1]));
    assert_eq!(s.mobs.moving.len(), 2, "it is with the other one");
    // On the edge between two areas none of them can have it alone.
    // (They are at 1200 and 1210, in the chunks 75, and tiles are four chunks wide.)
    assert!(s.structures_fit(Dim::Overworld, |t| (t.x > 20) as usize));
    assert!(!s.structures_fit(Dim::Overworld, |t| (t.x > 18) as usize));
    s.about_to_look();
    assert!(Host::remove_entity(&mut *s, made[0]));
    s.has_looked();
    split(&mut s);
    assert!(heard(0).1 == 1 && heard(1).1 == 1, "both hear that it is gone");
}

/// A structure that a plugin sends to the land of others within a tick or two pushes whoever stands
/// there, as in a level that is whole.
#[test]
fn structures_that_rush_arrive_on_others() {
    use crate::plugin::{Dimension, Host, Location, StructureBlock, Turn, Vec3};
    for ticks in [1, 2] {
        let end = [true, false].map(|whole| {
            let mut s = sim("areas-rush");
            (s.sides.whole, s.sides.split_small) = (whole, true);
            (s.s.simulation_distance, s.s.view_distance) = (3, 5);
            s.rules.set("spawn_mobs", 0);
            s.next_id = 5000;
            // (Somebody halfway: where nobody is, it would be put away.)
            let _told: Vec<(i32, Rx)> = [0.5, 1200.5, 597.5].map(|x| join(&mut s, Dim::Overworld, [x, -60.0, 8.5])).into();
            for (x, z) in [0, 74, 37].into_iter().flat_map(|c| (-1..=2).flat_map(move |x| (-1..=1).map(move |z| (c + x, z)))) {
                while !s.world.load_if_ready(crate::world::ChunkPos { x, z }) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            let blocks: Vec<_> = (0..9).map(|i| StructureBlock { x: i % 3 - 1, y: 0, z: i / 3 - 1, block: "minecraft:stone".into() }).collect();
            let id = Host::spawn_structure(&mut *s, &blocks, Location { dimension: Dimension::Overworld, x: 4.5, y: -57.5, z: 0.5, yaw: 0.0, pitch: 0.0 }).unwrap();
            Host::set_structure_solid(&mut *s, id, true).unwrap();
            // (The wall stops it soon.)
            (-60..-54).for_each(|y| _ = s.world.set_block(1192, y, 0, st("stone", &[])));
            let stand = s.summon_nbt("armor_stand", [1190.5, -60.0, 0.5], &Default::default()).unwrap();
            for _ in 0..3 {
                s.run_tick();
            }
            assert_eq!(s.scattered(Dim::Overworld), !whole);
            // As the runtime says it for one that has time.
            s.about_to_touch(id);
            Host::move_structure(&mut *s, id, Vec3 { x: 1190.5, y: -59.5, z: 0.5 }, Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, ticks).unwrap();
            s.has_looked();
            for _ in 0..ticks {
                s.run_tick();
                assert!(!s.scattered(Dim::Overworld), "it rushes from area to area");
            }
            s.enter(Dim::Overworld);
            assert_eq!(s.mobs.list[&id].pos[0], 1190.5);
            let there = s.mobs.list[&stand].pos;
            for _ in 0..4 {
                s.run_tick();
            }
            assert_eq!(s.scattered(Dim::Overworld), !whole, "it has arrived");
            there
        });
        assert_ne!(end[0], [1190.5, -60.0, 0.5], "it has met nobody");
        assert_eq!(end[0], end[1]);
    }
}

/// A plugin that asks who is near a place leaves the areas as they are.
#[test]
fn questions_about_a_place_keep_the_areas() {
    use crate::plugin::{Dimension, Host, Location};
    let mut s = sim("areas-asks");
    (s.sides.split_small, s.sides.restless) = (true, true);
    (s.s.simulation_distance, s.s.view_distance) = (3, 5);
    s.rules.set("spawn_mobs", 0);
    s.next_id = 5000;
    let _told: Vec<(i32, Rx)> = [0.5, 1200.5].map(|x| join(&mut s, Dim::Overworld, [x, -60.0, 0.5])).into();
    let to = |x: f64| Location { dimension: Dimension::Overworld, x, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 };
    for x in [4.5, 8.5, 1204.5] {
        Host::spawn_entity(&mut *s, "minecraft:armor_stand", to(x), Some("{NoGravity:1b}")).unwrap();
    }
    let split = |s: &mut Sim| {
        for _ in 0..3 {
            s.run_tick();
        }
        assert!(s.scattered(Dim::Overworld), "no areas");
    };
    for (x, selector, many, stays) in [
        (4.5, "@e[type=armor_stand,distance=..9]", 2, true),
        (1200.5, "@e[type=armor_stand,distance=..9]", 1, true),
        (0.5, "@e[type=armor_stand,x=1200,distance=..9.0]", 1, true),
        // (Somewhere between the areas there is an edge.)
        (600.5, "@e[type=armor_stand,distance=..700]", 3, false),
        // (And these ask one area after the other.)
        (0.5, "@e[type=armor_stand]", 3, true),
        (0.5, "@e[type=armor_stand,limit=2]", 2, true),
        (700.5, "@e[type=armor_stand,sort=nearest,limit=1]", 1, true),
        (0.5, "@e", 5, true),
        (0.5, "@a", 2, true),
        (0.5, "@s", 0, false),
    ] {
        split(&mut s);
        s.about_to_select(selector, to(x));
        let ids = |s: &mut Sim| Host::select(s, selector, to(x), None).unwrap().iter().map(|e| (e.id, e.location.x.to_bits())).collect::<Vec<_>>();
        let found = ids(&mut s);
        s.has_looked();
        assert_eq!((found.len(), s.scattered(Dim::Overworld)), (many, stays), "{selector}");
        s.all_whole();
        assert_eq!(found, ids(&mut s), "{selector}");
        // How many it is asks the same way.
        split(&mut s);
        s.about_to_select(selector, to(x));
        let counted = Host::count_entities(&mut *s, selector, to(x), None).unwrap() as usize;
        s.has_looked();
        assert_eq!((counted, s.scattered(Dim::Overworld)), (many, stays), "{selector}");
    }
    split(&mut s);
    s.about_to_list();
    let ids = |s: &mut Sim| Host::entities(s, Dimension::Overworld).iter().map(|e| e.id).collect::<Vec<_>>();
    let found = ids(&mut s);
    s.has_looked();
    assert!(found.len() == 5 && s.scattered(Dim::Overworld));
    s.all_whole();
    assert_eq!(found, ids(&mut s));
    for (line, many, stays) in [
        ("execute if entity @e[type=armor_stand,x=4,y=-60,z=8,distance=..9]", 2, true),
        ("execute in minecraft:overworld if entity @e[type=armor_stand,x=1200,y=-60,z=8,distance=..9]", 1, true),
        ("execute if entity @e[type=armor_stand,x=1200,y=-60,z=8,distance=..9] run say hello", 0, false),
        ("execute if entity @e[type=armor_stand,distance=..9]", 0, false),
        ("execute if entity @e[type=armor_stand]", 3, true),
        ("execute if entity @e[type=armor_stand,x=600,y=-60,z=8,distance=..700]", 3, true),
        ("execute unless entity @e[type=pig]", 0, true),
        ("execute as @e[type=armor_stand] if entity @s", 0, false),
        ("difficulty", 0, true),
        ("advancement grant p1000 only story/root", 0, true),
        ("summon minecraft:falling_block 1200.5 -50 0.5 {Time:1}", 0, true),
        ("execute in minecraft:overworld run summon item 0.5 -50 0.5 {Item:{id:stone},Passengers:[]}", 0, false),
    ] {
        split(&mut s);
        // (They are kept from the third time on in a level that is whole: never in an area.)
        for _ in 0..4 {
            s.about_to_run(line);
            let said = Host::run_command(&mut *s, line).join(" ");
            assert!(many == 0 || said.contains(&many.to_string()), "{line}: {said}");
            s.has_looked();
        }
        assert_eq!(s.scattered(Dim::Overworld), stays, "{line}");
    }
    // What the land is like where each player stands, in all levels.
    let _there = join(&mut s, Dim::Nether, [0.5, 70.0, 0.5]);
    for (line, many, stays) in [
        ("execute at @a if predicate {type:\"minecraft:location_check\",predicate:{biomes:\"minecraft:plains\"}}", 2, true),
        ("execute at @a if predicate {type:location_check,predicate:{biomes:plains,position:{x:{min:1000}}}}", 1, true),
        ("execute at @a[x=0] unless predicate {type:location_check,predicate:{dimension:the_nether}}", 2, true),
        ("execute at @a if predicate {type:location_check,predicate:{structures:\"#village\"}}", 0, true),
        ("execute at @a unless predicate {type:location_check,predicate:{dimension:overworld}}", 1, true),
        ("execute at @a if predicate {type:location_check,offsetX:600,predicate:{biomes:plains}}", 0, false),
        ("execute at @a if predicate {type:location_check,predicate:{block:{blocks:air}}}", 2, false),
        ("execute at @e[type=armor_stand] if predicate {type:location_check,predicate:{biomes:plains}}", 3, false),
        ("execute at @a if predicate {type:location_check,predicate:{biomes:plains}} run say here", 0, false),
    ] {
        split(&mut s);
        s.about_to_run(line);
        let said = Host::run_command(&mut *s, line);
        s.has_looked();
        assert_eq!(s.scattered(Dim::Overworld), stays, "{line}");
        assert_eq!(said.iter().filter(|l| l.contains("passed")).count(), many, "{line}: {said:?}");
        s.all_whole();
        assert_eq!(said, Host::run_command(&mut *s, line), "{line}");
    }
}

/// Whatever a selector asks for, a plugin finds the same as a command does: with everybody in one place, where a level
/// has no areas, and in areas.
#[test]
fn plugins_find_what_commands_find() {
    use crate::plugin::{Dimension, Host, Location};
    let mut s = sim("areas-finds");
    (s.sides.split_small, s.sides.restless) = (true, true);
    (s.s.simulation_distance, s.s.view_distance) = (3, 5);
    s.rules.set("spawn_mobs", 0);
    s.next_id = 5000;
    let _one: Vec<(i32, Rx)> = vec![join(&mut s, Dim::Overworld, [0.5, -60.0, 0.5])];
    let to = |dimension, x: f64| Location { dimension, x, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 };
    let (here, below) = (Dimension::Overworld, Dimension::Nether);
    s.console_command("execute in the_nether run forceload add 0 0", false);
    s.console_command("scoreboard objectives add n dummy", false);
    s.console_command("team add red", false);
    Host::spawn_entity(&mut *s, "minecraft:armor_stand", to(here, 4.5), Some("{Tags:[\"new\"],CustomName:\"Bo\",NoGravity:1b}")).unwrap();
    Host::spawn_entity(&mut *s, "minecraft:text_display", to(here, 6.5), Some("{Tags:[\"new\",\"text\"]}")).unwrap();
    Host::spawn_entity(&mut *s, "minecraft:item", to(here, 5.5), Some("{Item:{id:stone},Tags:[\"thing\"],NoGravity:1b}")).unwrap();
    Host::spawn_entity(&mut *s, "minecraft:armor_stand", to(below, 4.5), Some("{Tags:[\"deep\"],NoGravity:1b}")).unwrap();
    for line in ["tag @a add new", "scoreboard players set @e[type=armor_stand,tag=new] n 4", "team join red @e[tag=new,type=armor_stand]"] {
        s.console_command(line, false);
    }
    let mut far = Vec::new();
    for split in [false, true] {
        if split {
            far.push(join(&mut s, Dim::Overworld, [1200.5, -60.0, 0.5]));
        }
        for (selector, many) in [
            ("@e[tag=new]", 3),
            ("@e[tag=new,limit=1,sort=nearest]", 1),
            ("@e[tag=thing]", 1),
            ("@e[tag=deep]", 1),
            ("@e[tag=nobody]", 0),
            ("@a[tag=new]", 1),
            ("@e[tag=!new,type=armor_stand]", 1),
            ("@e[type=text_display,tag=text]", 1),
            ("@e[tag=new,distance=..9]", 3),
            ("@e[tag=new,x=0]", 3),
            ("@e[tag=deep,x=0]", 0),
            ("@e[scores={n=4}]", 1),
            ("@e[team=red]", 1),
            ("@e[name=Bo]", 1),
            ("@e[nbt={Tags:[\"text\"]}]", 1),
        ] {
            for at in [to(here, 0.5), to(below, 0.5)] {
                for _ in 0..3 {
                    s.run_tick();
                }
                assert_eq!(s.scattered(Dim::Overworld), split);
                s.about_to_select(selector, at);
                let found: Vec<i32> = Host::select(&mut *s, selector, at, None).unwrap().iter().map(|e| e.id).collect();
                s.has_looked();
                s.about_to_select(selector, at);
                let counted = Host::count_entities(&mut *s, selector, at, None).unwrap() as usize;
                s.has_looked();
                let line = format!("execute if entity {selector}");
                s.about_to_run(&line);
                let said = Host::run_command(&mut *s, &line).join(" ");
                s.has_looked();
                s.all_whole();
                let all: Vec<i32> = Host::select(&mut *s, selector, at, None).unwrap().iter().map(|e| e.id).collect();
                assert_eq!((&found, counted), (&all, all.len()), "{selector} split: {split}");
                if at.dimension == here {
                    assert_eq!(all.len(), many, "{selector} split: {split}");
                    // (The command is read at the world's spawn.)
                    assert!(many == 0 || said.contains(&many.to_string()) || selector.contains("distance"), "{line}: {said}");
                }
            }
        }
    }
}
