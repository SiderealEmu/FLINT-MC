//! Chunks that were shown from afar become the real ones where they are, block by block
//! (`world::reveal` says why). What can be seen from outside is told of as soon as a chunk is
//! within the real distance. Caves follow before the player can see them: those around, and to
//! somebody in the dark whatever lies in their sight now or in a moment. What is in the rock just behind
//! the walls of caves is told of around those who stay for a moment and could dig it out. Nearest
//! first, and only so much at a time, as each block is work for the client.
//!
//! Most that differs lies deeper in the rock. Chunks that are sent whole leave that out
//! (`world::buried`), and the same goes for it here: it is told of when the player's eyes are near, and the
//! world tells everybody of what is laid open.

use super::*;
use crate::world::far::FarChunk;
use crate::world::light::LightView;
use crate::world::buried;
use crate::world::reveal::{Places, SIDES, Unlike, Ways, beside, seen_from_beside, way};
use rustc_hash::FxHashSet;
use std::collections::VecDeque;

/// With more places than this to be seen from outside, the chunk is sent whole. (A chunk that a
/// ravine or a wide cave opens into has some thousands.)
const MOST_OPEN: usize = 16384;
/// How near blocks are told of that nobody can see from where the player is, in sections of 16
/// blocks each way: at once, and when the player stayed in their section for a while.
const BESIDE: i32 = 1;
const CLOSE: i32 = 3;
const STAYED: Duration = Duration::from_secs(1);
/// How far all caves are told of that are open to where the player is.
const AROUND: i32 = 5;
/// How many looks in how many directions are taken along caves that go on farther than that, and
/// how far ahead of a moving player.
const LOOKS: usize = 1000;
const LOOK_EVERY: Duration = Duration::from_millis(100);
const AHEAD: f64 = 1.0;
/// How often some are told of, and about how many at a time.
const EVERY: Duration = Duration::from_millis(50);
const AT_ONCE: usize = 1024;
/// As many times as many when they are in the player's sight.
const SEEN_FASTER: usize = 3;

/// In place of the number of a part: what can be seen through the chunks beside.
const SIDES_OF: usize = usize::MAX;

/// In which order blocks are told of.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    /// They can be seen from outside.
    Open,
    /// They are in the player's sight, or will be in a moment.
    Seen,
    /// They are in caves around the player.
    Around,
    Caves,
    Buried,
}

/// A chunk that is real to the client but for some blocks.
struct Veiled {
    unlike: Arc<Unlike>,
    /// How many parts of `unlike.open` the client was told of.
    open: usize,
    /// Parts of the others that can be seen through the chunks beside this one, and which places the client
    /// was told of for that. (They come again with the others.)
    sides: Vec<Places>,
    told: FxHashSet<(usize, u16)>,
    /// The parts of `unlike.caves` and `unlike.buried` it was not told of.
    caves: Vec<usize>,
    buried: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Unveil {
    /// What the client was shown of the chunks it has only as seen from afar.
    pub shown: FxHashMap<ChunkPos, Arc<FarChunk>>,
    veiled: FxHashMap<ChunkPos, Veiled>,
    /// What lies deep in the rock where the client has another block, and the cube of 4x4x4 blocks the
    /// player's eyes were in when they were last near some of it.
    deep: FxHashMap<ChunkPos, Vec<Places>>,
    deep_at: Option<[i32; 3]>,
    /// The ways through the chunks it was told of, or will be.
    ways: FxHashMap<ChunkPos, Ways>,
    /// The sections around the player that are open to where they are, once that was worked out.
    around: Option<FxHashSet<[i32; 3]>>,
    /// When the next blocks are due.
    next: Option<Instant>,
    /// The sections that lie in the player's sight, while they have something to tell of.
    in_sight: FxHashSet<[i32; 3]>,
    /// When and from where the player last looked along caves, and how often they did.
    looked: Option<(Instant, [f64; 3])>,
    looks: u32,
    /// The section the player was in at the last turn.
    at: [i32; 3],
    /// When they came there.
    since: Option<Instant>,
    /// Nothing is left to tell of from there.
    done: bool,
}

impl Unveil {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The client has these chunks no more, or gets them anew.
    pub fn retain(&mut self, keep: impl Fn(&ChunkPos) -> bool) {
        self.shown.retain(|p, _| keep(p));
        self.veiled.retain(|p, _| keep(p));
        self.deep.retain(|p, _| keep(p));
        self.ways.retain(|p, _| keep(p));
        self.in_sight.retain(|s| keep(&ChunkPos { x: s[0], z: s[2] }));
    }

