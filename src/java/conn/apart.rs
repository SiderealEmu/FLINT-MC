//! Plugin blocks whose look is an entity's, for Java clients.
//!
//! A Java client only knows the block states of its game, and plugins may have more blocks than
//! there are states to spare. All blocks past the last one are shown as the same state, of which
//! nothing is drawn (`data::java_blocks::goes_on`), and each of them has an entity that holds its
//! look: an item display, which only this client is told of. It costs a client more than a block
//! does, so there is none for a block that is shut in by others.
//!
//! A client of an older game may have fewer states, and more such blocks (`java_blocks::apart_without`).
//!
//! The client draws an entity in the light at the place it stands at. Within a full block that is
//! none, so the one for such a block stands in a place beside it that light reaches.
//!
//! It draws the cracks of a block that is dug over the state it knows, so over nothing: here they
//! are entities too, one around each box of the block's outline (`plugin::cracks`).
//!
//! Checked against the code of the 26.4.1 client (`Display.updateCulling`, `getLightProbePosition`,
//! `DisplayRenderer.ItemDisplayRenderer`).

use super::Play;
use crate::data::blocks::{flag, registry};
use crate::data::java_blocks::{look_alike, shown};
use crate::data::outlines;
use crate::game::mirage::Mirages;
use crate::game::mob::types_gen::{id, meta, ser};
use crate::java::older::V1_21_4;
use crate::java::packets::{JavaPut, cb};
use crate::net::buf::Put;
use crate::plugin::{content, cracks, models};
use crate::world::chunk::Chunk;
use crate::world::{ChunkPos, World};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// The numbers of these entities are far from those of the game's, which count up from 1, and of
/// the cracks in blocks, which count down from -1.
const FIRST: i32 = i32::MIN / 2;

/// How far away such an entity is drawn, in 64 blocks: as far as anybody sees.
const FAR: f32 = 8.0;

/// How far away cracks are drawn, in 64 blocks: as far as the game draws its own.
const CRACKS_FAR: f32 = 0.5;

/// After so long at one stage the game takes cracks away: who made them may be gone.
const CRACKS_STAY: Duration = Duration::from_secs(20);

/// How far in front of the block they are, so that they are not within its sides.
const BEFORE: f32 = 1.0 / 256.0;

/// The places around a block, those first that are likely to have the light it is seen in.
const AROUND: [[i32; 3]; 6] = [[0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0], [0, -1, 0]];

type Pos = [i32; 3];

/// The entities a client has for such blocks.
#[derive(Default)]
pub(super) struct Apart {
    chunks: FxHashMap<ChunkPos, BTreeMap<Pos, Drawn>>,
    /// The cracks there are, by who digs.
    cracks: BTreeMap<i32, Cracks>,
    told: i32,
}

/// The cracks somebody makes in such a block, one entity for each of its boxes.
struct Cracks {
    pos: Pos,
    look: Look,
    stage: u8,
    ids: Vec<i32>,
    /// When it came to this stage.
    since: Instant,
}

struct Drawn {
    id: i32,
    look: Look,
}

/// What is drawn: a state, by an entity that stands so far from the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Look {
    pub state: u16,
    pub from: [i32; 3],
}

impl Apart {
    /// All entities, for a client that is to forget them.
    pub(super) fn ids(&self) -> impl Iterator<Item = i32> + '_ {
        self.chunks.values().flat_map(|c| c.values().map(|d| d.id)).chain(self.cracks.values().flat_map(|c| c.ids.iter().copied()))
    }

    /// The client is in another dimension and has forgotten them all.
    pub(super) fn clear(&mut self) {
        self.chunks.clear();
        self.cracks.clear();
    }

    /// How the block at a place is drawn, if by an entity.
    fn look_at(&self, pos: Pos) -> Option<Look> {
        Some(self.chunks.get(&ChunkPos::of_block(pos[0], pos[2]))?.get(&pos)?.look)
    }

    fn next_id(&mut self) -> i32 {
        let id = FIRST + self.told;
        self.told = (self.told + 1) % (i32::MAX / 4);
        id
    }
}

/// The blocks around, as the client sees them.
struct Around<'a> {
    world: &'a World,
    mirages: &'a Mirages,
    chunks: Vec<(ChunkPos, Option<Arc<Chunk>>)>,
}

