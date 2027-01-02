//! The blocks that changed in a tick as Bedrock packets, made once for every Bedrock player, and
//! packed once for all who have the same chunks.
//!
//! Mojang's server tells of blocks that change together with one packet for each cube of 16 blocks. So
//! does Flint where many do: a game that is told of thousands of blocks one by one, as in the blast of a
//! thousand TNT, is busy with each, and comes to drawing them only when it is all over.
//!
//! A client takes all packets of a batch in before it shows anything, so the order among the
//! blocks is free, and Flint takes the one that packs best: by kind, then by height and row. Then a
//! block mostly differs from the one before it in a single byte. What is told of one and the
//! same block stays in its order.

use super::packets::*;
use super::shared::put_packet;
use crate::data;
use crate::game::SectionChange;
use crate::net::buf::Put;
use crate::net::deflate::with_deflater;
use crate::world::ChunkPos;
use crate::world::encode::{bedrock_block_actor, bedrock_water_layer};
use parking_lot::Mutex;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::{Arc, OnceLock};

/// Fewer bytes than these go along with the other packets of the tick.
const WORTH_PACKING: usize = 1024;

#[derive(Debug, Default)]
pub struct Shared {
    chunks: Vec<ChunkPos>,
    /// Each packet, after its length, as it lies in a batch.
    packets: Vec<u8>,
    /// Whose packets come one after the other: which of `chunks`, and where they end.
    spans: Vec<(u32, u32)>,
    /// Compressed, for those who have the same of the chunks: whoever plays at one place does,
    /// however much changes elsewhere.
    packed: Mutex<Vec<(Vec<bool>, Packed)>>,
}

/// Made by the first who needs it.
type Packed = Arc<OnceLock<Vec<u8>>>;

/// How hard the few blocks are that Bedrock games dig faster than Java ones (script `digpace` of
/// tools/bedrock_diff held all blocks against Mojang's server).
pub fn hardness(state: u16) -> Option<f32> {
    static OWN: OnceLock<Vec<(u16, f32)>> = OnceLock::new();
    let reg = data::blocks::registry();
    let own = OWN.get_or_init(|| {
        let of = |names: &[&str], h: f32| names.iter().filter_map(|n| reg.block(n)).map(|b| (reg.block_index(b.default), h)).collect::<Vec<_>>();
        [of(&["obsidian", "crying_obsidian"], 35.0), of(&["snow_bricks", "snow_brick_stairs", "snow_brick_slab", "snow_brick_wall"], 0.5)].concat()
    });
    let block = reg.block_index(state);
    own.iter().find(|(b, _)| *b == block).map(|(_, h)| *h)
}

/// UpdateBlock: what stands at a place, or what its second layer holds.
pub fn put_update(b: &mut Vec<u8>, at: [i32; 3], hash: u32, layer: bool) {
    put_flagged(b, at, hash, layer, 0b11); // neighbours | network
}

/// The same with `priority`, which asks the client to draw the change at once. Otherwise it draws its
/// cubes of 16 blocks anew one after the other, and where one with the new blocks meets one with the old
/// ones there may be a hole for a moment. (That is work for the device: only for few cubes.)
pub fn put_prompt(b: &mut Vec<u8>, at: [i32; 3], hash: u32, layer: bool) {
    put_flagged(b, at, hash, layer, 0b1011);
}

fn put_flagged(b: &mut Vec<u8>, [x, y, z]: [i32; 3], hash: u32, layer: bool, flags: u32) {
    b.block_pos(x, y, z);
    b.uvar(hash);
    b.uvar(flags);
    b.uvar(layer as u32);
}

/// What a place holds now.
pub struct Told {
    pub at: [i32; 3],
    pub hash: u32,
    /// The falling thing that the block has just become or has been, and whether it landed: see `put_synced`.
    pub fall: Option<(i32, bool)>,
}

impl Told {
    pub fn new(at: [i32; 3], hash: u32) -> Told {
        Told { at, hash, fall: None }
    }
}