    /// The chunk was sent, as it is or (`shown`) as it looks from afar.
    pub fn sent(&mut self, p: ChunkPos, shown: Option<Arc<FarChunk>>) {
        self.veiled.remove(&p);
        self.deep.remove(&p);
        self.ways.remove(&p);
        match shown {
            Some(f) => self.shown.insert(p, f),
            None => self.shown.remove(&p),
        };
    }

    /// Take what lies deep in the rock out of these cubes of 4x4x4 blocks.
    fn take_deep(&mut self, chunks: impl Iterator<Item = ChunkPos>, cubes: impl Fn([i32; 3]) -> bool) -> Vec<(ChunkPos, Places)> {
        let mut out = Vec::new();
        for p in chunks {
            let Some(parts) = self.deep.get_mut(&p) else { continue };
            let low = crate::world::min_y() >> 2;
            parts.retain_mut(|(si, list)| {
                let at = |i: u16| [p.x << 2 | i as i32 >> 2 & 3, (*si as i32) << 2 | i as i32 >> 10, p.z << 2 | i as i32 >> 6 & 3];
                let (now, later): (Vec<u16>, Vec<u16>) = list.iter().partition(|&&i| {
                    let [x, y, z] = at(i);
                    cubes([x, y + low, z])
                });
                if !now.is_empty() {
                    out.push((p, (*si, now.into())));
                    *list = later.into();
                }
                !list.is_empty()
            });
            if parts.is_empty() {
                self.deep.remove(&p);
            }
        }
        out
    }

    /// The sections at most `reach` away that can be looked at from section `at`: from one to the
    /// next through sides that are open to each other, and never back again, as no look turns.
    /// (Chunks that nothing is known of count as open.)
    fn look_around(&self, at: [i32; 3], reach: i32) -> FxHashSet<[i32; 3]> {
        let (lowest, n) = (crate::world::min_y() >> 4, crate::world::chunk::sections() as i32);
        // For each section and side it is looked into at, the directions not taken on the way.
        let wide = 2 * reach as usize + 1;
        let mut free = vec![0u8; wide * wide * wide * 6];
        let place = |s: [i32; 3], side: usize| (0..3).fold(0, |n, i| n * wide + (s[i] - at[i] + reach) as usize) * 6 + side;
        let mut todo = VecDeque::from([(at, None, 0b11_1111u8)]);
        let mut sight = FxHashSet::default();
        while let Some((s, from, left)) = todo.pop_front() {
            sight.insert(s);
            let ways = match self.ways.get(&ChunkPos { x: s[0], z: s[2] }) {
                Some(w) => w.get((s[1] - lowest) as usize).copied().unwrap_or(!0),
                None => !0,
            };
            for (side, step) in SIDES.iter().enumerate() {
                if left >> side & 1 == 0 || from.is_some_and(|f| f == side || ways & way(f, side) == 0) {
                    continue;
                }
                let to: [i32; 3] = std::array::from_fn(|i| s[i] + step[i]);
                if (0..3).any(|i| (to[i] - at[i]).abs() > reach) || !(lowest..lowest + n).contains(&to[1]) {
                    continue;
                }
                let (side_in, left) = (side ^ 1, left & !(1 << (side ^ 1)));
                let known = &mut free[place(to, side_in)];
                if left & !*known != 0 {
                    *known |= left;
                    todo.push_back((to, Some(side_in), *known));
                }
            }
        }
        sight
    }
}

impl Conn {
    /// A chunk the client has as seen from afar is near now: tell it of what looks different.
    /// False: it has to be sent whole.
    pub(super) fn unveil(&mut self, p: ChunkPos) -> bool {
        let Some(shown) = self.unveil.shown.get(&p).cloned() else { return false };
        let Some(unlike) = self.world.unlike_ready(p, &shown) else { return true };
        if unlike.open.iter().map(|(_, l)| l.len()).sum::<usize>() > MOST_OPEN {
            log::debug!("chunk {} {} looks too different from afar: it is sent whole", p.x, p.z);
            return false;
        }
        self.unveil.shown.remove(&p);
        if !unlike.open.is_empty() || !unlike.caves.is_empty() || !unlike.buried.is_empty() {
            let (caves, buried) = ((0..unlike.caves.len()).collect(), (0..unlike.buried.len()).collect());
            self.unveil.ways.insert(p, unlike.ways.clone());
            self.unveil.veiled.insert(p, Veiled { unlike, open: 0, sides: Vec::new(), told: Default::default(), caves, buried });
            self.unveil.around = None;
            self.unveil.done = false;
        }
        self.unveil_sides(p);
        true
    }