impl<'a> Around<'a> {
    fn new(world: &'a World, mirages: &'a Mirages) -> Around<'a> {
        Around { world, mirages, chunks: Vec::new() }
    }

    fn chunk(&mut self, pos: ChunkPos) -> Option<&Chunk> {
        let at = self.chunks.iter().position(|(p, _)| *p == pos).unwrap_or_else(|| {
            self.chunks.push((pos, self.world.glance(pos)));
            self.chunks.len() - 1
        });
        self.chunks[at].1.as_deref()
    }

    /// The state at a place, None where nobody knows.
    fn at(&mut self, pos @ [x, y, z]: Pos) -> Option<u16> {
        if !self.world.dim.contains_y(y) {
            return Some(0);
        }
        let real = self.chunk(ChunkPos::of_block(x, z))?.at(x, y, z);
        Some(self.mirages.shown(pos, real))
    }

    /// How a block in this state is drawn at a place, None when other blocks shut it in.
    fn look(&mut self, pos: Pos, state: u16) -> Option<Look> {
        let reg = registry();
        let shuts = |s: u16| reg.info(shown(s)).flags & flag::SOLID_RENDER != 0;
        let mut open = AROUND.into_iter().filter(|off| self.at([0, 1, 2].map(|i| pos[i] + off[i])).is_none_or(|s| !shuts(s)));
        let beside = open.next()?;
        Some(Look { state, from: if shuts(state) { beside } else { [0; 3] } })
    }
}

/// The places of a chunk that have such a block, and what is there.
fn places(chunk: &Chunk, at: ChunkPos, table: &[bool]) -> BTreeMap<Pos, u16> {
    let mut out = BTreeMap::new();
    let is = |s: u16| table.get(s as usize) == Some(&true);
    for i in chunk.dim.section_range() {
        let blocks = &chunk.sections[i].blocks;
        if !blocks.may_have(is) {
            continue;
        }
        let low = crate::world::min_y() + 16 * i as i32;
        for k in 0..4096usize {
            let state = blocks.get(k);
            if is(state) {
                out.insert([at.x * 16 + (k & 15) as i32, low + (k >> 8) as i32, at.z * 16 + (k >> 4 & 15) as i32], state);
            }
        }
    }
    out
}

/// The blocks of a chunk that the client is to have entities for, of those in the table.
pub(crate) fn drawn_in(world: &World, mirages: &Mirages, chunk: ChunkPos, table: &[bool]) -> BTreeMap<Pos, Look> {
    let mut around = Around::new(world, mirages);
    let mut there = around.chunk(chunk).map(|c| places(c, chunk, table)).unwrap_or_default();
    for (pos, state) in mirages.of_chunk(chunk, world) {
        if table.get(state as usize) == Some(&true) {
            there.insert(pos, state);
        } else {
            there.remove(&pos);
        }
    }
    there.into_iter().filter_map(|(pos, state)| Some((pos, around.look(pos, state)?))).collect()
}

/// How far such an entity is seen (in 64 blocks), and the box the client looks for on the screen:
/// from where it stands so far to each side and up (or down, to a block below).
fn room(b: &mut Vec<u8>, look: Look, far: f32) {
    let tall = if look.from[1] > 0 { -1.0 } else { 2.0 };
    for (at, v) in [(meta::DISPLAY_VIEW_RANGE, far), (meta::DISPLAY_WIDTH, 3.0), (meta::DISPLAY_HEIGHT, tall)] {
        b.u8(at);
        b.var(ser::FLOAT);
        b.f32_be(v);
    }
}

impl Play {
    /// The client was sent a chunk: it gets the entities of its blocks.
    pub(super) fn apart_in(&mut self, chunk: ChunkPos) {
        let Some(table) = self.c.apart_table() else { return };
        let mut now = drawn_in(&self.world, &self.mirages, chunk, table);
        let was = self.apart.chunks.remove(&chunk).unwrap_or_default();
        let mut gone = Vec::new();
        for (pos, d) in was {
            if now.get(&pos) == Some(&d.look) {
                now.remove(&pos);
                self.apart.chunks.entry(chunk).or_default().insert(pos, d);
            } else {
                gone.push(d.id);
            }
        }
        self.apart_gone(gone);
        now.into_iter().for_each(|(pos, look)| self.draw_apart(pos, look));
        self.cracks_follow();
    }

