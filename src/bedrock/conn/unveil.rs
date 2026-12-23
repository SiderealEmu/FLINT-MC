//! Chunks that were shown from afar become the real ones where they are, block by block
//! (`world::reveal` says why). What can be seen from outside is told of as soon as a chunk is
//! within the real distance. What is in the ground follows when the player is close to it, or
//! is in the ground too: nearest first, and only so much at a time, as each block is work for
//! the client.

use super::*;
use crate::world::far::FarChunk;
use crate::world::light::LightView;
use crate::world::reveal::{Places, Unlike};

/// With more places than this to be seen from outside, the chunk is sent whole. (A chunk that a
/// ravine or a wide cave opens into has some thousands.)
const MOST_OPEN: usize = 16384;
/// How near the hidden blocks are told of, in sections of 16 blocks each way: to somebody in
/// daylight, and to somebody in the dark, who may see along a cave.
const CLOSE: i32 = 4;
const CLOSE_IN_CAVES: i32 = 6;
/// How often some are told of, and about how many at a time.
const EVERY: Duration = Duration::from_millis(50);
const AT_ONCE: usize = 1024;

/// A chunk that is real to the client but for some blocks.
struct Veiled {
    unlike: Arc<Unlike>,
    /// How many parts of `unlike.open` the client was told of.
    open: usize,
    /// The parts of `unlike.hidden` it was not told of.
    hidden: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Unveil {
    /// What the client was shown of the chunks it has only as seen from afar.
    pub shown: FxHashMap<ChunkPos, Arc<FarChunk>>,
    veiled: FxHashMap<ChunkPos, Veiled>,
    /// When the next blocks are due.
    next: Option<Instant>,
    /// Where the player was when nothing was left to tell of nearby.
    done_at: Option<([i32; 3], i32)>,
}

impl Unveil {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The client has these chunks no more, or gets them anew.
    pub fn retain(&mut self, keep: impl Fn(&ChunkPos) -> bool) {
        self.shown.retain(|p, _| keep(p));
        self.veiled.retain(|p, _| keep(p));
    }

    /// The chunk was sent, as it is or (`shown`) as it looks from afar.
    pub fn sent(&mut self, p: ChunkPos, shown: Option<Arc<FarChunk>>) {
        self.veiled.remove(&p);
        match shown {
            Some(f) => self.shown.insert(p, f),
            None => self.shown.remove(&p),
        };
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
        if !unlike.open.is_empty() || !unlike.hidden.is_empty() {
            let hidden = (0..unlike.hidden.len()).collect();
            self.unveil.veiled.insert(p, Veiled { unlike, open: 0, hidden });
            self.unveil.done_at = None;
        }
        true
    }

    /// One block as the real chunk has it, with what belongs to it.
    fn reveal_block(&mut self, [x, y, z]: [i32; 3], state: u16, real: &crate::world::chunk::Chunk) {
        let state = self.mirages.shown([x, y, z], state);
        self.update_block(x, y, z, state, true);
        self.reveal_actor([x, y, z], state, real);
    }