    /// The client has another look of this chunk now: what can be seen through it of those beside it, and
    /// through those of it, is told of as what can be seen from outside.
    pub(super) fn unveil_sides(&mut self, p: ChunkPos) {
        if self.unveil.veiled.is_empty() {
            return;
        }
        for to in SIDES.into_iter().filter(|s| s[1] == 0) {
            let n = ChunkPos { x: p.x + to[0], z: p.z + to[2] };
            for (of, through, to) in [(p, n, to), (n, p, to.map(|v| -v))] {
                let Some(v) = self.unveil.veiled.get(&of) else { continue };
                if !self.loaded.contains(&through) {
                    continue;
                }
                let look = match self.unveil.shown.get(&through) {
                    Some(f) => Some(f.look()),
                    None => self.world.real_chunk(through),
                };
                let Some(look) = look else { continue };
                let parts = v.caves.iter().map(|&i| &v.unlike.caves[i]).chain(v.buried.iter().map(|&i| &v.unlike.buried[i]));
                let seen: Vec<(usize, Vec<u16>)> = parts.map(|part| (part.0, seen_from_beside(part, &look, to).collect())).collect();
                let v = self.unveil.veiled.get_mut(&of).expect("it is there");
                for (si, mut list) in seen {
                    list.retain(|i| v.told.insert((si, *i)));
                    if !list.is_empty() {
                        v.sides.push((si, list.into()));
                        self.unveil.done = false;
                    }
                }
            }
        }
    }

    /// Near the player's eyes the client knows all blocks as they are.
    fn deep_turn(&mut self) {
        if self.unveil.deep.is_empty() {
            return;
        }
        let eye = [self.pos.x, self.pos.y + EYE, self.pos.z].map(|v| v.floor() as i32 >> 2);
        if self.unveil.deep_at.replace(eye) == Some(eye) {
            return;
        }
        let chunks = (0..9).map(|i| ChunkPos { x: (eye[0] >> 2) + i % 3 - 1, z: (eye[2] >> 2) + i / 3 - 1 });
        let near = self.unveil.take_deep(chunks, |c| (0..3).all(|a| (c[a] - eye[a]).abs() <= buried::CLOSE));
        self.tell_deep(near);
    }

    /// The client is about to be shown these blocks, which are not there: what can be seen beside them is to
    /// be as it is.
    pub(super) fn unveil_beside(&mut self, shown: impl IntoIterator<Item = ([i32; 3], u16)>) {
        if self.unveil.deep.is_empty() {
            return;
        }
        let places = shown.into_iter().filter(|s| !buried::rock(s.1)).flat_map(|(p, _)| SIDES.iter().map(move |s| std::array::from_fn(|a| (p[a] + s[a]) >> 2)));
        let cubes: FxHashSet<[i32; 3]> = places.collect();
        let chunks: std::collections::BTreeSet<(i32, i32)> = cubes.iter().map(|c| (c[0] >> 2, c[2] >> 2)).collect();
        let near = self.unveil.take_deep(chunks.into_iter().map(|(x, z)| ChunkPos { x, z }), |c| cubes.contains(&c));
        self.tell_deep(near);
    }

    fn tell_deep(&mut self, list: Vec<(ChunkPos, Places)>) {
        for (p, part) in list {
            match self.world.real_chunk(p) {
                Some(real) => self.reveal_part(p, &part, &[], &real),
                None => {
                    // (It is told when it is there again.)
                    self.unveil.deep.entry(p).or_default().push(part);
                    self.unveil.deep_at = None;
                }
            }
        }
    }