/// UpdateSubChunkBlocks: what blocks of one cube are now, and what the second layer of some of them holds.
/// (In any order; they go out in the one that packs best.)
pub fn put_together(b: &mut Vec<u8>, section: [i32; 3], blocks: &mut [Told], layers: &mut [Told]) {
    let [x, y, z] = section.map(|v| v * 16);
    b.block_pos(x, y, z);
    for list in [blocks, layers] {
        list.sort_unstable_by_key(|t| (t.hash, t.at[1], t.at[2], t.at[0]));
        b.uvar(list.len() as u32);
        for t in &*list {
            let [x, y, z] = t.at;
            b.block_pos(x, y, z);
            b.uvar(t.hash);
            // (As Mojang's server has it here: network, and neighbours only with what falls.)
            b.uvar(0b10 | t.fall.is_some() as u32);
            let (id, how) = t.fall.map_or((0, 0), |(id, landed)| (id as u64, 1 + landed as u32));
            b.uvar64(id);
            b.uvar(how);
        }
    }
}

/// UpdateBlockSynced: the same of a block that something falling has just left or become. The
/// client shows the one until it can show the other.
pub fn put_synced(b: &mut Vec<u8>, at: [i32; 3], hash: u32, id: i32, landed: bool) {
    put_update(b, at, hash, false);
    b.uvar64(id as u64);
    b.uvar64(1 + landed as u64);
}

/// What the second layer of a wet or a dry block holds.
pub fn liquid(state: u16) -> u32 {
    data::java_to_bedrock()[if bedrock_water_layer(state) { data::generated::WATER } else { data::generated::AIR } as usize]
}

impl Shared {
    pub fn new(sections: &[SectionChange]) -> Shared {
        let mut s = Shared::default();
        let mut number: FxHashMap<ChunkPos, u32> = FxHashMap::default();
        let hashes = data::java_to_bedrock();
        s.packets.reserve(sections.iter().map(|c| 24 + c.blocks.len() * 14).sum());
        let (mut blocks, mut layers, mut together) = (Vec::new(), Vec::new(), Vec::new());
        for c in sections {
            let at = ChunkPos { x: c.section[0], z: c.section[2] };
            let chunk = *number.entry(at).or_insert_with(|| {
                s.chunks.push(at);
                s.chunks.len() as u32 - 1
            });
            blocks.clear();
            layers.clear();
            blocks.extend(c.blocks.iter().map(|b| Told::new(c.pos(b.0), hashes[b.1 as usize])));
            layers.extend(c.blocks.iter().filter(|b| b.2).map(|b| Told::new(c.pos(b.0), liquid(b.1))));
            together.clear();
            together.uvar(UPDATE_SUB_CHUNK_BLOCKS);
            put_together(&mut together, c.section, &mut blocks, &mut layers);
            s.add(chunk, |b| {
                b.uvar(together.len() as u32);
                b.extend_from_slice(&together);
            });
            for &(at, state, _) in &c.blocks {
                let p = c.pos(at);
                let Some(actor) = bedrock_block_actor(p[0], p[1], p[2], state, None) else { continue };
                let mut body = Vec::with_capacity(256);
                body.uvar(BLOCK_ACTOR_DATA);
                body.block_pos(p[0], p[1], p[2]);
                crate::nbt::write_bedrock_network(&actor, &mut body);
                s.add(chunk, |b| {
                    b.uvar(body.len() as u32);
                    b.extend_from_slice(&body);
                    if crate::game::blockfx::bedrock_update_twice(state) {
                        put_packet(b, UPDATE_BLOCK, |b| put_update(b, p, hashes[state as usize], false));
                    }
                });
            }
        }
        s
    }

    fn add(&mut self, chunk: u32, write: impl FnOnce(&mut Vec<u8>)) {
        write(&mut self.packets);
        let end = self.packets.len() as u32;
        match self.spans.last_mut() {
            Some(last) if last.0 == chunk => last.1 = end,
            _ => self.spans.push((chunk, end)),
        }
    }

    /// The packets for somebody with these chunks: as a piece of a deflate stream if they are
    /// worth it, or as they are, into `out`.
    pub fn pick(&self, loaded: &FxHashSet<ChunkPos>, level: Option<u32>, out: &mut Vec<u8>) -> Option<Packed> {
        let has: Vec<bool> = self.chunks.iter().map(|c| loaded.contains(c)).collect();
        let size = self.parts(&has).map(|p| p.len()).sum::<usize>();
        let Some(level) = level.filter(|_| size >= WORTH_PACKING) else {
            self.parts(&has).for_each(|p| out.extend_from_slice(p));
            return None;
        };
        let packed = {
            let mut all = self.packed.lock();
            match all.iter().find(|p| p.0 == has) {
                Some(p) => p.1.clone(),
                None => {
                    all.push((has.clone(), Packed::default()));
                    all[all.len() - 1].1.clone()
                }
            }
        };
        packed.get_or_init(|| {
            let mut plain = Vec::new();
            if !has.iter().all(|h| *h) {
                plain.reserve_exact(size);
                self.parts(&has).for_each(|p| plain.extend_from_slice(p));
            }
            let mut packed = Vec::with_capacity(size / 4);
            with_deflater(level, |d| d.part(if plain.is_empty() { &self.packets } else { &plain }, &mut packed));
            packed.shrink_to_fit();
            packed
        });
        Some(packed)
    }

