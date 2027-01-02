//! Blocks one player is shown in place of the real ones (plugins' `show-blocks` and `show-sea`). The game keeps
//! which they are and hears the clicks on them (`sim/plugin_mirages.rs`); the player's connection
//! keeps those of the dimension they are in, and puts them wherever it would send the real block.
//! Structures far away are shown the same way (`shade`), where the world has air. So are lights that
//! plugins show (`show-lights`): the game's own light block, but only where a client would otherwise
//! have air or still water, whoever put that there.

use super::SectionChange;
use super::shade::Shades;
use crate::data::blocks::registry;
use crate::data::{behavior, generated as ids, leaves};
use crate::game::mob::fluid;
use crate::world::chunk::Chunk;
use crate::world::{ChunkPos, World};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// The blocks a client is shown in the dimension it is in, by chunk.
#[derive(Default)]
pub struct Mirages {
    chunks: HashMap<ChunkPos, BTreeMap<[i32; 3], u16>>,
    /// The sea, where it is shown higher or lower than it is.
    seas: HashMap<ChunkPos, Arc<Sea>>,
    /// Where that is no longer so and the client has yet to be told, by the still sea's top layer.
    gone: HashMap<ChunkPos, i32>,
    /// Where leaves shake as in a storm (`data::leaves`).
    storm: Arc<HashSet<ChunkPos>>,
    /// Moving structures as blocks.
    pub shades: Shades,
    pub lights: Lights,
    /// Those of them that the client has.
    lit: BTreeSet<[i32; 3]>,
    pub late: Late,
}

/// The sea of a chunk as a plugin shows it (`show-sea`).
#[derive(Clone, Debug, PartialEq)]
pub struct Sea {
    /// The highest layer of the still sea.
    pub y: i32,
    /// How much higher it is shown in each column (`x + z * 16`), in eighths of a block.
    pub high: [i8; 256],
    /// What lies on top of it in each column, foam or ice (air: nothing), if there is anything.
    pub cover: Option<Box<[u16; 256]>>,
}

/// (Arrays of this size have no form of their own.)
impl serde::Serialize for Sea {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (self.y, &self.high[..], self.cover.as_ref().map(|c| &c[..])).serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Sea {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Sea, D::Error> {
        let (y, high, cover) = <(i32, Vec<i8>, Option<Box<[u16]>>)>::deserialize(d)?;
        let whole = |_| serde::de::Error::custom("a sea of another size");
        Ok(Sea { y, high: high.try_into().map_err(|_| whole(()))?, cover: cover.map(|c| c.try_into().map_err(|_| whole(()))).transpose()? })
    }
}

impl Sea {
    /// How far over the still sea's top layer the highest layer with water in it is that is shown,
    /// or that there is.
    fn top(high: i8) -> i32 {
        (high as i32 + 7).div_euclid(8).max(0)
    }

    /// The highest layer that is full of water, counted in the same way.
    fn full(high: i8) -> i32 {
        high.div_euclid(8) as i32
    }

    /// What is shown `up` layers over the still sea's top one. None: what there is.
    fn look(high: i8, up: i32) -> Option<u16> {
        let (full, part) = (Sea::full(high), high.rem_euclid(8) as u16);
        match up {
            // (Water of level 1 is the fullest that is not full.)
            _ if part > 0 && up == full + 1 => Some(ids::WATER + 8 - part),
            1.. if up <= full => Some(ids::WATER),
            ..=0 if up > full => Some(ids::AIR),
            _ => None,
        }
    }

    pub fn at(&self, [x, y, z]: [i32; 3]) -> Option<u16> {
        self.of(((x & 15) | (z & 15) << 4) as usize, y - self.y)
    }

    /// The same for a column, with what lies on it.
    fn of(&self, i: usize, up: i32) -> Option<u16> {
        let high = self.high[i];
        // (In a trough it lies where air is shown.)
        let cover = || self.covers(i).filter(|_| up == (high as i32 + 7).div_euclid(8) + 1);
        cover().or_else(|| Sea::look(high, up))
    }

    /// What lies on a column.
    fn covers(&self, i: usize) -> Option<u16> {
        self.cover.as_ref().map(|c| c[i]).filter(|s| *s != ids::AIR)
    }

    /// Every place of the chunk that is not shown as it is, and what is shown there.
    fn all(&self, chunk: ChunkPos) -> impl Iterator<Item = ([i32; 3], u16)> + '_ {
        self.high.iter().enumerate().flat_map(move |(i, &high)| {
            let (x, z) = (chunk.x * 16 + (i as i32 & 15), chunk.z * 16 + (i as i32 >> 4));
            (Sea::full(high).min(0) + 1..=Sea::top(high) + 1).filter_map(move |up| Some(([x, self.y + up, z], self.of(i, up)?)))
        })
    }

