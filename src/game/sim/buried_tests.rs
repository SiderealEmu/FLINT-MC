//! Hidden rock that players are sent as plain rock (`world/buried.rs`) is never seen by anybody.

use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::world::buried::{Bared, Hiding, rock};
use crate::world::chunk::Chunk;
use std::collections::{BTreeSet, HashMap, VecDeque};

const SIDES: [[i32; 3]; 6] = [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]];

/// What a client has of the world.
#[derive(Default)]
struct Client {
    chunks: HashMap<ChunkPos, Chunk>,
    /// Where it has another block than there is, and was not told so.
    wrong: BTreeSet<[i32; 3]>,
    /// Those it sees and is told of later in the same breath: they are something else than rock by now.
    late: BTreeSet<[i32; 3]>,
    /// What it knows around its eyes.
    bared: Bared,
}

impl Client {
    fn get(&self, [x, y, z]: [i32; 3]) -> Option<u16> {
        self.chunks.get(&ChunkPos::of_block(x, z)).map(|c| c.get(x & 15, y - crate::world::min_y(), z & 15))
    }

    /// It gets a chunk, as it is packed for everybody.
    fn sent(&mut self, w: &World, pos: ChunkPos) {
        let real = w.real_chunk(pos).unwrap();
        let out = w.buried(pos, &real);
        self.gets(w, pos, &real, out);
    }