    fn reveal_actor(&mut self, [x, y, z]: [i32; 3], state: u16, real: &crate::world::chunk::Chunk) {
        let data = real.block_entities.get(&crate::world::chunk::be_key(x, y, z));
        let Some(a) = crate::world::encode::bedrock_actor_here(x, y, z, state, data) else { return };
        self.send(BLOCK_ACTOR_DATA, |b| {
            b.block_pos(x, y, z);
            crate::nbt::write_bedrock_network(&a, b);
        });
        if crate::game::blockfx::bedrock_update_twice(state) {
            self.update_block(x, y, z, state, false);
        }
    }

    /// When `unveil_turn` has something to do next.
    pub(super) fn unveil_deadline(&self) -> Option<Instant> {
        self.unveil.next
    }

    /// Runs after every turn of the connection's loop: tells of some blocks in the ground.
    pub(super) fn unveil_turn(&mut self) {
        if self.stage == Stage::Playing {
            self.bared_turn();
            self.deep_turn();
        }
        if self.unveil.veiled.is_empty() || self.stage != Stage::Playing {
            self.unveil.next = None;
            return;
        }
        let now = Instant::now();
        if self.unveil.next.is_some_and(|t| now < t) {
            return;
        }
        let at = [self.pos.x, self.pos.y, self.pos.z].map(|v| (v.floor() as i32) >> 4);
        if self.unveil.at != at {
            self.unveil.at = at;
            self.unveil.since = Some(now);
            self.unveil.around = None;
            self.unveil.done = false;
        }
        let eye = [self.pos.x, self.pos.y + EYE, self.pos.z];
        let moved = self.unveil.looked.is_none_or(|(_, from)| (0..3).any(|i| (from[i] - eye[i]).abs() > 1.0));
        if moved {
            self.unveil.done = false;
        }
        if self.unveil.done {
            self.unveil.next = None;
            return;
        }
        self.unveil.next = Some(now + EVERY);
        if !self.chunk_room() {
            return;
        }
        let stayed = self.unveil.since.map_or(STAYED, |t| now - t);
        let close = if stayed < STAYED { BESIDE } else { CLOSE };
        let around = self.unveil.around.take().unwrap_or_else(|| self.unveil.look_around(at, AROUND));
        if self.unveil.looked.is_none_or(|(t, _)| moved && now - t >= LOOK_EVERY) {
            self.look_along_caves(now, eye);
        }
        // The surface first, however far it is; then what is in sight; then the ground around
        // the player.
        let lowest = crate::world::min_y() >> 4;
        let mut todo = Vec::new();
        for (p, v) in &self.unveil.veiled {
            let flat = (p.x - at[0]).pow(2) + (p.z - at[2]).pow(2);
            todo.extend((v.open..v.unlike.open.len()).map(|i| (Turn::Open, flat, *p, i)));
            todo.extend((!v.sides.is_empty()).then_some((Turn::Open, flat, *p, SIDES_OF)));
            let far = |part: &Places| flat + (part.0 as i32 + lowest - at[1]).pow(2);
            for &i in &v.caves {
                let part = &v.unlike.caves[i];
                let section = [p.x, part.0 as i32 + lowest, p.z];
                if self.unveil.in_sight.contains(&section) {
                    todo.push((Turn::Seen, far(part), *p, i));
                } else if around.contains(&section) {
                    todo.push((Turn::Around, far(part), *p, i));
                } else if far(part) <= CLOSE * CLOSE {
                    todo.push((Turn::Caves, far(part), *p, i));
                }
            }
            for &i in &v.buried {
                let far = far(&v.unlike.buried[i]);
                if far <= close * close {
                    todo.push((Turn::Buried, far, *p, i));
                }
            }
        }
        self.unveil.around = Some(around);
        if todo.is_empty() {
            self.unveil.done = stayed >= STAYED;
            self.unveil.next = (!self.unveil.done).then(|| now + (STAYED - stayed));
            return;
        }
        // (Fewer at a time to a game that answers late, before its view gets shorter for that.)
        self.tune.tuner.filling();
        let at_once = self.tune.tuner.chunk_bytes(AT_ONCE);
        todo.sort_unstable_by_key(|(turn, d, p, i)| (*turn, *d, p.x, p.z, *i));
        let mut told = 0;
        for (turn, _, p, i) in todo {
            // (One that is not loaded for the moment has its turn later.)
            let Some(real) = self.world.real_chunk(p) else { continue };
            let Some(v) = self.unveil.veiled.get_mut(&p) else { continue };
            let unlike = v.unlike.clone();
            let (mut sides, mut part) = (Vec::new(), None);
            match turn {
                Turn::Open if i == SIDES_OF => sides = std::mem::take(&mut v.sides),
                Turn::Open => {
                    v.open = i + 1;
                    part = Some(&unlike.open[i]);
                }
                Turn::Seen | Turn::Around | Turn::Caves => {
                    v.caves.retain(|c| *c != i);
                    part = Some(&unlike.caves[i]);
                }
                Turn::Buried => {
                    v.buried.retain(|b| *b != i);
                    part = Some(&unlike.buried[i]);
                }
            }
            if v.caves.is_empty() && v.buried.is_empty() && v.sides.is_empty() && v.open == unlike.open.len() {
                self.unveil.veiled.remove(&p);
            }
            for part in sides.iter().chain(part) {
                let others = match turn {
                    Turn::Open => None,
                    Turn::Seen | Turn::Around | Turn::Caves => {
                        let walls = self.outer_walls(p, part.0, &unlike);
                        Some(part.1.iter().copied().chain(walls).collect())
                    }
                    Turn::Buried => self.world.deep(p, &real, part.0, &part.1).map(|(deep, others)| {
                        if !deep.is_empty() {
                            self.unveil.deep.entry(p).or_default().push((part.0, deep.into()));
                            self.unveil.deep_at = None;
                        }
                        others.into()
                    }),
                };
                let others = others.map(|list| (part.0, list));
                let part = others.as_ref().unwrap_or(part);
                self.reveal_part(p, part, &unlike.dry, &real);
                told += part.1.len();
            }
            // (What is in sight cannot wait.)
            if told >= if turn == Turn::Seen { at_once * SEEN_FASTER } else { at_once } {
                break;
            }
        }
    }