    /// The places that look different when one sea of a chunk takes the place of another.
    fn changes(was: Option<&Sea>, now: Option<&Sea>, chunk: ChunkPos) -> Vec<[i32; 3]> {
        let Some(some) = now.or(was) else { return Vec::new() };
        let of = |sea: Option<&Sea>, i: usize| sea.map_or((some.y, 0, None), |s| (s.y, s.high[i], s.covers(i)));
        let look = |sea: Option<&Sea>, i: usize, y: i32| sea.and_then(|s| s.of(i, y - s.y));
        let mut out = Vec::new();
        for i in 0..256 {
            let (a, b) = (of(was, i), of(now, i));
            if a == b {
                continue;
            }
            let (x, z) = (chunk.x * 16 + (i as i32 & 15), chunk.z * 16 + (i as i32 >> 4));
            // (Under both all is as it is.)
            let low = (a.0 + Sea::full(a.1).min(0)).min(b.0 + Sea::full(b.1).min(0)) + 1;
            let high = (a.0 + Sea::top(a.1) + a.2.is_some() as i32).max(b.0 + Sea::top(b.1) + b.2.is_some() as i32);
            out.extend((low..=high).filter(|y| look(was, i, *y) != look(now, i, *y)).map(|y| [x, y, z]));
        }
        out
    }

    /// Whether anything within these columns and layers (all of one chunk) is not shown as it is.
    pub fn differs(&self, [x0, y0, z0]: [i32; 3], [x1, y1, z1]: [i32; 3]) -> bool {
        (z0..=z1).any(|z| (x0..=x1).any(|x| (y0..=y1).any(|y| self.at([x, y, z]).is_some())))
    }
}

/// Where a client is shown light, and how much (1 to 15).
pub type Lights = BTreeMap<[i32; 3], u8>;

/// Among the lights: an unseen block that is solid, in air only. It is over the head of a Bedrock
/// player whom a plugin has lie or crawl (`sim/plugin_poses.rs`).
pub const LID: u8 = 16;

/// The light block of a level that stands in air, or in water.
fn light_block(level: u8, wet: bool) -> u16 {
    static STATES: OnceLock<[[u16; 16]; 2]> = OnceLock::new();
    let states = STATES.get_or_init(|| {
        ["false", "true"].map(|wet| {
            std::array::from_fn(|level| {
                let level = level.to_string();
                let prop = |k: &str| match k {
                    "level" => Some(&*level),
                    "waterlogged" => Some(wet),
                    _ => None,
                };
                registry().state("light", prop).unwrap_or_default()
            })
        })
    });
    states[wet as usize][level.min(15) as usize]
}

/// Places whose new look the client has yet to be told. What a plugin shows may change everywhere
/// from tick to tick (a sea with waves). A weak device, and whoever plays over a slow line, is told
/// of fewer of the steps: each time how the places look then. And a whole sea is told of in shares,
/// so that everything else that is to be sent comes in between.
#[derive(Default)]
pub struct Late {
    /// Those for which a plugin asked for speed (`show-blocks-now`): they wait for nothing, and go before all others.
    hurried: Places,
    /// All others, each place in one of the two.
    places: Places,
    /// Not before then, for each.
    next_hurried: Option<Instant>,
    next: Option<Instant>,
}

#[derive(Default)]
struct Places {
    /// By chunk, and whether it is told of Bedrock's second layer there (`Event::BlockChanged::layer`).
    chunks: BTreeMap<(i32, i32), BTreeMap<[i32; 3], bool>>,
    /// How many places that are.
    count: usize,
    /// Where the next share goes on.
    from: (i32, i32),
}

/// How many places make a share, about: 25 kB for a Java client.
const SHARE: usize = 8192;
/// Between two shares.
const PAUSE: Duration = Duration::from_millis(10);
/// The chunks so near to the player have the first half of each.
const NEAR: i32 = 2;

const TICK: Duration = Duration::from_millis(50);
/// Ticks do not come to the millisecond.
const SLACK: Duration = Duration::from_millis(20);

impl Places {
    fn add(&mut self, pos: [i32; 3], layer: bool) {
        let place = self.chunks.entry((pos[0] >> 4, pos[2] >> 4)).or_default().entry(pos);
        if let Entry::Vacant(_) = place {
            self.count += 1;
        }
        *place.or_default() |= layer;
    }

    fn drop(&mut self, pos: [i32; 3]) -> Option<bool> {
        let at = (pos[0] >> 4, pos[2] >> 4);
        let chunk = self.chunks.get_mut(&at)?;
        let was = chunk.remove(&pos);
        if chunk.is_empty() {
            self.chunks.remove(&at);
        }
        self.count -= was.is_some() as usize;
        was
    }

    /// As many as may go at once.
    fn take(&mut self, near: ChunkPos) -> BTreeMap<[i32; 3], bool> {
        if self.count > SHARE { self.share(near) } else { self.all() }
    }