    /// Blocks changed (or what the client sees in their places): so may the entities of these and of
    /// those beside them.
    pub(super) fn apart_changed(&mut self, changed: impl Iterator<Item = Pos>) {
        let Some(table) = self.c.apart_table() else { return };
        let mut places: Vec<Pos> = changed.flat_map(|p| std::iter::once(p).chain(AROUND.map(|off| [0, 1, 2].map(|i| p[i] + off[i])))).collect();
        places.sort_unstable();
        places.dedup();
        let world = self.world.clone();
        let (mut gone, mut new) = (Vec::new(), Vec::new());
        {
            let mut around = Around::new(&world, &self.mirages);
            for pos in places {
                let chunk = ChunkPos::of_block(pos[0], pos[2]);
                if !self.loaded.contains(&chunk) {
                    continue;
                }
                let Some(state) = around.at(pos) else { continue };
                let look = if table.get(state as usize) == Some(&true) { around.look(pos, state) } else { None };
                let had = self.apart.chunks.get_mut(&chunk);
                if had.as_ref().and_then(|c| c.get(&pos)).map(|d| d.look) == look {
                    continue;
                }
                gone.extend(had.and_then(|c| c.remove(&pos)).map(|d| d.id));
                new.extend(look.map(|look| (pos, look)));
            }
        }
        self.apart_gone(gone);
        new.into_iter().for_each(|(pos, look)| self.draw_apart(pos, look));
        self.cracks_follow();
    }

    /// The client forgets a chunk, but not the entities in it.
    pub(super) fn apart_out(&mut self, chunk: ChunkPos) {
        if let Some(c) = self.apart.chunks.remove(&chunk) {
            self.apart_gone(c.into_values().map(|d| d.id).collect());
            self.cracks_follow();
        }
    }

    /// Somebody's digging came to a stage at a block (none, when it is no picture's): where an entity
    /// draws the block, others draw the cracks.
    pub(super) fn apart_cracks(&mut self, by: i32, pos: Pos, stage: i8) {
        let stage = u8::try_from(stage).ok().filter(|s| *s < cracks::STAGES);
        let there = stage.and_then(|stage| Some((stage, self.apart.look_at(pos)?)));
        match (self.apart.cracks.get_mut(&by), there) {
            (None, None) => {}
            (Some(c), Some((stage, look))) if (c.pos, c.look) == (pos, look) => {
                c.since = Instant::now();
                if std::mem::replace(&mut c.stage, stage) != stage {
                    let ids = c.ids.clone();
                    self.show_cracks(&ids, look, stage);
                }
            }
            (_, there) => {
                let gone = self.apart.cracks.remove(&by).map(|c| c.ids).unwrap_or_default();
                self.apart_gone(gone);
                if let Some((stage, look)) = there {
                    self.draw_cracks(by, pos, look, stage);
                }
            }
        }
    }

    /// Takes away the cracks that nobody has gone on with.
    pub(super) fn cracks_over(&mut self, now: Instant) {
        let old: Vec<i32> = self.apart.cracks.iter().filter(|(_, c)| now.duration_since(c.since) > CRACKS_STAY).map(|(by, _)| *by).collect();
        old.into_iter().for_each(|by| self.apart_cracks(by, [0; 3], -1));
    }

    /// Blocks with cracks may be drawn another way now, or not at all.
    fn cracks_follow(&mut self) {
        let other = |(by, c): (&i32, &Cracks)| (self.apart.look_at(c.pos) != Some(c.look)).then_some((*by, c.pos, c.stage));
        let moved: Vec<_> = self.apart.cracks.iter().filter_map(other).collect();
        moved.into_iter().for_each(|(by, pos, stage)| self.apart_cracks(by, pos, stage as i8));
    }