    /// Find the sections that lie in the sight of a player at `eye`, or of one who goes on as they
    /// did since the last time, as far as chunks are real.
    fn look_along_caves(&mut self, now: Instant, eye: [f64; 3]) {
        let last = self.unveil.looked.replace((now, eye));
        if !self.in_the_dark() || self.unveil.veiled.values().all(|v| v.caves.is_empty()) {
            return;
        }
        let mut land = Land { world: &self.world, chunks: FxHashMap::default(), last: None };
        let (reach, mut from) = (self.real_radius() as f64 * 16.0, vec![eye]);
        if let Some((t, was)) = last {
            // (Not after a teleport, nor through the wall ahead.)
            let secs = (now - t).as_secs_f64();
            let speed: [f64; 3] = std::array::from_fn(|i| (eye[i] - was[i]) / secs);
            let fast = speed.iter().map(|v| v * v).sum::<f64>().sqrt();
            if secs < 1.0 && (1.0..200.0).contains(&fast) {
                let free = land.look(eye, speed.map(|v| v / fast), fast * AHEAD, &mut |_| ());
                let way = (free - 1.0).max(0.0) / fast;
                from.push(std::array::from_fn(|i| eye[i] + speed[i] * way));
            }
        }
        // Evenly around, and between the last ones the next time.
        self.unveil.looks = self.unveil.looks.wrapping_add(1);
        let turn = self.unveil.looks as f64 * 0.618_034;
        let mut seen = std::mem::take(&mut self.unveil.in_sight);
        for i in 0..LOOKS {
            let y = 1.0 - 2.0 * (i as f64 + turn.fract()) / LOOKS as f64;
            let (around, flat) = (i as f64 * 2.399_963 + turn, (1.0 - y * y).max(0.0).sqrt());
            let dir = [around.cos() * flat, y, around.sin() * flat];
            land.look(from[i % from.len()], dir, reach, &mut |s| {
                seen.insert(s);
            });
        }
        seen.retain(|s| {
            let si = (s[1] - (crate::world::min_y() >> 4)) as usize;
            self.unveil.veiled.get(&ChunkPos { x: s[0], z: s[2] }).is_some_and(|v| v.caves.iter().any(|&i| v.unlike.caves[i].0 == si))
        });
        self.unveil.in_sight = seen;
    }