    fn share(&mut self, near: ChunkPos) -> BTreeMap<[i32; 3], bool> {
        let mut around: Vec<_> = (-NEAR..=NEAR).flat_map(|x| (-NEAR..=NEAR).map(move |z| (x, z))).collect();
        around.sort_by_key(|(x, z)| x * x + z * z);
        let mut around = around.into_iter().map(|(x, z)| (near.x + x, near.z + z));
        let mut out = BTreeMap::new();
        while out.len() < SHARE {
            let chunk = if out.len() < SHARE / 2 { around.find(|c| self.chunks.contains_key(c)) } else { None };
            // (All others have their turn, whatever happens in the first ones meanwhile.)
            let turn = || self.chunks.range(self.from..).next().or_else(|| self.chunks.first_key_value()).map(|c| *c.0);
            let Some(at) = chunk.or_else(turn) else { break };
            if chunk.is_none() {
                self.from = (at.0, at.1 + 1);
            }
            out.append(&mut self.chunks.remove(&at).unwrap_or_default());
        }
        self.count -= out.len();
        out
    }

    fn all(&mut self) -> BTreeMap<[i32; 3], bool> {
        self.count = 0;
        std::mem::take(&mut self.chunks).into_values().flatten().collect()
    }
}

impl Late {
    pub fn is_empty(&self) -> bool {
        self.places.count + self.hurried.count == 0
    }

    fn has(&self, chunk: ChunkPos) -> bool {
        [&self.hurried, &self.places].iter().any(|p| p.chunks.contains_key(&(chunk.x, chunk.z)))
    }

    pub fn add(&mut self, pos: [i32; 3], layer: bool) {
        let hurried = self.hurried.count > 0 && self.hurried.chunks.get(&(pos[0] >> 4, pos[2] >> 4)).is_some_and(|c| c.contains_key(&pos));
        if hurried { &mut self.hurried } else { &mut self.places }.add(pos, layer);
    }

    /// This one goes out as fast as the line takes it, also to whoever can't keep up. What waits besides it, such as
    /// the waves of a sea, keeps its pace and does not hold it up.
    pub fn add_hurried(&mut self, pos: [i32; 3], layer: bool) {
        let layer = layer | self.places.drop(pos).unwrap_or_default();
        self.hurried.add(pos, layer);
    }

    /// Whether `take` gives such ones next.
    pub fn hurries(&self) -> bool {
        self.hurried.count > 0
    }

    /// The client is about to be told of the real block there. Whether it was to be told of the
    /// second layer.
    pub fn drop(&mut self, pos: [i32; 3]) -> bool {
        self.hurried.drop(pos).or_else(|| self.places.drop(pos)).unwrap_or_default()
    }

    /// The places to tell of now, which happens once in `every` ticks, and only if there is `room`
    /// on the line. When they are too many for once, those `near` the player come first.
    /// (Hurried ones go alone, whatever the two say.)
    pub fn take(&mut self, now: Instant, every: u8, room: bool, near: ChunkPos) -> BTreeMap<[i32; 3], bool> {
        if self.hurries() {
            if self.next_hurried.is_some_and(|t| now < t) {
                return BTreeMap::new();
            }
            let told = self.hurried.take(near);
            self.next_hurried = self.hurries().then(|| now + PAUSE);
            if !self.hurries() {
                // (The others have their turn right after this.)
                self.next = self.next.or(Some(now));
            }
            return told;
        }
        if self.is_empty() || self.next.is_some_and(|t| now < t) {
            return BTreeMap::new();
        }
        if !room {
            self.next = Some(now + TICK);
            return BTreeMap::new();
        }
        let told = self.places.take(near);
        let wait = if every > 1 { TICK * every as u32 - SLACK } else { PAUSE };
        self.next = (every > 1 || !self.is_empty()).then(|| now + wait);
        told
    }

    /// All of them, whenever they were due.
    pub fn all(&mut self) -> BTreeMap<[i32; 3], bool> {
        (self.next, self.next_hurried) = (None, None);
        let mut all = self.places.all();
        all.append(&mut self.hurried.all());
        all
    }

    /// When to ask again, if some wait.
    pub fn next_due(&self) -> Option<Instant> {
        if self.hurries() { self.next_hurried } else { self.next.filter(|_| !self.is_empty()) }
    }
}

impl Mirages {
    /// Whether the client is shown everything as it is.
    pub fn is_empty(&self) -> bool {
        self.no_blocks() && self.lights.is_empty()
    }

    /// The same, but for lights, which are few.
    pub fn no_blocks(&self) -> bool {
        self.chunks.is_empty() && self.seas.is_empty() && self.shades.is_empty() && self.storm.is_empty()
    }

    /// What a plugin shows in place of the block at `pos`, if anything.
    pub fn at(&self, pos: [i32; 3]) -> Option<u16> {
        if self.chunks.is_empty() && self.seas.is_empty() {
            return None;
        }
        let chunk = ChunkPos::of_block(pos[0], pos[2]);
        let block = self.chunks.get(&chunk).and_then(|c| c.get(&pos)).copied();
        block.or_else(|| self.seas.get(&chunk)?.at(pos))
    }

