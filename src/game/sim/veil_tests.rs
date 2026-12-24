//! The veil experiment held against what players would really see: on natural land with natural
//! mobs, players walk, crawl through caves, glide and dig, and what they see comes `LATE` ticks
//! after what the game loop knew when it decided.
//!
//! FLINT_VEIL=250 cargo test --release veil_check -- --ignored --nocapture

use super::environment_tests::join;
use super::redstone_tests::sim_of;
use super::*;
use super::veil::clear;
use crate::world::GenOptions;
use std::collections::VecDeque;

fn var(k: &str, d: i64) -> i64 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

/// Whether anything of a box is seen: its middle, its corners.
fn seen(w: &World, eye: [f64; 3], b: &([f64; 3], f64, f64)) -> bool {
    let (at, wide, high) = (b.0, b.1 / 2.0, b.2);
    (0..9).any(|k| {
        let to = if k == 8 { [at[0], at[1] + high / 2.0, at[2]] } else { [at[0] + if k & 1 == 0 { -wide } else { wide }, at[1] + if k & 2 == 0 { 0.02 } else { high }, at[2] + if k & 4 == 0 { -wide } else { wide }] };
        clear(w, eye, to)
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Land,
    Cave,
    Glide,
    Dig,
    /// Caves, with a burst of speed now and then (riptide, rockets, blasts).
    Dash,
    /// Caves, with a teleport now and then.
    Hop,
}

struct Mover {
    id: i32,
    way: Way,
    yaw: f64,
    /// The way ahead, its next step last.
    path: Vec<[i32; 3]>,
    walked: f64,
}

/// Places to stand that can be walked to from `at` (up a block, down three), nearest first, each
/// with the one it is reached from.
fn walks(w: &World, at: [i32; 3], most: usize) -> Vec<([i32; 3], usize)> {
    let solid = |x: i32, y: i32, z: i32| w.loaded_block(x, y, z).is_none_or(crate::data::behavior::solid);
    let mut got = vec![(at, 0)];
    let mut known = std::collections::HashSet::from([at]);
    let mut i = 0;
    while i < got.len() && got.len() < most {
        let [x, y, z] = got[i].0;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (a, c) = (x + dx, z + dz);
            let y2 = [0, 1, -1, -2, -3].into_iter().map(|u| y + u).find(|&b| solid(a, b - 1, c) && (b..=y.max(b) + 1).all(|h| !solid(a, h, c)) && (b <= y || !solid(x, y + 2, z)));
            if let Some(b) = y2
                && known.insert([a, b, c])
            {
                got.push(([a, b, c], i));
            }
        }
        i += 1;
    }
    got
}

impl Mover {
    /// One tick of moving.
    fn go(&mut self, t: &mut Sim, rng: &mut fastrand::Rng) {
        let w = t.world.clone();
        let p = &t.players[&self.id].snap.pos;
        let mut at = [p.x, p.y, p.z];
        let solid = |x: f64, y: f64, z: f64| w.loaded_block(x.floor() as i32, y.floor() as i32, z.floor() as i32).is_none_or(crate::data::behavior::solid);
        if rng.u32(..40) == 0 {
            self.yaw += rng.f64() * 3.0 - 1.5;
        }
        let (dx, dz) = (self.yaw.cos(), self.yaw.sin());
        if matches!(self.way, Way::Land | Way::Cave | Way::Dash) && self.path.is_empty() {
            let here = at.map(|v| v.floor() as i32);
            let there = walks(&w, here, 9000);
            if there.len() > 50 {
                let mut i = rng.usize(there.len() / 2..there.len());
                while i != 0 {
                    self.path.push(there[i].0);
                    i = there[i].1;
                }
            }
        }
        // (A run with jumps is 7.1 blocks a second; a dash 40.)
        let mut left: f64 = if self.way == Way::Dash && t.tick % 60 < 12 { 2.0 } else { 0.36 };
        while let Some(to) = self.path.last().filter(|_| left > 0.0) {
            let to = [to[0] as f64 + 0.5, to[1] as f64, to[2] as f64 + 0.5];
            let far = (to[0] - at[0]).abs() + (to[2] - at[2]).abs();
            let go = left.min(far);
            if far > 1e-9 {
                at[0] += (to[0] - at[0]) * go / far;
                at[2] += (to[2] - at[2]) * go / far;
            }
            left -= go;
            self.walked += go;
            if go >= far {
                at[1] = to[1];
                self.path.pop();
            } else if to[1] > at[1] {
                at[1] = to[1];
            }
        }
        match self.way {
            Way::Glide => {
                let speed = 1.7;
                at[0] += dx * speed;
                at[2] += dz * speed;
                let ground = (at[1] as i32 - 60..at[1] as i32 + 60).rev().find(|&y| solid(at[0], y as f64, at[2])).unwrap_or(60) as f64;
                at[1] += (ground + 4.0 + 12.0 * (t.tick as f64 / 60.0).sin().abs() - at[1]).clamp(-1.5, 1.0);
            }
            Way::Dig => {
                if t.tick % 5 == 0 {
                    let down = rng.u32(..4) == 0 && at[1] > -50.0;
                    let to = [(at[0] + dx).floor() as i32, at[1].floor() as i32 - down as i32, (at[2] + dz).floor() as i32];
                    for y in 0..2 + down as i32 {
                        t.set_block_flags([to[0], to[1] + y, to[2]], 0, 2);
                    }
                    at = [to[0] as f64 + 0.5, to[1] as f64, to[2] as f64 + 0.5];
                }
            }
            Way::Hop if t.tick % 150 == 0 => {
                for _ in 0..400 {
                    let c = [at[0].floor() + rng.i32(-70..70) as f64 + 0.5, rng.i32(-50..60) as f64, at[2].floor() + rng.i32(-70..70) as f64 + 0.5];
                    if solid(c[0], c[1] - 1.0, c[2]) && !solid(c[0], c[1], c[2]) && !solid(c[0], c[1] + 1.0, c[2]) {
                        at = c;
                        break;
                    }
                }
            }
            Way::Dash if t.tick % 60 < 12 && self.path.is_empty() => {
                for _ in 0..5 {
                    let (x, z) = (at[0] + dx * 0.4, at[2] + dz * 0.4);
                    match [0.0, 1.0, -1.0].into_iter().find(|u| !solid(x, at[1] + u, z) && !solid(x, at[1] + u + 1.0, z)) {
                        Some(u) => at = [x, at[1] + u, z],
                        None => break,
                    }
                }
            }
            _ if !self.path.is_empty() => {}
            _ => {
                let speed = 0.33;
                let (x, z) = (at[0] + dx * speed, at[2] + dz * speed);
                let free = |y: f64| !solid(x, y, z) && !solid(x, y + 1.0, z);
                let up = (0..=1).find(|&u| free(at[1] + u as f64));
                match up {
                    Some(u) => at = [x, at[1] + u as f64, z],
                    None => self.yaw += rng.f64() * 6.0,
                }
                for _ in 0..2 {
                    if !solid(at[0], at[1] - 0.5, at[2]) {
                        at[1] = (at[1] - 0.5).floor().max(-63.0);
                    }
                }
            }
        }
        let p = &mut t.players.get_mut(&self.id).unwrap().snap.pos;
        (p.x, p.y, p.z) = (at[0], at[1], at[2]);
    }
}

/// What the game loop decided in a tick: of each player, the mobs in range they were not sent.
type Kept = Vec<(i32, Vec<(i32, &'static str, ([f64; 3], f64, f64))>)>;

#[test]
#[ignore]
fn veil_check() {
    let dir = std::env::temp_dir().join(format!("flint-veil-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let seed = var("SEED", 12345);
    let opts = GenOptions { structures: true, level_type: "normal".into(), seed: seed.to_string(), threads: 2, far: None, generator_settings: None };
    let mut t = sim_of(World::open_with(&dir, 1, 256, &opts).unwrap(), dir);
    t.eng.tick_all = false;
    t.land.all_wait = false;
    t.s.view_distance = 10;
    t.s.simulation_distance = 10;
    t.s.difficulty = 3;
    t.time.set_clock(0, 18000, false);
    let mut rng = fastrand::Rng::with_seed(seed as u64);
    let ways: Vec<Way> = match std::env::var("WAY").as_deref() {
        Ok("land") => vec![Way::Land],
        Ok("cave") => vec![Way::Cave],
        Ok("glide") => vec![Way::Glide],
        Ok("dig") => vec![Way::Dig],
        Ok("dash") => vec![Way::Dash],
        Ok("hop") => vec![Way::Hop],
        _ => vec![Way::Land, Way::Cave, Way::Glide, Way::Dig],
    };
    let mut movers = Vec::new();
    let mut inboxes = Vec::new();
    for i in 0..var("PLAYERS", 4) as usize {
        let way = ways[i % ways.len()];
        let far = 400.0 * (i / ways.len() + 1) as f64;
        let turn = i as f64 * 2.4;
        let (id, rx) = join(&mut t, [turn.cos() * far + 0.5, 100.0, turn.sin() * far + 0.5]);
        t.set_gamemode(id, 1);
        movers.push(Mover { id, way, yaw: turn, path: Vec::new(), walked: 0.0 });
        inboxes.push(rx);
    }
    // (Mobs must not come to the ids of these players.)
    t.next_id = t.next_id.max(10_000);
    let settle = var("SETTLE", 1200);
    let ticks = var("TICKS", 3000);
    let late = var("LATE", 6) as usize;
    let mobs = var("MOBS", 200) as usize;
    let pace = var("PACE", 5) as u64;
    // Of each player and mob, the last tick it was kept back; how many ticks before they really
    // came into view the kept ones were sent.
    let mut last_kept: std::collections::HashMap<(i32, i32), i64> = Default::default();
    let mut leads: Vec<i64> = Vec::new();
    let mut past: VecDeque<Kept> = VecDeque::new();
    let (mut asked, mut wrong, mut truly, mut in_range, mut spent) = (0u64, 0u64, [0u64; 2], 0u64, std::time::Duration::ZERO);
    let (mut shown, mut updates) = (0u64, 0u64);
    for n in 0..settle + ticks {
        if n == settle / 2 {
            // Down into the caves, where there is one.
            for m in &movers {
                let p = &t.players[&m.id].snap.pos;
                let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
                let solid = |x: i32, y: i32, z: i32| t.world.loaded_block(x, y, z).is_none_or(crate::data::behavior::solid);
                let open = |(x, z): (i32, i32), y: i32| solid(x, y - 1, z) && !solid(x, y, z) && !solid(x, y + 1, z);
                let near = (0..60i32).flat_map(|r| (-r..=r).flat_map(move |a| [(a, -r), (a, r), (-r, a), (r, a)])).map(|(a, b)| (x + a, z + b));
                let place = match m.way {
                    Way::Cave | Way::Dig | Way::Dash | Way::Hop => near.clone().filter(|c| c.0 % 3 == 0 && c.1 % 3 == 0).find_map(|c| (-40..45).find(|&y| open(c, y) && walks(&t.world, [c.0, y, c.1], 5000).len() >= 5000).map(|y| (c, y))),
                    _ => (-40..200).rev().find(|&y| open((x, z), y)).map(|y| ((x, z), y)),
                };
                let Some((c, y)) = place else { continue };
                let p = &mut t.players.get_mut(&m.id).unwrap().snap.pos;
                (p.x, p.y, p.z) = (c.0 as f64 + 0.5, y as f64, c.1 as f64 + 0.5);
            }
        } else if n > settle / 2 {
            for m in &mut movers {
                m.go(&mut t, &mut rng);
            }
        }
        // More mobs than nature has, where players come by: in all that is open around them.
        if n >= settle && n % 40 == 0 && mobs > 0 {
            for m in &movers {
                let p = &t.players[&m.id].snap.pos;
                let at = [p.x, p.y, p.z];
                let far = |b: [f64; 3]| (b[0] - at[0]).abs().max((b[1] - at[1]).abs()).max((b[2] - at[2]).abs());
                let have = t.mobs.list.values().filter(|m| m.no_ai && far(m.pos) < 90.0).count();
                let solid = |x: i32, y: i32, z: i32| t.world.loaded_block(x, y, z).is_none_or(crate::data::behavior::solid);
                let mut new = Vec::new();
                for _ in 0..60_000 {
                    if have + new.len() >= mobs {
                        break;
                    }
                    let c = [at[0].floor() as i32 + rng.i32(-80..80), at[1].floor() as i32 + rng.i32(-40..40), at[2].floor() as i32 + rng.i32(-80..80)];
                    if solid(c[0], c[1] - 1, c[2]) && !solid(c[0], c[1], c[2]) && !solid(c[0], c[1] + 1, c[2]) {
                        new.push(c);
                    }
                }
                for c in new {
                    t.console_command(&format!("summon zombie {}.5 {} {}.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b}}", c[0], c[1], c[2]), false);
                }
            }
        }
        let began = std::time::Instant::now();
        t.let_through();
        t.run_tick();
        if n < settle {
            std::thread::sleep(Duration::from_millis(5));
        } else {
            spent += began.elapsed();
            std::thread::sleep(Duration::from_millis(pace));
        }
        if n == settle {
            t.mobs.veil.stats = Default::default();
        }
        for rx in &mut inboxes {
            while let Ok(e) = rx.try_recv() {
                if n >= settle {
                    match &*e {
                        Event::MobsShown(l) => shown += l.len() as u64,
                        Event::MobUpdates(_) => updates += 1,
                        _ => {}
                    }
                }
            }
        }
        if n < settle {
            continue;
        }
        let kept = movers
            .iter()
            .map(|m| {
                let has = t.mobs.seen.get(&m.id).cloned().unwrap_or_default();
                let w = t.watchers().into_iter().find(|w| w.id == m.id).unwrap();
                let all = t.mobs.list.iter().filter(|(_, m)| w.sees(m.t.tracking as i32, m.pos));
                in_range += all.clone().count() as u64;
                let not = all.filter(|(id, _)| has.binary_search(id).is_err()).map(|(id, m)| (*id, m.t.name, (m.pos, m.width(), m.height()))).collect();
                (m.id, not)
            })
            .collect();
        let kept: Kept = kept;
        for (pid, mobs) in &kept {
            last_kept.extend(mobs.iter().map(|m| ((*pid, m.0), n)));
        }
        last_kept.retain(|&(pid, id), &mut when| {
            let Some(m) = t.mobs.list.get(&id) else { return false };
            let p = &t.players[&pid].snap.pos;
            let near = seen(&t.world, [p.x, p.y + 1.62, p.z], &(m.pos, m.width(), m.height()));
            if near {
                leads.push(n - when);
            }
            !near
        });
        past.push_back(kept);
        if ways.contains(&Way::Hop) && t.tick % 150 <= 1 {
            // (A teleport reaches the client together with what the game decided after it.)
            past.clear();
        }
        if past.len() <= late {
            continue;
        }
        let kept = past.pop_front().unwrap();
        for (pid, mobs) in kept {
            let p = &t.players[&pid].snap.pos;
            let eye = [p.x, p.y + 1.62, p.z];
            // The camera of the third person, one way each tick.
            let (yaw, pitch) = (rng.f64() * 6.3, rng.f64() * 3.0 - 1.5);
            let back = [yaw.cos() * pitch.cos(), pitch.sin(), yaw.sin() * pitch.cos()];
            let far = (1..=40).map(|s| s as f64 / 10.0).take_while(|s| clear(&t.world, eye, std::array::from_fn(|i| eye[i] + back[i] * s))).last().unwrap_or(0.0);
            let camera = std::array::from_fn(|i| eye[i] + back[i] * far);
            for (id, name, b) in mobs {
                asked += 1;
                for (k, from) in [eye, camera].into_iter().enumerate() {
                    if seen(&t.world, from, &b) {
                        wrong += 1;
                        if wrong < 20 {
                            let way = movers.iter().find(|m| m.id == pid).unwrap().way;
                            eprintln!("LATE: {way:?} player at {eye:.1?} ({k}) sees {name} {id} at {:.1?}", b.0);
                        }
                        break;
                    }
                }
            }
            // Now and then: how many could be hidden if one knew exactly.
            if n % 40 == 0 {
                let w = t.watchers().into_iter().find(|w| w.id == pid).unwrap();
                for m in t.mobs.list.values().filter(|m| w.sees(m.t.tracking as i32, m.pos)) {
                    truly[seen(&t.world, eye, &(m.pos, m.width(), m.height())) as usize] += 1;
                }
            }
        }
    }
    let s = t.mobs.veil.stats.clone();
    eprintln!("walked {:.0?} blocks", movers.iter().map(|m| m.walked).collect::<Vec<_>>());
    eprintln!("ways {ways:?}, {} players, {ticks} ticks: {:.1} mobs in range of a player, {:.1}% kept back ({:.1}% cannot be seen at that moment)", movers.len(), in_range as f64 / (ticks * movers.len() as i64) as f64, asked as f64 * 100.0 / in_range as f64, truly[0] as f64 * 100.0 / (truly[0] + truly[1]).max(1) as f64);
    eprintln!("checked {asked} kept-back mobs {late} ticks later: {wrong} could be seen; sent anew {shown} ({} from behind the veil)", s.shown_again);
    leads.sort();
    let of = |f: f64| leads.get((leads.len().max(1) as f64 * f) as usize).copied().unwrap_or(-1);
    eprintln!("{} kept-back mobs later came into view; ticks between being sent and that: least {}, of 1 in 100 {}, of 1 in 10 {}, of half {}; under {late} ticks: {}", leads.len(), of(0.0), of(0.01), of(0.1), of(0.5), leads.iter().filter(|l| **l <= late as i64).count());
    eprintln!("a tick {:.3} ms, the veil's part {:.3} ms, {:.0} ns a line, {:.1} lines, {:.2} chunks read, {:.2} worn a tick; updates in {updates} ticks", spent.as_secs_f64() * 1e3 / ticks as f64, s.nanos as f64 / 1e6 / s.ticks as f64, s.nanos as f64 / s.lines.max(1) as f64, s.lines as f64 / s.ticks as f64, s.rock_made as f64 / s.ticks as f64, s.cores_made as f64 / s.ticks as f64);
}