    fn gets(&mut self, w: &World, pos: ChunkPos, real: &Chunk, (chunk, hiding): (Option<Chunk>, Hiding)) {
        let chunk = chunk.unwrap_or_else(|| Chunk::clone(real));
        self.wrong.retain(|p| ChunkPos::of_block(p[0], p[2]) != pos);
        for y in 0..crate::world::chunk::sections() as i32 * 16 {
            for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
                if chunk.get(x, y, z) != real.get(x, y, z) {
                    self.wrong.insert([pos.x * 16 + x, y + crate::world::min_y(), pos.z * 16 + z]);
                }
            }
        }
        self.chunks.insert(pos, chunk);
        self.bared.sent(pos, &hiding);
        let (open, again) = self.bared.meet(w, pos, |p| self.chunks.contains_key(p));
        assert!(again.is_empty());
        open.iter().for_each(|s| self.set_all(s));
    }

    /// The same if it was packed before there were any chunks beside it.
    fn sent_alone(&mut self, w: &World, pos: ChunkPos) {
        let real = w.real_chunk(pos).unwrap();
        let out = crate::world::buried::leave_out(&real, |_, _| None);
        self.gets(w, pos, &real, out.map_or_else(|| (None, Default::default()), |(c, plain)| (Some(c), Hiding { plain: Some(plain), guess: 0b111_101_111 })));
    }

    fn set(&mut self, p @ [x, y, z]: [i32; 3], state: u16) {
        self.wrong.remove(&p);
        if self.late.remove(&p) {
            assert!(!rock(state), "{p:?} is told of as {state} too late");
        }
        if let Some(c) = self.chunks.get_mut(&ChunkPos::of_block(x, z)) {
            c.set(x & 15, y - crate::world::min_y(), z & 15, state);
        }
    }

    fn set_all(&mut self, s: &SectionChange) {
        s.blocks.iter().for_each(|&(at, state, _)| self.set(s.pos(at), state));
    }

    /// Around these places it sees nothing that is not there.
    fn looks(&self, at: impl IntoIterator<Item = [i32; 3]>, what: &str) {
        for p in at {
            if self.get(p).is_some_and(|s| !rock(s)) {
                for q in SIDES.map(|s| [p[0] + s[0], p[1] + s[1], p[2] + s[2]]) {
                    assert!(!self.wrong.contains(&q), "{what}: {q:?} is seen as {:?}, beside {p:?}", self.get(q));
                }
            }
        }
    }

    fn looks_everywhere(&self, what: &str) {
        self.looks(self.wrong.iter().flat_map(|p| SIDES.map(|s| [p[0] + s[0], p[1] + s[1], p[2] + s[2]])), what);
    }

    fn hears(&mut self, ev: &Event, what: &str) {
        let told: Vec<[i32; 3]> = match ev {
            Event::BlockChanged { x, y, z, state, .. } => {
                self.set([*x, *y, *z], *state);
                vec![[*x, *y, *z]]
            }
            Event::BlocksChanged(s) => {
                self.set_all(s);
                s.blocks.iter().map(|b| s.pos(b.0)).collect()
            }
            Event::ManyBlocks(m) => {
                m.sections.iter().for_each(|s| self.set_all(s));
                m.sections.iter().flat_map(|s| s.blocks.iter().map(|b| s.pos(b.0))).collect()
            }
            // Both games move the blocks they have.
            Event::PistonArm { attached, .. } => {
                for p in attached {
                    assert!(!self.wrong.contains(p), "{what}: a piston moves {p:?}, which is no {:?}", self.get(*p));
                    self.looks_with(p, what);
                }
                Vec::new()
            }
            _ => Vec::new(),
        };
        let open: Vec<_> = told.into_iter().filter(|p| self.get(*p).is_some_and(|s| !rock(s))).collect();
        for p in open {
            self.late.extend(SIDES.map(|s| [p[0] + s[0], p[1] + s[1], p[2] + s[2]]).iter().filter(|q| self.wrong.contains(*q)));
        }
    }

    /// All that is told of a tick.
    fn hears_all(&mut self, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, what: &str) -> usize {
        let mut n = 0;
        while let Ok(ev) = rx.try_recv() {
            self.hears(&ev, what);
            n += 1;
        }
        assert!(self.late.is_empty(), "{what}: {:?} are seen as they are not", self.late);
        n
    }

    /// Nothing would be seen that is not there if the block at `p` went.
    fn looks_with(&self, p: &[i32; 3], what: &str) {
        for q in SIDES.map(|s| [p[0] + s[0], p[1] + s[1], p[2] + s[2]]) {
            assert!(!self.wrong.contains(&q), "{what}: {q:?} is laid bare as {:?} as {p:?} moves", self.get(q));
        }
    }

    /// Where it is not wrong it has the world as it is.
    fn is_right(&self, w: &World, what: &str) {
        for (pos, c) in &self.chunks {
            let real = w.real_chunk(*pos).unwrap();
            for y in 0..crate::world::chunk::sections() as i32 * 16 {
                for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
                    let p = [pos.x * 16 + x, y + crate::world::min_y(), pos.z * 16 + z];
                    let (a, b) = (c.get(x, y, z), real.get(x, y, z));
                    assert!(a == b || self.wrong.contains(&p) || [a, b].iter().all(|&s| crate::data::behavior::air(s)), "{what}: {p:?} is {a}, and not {b}");
                }
            }
        }
    }
}

const LOW: i32 = -60;
const HIGH: i32 = -20;

/// Rock with ores and gravel and some caves in it, from -32 to 47 each way.
fn ground(name: &str, rng: &mut fastrand::Rng) -> TestSim {
    let mut s = sim(name);
    s.world.bury(true);
    s.rules.set("spawn_mobs", 0);
    s.rules.set("max_entity_cramming", 0);
    let kinds = ["stone", "stone", "stone", "deepslate", "tuff", "granite", "iron_ore", "diamond_ore", "dirt", "coal_ore"].map(|n| st(n, &[]));
    let caves: Vec<([i32; 3], i32)> = (0..12).map(|_| ([rng.i32(-28..44), rng.i32(LOW..HIGH), rng.i32(-28..44)], rng.i32(1..5))).collect();
    for x in -32..48 {
        for z in -32..48 {
            for y in LOW..HIGH {
                let open = caves.iter().any(|(c, r)| (x - c[0]).pow(2) + (y - c[1]).pow(2) + (z - c[2]).pow(2) <= r * r);
                s.world.set_block(x, y, z, if open { crate::data::generated::AIR } else { kinds[rng.usize(..kinds.len())] });
            }
        }
    }
    s.world.light_up();
    s.world.bared();
    s
}