    /// Another sea in a chunk (None: the real one). The client is to be told of what is different,
    /// if it `has` the chunk.
    pub fn set_sea(&mut self, chunk: ChunkPos, sea: Option<Arc<Sea>>, has: bool) {
        let was = match &sea {
            Some(s) => self.seas.insert(chunk, s.clone()),
            None => self.seas.remove(&chunk),
        };
        match (&sea, &was) {
            (None, Some(was)) if has => drop(self.gone.insert(chunk, was.y)),
            _ => drop(self.gone.remove(&chunk)),
        }
        if has {
            let blocks = self.chunks.get(&chunk);
            for pos in Sea::changes(was.as_deref(), sea.as_deref(), chunk) {
                if blocks.is_none_or(|b| !b.contains_key(&pos)) {
                    self.late.add(pos, false);
                }
            }
        }
    }

    /// The cubes of 16 blocks that a Bedrock client is asked to draw at once when it is told of these
    /// places: those of a shown sea, the nearest to the player first, and at `most` so many. Drawn one
    /// after the other there are holes between them for a moment, and who flies sees them however far
    /// away they are. `hurry`: all others too (`Late::add_hurried`). (Asked before `told`.)
    pub fn prompt(&self, late: &BTreeMap<[i32; 3], bool>, most: usize, near: ChunkPos, hurry: bool) -> HashSet<[i32; 3]> {
        if most == 0 || !hurry && self.seas.is_empty() && self.gone.is_empty() {
            return HashSet::new();
        }
        let mut cubes = BTreeSet::new();
        for (&[x, y, z], _) in late {
            let chunk = ChunkPos::of_block(x, z);
            // (Blocks that plugins show by themselves are told of as real ones are.)
            let sea = || self.seas.contains_key(&chunk) || self.gone.contains_key(&chunk);
            let of_sea = || sea() && self.chunks.get(&chunk).is_none_or(|c| !c.contains_key(&[x, y, z]));
            if hurry || of_sea() {
                let (dx, dz) = (chunk.x - near.x, chunk.z - near.z);
                cubes.insert((dx * dx + dz * dz, [chunk.x, y >> 4, chunk.z]));
            }
        }
        cubes.into_iter().take(most).map(|(_, cube)| cube).collect()
    }

    /// Leaves shake as in a storm in these chunks now, and in no others. The client is to be told of the
    /// leaves in those of them that it `has` and where that is new, or no longer so.
    pub fn set_storm(&mut self, storm: &Arc<HashSet<ChunkPos>>, has: impl Fn(&ChunkPos) -> bool, world: &World) {
        let was = std::mem::replace(&mut self.storm, storm.clone());
        for chunk in was.symmetric_difference(storm).filter(|c| has(c)) {
            for pos in leaves_in(*chunk, world) {
                self.late.add(pos, false);
            }
        }
    }

    /// Whether leaves shake as in a storm nowhere.
    pub fn is_calm(&self) -> bool {
        self.storm.is_empty()
    }

    /// Whether the sea is shown as it is, everywhere.
    pub fn sea_is_still(&self) -> bool {
        self.seas.is_empty()
    }

    /// The sea to show in a chunk that the client just got as it really is, with
    /// `Event::BlockChanged::layer`.
    pub fn sea_of(&self, chunk: ChunkPos, world: &World) -> Vec<([i32; 3], u16, bool)> {
        let Some(sea) = self.seas.get(&chunk) else { return Vec::new() };
        let blocks = self.chunks.get(&chunk);
        let real = world.glance(chunk);
        let real = |pos| real.as_deref().is_some_and(|c| water_layer(block(Some(c), world, pos)));
        sea.all(chunk).filter(|(pos, _)| blocks.is_none_or(|b| !b.contains_key(pos))).map(|(pos, state)| (pos, state, real(pos))).collect()
    }

    /// What to tell the client of places that changed (`late`), as they are without a light.
    /// `layers`: with Bedrock's second layer (`Event::BlockChanged::layer`).
    pub fn told(&mut self, late: BTreeMap<[i32; 3], bool>, layers: bool, world: &World) -> Vec<([i32; 3], u16, bool)> {
        // The chunks at hand (one that is stowed away has to be unpacked to look into it).
        let mut known: HashMap<ChunkPos, Option<Arc<Chunk>>> = HashMap::new();
        let look = |(pos, layer): ([i32; 3], bool)| {
            let chunk = ChunkPos::of_block(pos[0], pos[2]);
            let Some(still) = self.seas.get(&chunk).map(|s| s.y).or_else(|| self.gone.get(&chunk).copied()) else {
                return Some((pos, self.now_at(pos, world)?, layer));
            };
            let shown = self.at(pos);
            // (What is over the sea has nothing in its second layer.)
            let over = pos[1] > still;
            if let Some(state) = shown.filter(|_| layer || over || !layers) {
                return Some((pos, state, layer));
            }
            let mut real = || known.entry(chunk).or_insert_with(|| world.glance(chunk)).as_deref().map(|c| block(Some(c), world, pos));
            // (In what is seen from afar nothing stands on the open sea.)
            let real = if over && !world.is_loaded(chunk) { None } else { real() };
            let real = real.unwrap_or(if over { ids::AIR } else { ids::WATER });
            Some((pos, shown.unwrap_or_else(|| self.unlit(pos, real)), layer || water_layer(real)))
        };
        let told = late.into_iter().filter_map(look).collect();
        self.gone.retain(|chunk, _| self.late.has(*chunk));
        told
    }