    /// Buried places at the sides of a section that are walls of a cave in the one beside it.
    fn outer_walls(&self, p: ChunkPos, si: usize, unlike: &Unlike) -> Vec<u16> {
        let Some((_, buried)) = unlike.buried.iter().find(|(i, _)| *i == si) else { return Vec::new() };
        let mut out = Vec::new();
        for [x, y, z] in SIDES {
            let Some(chunk) = self.world.real_chunk(ChunkPos { x: p.x + x, z: p.z + z }) else { continue };
            let Some(s) = si.checked_add_signed(y as isize).and_then(|i| chunk.sections.get(i)) else { continue };
            out.extend(buried.iter().copied().filter(|&i| {
                // (One step back from the side is 15 steps on.)
                beside(i as usize, [x, y, z]).is_none() && beside(i as usize, [-15 * x, -15 * y, -15 * z]).is_some_and(|i| crate::world::reveal::clear(s.blocks.get(i)))
            }));
        }
        out
    }

    /// Whether no daylight reaches the player's head.
    fn in_the_dark(&self) -> bool {
        let [x, y, z] = [self.pos.x, self.pos.y + EYE, self.pos.z].map(|v| v.floor() as i32);
        let chunk = self.world.real_chunk(ChunkPos::of_block(x, z));
        // (The light starts a section below the lowest blocks.)
        chunk.is_some_and(|c| self.world.dim.contains_y(y) && c.light(true, x & 15, y - crate::world::min_y() + 16, z & 15) == 0)
    }

    /// Tell of these places of a section, which are as in `real`. `dry`: where the client has water that is
    /// not there.
    fn reveal_part(&mut self, p: ChunkPos, part: &Places, dry: &[Places], real: &Arc<crate::world::chunk::Chunk>) {
        let dry = dry.iter().find(|d| d.0 == part.0).map_or(&[][..], |d| &d.1);
        let (mut blocks, mut actors) = (Vec::with_capacity(part.1.len()), Vec::new());
        for (i, (at, state)) in part.1.iter().zip(places(p, part, real)) {
            let state = self.shown_at(at, state);
            blocks.push((at, state, crate::world::encode::bedrock_water_layer(state) || dry.binary_search(i).is_ok()));
            if crate::world::encode::has_bedrock_actor(state) {
                actors.push((at, state));
            }
        }
        self.blocks_of_section([p.x, part.0 as i32 + (crate::world::min_y() >> 4), p.z], blocks);
        for (at, state) in actors {
            self.reveal_actor(at, state, real);
        }
    }

    /// Show blocks of one section, all in one packet, as Mojang's server tells of blocks that change
    /// together: where each is, what it is, and `Event::BlockChanged::layer`.
    pub(super) fn blocks_of_section(&mut self, section: [i32; 3], mut list: Vec<([i32; 3], u16, bool)>) {
        let hashes = data::java_to_bedrock();
        list.retain(|&(at, state, _)| {
            self.border_uncover((at[0], at[1], at[2]));
            // An item frame shown in that block stays while the block is air.
            hashes[state as usize] != hashes[0] || !self.decor_block_changed((at[0], at[1], at[2]))
        });
        if list.is_empty() {
            return;
        }
        // (The order is free: the one that packs best, see `blocks::Shared`.)
        list.sort_unstable_by_key(|&([x, y, z], state, _)| (hashes[state as usize], y, z, x));
        let put = |b: &mut Vec<u8>, [x, y, z]: [i32; 3], hash: u32| {
            b.block_pos(x, y, z);
            b.uvar(hash);
            b.uvar(0b11); // neighbours | network
            b.uvar64(0); // no falling block it comes from or becomes
            b.uvar(0);
        };
        self.send(UPDATE_SUB_CHUNK_BLOCKS, |b| {
            let [x, y, z] = section.map(|v| v * 16);
            b.block_pos(x, y, z);
            b.uvar(list.len() as u32);
            for &(at, state, _) in &list {
                put(b, at, hashes[state as usize]);
            }
            b.uvar(list.iter().filter(|l| l.2).count() as u32);
            for &(at, state, _) in list.iter().filter(|l| l.2) {
                put(b, at, liquid(state));
            }
        });
    }
}

/// The real chunks around a player, to look through.
struct Land<'a> {
    world: &'a crate::world::World,
    chunks: FxHashMap<ChunkPos, Option<Arc<crate::world::chunk::Chunk>>>,
    last: Option<(ChunkPos, Option<Arc<crate::world::chunk::Chunk>>)>,
}