fn chunks() -> impl Iterator<Item = ChunkPos> {
    (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos { x, z }))
}

/// Digging, blasts, pistons, sand, `/fill` and `/clone` at random: after everything they are told, nobody
/// sees a block that is not there, whenever they came.
#[test]
fn nobody_sees_what_is_not_there() {
    for seed in std::env::var("BURIED").map_or(0..6, |s| s.parse::<u64>().map_or(0..6, |n| n..n + 60)) {
        fastrand::seed(seed);
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut s = ground(&format!("buried-{seed}"), &mut rng);
        let (id, mut java_rx) = super::environment_tests::join(&mut s, [8.5, HIGH as f64, 8.5]);
        s.players.get_mut(&id).unwrap().snap.gamemode = 3;
        let (id, mut bedrock_rx) = super::environment_tests::join(&mut s, [8.5, HIGH as f64, 8.5]);
        s.players.get_mut(&id).unwrap().snap.gamemode = 3;
        s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
        let (mut java, mut bedrock) = (Client::default(), Client::default());
        for c in chunks() {
            java.sent(&s.world, c);
            bedrock.sent(&s.world, c);
        }
        assert!(java.wrong.len() > 20_000, "only {} blocks are hidden", java.wrong.len());
        let mut told = 0;
        for step in 0..40 {
            let at = [rng.i32(-14..30), rng.i32(LOW + 4..HIGH - 4), rng.i32(-14..30)];
            let what = match rng.u32(0..9) {
                0 | 1 => {
                    // A tunnel, block after block.
                    let side = SIDES[rng.usize(..6)];
                    (0..rng.i32(1..6)).for_each(|i| _ = s.destroy_block_world([at[0] + side[0] * i, at[1] + side[1] * i, at[2] + side[2] * i], false, 512));
                    format!("a tunnel from {at:?}")
                }
                2 => {
                    s.explode(at.map(|v| v as f64 + 0.5), rng.u32(2..9) as f32, false, super::explosion::Interaction::Tnt, None, None);
                    format!("a blast at {at:?}")
                }
                3..=5 => {
                    // A piston in the rock, which pushes up to twelve blocks into a free place.
                    let names = ["down", "up", "north", "south", "west", "east"];
                    let facing = rng.usize(..6);
                    let [dx, dy, dz] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]][facing];
                    let on = |i: i32| [at[0] + dx * i, at[1] + dy * i, at[2] + dz * i];
                    let kind = if rng.bool() { "sticky_piston" } else { "piston" };
                    s.command_setblock(on(rng.i32(3..14)), "air");
                    s.command_setblock(at, &format!("{kind}[facing={}]", names[facing]));
                    if rng.bool() {
                        s.command_setblock(on(1), "slime_block");
                    }
                    s.run_tick();
                    s.command_setblock(on(-1), "redstone_block");
                    if rng.bool() {
                        (0..rng.u32(1..5)).for_each(|_| s.run_tick());
                        s.command_setblock(on(-1), "stone");
                    }
                    format!("a {kind} at {at:?} facing {}", names[facing])
                }
                6 => {
                    let to = [0, 1, 2].map(|a| at[a] + rng.i32(0..7));
                    let block = ["air", "glass", "water", "sand", "stone", "iron_ore"][rng.usize(..6)];
                    let line = format!("fill {} {} {} {} {} {} {block}", at[0], at[1], at[2], to[0], to[1], to[2]);
                    s.console_command(&line, false);
                    line
                }
                7 => {
                    let to = [rng.i32(-14..24), rng.i32(LOW..HIGH - 6), rng.i32(-14..24)];
                    let line = format!("clone {} {} {} {} {} {} {} {} {}", at[0], at[1], at[2], at[0] + 5, at[1] + 5, at[2] + 5, to[0], to[1], to[2]);
                    s.console_command(&line, false);
                    line
                }
                _ => {
                    // Somebody who was away comes back, and gets chunks as they are packed now.
                    let c = ChunkPos { x: rng.i32(-1..2), z: rng.i32(-1..2) };
                    if s.eng.pending.is_empty() {
                        java.sent(&s.world, c);
                    }
                    "a chunk comes again".to_string()
                }
            };
            let what = format!("seed {seed}, step {step}, {what}");
            for _ in 0..rng.u32(1..6) {
                s.run_tick();
                told += java.hears_all(&mut java_rx, &what) + bedrock.hears_all(&mut bedrock_rx, &what);
            }
            java.looks_everywhere(&what);
            bedrock.looks_everywhere(&what);
        }
        // (Java hears the end of a push a tick later.)
        for _ in 0..12 {
            s.run_tick();
        }
        for (rx, client) in [(&mut java_rx, &mut java), (&mut bedrock_rx, &mut bedrock)] {
            client.hears_all(rx, "in the end");
            client.is_right(&s.world, &format!("seed {seed}"));
        }
        // Who joins now sees the same.
        let mut late = Client::default();
        chunks().for_each(|c| late.sent(&s.world, c));
        late.looks_everywhere("a late one");
        late.is_right(&s.world, "a late one");
        assert!(told > 100);
    }
}