    /// The blocks that plugins show in this chunk.
    pub fn in_chunk(&self, chunk: ChunkPos) -> impl Iterator<Item = ([i32; 3], u16)> {
        self.chunks.get(&chunk).into_iter().flatten().map(|(&pos, &state)| (pos, state))
    }

    /// What to show for the block at `pos`, which really is `state`.
    pub fn shown(&self, pos: [i32; 3], state: u16) -> u16 {
        self.lit(pos, self.unlit(pos, state))
    }

    /// The same without the lights.
    pub fn unlit(&self, pos: [i32; 3], state: u16) -> u16 {
        let shade = || behavior::air(state).then(|| self.shades.at(pos)).flatten();
        let storm = || leaves::in_storm(state).filter(|_| self.storm.contains(&ChunkPos::of_block(pos[0], pos[2])));
        self.at(pos).or_else(shade).or_else(storm).unwrap_or(state)
    }

    /// A block the client is to have at `pos`, or the light that is shown in it.
    pub fn lit(&self, pos: [i32; 3], state: u16) -> u16 {
        if self.lights.is_empty() {
            return state;
        }
        self.light_in(pos, state, false).unwrap_or(state)
    }

    /// The light that is shown at `pos`, where the client has this block otherwise, or the same one
    /// level `darker`.
    pub fn light_in(&self, pos: [i32; 3], state: u16, darker: bool) -> Option<u16> {
        let level = *self.lights.get(&pos)?;
        if level == LID {
            static BARRIER: OnceLock<u16> = OnceLock::new();
            return behavior::air(state).then(|| *BARRIER.get_or_init(|| registry().state("barrier", |_| Some("false")).unwrap_or(ids::AIR)));
        }
        let level = level - darker as u8;
        if behavior::air(state) {
            Some(light_block(level, false))
        } else if registry().block_index(state) == registry().block_index(crate::data::generated::WATER) && fluid::of(state).is_source() {
            Some(light_block(level, true))
        } else {
            None
        }
    }

    /// The client is shown these lights now, and no others: it has yet to be told where (`late`), of
    /// all together, so that one that moves does not flicker.
    ///
    /// Gives the chunks where it would keep one, for the game does not have what is really there at
    /// hand any more: it is to get them again.
    pub fn set_lights(&mut self, lights: &Lights, world: &World) -> Vec<ChunkPos> {
        let was = std::mem::replace(&mut self.lights, lights.clone());
        for pos in was.keys().chain(lights.keys()).filter(|p| was.get(*p) != lights.get(*p)) {
            // (There may be water in it, or have been.)
            self.late.add(*pos, true);
        }
        let mut again = Vec::new();
        self.lit.retain(|pos| {
            let chunk = ChunkPos::of_block(pos[0], pos[2]);
            let there = lights.contains_key(pos);
            if !there && !world.is_loaded(chunk) && !again.contains(&chunk) {
                again.push(chunk);
            }
            there
        });
        again
    }

    /// The client is about to be told of these places (as they are without a light).
    pub fn tells(&mut self, places: impl IntoIterator<Item = [i32; 3]>) {
        if !self.lights.is_empty() {
            self.lit.extend(places.into_iter().filter(|p| self.lights.contains_key(p)));
        }
    }

    /// What to tell the client of a place that changed (`late`), with what lies in the world there.
    /// None: nothing, as the chunk is not at hand.
    pub fn now_at(&self, pos: [i32; 3], world: &World) -> Option<u16> {
        self.at(pos).or_else(|| {
            let chunk = ChunkPos::of_block(pos[0], pos[2]);
            (world.dim.contains_y(pos[1]) && world.is_loaded(chunk)).then(|| self.unlit(pos, world.get_block(pos[0], pos[1], pos[2])))
        })
    }

    pub fn set(&mut self, pos: [i32; 3], state: Option<u16>) {
        let chunk = ChunkPos::of_block(pos[0], pos[2]);
        match state {
            Some(state) => {
                self.chunks.entry(chunk).or_default().insert(pos, state);
            }
            None => {
                if let Some(c) = self.chunks.get_mut(&chunk) {
                    c.remove(&pos);
                    if c.is_empty() {
                        self.chunks.remove(&chunk);
                    }
                }
            }
        }
    }