    fn reveal_actor(&mut self, [x, y, z]: [i32; 3], state: u16, real: &crate::world::chunk::Chunk) {
        let data = real.block_entities.get(&crate::world::chunk::be_key(x, y, z));
        let Some(a) = crate::world::encode::bedrock_block_actor(x, y, z, state, data) else { return };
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
        if self.unveil.veiled.is_empty() || self.stage != Stage::Playing {
            self.unveil.next = None;
            return;
        }
        let now = Instant::now();
        if self.unveil.next.is_some_and(|t| now < t) {
            return;
        }
        let at = [self.pos.x, self.pos.y, self.pos.z].map(|v| (v.floor() as i32) >> 4);
        let reach = if self.in_the_dark() { CLOSE_IN_CAVES } else { CLOSE };
        if self.unveil.done_at == Some((at, reach)) {
            self.unveil.next = None;
            return;
        }
        self.unveil.next = Some(now + EVERY);
        if !self.chunk_room() {
            return;
        }
        // The surface first, however far it is; then the ground around the player.
        let lowest = crate::world::min_y() >> 4;
        let mut todo = Vec::new();
        for (p, v) in &self.unveil.veiled {
            let flat = (p.x - at[0]).pow(2) + (p.z - at[2]).pow(2);
            todo.extend((v.open..v.unlike.open.len()).map(|i| (false, flat, *p, i)));
            if flat <= reach * reach {
                let far = |i: usize| flat + (v.unlike.hidden[i].0 as i32 + lowest - at[1]).pow(2);
                todo.extend(v.hidden.iter().map(|&i| (true, far(i), *p, i)).filter(|(_, d, ..)| *d <= reach * reach));
            }
        }
        if todo.is_empty() {
            self.unveil.done_at = Some((at, reach));
            self.unveil.next = None;
            return;
        }
        todo.sort_unstable_by_key(|(hidden, d, p, i)| (*hidden, *d, p.x, p.z, *i));
        let mut told = 0;
        for (hidden, _, p, i) in todo {
            // (One that is not loaded for the moment has its turn later.)
            let Some(real) = self.world.real_chunk(p) else { continue };
            let Some(v) = self.unveil.veiled.get_mut(&p) else { continue };
            let unlike = v.unlike.clone();
            let part = if hidden {
                v.hidden.retain(|h| *h != i);
                &unlike.hidden[i]
            } else {
                v.open = i + 1;
                &unlike.open[i]
            };
            if v.hidden.is_empty() && v.open == unlike.open.len() {
                self.unveil.veiled.remove(&p);
            }
            if hidden {
                self.reveal_part(p, part, &real);
            } else {
                for (at, state) in places(p, part, &real) {
                    self.reveal_block(at, state, &real);
                }
            }
            told += part.1.len();
            if told >= AT_ONCE {
                break;
            }
        }
    }

    /// Whether no daylight reaches the player's head.
    fn in_the_dark(&self) -> bool {
        let [x, y, z] = [self.pos.x, self.pos.y + EYE, self.pos.z].map(|v| v.floor() as i32);
        let chunk = self.world.real_chunk(ChunkPos::of_block(x, z));
        // (The light starts a section below the lowest blocks.)
        chunk.is_some_and(|c| self.world.dim.contains_y(y) && c.light(true, x & 15, y - crate::world::min_y() + 16, z & 15) == 0)
    }

    /// The hidden blocks of one section, all in one packet, as Mojang's server tells of blocks
    /// that change together.
    fn reveal_part(&mut self, p: ChunkPos, part: &Places, real: &Arc<crate::world::chunk::Chunk>) {
        let water = data::java_to_bedrock()[data::generated::WATER as usize];
        let (mut blocks, mut wet) = (Vec::with_capacity(part.1.len()), Vec::new());
        let mut actors = Vec::new();
        for (at, state) in places(p, part, real) {
            let state = self.mirages.shown(at, state);
            let hash = data::java_to_bedrock()[state as usize];
            self.border_uncover((at[0], at[1], at[2]));
            // An item frame shown in that block stays while the block is air.
            if hash == data::java_to_bedrock()[0] && self.decor_block_changed((at[0], at[1], at[2])) {
                continue;
            }
            blocks.push((at, hash));
            if crate::world::encode::bedrock_water_layer(state) {
                wet.push((at, water));
            }
            if real.block_entities.contains_key(&crate::world::chunk::be_key(at[0], at[1], at[2])) {
                actors.push((at, state));
            }
        }
        let y = (part.0 as i32) * 16 + crate::world::min_y();
        self.send(UPDATE_SUB_CHUNK_BLOCKS, |b| {
            b.block_pos(p.x * 16, y, p.z * 16);
            for list in [&blocks, &wet] {
                b.uvar(list.len() as u32);
                for &([x, y, z], hash) in list {
                    b.block_pos(x, y, z);
                    b.uvar(hash);
                    b.uvar(0b11); // neighbours | network
                    b.uvar64(0); // no falling block it comes from or becomes
                    b.uvar(0);
                }
            }
        });
        for (at, state) in actors {
            self.reveal_actor(at, state, real);
        }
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