/// Somebody digs through the rock as fast as they run, a block a tick, and the line takes half a second
/// there and back. Their own game shows them what they dug at once.
#[test]
fn fast_diggers_on_slow_lines_see_the_rock_as_it_is() {
    const THERE: usize = 5;
    let mut rng = fastrand::Rng::with_seed(3);
    let mut s = ground("buried-fast", &mut rng);
    let mut client = Client::default();
    chunks().for_each(|c| client.sent(&s.world, c));
    let y = -40;
    // They stand in a hole, whose place the server knows.
    for (dx, dy) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        s.command_setblock([-14 + dx, y + dy, 8], "air");
    }
    s.world.bared().iter().for_each(|b| client.set_all(b));
    for dy in 0..2 {
        client.set([-14, y + dy, 8], crate::data::generated::AIR);
        client.set([-13, y + dy, 8], crate::data::generated::AIR);
    }
    let eyes = |x: f64| [x, y as f64 + 1.62, 8.5];
    let mut x = -13.0;
    let near = client.bared.around(&s.world, eyes(x));
    near.iter().for_each(|b| client.set_all(b));
    client.looks_everywhere("before they dig");
    // On their way: to the server (where they are, what they dug), and back.
    let mut there: VecDeque<(f64, Option<[i32; 3]>)> = (0..THERE).map(|_| (x, None)).collect();
    let mut back: VecDeque<Vec<SectionChange>> = (0..THERE).map(|_| Vec::new()).collect();
    let (mut dug, mut face) = (0, -12);
    while face < 28 {
        // As far as they reach, the upper block and then the lower one.
        let mut now = None;
        if face as f64 - x < 4.5 {
            let p = [face, y + 1 - dug % 2, 8];
            client.set(p, crate::data::generated::AIR);
            client.looks([p], "digging");
            now = Some(p);
            dug += 1;
            face += (dug % 2 == 0) as i32;
        }
        x = (x + 0.28).min(face as f64 - 0.3);
        there.push_back((x, now));
        let (at, broken) = there.pop_front().unwrap();
        let mut told = client.bared.around(&s.world, eyes(at));
        if let Some(p) = broken {
            s.world.set_block(p[0], p[1], p[2], crate::data::generated::AIR);
            told.extend(s.world.bared());
        }
        back.push_back(told);
        for b in back.pop_front().unwrap() {
            for &(at, state, _) in &b.blocks {
                // (What they dug meanwhile stays dug: vanilla's `BlockStatePredictionHandler`.)
                if client.get(b.pos(at)).is_some_and(rock) {
                    client.set(b.pos(at), state);
                }
            }
        }
        client.looks_everywhere("on the way");
    }
    assert!(dug > 70);
}