    /// Those in the chunks around one, right at its edge.
    pub fn beside_chunk(&self, chunk: ChunkPos) -> impl Iterator<Item = ([i32; 3], u16)> + '_ {
        let ChunkPos { x, z } = chunk;
        [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)].into_iter().flat_map(move |(cx, cz)| {
            self.in_chunk(ChunkPos { x: cx, z: cz }).filter(move |(p, _)| (x * 16 - 1..=x * 16 + 16).contains(&p[0]) && (z * 16 - 1..=z * 16 + 16).contains(&p[2]))
        })
    }

    /// What to show in one chunk, which the client just got as it really is. (The lights in what is
    /// listed are not in it yet, as in `after`: see `lit`.)
    pub fn of_chunk(&self, chunk: ChunkPos, world: &World) -> Vec<([i32; 3], u16)> {
        let mut out = Vec::new();
        self.shades.of_chunk(chunk, &mut out);
        if !out.is_empty() {
            let real = world.glance(chunk);
            out.retain(|&(pos, _)| behavior::air(block(real.as_deref(), world, pos)));
        }
        let blocks = self.chunks.get(&chunk);
        out.extend(blocks.into_iter().flatten().map(|(&p, &s)| (p, s)));
        for &pos in self.lights.keys().filter(|p| ChunkPos::of_block(p[0], p[2]) == chunk) {
            if blocks.is_none_or(|b| !b.contains_key(&pos)) {
                out.extend(self.now_at(pos, world).map(|state| (pos, state)));
            }
        }
        if self.storm.contains(&chunk) {
            out.extend(leaves_in(chunk, world).into_iter().filter(|&pos| self.at(pos).is_none()).filter_map(|pos| Some((pos, self.now_at(pos, world)?))));
        }
        out
    }

    /// What to send for changes of `shades`: what is to be seen at each place now. (Where the world
    /// has a block, that stays as the client has it.)
    pub fn after(&self, changes: Vec<([i32; 3], Option<u16>)>, world: &World) -> Vec<([i32; 3], u16)> {
        let mut last: Option<(ChunkPos, Option<Arc<Chunk>>)> = None;
        let now = |(pos, _): ([i32; 3], Option<u16>)| {
            let chunk = ChunkPos::of_block(pos[0], pos[2]);
            if last.as_ref().is_none_or(|l| l.0 != chunk) {
                last = Some((chunk, world.glance(chunk)));
            }
            let real = block(last.as_ref().and_then(|l| l.1.as_deref()), world, pos);
            (behavior::air(real) && self.at(pos).is_none()).then(|| (pos, self.unlit(pos, real)))
        };
        changes.into_iter().filter_map(now).collect()
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
        self.seas.clear();
        self.gone.clear();
        self.storm = Default::default();
        self.shades.clear();
        self.lights.clear();
        self.lit.clear();
        self.late.all();
    }
}

/// Where leaves are in a chunk that is loaded.
fn leaves_in(chunk: ChunkPos, world: &World) -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    let Some(c) = world.is_loaded(chunk).then(|| world.glance(chunk)).flatten() else { return out };
    let is = |state| leaves::in_storm(state).is_some();
    for (s, section) in c.sections.iter().enumerate().filter(|(_, s)| s.blocks.may_have(is)) {
        let y = crate::world::min_y() + s as i32 * 16;
        let at = |i: i32| [chunk.x * 16 + (i & 15), y + (i >> 8), chunk.z * 16 + (i >> 4 & 15)];
        out.extend((0..4096).filter(|&i| is(section.blocks.get(i))).map(|i| at(i as i32)));
    }
    out
}

/// Whether a block has water in Bedrock's second layer.
fn water_layer(state: u16) -> bool {
    state != ids::AIR && state != ids::WATER && crate::world::encode::bedrock_water_layer(state)
}

/// Blocks to show, those of a chunk section together.
pub fn by_section(list: &[([i32; 3], u16)]) -> impl Iterator<Item = SectionChange> {
    let mut sections: BTreeMap<[i32; 3], BTreeMap<u16, u16>> = BTreeMap::new();
    for &(pos, state) in list {
        sections.entry(SectionChange::section_of(pos)).or_default().insert(SectionChange::pack(pos), state);
    }
    sections.into_iter().map(|(section, blocks)| SectionChange::new(section, blocks.into_iter().map(|(at, state)| (at, state, true)).collect()))
}