    fn draw_cracks(&mut self, by: i32, pos: Pos, look: Look, stage: u8) {
        let boxes: Vec<[f64; 6]> = outlines::boxes(look.state, pos).collect();
        let ids: Vec<i32> = boxes.iter().map(|_| self.apart.next_id()).collect();
        for (id, b) in ids.iter().zip(&boxes) {
            self.apart_stands(*id, id::ITEM_DISPLAY, pos, look);
            // From there to the middle of the box, and how large that is.
            let middle: [f32; 3] = std::array::from_fn(|i| ((b[i] + b[i + 3]) / 2.0 - [0.5, 0.0, 0.5][i]) as f32 - look.from[i] as f32);
            let size: [f32; 3] = std::array::from_fn(|i| (b[i + 3] - b[i]) as f32 + 2.0 * BEFORE);
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(*id);
                for (at, v) in [(meta::DISPLAY_TRANSLATION, middle), (meta::DISPLAY_SCALE, size)] {
                    b.u8(at);
                    b.var(ser::VECTOR3);
                    v.iter().for_each(|v| b.f32_be(*v));
                }
                room(b, look, CRACKS_FAR);
                b.u8(0xff);
            });
        }
        self.show_cracks(&ids, look, stage);
        self.apart.cracks.insert(by, Cracks { pos, look, stage, ids, since: Instant::now() });
    }

    /// The picture that the entities of cracks hold.
    fn show_cracks(&mut self, ids: &[i32], look: Look, stage: u8) {
        let Some(stack) = content::get().map(|c| c.cracks_apart(look.state, stage, self.c.protocol() >= V1_21_4)) else { return };
        for id in ids {
            self.c.send(cb::SET_ENTITY_DATA, |b| {
                b.var(*id);
                b.u8(meta::ITEM_DISPLAY_ITEM_STACK);
                b.var(ser::ITEM_STACK);
                stack.write_java_plain(b);
                b.u8(0xff);
            });
        }
    }

    /// The client has no room for these chunks any more: also for one that it still had, but as it
    /// was before (so nobody counts it among those that it has).
    pub(super) fn apart_beyond(&mut self, gone: impl Fn(ChunkPos) -> bool) {
        for p in self.apart.chunks.keys().copied().filter(|p| gone(*p)).collect::<Vec<_>>() {
            self.apart_out(p);
        }
    }

    fn apart_gone(&mut self, ids: Vec<i32>) {
        if !ids.is_empty() {
            self.c.send(cb::REMOVE_ENTITIES, |b| {
                b.var(ids.len() as i32);
                ids.iter().for_each(|id| b.var(*id));
            });
        }
    }

    /// An entity for a block comes to be where light reaches it.
    fn apart_stands(&mut self, id: i32, ty: u16, pos: Pos, look: Look) {
        self.c.send(cb::ADD_ENTITY, |b| {
            b.var(id);
            b.uuid(&Uuid::new_v4());
            b.var(crate::java::mobs::entity_type(ty));
            // The middle of the bottom of its place.
            [0.5, 0.0, 0.5].into_iter().enumerate().for_each(|(i, d)| b.f64_be((pos[i] + look.from[i]) as f64 + d));
            b.u8(0); // velocity (LpVec3 zero)
            b.bytes(&[0; 3]); // angles
            b.var(0);
        });
    }

    fn draw_apart(&mut self, pos: Pos, look: Look) {
        let Some((stack, (x, y))) = content::get().and_then(|c| c.look_apart(look.state)) else { return };
        // Clients before 1.21.4 know no items in pieces (`plugin::pieces`): they see the block of the
        // game that it is most like, which can be drawn in all its ways.
        let block = (self.c.protocol() < V1_21_4 && stack.component("custom_model_data").is_some()).then(|| shown(look_alike(registry(), look.state)));
        let id = self.apart.next_id();
        self.apart.chunks.entry(ChunkPos::of_block(pos[0], pos[2])).or_default().insert(pos, Drawn { id, look });
        self.apart_stands(id, if block.is_some() { id::BLOCK_DISPLAY } else { id::ITEM_DISPLAY }, pos, look);
        // From there to the middle of the block, or to the corner that a block is drawn from.
        let start = if block.is_some() { [-0.5, 0.0, -0.5] } else { [0.0, 0.5, 0.0] };
        let start = [0, 1, 2].map(|i| start[i] - look.from[i] as f32);
        self.c.send(cb::SET_ENTITY_DATA, |b| {
            b.var(id);
            b.u8(meta::DISPLAY_TRANSLATION);
            b.var(ser::VECTOR3);
            start.iter().for_each(|v| b.f32_be(*v));
            let turns =
                [(meta::DISPLAY_LEFT_ROTATION, models::left_rotation([x as f32, y as f32], 1, 0.0)), (meta::DISPLAY_RIGHT_ROTATION, models::RIGHT_ROTATION)];
            for (at, turn) in turns.into_iter().filter(|_| block.is_none()) {
                b.u8(at);
                b.var(ser::QUATERNION);
                turn.iter().for_each(|v| b.f32_be(*v));
            }
            room(b, look, FAR);
            if let Some(state) = block {
                b.u8(meta::BLOCK_DISPLAY_BLOCK_STATE);
                b.var(ser::BLOCK_STATE);
                b.var(state as i32);
            } else {
                b.u8(meta::ITEM_DISPLAY_ITEM_STACK);
                b.var(ser::ITEM_STACK);
                stack.write_java_plain(b);
            }
            b.u8(0xff);
        });
    }
}