impl Land<'_> {
    /// Whether one can look through the block at a place. (Not where nothing is known.)
    fn clear(&mut self, [x, y, z]: [i32; 3]) -> bool {
        let p = ChunkPos::of_block(x, z);
        if self.last.as_ref().is_none_or(|(l, _)| *l != p) {
            let chunk = self.chunks.entry(p).or_insert_with(|| self.world.real_chunk(p));
            self.last = Some((p, chunk.clone()));
        }
        let Some((_, Some(chunk))) = &self.last else { return false };
        let y = y - crate::world::min_y();
        chunk.sections.get((y >> 4) as usize).is_some_and(|s| crate::world::reveal::clear(s.blocks.get(((y & 15) << 8 | (z & 15) << 4 | x & 15) as usize)))
    }

    /// Look from a place into a direction, at most `reach` far: tells of the sections on the way
    /// and returns how far it is to what stands there.
    fn look(&mut self, from: [f64; 3], dir: [f64; 3], reach: f64, on_the_way: &mut dyn FnMut([i32; 3])) -> f64 {
        let mut at = from.map(|v| v.floor() as i32);
        let each = dir.map(|d| 1.0 / d.abs().max(1e-9));
        let mut next: [f64; 3] = std::array::from_fn(|i| {
            let into = from[i] - from[i].floor();
            (if dir[i] > 0.0 { 1.0 - into } else { into }) * each[i]
        });
        let (mut far, mut section) = (0.0, None);
        while far < reach {
            let s = at.map(|v| v >> 4);
            if section != Some(s) {
                section = Some(s);
                on_the_way(s);
            }
            if !self.clear(at) {
                return far;
            }
            let axis = (0..3).min_by(|&a, &b| next[a].total_cmp(&next[b])).unwrap_or(0);
            far = next[axis];
            next[axis] += each[axis];
            at[axis] += if dir[axis] > 0.0 { 1 } else { -1 };
        }
        reach
    }
}

/// The places of one section, and what the real chunk has there now.
fn places<'a>(p: ChunkPos, (si, list): &'a Places, real: &'a crate::world::chunk::Chunk) -> impl Iterator<Item = ([i32; 3], u16)> + 'a {
    let y = *si as i32 * 16 + crate::world::min_y();
    let blocks = &real.sections[*si].blocks;
    list.iter().map(move |&i| {
        let (dx, dy, dz) = (i as i32 & 15, i as i32 >> 8, i as i32 >> 4 & 15);
        ([p.x * 16 + dx, y + dy, p.z * 16 + dz], blocks.get(i as usize))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rock all around but for a tunnel: east from the player's section for three sections, then
    /// up. What it leads to is in sight, with the rock at its end, and what is behind rock is not.
    #[test]
    fn looks_go_along_caves() {
        let (lowest, n) = (crate::world::min_y() >> 4, crate::world::chunk::sections());
        let mut u = Unveil::default();
        for x in -6..=6 {
            for z in -6..=6 {
                let mut ways = vec![0; n];
                if z == 0 && (0..3).contains(&x) {
                    ways[2] = way(0, 1);
                } else if z == 0 && x == 3 {
                    ways[2] = way(0, 3);
                    ways[3] = way(2, 3);
                }
                u.ways.insert(ChunkPos { x, z }, ways.into());
            }
        }
        let y = lowest + 2;
        let sight = u.look_around([0, y, 0], 5);
        for s in [[0, y, 0], [1, y, 0], [2, y, 0], [3, y, 0], [3, y + 1, 0], [3, y + 2, 0]] {
            assert!(sight.contains(&s), "{s:?}");
        }
        // (Of the player's own section every side counts as open.)
        assert!(sight.contains(&[0, y, 1]) && !sight.contains(&[0, y, 2]));
        assert!(!sight.contains(&[4, y, 0]) && !sight.contains(&[3, y + 3, 0]) && !sight.contains(&[1, y, 1]));
        // Without a turn back: from above, the tunnel is not seen to its other end and beyond.
        assert!(u.look_around([3, y + 1, 0], 2).iter().all(|s| (s[0] - 3).abs() <= 2 && (s[1] - y - 1).abs() <= 2 && s[2].abs() <= 2));
    }
}