/// The block at `pos` in its chunk. Structures fly where there is air: so it is taken for that
/// where the chunk is not at hand.
fn block(chunk: Option<&Chunk>, world: &World, [x, y, z]: [i32; 3]) -> u16 {
    match chunk {
        Some(c) if world.dim.contains_y(y) => c.at(x, y, z),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every place of a column that a sea shows otherwise than it is, by how far it is over the
    /// still sea's top layer.
    #[test]
    fn a_sea_rises_and_falls_by_eighths() {
        let look = |high| (-20..20).filter_map(|up| Some((up, Sea::look(high, up)? as i32 - ids::WATER as i32))).collect::<Vec<_>>();
        let air = ids::AIR as i32 - ids::WATER as i32;
        assert_eq!(look(0), []);
        assert_eq!((look(8), look(17)), (vec![(1, 0)], vec![(1, 0), (2, 0), (3, 7)]));
        assert_eq!((look(4), look(7)), (vec![(1, 4)], vec![(1, 1)]));
        assert_eq!((look(-8), look(-4), look(-12)), (vec![(0, air)], vec![(0, 4)], vec![(-1, 4), (0, air)]));
        assert_eq!((look(127).len(), look(-128).len()), (16, 16));
        // What is told of when one follows another is just what is different, for all heights.
        let chunk = ChunkPos { x: -2, z: 3 };
        let one = |at: u16| move |i| if i == 18 { at } else { ids::AIR };
        // (Some with something on top.)
        let cover = |high: i32| (high % 5 > 1).then(|| Box::new(std::array::from_fn(one(high as u16 % 5))));
        let sea = |y, high: i32| Sea { y, high: std::array::from_fn(|i| if i == 18 { high as i8 } else { 0 }), cover: cover(high) };
        let seen = |s: &Sea, y| s.at([-30, y, 49]);
        for a in -128..128 {
            for (b, y) in (-128..128).step_by(3).map(|b| (b, 62)).chain([(a, 60), (0, 65)]) {
                let (was, now) = (sea(62, a), sea(y, b));
                let want: Vec<_> = (30..95).filter(|y| seen(&was, *y) != seen(&now, *y)).map(|y| [-30, y, 49]).collect();
                assert_eq!(Sea::changes(Some(&was), Some(&now), chunk), want, "{a} {b}");
            }
            let all: Vec<_> = sea(62, a).all(chunk).map(|(pos, _)| pos).collect();
            assert_eq!(Sea::changes(None, Some(&sea(62, a)), chunk), all);
            assert_eq!(Sea::changes(Some(&sea(62, a)), None, chunk), all);
        }
    }

    #[test]
    fn many_steps_become_one_for_who_is_behind() {
        let (mut late, start) = (Late::default(), Instant::now());
        let at = |ticks: u32| start + TICK * ticks;
        let mut tell = |tick, every, room, pos: &[i32]| {
            pos.iter().for_each(|&x| late.add([x, 0, 0], x == 2));
            let told: Vec<_> = late.take(at(tick), every, room, ChunkPos { x: 0, z: 0 }).into_iter().map(|(p, layer)| (p[0], layer)).collect();
            (told, late.next_due().map(|t| (t + SLACK - start).as_millis() / 50))
        };
        // Who copes hears of each step at once.
        assert_eq!(tell(0, 1, true, &[1]), (vec![(1, false)], None));
        assert_eq!(tell(0, 1, true, &[1, 2]), (vec![(1, false), (2, true)], None));
        assert_eq!(tell(0, 1, true, &[]), (vec![], None));
        // A weak device hears of the first at once, and of what comes then together.
        assert_eq!(tell(10, 6, true, &[1]), (vec![(1, false)], None));
        assert_eq!(tell(11, 6, true, &[2]), (vec![], Some(16)));
        assert_eq!(tell(14, 6, true, &[1, 2]), (vec![], Some(16)));
        assert_eq!(tell(16, 6, true, &[]), (vec![(1, false), (2, true)], None));
        // Nothing goes on a full line. It is looked at again a tick later.
        assert_eq!(tell(30, 1, false, &[3]), (vec![], Some(31)));
        assert_eq!(tell(31, 1, true, &[4]), (vec![(3, false), (4, false)], None));
        // The real block is there again.
        late.add([2, 0, 0], true);
        assert!(late.drop([2, 0, 0]) && !late.drop([2, 0, 0]) && late.is_empty());
    }

    /// What a plugin wants to be seen at once (`show-blocks-now`) waits for nothing. All else keeps its pace.
    #[test]
    fn who_hurries_does_not_wait() {
        let (mut late, start, near) = (Late::default(), Instant::now(), ChunkPos { x: 0, z: 0 });
        let places = |n: i32| (0..n).map(|i| [i % 64, 60 + i / 4096, i / 64 % 64]);
        let add = |late: &mut Late, n| places(n).for_each(|p| late.add(p, p[0] == 1));
        let hurry = |late: &mut Late, n| places(n).for_each(|p| late.add_hurried(p, false));
        add(&mut late, 3);
        assert_eq!(late.take(start, 6, true, near).len(), 3);
        add(&mut late, 5);
        assert!(late.take(start, 6, true, near).is_empty() && late.take(start + TICK * 7, 6, false, near).is_empty());
        // Two of these are in a hurry now, and a new one. What was known of them still counts.
        hurry(&mut late, 2);
        late.add_hurried([-1, 0, 0], false);
        late.add([-1, 0, 0], true);
        assert!(late.hurries() && !late.is_empty());
        assert_eq!(late.take(start + TICK * 7, 6, false, near), BTreeMap::from([([-1, 0, 0], true), ([0, 60, 0], false), ([1, 60, 0], true)]));
        // The others are as they were: a tick later they may ask for room again.
        assert_eq!((late.hurries(), late.next_due()), (false, Some(start + TICK * 8)));
        assert_eq!(late.take(start + TICK * 8, 6, true, near).len(), 3);
        // A whole sea that waits does not hold them up, nor is it hurried along.
        add(&mut late, 20000);
        late.add_hurried([500, 70, 500], false);
        let now = start + TICK * 9;
        assert_eq!(late.take(now, 12, false, near), BTreeMap::from([([500, 70, 500], false)]));
        assert!(!late.hurries() && late.take(now, 12, false, near).is_empty() && !late.is_empty());
        assert_eq!(late.all().len(), 20000);
        // For who copes they come right after.
        add(&mut late, 2);
        late.add_hurried([500, 70, 500], false);
        assert_eq!((late.take(now, 1, true, near).len(), late.next_due()), (1, Some(now)));
        assert_eq!((late.take(now, 1, true, near).len(), late.next_due(), late.is_empty()), (2, None, true));
        // More than a share of them: one right after the other.
        hurry(&mut late, 20000);
        let (mut now, mut told) = (start, vec![]);
        while !late.is_empty() {
            told.push(late.take(now, 12, false, near).len());
            now = late.next_due().unwrap_or(now);
        }
        assert_eq!((told.iter().sum::<usize>(), told.len(), now), (20000, 3, start + PAUSE * 2), "{told:?}");
        // The real block is there again.
        late.add_hurried([2, 0, 0], true);
        assert!(late.drop([2, 0, 0]) && !late.drop([2, 0, 0]) && late.is_empty());
    }

    /// A sea that changes everywhere all the time: whoever sees it is told of a share at a time, first of what
    /// is near, and everything has its turn.
    #[test]
    fn a_whole_sea_is_told_of_in_shares() {
        let (mut late, start, near) = (Late::default(), Instant::now(), ChunkPos { x: 3, z: -4 });
        let sea = |late: &mut Late| (0..256 * 400).for_each(|i| late.add([i % 320 - 160, 62, i / 320 - 160], false));
        let mut told: HashMap<(i32, i32), usize> = HashMap::new();
        let mut now = start;
        for _ in 0..30 {
            sea(&mut late);
            let share = late.take(now, 1, true, near);
            assert!((SHARE..SHARE + 256).contains(&share.len()), "{}", share.len());
            let chunks: BTreeSet<_> = share.keys().map(|p| (p[0] >> 4, p[2] >> 4)).collect();
            assert!(chunks.contains(&(3, -4)) && chunks.contains(&(4, -3)) && chunks.len() == share.len() / 256);
            chunks.into_iter().for_each(|c| *told.entry(c).or_default() += 1);
            assert_eq!((late.places.count, late.next_due()), (256 * 400 - share.len(), Some(now + PAUSE)));
            now += PAUSE;
        }
        assert_eq!((told.len(), told[&(3, -4)]), (400, 30));
        // What is left goes when it stands still.
        while !late.is_empty() {
            assert!(!late.take(now, 1, true, near).is_empty());
            now += PAUSE;
        }
        assert_eq!((late.next_due(), late.places.chunks.len()), (None, 0));
    }

    /// A Bedrock client draws waves near its player at once, but never many cubes in one go, and nothing
    /// that is no part of a shown sea.
    #[test]
    fn few_cubes_of_a_sea_are_drawn_at_once() {
        let (mut m, near) = (Mirages::default(), ChunkPos { x: 3, z: -4 });
        let everywhere: BTreeMap<_, _> = (0..160 * 160).map(|i| ([i % 160 - 32, 63 + i % 2, i / 160 - 144], false)).collect();
        assert!(m.prompt(&everywhere, 12, near, false).is_empty(), "blocks where no sea is shown");
        for (x, z) in (-2..8).flat_map(|x| (-9..1).map(move |z| (x, z))) {
            m.set_sea(ChunkPos { x, z }, Some(Arc::new(Sea { y: 62, high: [9; 256], cover: None })), true);
        }
        // Two cubes a chunk: those here, and in the five chunks that are nearest.
        let cubes = m.prompt(&everywhere, 12, near, false);
        assert_eq!((cubes.len(), m.prompt(&everywhere, 999, near, false).len()), (12, 10 * 10 * 2));
        assert!([3, 4].iter().all(|&y| cubes.contains(&[3, y, -4]) && cubes.contains(&[4, y, -4]) && cubes.contains(&[3, y, -5])));
        assert!(cubes.iter().all(|c| (c[0] - 3).abs() + (c[2] + 4).abs() <= 2), "{cubes:?}");
        assert!(m.prompt(&everywhere, 0, near, false).is_empty() && m.prompt(&everywhere, 0, near, true).is_empty());
        // A few changes, near and far: all of them, as there is room.
        let some = |at: &[[i32; 3]]| at.iter().map(|p| (*p, false)).collect::<BTreeMap<_, _>>();
        assert_eq!(m.prompt(&some(&[[48, 63, -64], [48 + 16 * 3, 64, -64], [48 + 16 * 4, 64, -64]]), 12, near, false), HashSet::from([[3, 3, -4], [6, 4, -4], [7, 4, -4]]));
        // A block a plugin shows by itself is told of like any other, and a sea that is taken back is
        // drawn at once a last time.
        m.set([48, 63, -64], Some(1));
        assert!(m.prompt(&some(&[[48, 63, -64]]), 12, near, false).is_empty());
        // (Unless the plugin wants it there at once.)
        assert_eq!(m.prompt(&some(&[[48, 63, -64]]), 12, near, true), HashSet::from([[3, 3, -4]]));
        m.set_sea(near, None, true);
        assert_eq!(m.prompt(&some(&[[50, 63, -64]]), 12, near, false), HashSet::from([[3, 3, -4]]));
    }
}