/// Chunks that go out before those around them are there leave out the rock at their edges as well. As the
/// others follow, in any order, a client sees everything as it is.
#[test]
fn chunks_meet_as_they_are() {
    use crate::world::GenOptions;
    if !std::path::Path::new("cache").exists() && std::env::var("FLINT_CACHE").is_err() {
        eprintln!("skipped: no vanilla data");
        return;
    }
    for (seed, far) in [("12345", 0), ("777", 40), ("5", 90)] {
        let dir = std::env::temp_dir().join(format!("flint-buried-{seed}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let opts = GenOptions { structures: true, level_type: "normal".into(), seed: seed.into(), threads: 2, far: None, generator_settings: None };
        let w = World::open_with(&dir, 1, 256, &opts).unwrap();
        w.bury(true);
        let mut list: Vec<ChunkPos> = (0..36).map(|i| ChunkPos { x: far + i % 6, z: i / 6 - far }).collect();
        fastrand::Rng::with_seed(far as u64).shuffle(&mut list);
        let mut client = Client::default();
        let mut guesses = 0;
        for &p in &list {
            w.java_chunk(p);
            guesses += w.java_chunk(p).hiding.guess.count_ones();
            client.sent(&w, p);
            client.looks_everywhere("chunks one by one");
        }
        client.is_right(&w, "chunks one by one");
        assert!(client.wrong.len() > 36 * 2000, "only {} blocks are hidden", client.wrong.len());
        assert!(guesses > 36, "all chunks were there already");
        // Whoever stands anywhere knows all that is around them.
        for _ in 0..20 {
            let at = [far as f64 * 16.0 + fastrand::f64() * 96.0, fastrand::f64() * 140.0 - 64.0, (fastrand::f64() * 6.0 - far as f64) * 16.0];
            let near = client.bared.around(&w, at);
            near.iter().for_each(|b| client.set_all(b));
            let hid = client.wrong.iter().find(|p| (0..3).all(|a| (p[a] as f64 + 0.5 - at[a]).abs() < 11.0));
            assert_eq!(hid, None, "around {at:?}");
        }
        client.is_right(&w, "after looking around");
        // Chunks one by one while somebody digs where they meet, in land the client has not all got.
        let mut dice = fastrand::Rng::with_seed(far as u64 + 1);
        let mut digger = Client::default();
        for (i, &p) in list.iter().enumerate() {
            // (As it goes out if none of the chunks beside it is there yet.)
            digger.sent_alone(&w, p);
            for _ in 0..40 {
                let at = list[dice.usize(..=(i + 3).min(35))];
                let edge = [dice.i32(-2..3), dice.i32(0..16)];
                let [x, z] = if dice.bool() { edge } else { [edge[1], edge[0]] };
                let hole = [at.x * 16 + x, dice.i32(-55..60), at.z * 16 + z];
                let holes: Vec<_> = (0..8).map(|b| [hole[0] + (b & 1), hole[1] + (b >> 1 & 1), hole[2] + (b >> 2)]).filter(|h| w.is_loaded(ChunkPos::of_block(h[0], h[2]))).collect();
                holes.iter().for_each(|h| _ = w.set_block(h[0], h[1], h[2], 0));
                w.bared().iter().for_each(|s| digger.set_all(s));
                holes.iter().for_each(|h| digger.set(*h, 0));
            }
            digger.looks_everywhere("digging where chunks meet");
        }
        digger.is_right(&w, "digging where chunks meet");
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