    /// The stretches of packets about the chunks that somebody has.
    fn parts(&self, has: &[bool]) -> impl Iterator<Item = &[u8]> {
        let mut from = 0;
        self.spans.iter().filter_map(move |&(chunk, end)| {
            let part = &self.packets[std::mem::replace(&mut from, end as usize)..end as usize];
            has[chunk as usize].then_some(part)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::buf::Reader;

    type At = [i32; 3];

    #[test]
    fn a_change_to_draw_at_once_only_has_one_more_flag() {
        let (mut usual, mut prompt) = (Vec::new(), Vec::new());
        put_update(&mut usual, [1, 64, -2], 77, true);
        put_prompt(&mut prompt, [1, 64, -2], 77, true);
        let at = usual.len() - 2;
        assert_eq!((usual[at], prompt[at]), (0b0011, 0b1011));
        usual[at] = prompt[at];
        assert_eq!(usual, prompt);
    }

    /// What is told of each block, each block's in the order it came in: of a layer what it holds, or
    /// the data.
    fn by_block(mut left: &[u8]) -> std::collections::BTreeMap<At, Vec<Vec<u8>>> {
        let mut found: std::collections::BTreeMap<At, Vec<Vec<u8>>> = Default::default();
        let place = |r: &mut Reader| [r.zz32().unwrap(), r.zz32().unwrap(), r.zz32().unwrap()];
        let holds = |hash: u32, layer: u32| [&hash.to_le_bytes()[..], &[layer as u8]].concat();
        while !left.is_empty() {
            let mut r = Reader::new(left);
            let len = r.uvar().unwrap() as usize;
            let head = left.len() - r.remaining();
            let one = &left[head..head + len];
            left = &left[head + len..];
            let mut r = Reader::new(one);
            match r.uvar().unwrap() {
                UPDATE_SUB_CHUNK_BLOCKS => {
                    let cube = place(&mut r);
                    for layer in 0..2 {
                        for _ in 0..r.uvar().unwrap() {
                            let at = place(&mut r);
                            assert_eq!(at.map(|v| v & !15), cube);
                            let hash = r.uvar().unwrap();
                            assert_eq!([r.uvar().unwrap(), r.uvar().unwrap(), r.uvar().unwrap()], [0b10, 0, 0]);
                            found.entry(at).or_default().push(holds(hash, layer));
                        }
                    }
                }
                UPDATE_BLOCK => {
                    let at = place(&mut r);
                    let (hash, _, layer) = (r.uvar().unwrap(), r.uvar().unwrap(), r.uvar().unwrap());
                    found.entry(at).or_default().push(holds(hash, layer));
                }
                id => {
                    assert_eq!(id, BLOCK_ACTOR_DATA);
                    found.entry(place(&mut r)).or_default().push(one.to_vec());
                    continue;
                }
            }
            assert_eq!(r.remaining(), 0);
        }
        found
    }

    /// Block by block, as it is told where few change.
    fn one_by_one(sections: &[SectionChange], loaded: &FxHashSet<ChunkPos>) -> Vec<u8> {
        let mut out = Vec::new();
        let hashes = data::java_to_bedrock();
        for s in sections {
            for &(at, state, layer) in &s.blocks {
                let p = s.pos(at);
                if !loaded.contains(&ChunkPos::of_block(p[0], p[2])) {
                    continue;
                }
                put_packet(&mut out, UPDATE_BLOCK, |b| put_update(b, p, hashes[state as usize], false));
                if layer {
                    put_packet(&mut out, UPDATE_BLOCK, |b| put_update(b, p, liquid(state), true));
                }
                if let Some(a) = bedrock_block_actor(p[0], p[1], p[2], state, None) {
                    let mut body = Vec::new();
                    body.uvar(BLOCK_ACTOR_DATA);
                    body.block_pos(p[0], p[1], p[2]);
                    crate::nbt::write_bedrock_network(&a, &mut body);
                    out.uvar(body.len() as u32);
                    out.extend(body);
                    if crate::game::blockfx::bedrock_update_twice(state) {
                        put_packet(&mut out, UPDATE_BLOCK, |b| put_update(b, p, hashes[state as usize], false));
                    }
                }
            }
        }
        out
    }

    /// Sand that falls or lands is told of with what it became or was, as in a packet of its own.
    #[test]
    fn what_falls_is_told_with_the_others() {
        let mut out = Vec::new();
        let mut blocks = [Told { fall: Some((700, true)), ..Told::new([-3, 70, 5], 9) }, Told::new([-4, 70, 5], 9), Told { fall: Some((701, false)), ..Told::new([-3, 71, 5], 4) }];
        put_together(&mut out, [-1, 4, 0], &mut blocks, &mut []);
        let mut r = Reader::new(&out);
        let place = |r: &mut Reader| [r.zz32().unwrap(), r.zz32().unwrap(), r.zz32().unwrap()];
        assert_eq!((place(&mut r), r.uvar().unwrap()), ([-16, 64, 0], 3));
        for (at, rest) in [([-3, 71, 5], [4, 0b11, 701, 1]), ([-4, 70, 5], [9, 0b10, 0, 0]), ([-3, 70, 5], [9, 0b11, 700, 2])] {
            assert_eq!(place(&mut r), at);
            assert_eq!(std::array::from_fn(|_| r.uvar().unwrap()), rest);
        }
        assert_eq!((r.uvar().unwrap(), r.remaining()), (0, 0));
    }

    /// Whichever chunks somebody has, they are told the same of each block, in the same order,
    /// as if they were told block by block; packed or not.
    #[test]
    fn everyone_is_told_the_same_of_each_block() {
        let mut rng = fastrand::Rng::with_seed(9);
        let states = data::java_to_bedrock().len() as u16;
        let mut packed_ones = 0;
        for round in 0..60 {
            let mut used = FxHashSet::default();
            let mut sections = Vec::new();
            for _ in 0..rng.usize(1..12) {
                let section = [rng.i32(-3..3), rng.i32(-4..20), rng.i32(-3..3)];
                if !used.insert(section) {
                    continue;
                }
                let mut places = FxHashSet::default();
                let blocks = (0..rng.usize(1..200)).map(|_| (rng.u16(..4096), rng.u16(..states), rng.bool())).filter(|b| places.insert(b.0)).collect();
                sections.push(SectionChange::new(section, blocks));
            }
            let shared = Shared::new(&sections);
            let mut loaded = FxHashSet::default();
            for player in 0..6 {
                // (Every second player has the chunks of the one before.)
                if player % 2 == 0 {
                    loaded = shared.chunks.iter().copied().filter(|_| player == 0 || rng.bool()).collect();
                }
                let mut got = Vec::new();
                let level = (round % 2 == 0).then_some(4);
                if let Some(packed) = shared.pick(&loaded, level, &mut got) {
                    assert!(got.is_empty());
                    packed_ones += 1;
                    let mut stream = packed.get().unwrap().clone();
                    stream.extend(crate::net::deflate::FINAL_BLOCK);
                    assert!(crate::net::deflate::inflate(false, &stream, &mut got, 1 << 24));
                }
                assert_eq!(by_block(&got), by_block(&one_by_one(&sections, &loaded)));
            }
            assert!(shared.packed.lock().len() <= 3);
        }
        assert!(packed_ones > 100);
    }

    /// A field of one kind of block says little more than which row each is in.
    #[test]
    fn rows_of_a_kind_pack_well() {
        let sections: Vec<SectionChange> = (0..16)
            .map(|i| {
                // (In the order a machine would have changed them: every which way.)
                let mut blocks: Vec<_> = (0..256u16).map(|at| (at << 4 | 3, crate::data::generated::STONE, false)).collect();
                fastrand::Rng::with_seed(i as u64).shuffle(&mut blocks);
                SectionChange::new([i % 4, 0, i / 4], blocks)
            })
            .collect();
        let shared = Shared::new(&sections);
        let packed = shared.pick(&shared.chunks.iter().copied().collect(), Some(4), &mut Vec::new()).unwrap().get().unwrap().len();
        assert!(packed < 2 * 4096, "{packed}");
    }
}
