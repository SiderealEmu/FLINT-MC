//! Plants and other blocks that change by themselves: a port of vanilla 26.4.1's random
//! ticks (`ServerLevel.tickChunk`) and the blocks behind them. Crops, stems, nether wart,
//! sweet berries, cocoa, sugar cane, cactus, bamboo, kelp and the nether and cave vines,
//! vines, farmland, grass and mycelium, nylium, leaves, ice, snow layers, weathering copper
//! and budding amethyst. Their shape updates and scheduled ticks are vanilla's too
//! (sugar cane, cactus and bamboo break a tick after losing support; leaves keep their
//! distance to the nearest log and decay at 7).
//!
//! Every ticking chunk picks `random_tick_speed` random blocks in each section that holds a
//! randomly ticking block. Nearly all of them do nothing; `world::odds` says which chunks have
//! one that does.

use super::update::*;
use super::near::ChunkSet;
use super::*;
use crate::data::behavior::{self, Support, LAVA, WATER};
use crate::data::blocks::{flag, registry};
use crate::data::reloaded::{FluidTag, Reloaded};
use crate::game::crew::{Crew, Later, crew, fetch};
use crate::game::fluid;
use crate::game::mob::Rng;
use crate::game::mob::view::HM_MOTION_BLOCKING;
use crate::game::place::DIR_NAMES;
use crate::world::worldgen::biome;
use crate::world::odds::{Draws, Hit};
use crate::world::{Ear, LiveChunk};
use parking_lot::Mutex;
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// What a block does on a random tick, shape update or scheduled tick (by vanilla class).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Plant {
    None,
    /// `CropBlock` and its subclasses: the age that is fully grown.
    Crop(CropKind),
    Stem,
    AttachedStem,
    NetherWart,
    SweetBerry,
    Cocoa,
    SugarCane,
    Cactus,
    Farmland,
    Bamboo,
    BambooSapling,
    /// `GrowingPlantHeadBlock` / `GrowingPlantBodyBlock`: an index into `VINES`.
    Head(u8),
    Body(u8),
    Vine,
    /// `SpreadingSnowyBlock`: grass block and mycelium.
    Spreading,
    Nylium,
    Leaves,
    Ice,
    SnowLayer,
    /// Weathering copper that still has a next stage.
    Copper,
    BuddingAmethyst,
    /// `SaplingBlock` (trees grow from `growth.rs`).
    Sapling,
    Propagule,
    Mushroom,
    /// The rarer plants of `flora.rs`.
    PitcherCrop,
    Eyeblossom,
    PottedEyeblossom,
    ChorusFlower,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum CropKind {
    Wheat,
    Beetroot,
    Torchflower,
}

impl CropKind {
    fn max_age(self) -> i32 {
        match self {
            CropKind::Wheat => 7,
            CropKind::Beetroot => 3,
            CropKind::Torchflower => 2,
        }
    }
}

/// Whether a state is the growing tip of a vine or kelp (`GrowingPlantHeadBlock`).
pub(super) fn is_growing_head(state: u16) -> bool {
    matches!(plant(state), Plant::Head(_))
}

/// A growing plant (`GrowingPlantHeadBlock` and its body block).
pub(super) struct Vines {
    head: u16,
    body: u16,
    dir: u8,
    /// Kelp lives in water: it schedules water ticks on shape updates.
    fluid: bool,
    prob: f64,
    kind: VineKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VineKind {
    Kelp,
    Weeping,
    Twisting,
    Cave,
}

/// Blocks looked up by name.
struct Names {
    table: Vec<Plant>,
    vines: Vec<Vines>,
    dirt: u16,
    netherrack: u16,
    water: u16,
    snow: u16,
    sugar_cane: u16,
    cactus: u16,
    cactus_flower: u16,
    bamboo: u16,
    torchflower: u16,
    pumpkin: u16,
    melon: u16,
    pumpkin_stem: u16,
    melon_stem: u16,
    attached_pumpkin_stem: u16,
    attached_melon_stem: u16,
    buds: [u16; 4],
}

fn names() -> &'static Names {
    static N: OnceLock<Names> = OnceLock::new();
    N.get_or_init(|| {
        let r = registry();
        let idx = |n: &str| r.block_index(r.block(n).unwrap_or_else(|| panic!("no block {n}")).default);
        let mut vines = Vec::new();
        for (head, body, dir, fluid, prob, kind) in [
            ("kelp", "kelp_plant", UP, true, 0.14, VineKind::Kelp),
            ("weeping_vines", "weeping_vines_plant", DOWN, false, 0.1, VineKind::Weeping),
            ("twisting_vines", "twisting_vines_plant", UP, false, 0.1, VineKind::Twisting),
            ("cave_vines", "cave_vines_plant", DOWN, false, 0.1, VineKind::Cave),
        ] {
            vines.push(Vines { head: idx(head), body: idx(body), dir, fluid, prob, kind });
        }
        let table = (0..r.blocks.len() as u16)
            .map(|b| {
                let name = r.blocks[b as usize].name;
                if let Some(i) = vines.iter().position(|v| v.head == b) {
                    return Plant::Head(i as u8);
                }
                if let Some(i) = vines.iter().position(|v| v.body == b) {
                    return Plant::Body(i as u8);
                }
                match crate::data::items::block_extra(b).class {
                    "CropBlock" | "CarrotBlock" | "PotatoBlock" => Plant::Crop(CropKind::Wheat),
                    "BeetrootBlock" => Plant::Crop(CropKind::Beetroot),
                    "TorchflowerCropBlock" => Plant::Crop(CropKind::Torchflower),
                    "StemBlock" => Plant::Stem,
                    "AttachedStemBlock" => Plant::AttachedStem,
                    "NetherWartBlock" => Plant::NetherWart,
                    "SweetBerryBushBlock" => Plant::SweetBerry,
                    "CocoaBlock" => Plant::Cocoa,
                    "SugarCaneBlock" => Plant::SugarCane,
                    "CactusBlock" => Plant::Cactus,
                    "FarmlandBlock" => Plant::Farmland,
                    "BambooStalkBlock" => Plant::Bamboo,
                    "BambooSaplingBlock" => Plant::BambooSapling,
                    "VineBlock" => Plant::Vine,
                    "GrassBlock" | "MyceliumBlock" => Plant::Spreading,
                    "NyliumBlock" => Plant::Nylium,
                    c if c.ends_with("LeavesBlock") => Plant::Leaves,
                    "IceBlock" => Plant::Ice,
                    "SnowLayerBlock" => Plant::SnowLayer,
                    c if c.starts_with("WeatheringCopper") || c == "WeatheringLanternBlock" || c == "WeatheringLightningRodBlock" => {
                        if copper_next_name(name).is_some_and(|n| r.block(&n).is_some()) {
                            Plant::Copper
                        } else {
                            Plant::None
                        }
                    }
                    "BuddingAmethystBlock" => Plant::BuddingAmethyst,
                    "SaplingBlock" => Plant::Sapling,
                    "MangrovePropaguleBlock" => Plant::Propagule,
                    "MushroomBlock" => Plant::Mushroom,
                    "PitcherCropBlock" => Plant::PitcherCrop,
                    "EyeblossomBlock" => Plant::Eyeblossom,
                    "FlowerPotBlock" if name.contains("eyeblossom") => Plant::PottedEyeblossom,
                    "ChorusFlowerBlock" => Plant::ChorusFlower,
                    _ => Plant::None,
                }
            })
            .collect();
        Names {
            table,
            vines,
            dirt: idx("dirt"),
            netherrack: idx("netherrack"),
            water: idx("water"),
            snow: idx("snow"),
            sugar_cane: idx("sugar_cane"),
            cactus: idx("cactus"),
            cactus_flower: idx("cactus_flower"),
            bamboo: idx("bamboo"),
            torchflower: idx("torchflower"),
            pumpkin: idx("pumpkin"),
            melon: idx("melon"),
            pumpkin_stem: idx("pumpkin_stem"),
            melon_stem: idx("melon_stem"),
            attached_pumpkin_stem: idx("attached_pumpkin_stem"),
            attached_melon_stem: idx("attached_melon_stem"),
            buds: [idx("small_amethyst_bud"), idx("medium_amethyst_bud"), idx("large_amethyst_bud"), idx("amethyst_cluster")],
        }
    })
}

/// The plant behaviour of a state's block.
#[inline]
pub(super) fn plant(state: u16) -> Plant {
    names().table[kind::block(state) as usize]
}

/// The next weathering stage's block name (`WeatheringCopper.NEXT_BY_BLOCK`): copper_block
/// -> exposed_copper -> weathered_copper -> oxidized_copper, cut_copper -> exposed_cut_copper...
fn copper_next_name(name: &str) -> Option<String> {
    const STAGES: [&str; 3] = ["exposed_", "weathered_", "oxidized_"];
    if name.starts_with("waxed_") || name.starts_with("oxidized_") {
        return None;
    }
    for (i, s) in STAGES.iter().enumerate().take(2) {
        if let Some(base) = name.strip_prefix(s) {
            return Some(format!("{}{base}", STAGES[i + 1]));
        }
    }
    let base = if name == "copper_block" { "copper" } else { name };
    Some(format!("exposed_{base}"))
}

const NUMS: [&str; 26] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25"];

/// An integer property's value.
#[inline]
fn int(state: u16, name: &str) -> i32 {
    kind::value(state, name).and_then(|v| v.parse().ok()).unwrap_or(0)
}

#[inline]
fn set_int(state: u16, name: &str, v: i32) -> u16 {
    kind::set_str(state, name, NUMS[v.clamp(0, 25) as usize])
}

#[inline]
fn in_tag(tag: &str, state: u16) -> bool {
    crate::data::items::tags().block(tag).is_some_and(|t| t.contains(kind::block(state)))
}

#[inline]
fn is_air(state: u16) -> bool {
    registry().info(state).has(flag::AIR)
}

#[inline]
fn default_of(block: u16) -> u16 {
    registry().blocks[block as usize].default
}

/// `Direction.getRandom` (all six, in vanilla order).
#[inline]
fn random_dir() -> u8 {
    ALL_DIRS[fastrand::usize(0..6)]
}

/// From this many chunks on the cores go through their random ticks side by side.
const MANY: usize = if cfg!(test) { 2 } else { 320 };
/// How many chunks a core takes at a time.
const PIECE: usize = 16;
/// The most random ticks a section gets in a tick: sixteen for each of its blocks, after which
/// there is nothing left to grow. (The rule takes up to two billion. Vanilla then never comes to the
/// end of the tick in which somebody could take it back.)
const MOST_RANDOM_TICKS: i32 = 1 << 16;

/// What decides over a level's random ticks besides its blocks.
#[derive(Clone, Copy, PartialEq)]
struct Turn {
    /// The dice of all chunks for this tick: each chunk's are made of them.
    dice: u64,
    speed: i32,
    raining: bool,
}

/// What the dice of a chunk come upon.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Meets {
    /// A column where the weather may do something, and how the draws go on after it.
    Sky(Draws, [i32; 2]),
    /// A block that ticks (its state and place), and how the draws go on after it.
    Block(Draws, u16, P),
}

impl Turn {
    /// The draws of a chunk (vanilla's go on from chunk to chunk).
    fn of(&self, cp: ChunkPos) -> Draws {
        Draws::new(self.speed, Rng::of(self.dice, [cp.x, cp.z, 0]).u64())
    }

    /// Whether the weather can do anything to a column.
    fn sky_acts(&self, world: &World, chunk: &LiveChunk, [x, z]: [i32; 2]) -> bool {
        self.raining || {
            let c = chunk.read();
            let top = c.top(HM_MOTION_BLOCKING, x, z);
            biome::cold_enough_now(c.biome(x, top, z), x, top - 1, z, world.sea_level())
        }
    }

    /// All that a chunk's dice come upon, in order.
    fn look(&self, world: &World, chunk: &LiveChunk, cp: ChunkPos, mut f: impl FnMut(Meets)) {
        let mut draws = self.of(cp);
        if draws.all_in_vain(chunk) {
            return;
        }
        while let Some(hit) = draws.next(chunk) {
            match hit {
                Hit::Sky([x, z]) => {
                    let at = [cp.x * 16 + x, cp.z * 16 + z];
                    if self.sky_acts(world, chunk, at) {
                        f(Meets::Sky(draws, at));
                    }
                }
                Hit::Block(state, [x, y, z]) => {
                    let p = [cp.x * 16 + x, y, cp.z * 16 + z];
                    if !self.rests(chunk, state, p, &draws) {
                        f(Meets::Block(draws, state, p));
                    }
                }
            }
        }
    }

    /// The dice of the block that was drawn last.
    fn dice_of(&self, p: P, draws: &Draws) -> Rng {
        Rng::of(self.dice, [p[0], draws.mark(), p[2]])
    }

    /// Whether a block of the chunk does nothing with its turn, as is easily seen from the chunk
    /// alone: grass between grass, leaves on a tree, lava with nothing to burn around it, and what
    /// has no luck. That is most of what is drawn.
    fn rests(&self, chunk: &LiveChunk, state: u16, p: P, draws: &Draws) -> bool {
        if kind::of(state) == Kind::Liquid {
            let c = chunk.read();
            let (from, upto) = (crate::world::min_y(), crate::world::min_y() + crate::world::height());
            return super::fire::lava_rests(p, &mut self.dice_of(p, draws), |q, is| {
                if q[1] < from || q[1] >= upto {
                    return Some(None);
                }
                (ChunkPos::of_block(q[0], q[2]) == ChunkPos::of_block(p[0], p[2])).then(|| Some(c.tell(q[0], q[1], q[2], is)))
            });
        }
        if registry().is_custom(state) || behavior::fluid(state).0 == LAVA {
            return plant(state) == Plant::Leaves && !leaves_decay(state);
        }
        match plant(state) {
            Plant::Vine => !vine_has_luck(&mut self.dice_of(p, draws)),
            Plant::Head(i) => int(state, "age") >= 25 || !head_has_luck(i, &mut self.dice_of(p, draws)),
            Plant::BuddingAmethyst => !amethyst_has_luck(&mut self.dice_of(p, draws)),
            Plant::Leaves => !leaves_decay(state),
            Plant::Spreading => {
                let c = chunk.read();
                let at = |q: P| c.at(q[0], q[1], q[2]);
                can_stay_alive(state, at(rel(p, UP)), true)
                    && spreads_to(p, &mut self.dice_of(p, draws)).iter().all(|&t| ChunkPos::of_block(t[0], t[2]) == ChunkPos::of_block(p[0], p[2]) && (!c.tell(t[0], t[1], t[2], |s| kind::block(s) == names().dirt) || !takes(state, at(rel(t, UP)))))
            }
            _ => false,
        }
    }
}

/// `LeavesBlock.isRandomlyTicking`'s other half, `decaying`.
fn leaves_decay(state: u16) -> bool {
    !kind::get_bool(state, "persistent") && int(state, "distance") == 7
}

/// Whether dirt with this above it can become the same kind of block as `state`
/// (`SpreadingSnowyBlock.canPropagate`).
fn takes(state: u16, above: u16) -> bool {
    can_stay_alive(default_of(kind::block(state)), above, true) && behavior::fluid(above).0 != WATER
}

/// What these throw first in their turn: most of the time that is all.
fn vine_has_luck(dice: &mut Rng) -> bool {
    dice.int(4) == 0
}

fn head_has_luck(vine: u8, dice: &mut Rng) -> bool {
    dice.double() < names().vines[vine as usize].prob
}

fn amethyst_has_luck(dice: &mut Rng) -> bool {
    dice.int(5) == 0
}

/// Where grass tries to spread to in a turn.
fn spreads_to(p: P, rng: &mut Rng) -> [P; 4] {
    std::array::from_fn(|_| [p[0] + rng.int(3) - 1, p[1] + rng.int(5) - 3, p[2] + rng.int(3) - 1])
}

/// The chunks whose blocks tick at random, as long as nothing changes that it goes by, and what
/// was found out about their next turn. (They are let go of when nobody is there any more:
/// `Sim::run`, `run_tick`.)
#[derive(Default)]
pub struct Living {
    /// `World::travel`, where players keep the level going and how far, `Forced::version`, and
    /// whether every chunk ticks.
    by: (u64, Vec<(i32, i32)>, i32, u64, bool),
    here: Arc<Chunks>,
    early: Option<Early>,
    /// The next tick's dice.
    dice: Option<u64>,
}

impl Living {
    /// The land is another one now. (The next tick's dice stay.)
    pub fn forget(&mut self) {
        *self = Living { dice: self.dice, ..Default::default() };
    }
}

#[cfg(test)]
impl Living {
    pub fn looks_ahead(&self) -> bool {
        self.early.is_some()
    }
}

/// Chunks by their positions, sorted, and the chunks themselves.
#[derive(Default)]
pub(super) struct Chunks {
    pub(super) at: Vec<ChunkPos>,
    held: Vec<Option<Arc<LiveChunk>>>,
}

impl PartialEq for Chunks {
    /// The same chunks, and none of them went and came back.
    fn eq(&self, o: &Chunks) -> bool {
        let which = |c: &Option<Arc<LiveChunk>>| c.as_ref().map(Arc::as_ptr);
        self.at == o.at && self.held.iter().map(which).eq(o.held.iter().map(which))
    }
}

/// What the next random ticks come upon, looked up by the crew when it has time: nearly every
/// draw meets a block that does nothing. It holds for all chunks that do not change until then.
struct Early {
    turn: Turn,
    here: Arc<Chunks>,
    work: Arc<Later>,
    found: Arc<Mutex<Vec<(u32, Meets)>>>,
}

impl Early {
    fn begin(crew: &Crew, world: &Arc<World>, here: &Arc<Chunks>, turn: Turn) -> Early {
        world.listen(Ear::RandomTicks);
        let found = Arc::new(Mutex::new(Vec::new()));
        let (w, h, f) = (world.clone(), here.clone(), found.clone());
        let work = crew.later(here.at.len().div_ceil(PIECE), move |piece| {
            let from = piece * PIECE;
            let held = &h.held[from..h.held.len().min(from + PIECE)];
            held.iter().flatten().for_each(|c| fetch(&**c));
            let mut mine = Vec::new();
            for (i, c) in (from..).zip(held) {
                let Some(c) = c else { continue };
                w.still_held(c);
                turn.look(&w, c, h.at[i], |m| mine.push((i as u32, m)));
            }
            if !mine.is_empty() {
                f.lock().append(&mut mine);
            }
        });
        Early { turn, here: here.clone(), work, found }
    }

    /// What was found, chunk by chunk, in the order of the chunks that are `here` now, and the
    /// chunks nothing is known of.
    fn finish(self, crew: &Crew, here: &Arc<Chunks>) -> (Vec<(u32, Meets)>, BTreeSet<u32>) {
        self.work.finish(crew);
        let mut found = std::mem::take(&mut *self.found.lock());
        // (Those of a chunk were found one after another.)
        found.sort_by_key(|f| f.0);
        let mut unknown = BTreeSet::new();
        if !Arc::ptr_eq(&self.here, here) {
            // Others have come and some are gone: both lists are sorted.
            let (old, mut j) = (&*self.here, 0);
            let mut now = vec![u32::MAX; old.at.len()];
            for (i, cp) in here.at.iter().enumerate() {
                while old.at.get(j).is_some_and(|o| (o.x, o.z) < (cp.x, cp.z)) {
                    j += 1;
                }
                let same = |a: &Option<Arc<LiveChunk>>, b: &Option<Arc<LiveChunk>>| matches!((a, b), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
                if old.at.get(j) == Some(cp) && same(&old.held[j], &here.held[i]) {
                    now[j] = i as u32;
                } else {
                    unknown.insert(i as u32);
                }
            }
            found.iter_mut().for_each(|f| f.0 = now[f.0 as usize]);
            found.retain(|f| f.0 != u32::MAX);
        }
        (found, unknown)
    }
}

impl Drop for Early {
    fn drop(&mut self) {
        self.work.give_up();
    }
}

impl Sim {
    // ---------- the random tick loop ----------

    /// The chunks where entities tick (`chunk_lives`) and whose neighbours are all loaded: plants
    /// read across the border.
    pub(super) fn chunks_that_live(&mut self) -> Arc<Chunks> {
        let mut going = self.kept_going();
        going.sort_unstable();
        going.dedup();
        let by = (self.world.travel(), going, self.s.simulation_distance, self.forced.version, self.eng.tick_all);
        if self.eng.living.by != by {
            let mut at = self.there_and_going_on(&by.1, by.2);
            at.sort_unstable_by_key(|c| (c.x, c.z));
            let now = Chunks { held: self.world.hold_all(&at), at };
            // (As a rule what came or went is none of these, and what was looked up ahead still holds.)
            if *self.eng.living.here != now {
                self.eng.living.here = Arc::new(now);
            }
            self.eng.living.by = by;
        }
        self.eng.living.here.clone()
    }

    /// The chunks within `r` of these places and those that tickets keep going, as far as they are in memory with
    /// their neighbours, in no order.
    fn there_and_going_on(&self, players: &[(i32, i32)], r: i32) -> Vec<ChunkPos> {
        let mut going = ChunkSet::around(players.iter().copied(), r);
        let mut wide = ChunkSet::around(players.iter().copied(), r.saturating_add(1));
        for c in self.forced.whose_entities_tick() {
            going.insert(c);
            (-1..=1).for_each(|dz| (-1..=1).for_each(|dx| wide.insert((c.0.saturating_add(dx), c.1.saturating_add(dz)))));
        }
        // While anybody travels, some chunk of the level comes or goes in nearly every tick, and each area asks
        // again. It may have a hundredth of the chunks in memory, so it looks for its own and not through all.
        if self.eng.tick_all || wide.len() > self.world.loaded_chunks() {
            return self.all_going_on(&going);
        }
        #[cfg(test)]
        let travel = self.world.travel();
        let there: ChunkSet = wide.iter().filter(|&(x, z)| self.world.is_loaded(ChunkPos { x, z })).collect();
        let at: Vec<ChunkPos> = going.iter().filter(|&c| there.contains_with_neighbours(c)).map(|(x, z)| ChunkPos { x, z }).collect();
        #[cfg(test)]
        {
            let set = |v: &[ChunkPos]| v.iter().map(|c| (c.x, c.z)).collect::<BTreeSet<_>>();
            let all = self.all_going_on(&going);
            // (Other threads bring chunks at any time.)
            assert!(set(&at) == set(&all) || self.world.travel() != travel, "both ways find the same chunks");
        }
        at
    }

    /// The same by going through all chunks in memory.
    fn all_going_on(&self, going: &ChunkSet) -> Vec<ChunkPos> {
        let mut at = self.world.loaded_positions();
        let there: ChunkSet = at.iter().map(|c| (c.x, c.z)).collect();
        at.retain(|c| (self.eng.tick_all || going.contains((c.x, c.z))) && there.contains_with_neighbours((c.x, c.z)));
        at
    }

    /// Vanilla `ServerLevel.tickChunk` (the block part) for every chunk where entities tick
    /// (`forEachBlockTickingChunk` means those, whatever its name says).
    pub(super) fn tick_random_blocks(&mut self) {
        if self.is_thundering() {
            let mut chunks = self.world.loaded_positions();
            chunks.retain(|&cp| self.chunk_lives(cp) && self.thunder_reaches(cp));
            for cp in chunks {
                self.tick_thunder_chunk(cp);
            }
        }
        let early = self.eng.living.early.take();
        let speed = self.rules.int("random_tick_speed").min(MOST_RANDOM_TICKS);
        if speed <= 0 {
            return;
        }
        // (The dice are thrown a tick ahead, whether anybody looks what they come to or not.)
        let dice = self.eng.living.dice.take().unwrap_or_else(|| fastrand::u64(..));
        let turn = Turn { dice, speed, raining: self.is_raining() };
        let next = fastrand::u64(..);
        self.eng.living.dice = Some(next);
        let here = self.chunks_that_live();
        let world = self.world.clone();
        let Some(crew) = (here.at.len() >= MANY && !self.mobs.luck.never).then(crew).filter(|c| c.helpers() > 0) else {
            return self.plugins_may_look(|s| {
                for (&cp, chunk) in here.at.iter().zip(&here.held) {
                    let Some(chunk) = chunk else { continue };
                    world.still_held(chunk);
                    s.chunk_turn(&turn, cp, chunk, None);
                }
            });
        };
        // With many chunks the helpers have looked already, as a rule. Only the chunks where they
        // came upon something have a turn, and those that have changed since.
        let early = early.filter(|e| e.turn == turn).unwrap_or_else(|| Early::begin(crew, &world, &here, turn));
        let (found, mut anew) = early.finish(crew, &here);
        let mut found = found.chunk_by(|a, b| a.0 == b.0).peekable();
        let mut known = 0;
        let mut listen = |anew: &mut BTreeSet<u32>| {
            for cp in world.heard(Ear::RandomTicks, &mut known) {
                if let Ok(i) = here.at.binary_search_by_key(&(cp.x, cp.z), |c| (c.x, c.z)) {
                    anew.insert(i as u32);
                }
            }
        };
        listen(&mut anew);
        let mut at = 0;
        self.plugins_may_look(|s| {
            loop {
                while anew.first().is_some_and(|&i| i < at) {
                    anew.pop_first();
                }
                let i = match (found.peek().map(|f| f[0].0), anew.first().copied()) {
                    (Some(a), Some(b)) => a.min(b),
                    (a, b) => match a.or(b) {
                        Some(i) => i,
                        None => break,
                    },
                };
                let mine = found.next_if(|f| f[0].0 == i).filter(|_| !anew.contains(&i));
                #[cfg(test)]
                s.nothing_was_missed(&turn, &here, at..i);
                if let Some(chunk) = &here.held[i as usize] {
                    s.chunk_turn(&turn, here.at[i as usize], chunk, mine);
                }
                // (What this one's turn has changed in chunks after it.)
                at = i + 1;
                listen(&mut anew);
            }
        });
        #[cfg(test)]
        self.nothing_was_missed(&turn, &here, at..here.at.len() as u32);
        self.eng.living.early = Some(Early::begin(crew, &world, &here, Turn { dice: next, ..turn }));
    }

    /// The chunks that were passed over would have done nothing.
    #[cfg(test)]
    fn nothing_was_missed(&self, turn: &Turn, here: &Chunks, passed: std::ops::Range<u32>) {
        for i in passed {
            let i = i as usize;
            if let Some(c) = &here.held[i] {
                turn.look(&self.world, c, here.at[i], |m| panic!("{:?} has {m:?} that was not found", here.at[i]));
            }
        }
    }

    /// The random ticks of a chunk: what was `found` in it, as long as it does not change on the
    /// way.
    fn chunk_turn(&mut self, turn: &Turn, cp: ChunkPos, chunk: &LiveChunk, found: Option<&[(u32, Meets)]>) {
        #[cfg(test)]
        if let Some(found) = found {
            let mut now = Vec::new();
            turn.look(&self.world, chunk, cp, |m| now.push(m));
            assert!(found.iter().map(|f| f.1).eq(now.iter().copied()), "{cp:?} has {now:?}, found was {found:?}");
        }
        let mut last = None;
        if let Some(found) = found {
            for &(_, meets) in found {
                self.meet(turn, meets);
                last = Some(meets);
                if self.world.heard_of(Ear::RandomTicks, chunk) {
                    break;
                }
            }
            if !self.world.heard_of(Ear::RandomTicks, chunk) {
                return;
            }
        }
        // (A block that ticks may change the chunk: it is read anew each time.)
        let mut draws = match last {
            Some(Meets::Block(draws, ..) | Meets::Sky(draws, _)) => draws,
            None => {
                let draws = turn.of(cp);
                if draws.all_in_vain(chunk) {
                    return;
                }
                draws
            }
        };
        while let Some(hit) = draws.next(chunk) {
            match hit {
                Hit::Sky([x, z]) => {
                    let at = [cp.x * 16 + x, cp.z * 16 + z];
                    if turn.sky_acts(&self.world, chunk, at) {
                        self.meet(turn, Meets::Sky(draws, at));
                    }
                }
                Hit::Block(state, [x, y, z]) => {
                    let p = [cp.x * 16 + x, y, cp.z * 16 + z];
                    let rests = turn.rests(chunk, state, p, &draws);
                    if !rests || cfg!(test) {
                        let before = (self.world.block_changes(), fastrand::get_seed());
                        self.meet(turn, Meets::Block(draws, state, p));
                        assert!(!rests || before == (self.world.block_changes(), fastrand::get_seed()), "{p:?} was to rest");
                    }
                }
            }
        }
    }

    fn meet(&mut self, turn: &Turn, meets: Meets) {
        match meets {
            Meets::Sky(_, [x, z]) => {
                self.plugins.behind = Default::default();
                self.tick_precipitation(x, z)
            }
            Meets::Block(draws, state, p) => {
                self.turn_of_block(p);
                let mut dice = turn.dice_of(p, &draws);
                let before = self.world.block_changes();
                if registry().info(state).has(flag::RANDOM_TICKS) {
                    self.random_tick_with(state, p, &mut dice);
                }
                // (Mostly nothing came of it, and it is still there.)
                let state = if self.world.block_changes() == before { state } else { self.bs(p) };
                if behavior::fluid(state).0 == LAVA {
                    self.lava_random_tick(p, &mut dice);
                }
            }
        }
    }

    /// `BlockState.randomTick`.
    pub(super) fn random_tick(&mut self, state: u16, p: P) {
        self.random_tick_with(state, p, &mut Rng::seeded(fastrand::u64(..)));
    }

    /// Some have dice of their own for it: what comes of them can be seen before their turn
    /// (`Turn::rests`).
    fn random_tick_with(&mut self, state: u16, p: P, dice: &mut Rng) {
        if registry().is_custom(state) && self.plugin_random_tick(state, p) {
            return;
        }
        match plant(state) {
            Plant::Crop(k) => self.crop_random_tick(state, p, k),
            Plant::Stem => self.stem_random_tick(state, p),
            Plant::NetherWart => {
                let age = int(state, "age");
                if age < 3 && fastrand::i32(0..10) == 0 {
                    self.set_block_flags(p, set_int(state, "age", age + 1), fl::CLIENTS);
                }
            }
            Plant::SweetBerry => {
                let age = int(state, "age");
                if age < 3 && fastrand::i32(0..5) == 0 && self.raw_brightness(rel(p, UP)) >= 9 {
                    let older = set_int(state, "age", age + 1);
                    self.set_block_flags(p, older, fl::CLIENTS);
                    self.game_event_at(GameEvent::BlockChange, p, GameCtx::block(older));
                }
            }
            Plant::Cocoa => {
                if fastrand::i32(0..5) == 0 {
                    let age = int(state, "age");
                    if age < 2 {
                        self.set_block_flags(p, set_int(state, "age", age + 1), fl::CLIENTS);
                    }
                }
            }
            Plant::SugarCane => self.sugar_cane_random_tick(state, p),
            Plant::Cactus => self.cactus_random_tick(state, p),
            Plant::Farmland => self.farmland_random_tick(state, p),
            Plant::Bamboo => {
                if int(state, "stage") == 0 && fastrand::i32(0..3) == 0 && is_air(self.bs(rel(p, UP))) && self.raw_brightness(rel(p, UP)) >= 9 {
                    let height = self.bamboo_below(p) + 1;
                    if height < 16 {
                        self.grow_bamboo(state, p, height);
                    }
                }
            }
            Plant::BambooSapling => {
                if fastrand::i32(0..3) == 0 && is_air(self.bs(rel(p, UP))) && self.raw_brightness(rel(p, UP)) >= 9 {
                    self.grow_bamboo_from_sapling(p);
                }
            }
            Plant::Head(i) => {
                let v = &names().vines[i as usize];
                if int(state, "age") < 25 && head_has_luck(i, dice) {
                    let g = rel(p, v.dir);
                    if self.vine_can_grow_into(i, self.bs(g)) {
                        let next = self.vine_grow_into_state(i, state);
                        self.set_and_update(g, next);
                    }
                }
            }
            Plant::Vine => self.vine_random_tick(state, p, dice),
            Plant::Spreading => self.spreading_random_tick(state, p, dice),
            Plant::Nylium => {
                if !can_stay_alive(state, self.bs(rel(p, UP)), false) {
                    self.set_and_update(p, default_of(names().netherrack));
                }
            }
            Plant::Leaves => {
                if leaves_decay(state) {
                    self.drop_block_resources(state, p);
                    self.remove_block(p, false);
                }
            }
            Plant::Ice => {
                if self.world.block_light(p[0], p[1], p[2]) as i32 > 11 - registry().info(state).dampening as i32 {
                    self.melt_ice(p);
                }
            }
            Plant::SnowLayer => {
                if self.world.block_light(p[0], p[1], p[2]) > 11 {
                    self.drop_block_resources(state, p);
                    self.remove_block(p, false);
                    self.game_event_at(GameEvent::BlockDestroy, p, GameCtx::block(state));
                }
            }
            Plant::Copper => {
                // Of a door the lower half has the turn (the upper one follows); a chest waits
                // until it is closed, and of a double one the left half has it.
                let waits = kind::value(state, "half") == Some("upper") && registry().block_of(state).name.ends_with("_door")
                    || registry().block_of(state).name.ends_with("_chest") && (kind::value(state, "type") == Some("right") || self.openers.contains_key(&p));
                if !waits && fastrand::f32() < 0.05688889 {
                    if let Some(next) = self.copper_next_state(state, p) {
                        self.set_and_update(p, next);
                    }
                }
            }
            Plant::BuddingAmethyst => self.amethyst_random_tick(p, dice),
            Plant::Sapling => self.sapling_random_tick(state, p),
            Plant::Propagule => self.propagule_random_tick(state, p),
            Plant::Mushroom => self.mushroom_random_tick(state, p),
            Plant::PitcherCrop => self.pitcher_random_tick(state, p),
            Plant::Eyeblossom => {
                self.eyeblossom_change(state, p, true);
            }
            Plant::PottedEyeblossom => self.potted_eyeblossom_random_tick(state, p),
            Plant::ChorusFlower => self.chorus_random_tick(state, p),
            _ => {
                if kind::of(state) == Kind::RedstoneOre && kind::get_bool(state, "lit") {
                    self.set_and_update(p, kind::set_bool(state, "lit", false));
                } else if !self.speleothem_random_tick(state, p) && !self.turtle_egg_random_tick(state, p) && !self.dried_ghast_random_tick(state, p) {
                    self.portal_random_tick(state, p);
                }
            }
        }
    }

    // ---------- light and weather ----------

    /// `getRawBrightness(pos, 0)`.
    pub(super) fn raw_brightness(&self, p: P) -> i32 {
        self.world.raw_brightness(p[0], p[1], p[2], 0)
    }

    /// `getMaxLocalRawBrightness`: light with the sky darkened by the time of day.
    pub(super) fn max_local_raw_brightness(&self, p: P) -> i32 {
        self.world.raw_brightness(p[0], p[1], p[2], self.sky_darken())
    }

    /// `Level.isRainingAt`: raining, open to the sky, nothing above that blocks motion, and a
    /// biome where it rains (not snows) here.
    pub(super) fn is_raining_at(&self, p: P) -> bool {
        use crate::world::chunk::HM_MOTION_BLOCKING;
        use crate::world::worldgen::biome;
        if !self.rains_over(p[0], p[2]) || self.world.sky_light(p[0], p[1], p[2]) < 15 {
            return false;
        }
        let cp = ChunkPos::of_block(p[0], p[2]);
        let Some((top, b)) = self.world.with_loaded_chunk(cp, |c| {
            let top = c.top(HM_MOTION_BLOCKING, p[0], p[2]);
            (top, c.biome(p[0], p[1], p[2]))
        }) else {
            return false;
        };
        top <= p[1] && biome::climate_now(b).precipitation && !biome::cold_enough_now(b, p[0], p[1], p[2], self.world.sea_level())
    }

    // ---------- crops ----------

    /// `CropBlock.randomTick` (beetroots and torchflowers skip a third of their ticks).
    fn crop_random_tick(&mut self, state: u16, p: P, k: CropKind) {
        if k != CropKind::Wheat && fastrand::i32(0..3) == 0 {
            return;
        }
        if self.raw_brightness(p) >= 9 {
            let age = int(state, "age");
            if age < k.max_age() {
                let speed = self.growth_speed(state, p);
                if fastrand::i32(0..(25.0 / speed) as i32 + 1) == 0 {
                    self.set_block_flags(p, crop_state_for_age(state, k, age + 1), fl::CLIENTS);
                }
            }
        }
    }

    /// `CropBlock.getGrowthSpeed`: farmland around (wet counts three times), halved when the
    /// same crop grows in rows on both axes or on a diagonal.
    pub(super) fn growth_speed(&self, state: u16, p: P) -> f32 {
        // What farmland and the like give each crop on them and beside them.
        static SOIL: Reloaded<Box<[f32]>> = Reloaded::new();
        let soil = SOIL.get_or_init(|| {
            let of = |s: u16| match in_tag("grows_crops", s) {
                false => 0.0,
                true if kind::value(s, "moisture").is_some_and(|m| m != "0") => 3.0,
                true => 1.0,
            };
            (0..registry().info.len()).map(|s| of(s as u16)).collect()
        });
        let block = kind::block(state);
        let mut speed = 1.0f32;
        for dx in -1..=1 {
            for dz in -1..=1 {
                let s = self.bs([p[0] + dx, p[1] - 1, p[2] + dz]);
                let mut b = soil[s as usize];
                if dx != 0 || dz != 0 {
                    b /= 4.0;
                }
                speed += b;
            }
        }
        let is = |dx: i32, dz: i32| kind::block(self.bs([p[0] + dx, p[1], p[2] + dz])) == block;
        let horizontal = is(-1, 0) || is(1, 0);
        let vertical = is(0, -1) || is(0, 1);
        if horizontal && vertical {
            speed /= 2.0;
        } else if is(-1, -1) || is(1, -1) || is(1, 1) || is(-1, 1) {
            speed /= 2.0;
        }
        speed
    }

    /// `StemBlock.randomTick`: grows to age 7, then puts a pumpkin or melon beside itself.
    fn stem_random_tick(&mut self, state: u16, p: P) {
        if self.raw_brightness(p) < 9 {
            return;
        }
        let speed = self.growth_speed(state, p);
        if fastrand::i32(0..(25.0 / speed) as i32 + 1) != 0 {
            return;
        }
        let age = int(state, "age");
        if age < 7 {
            self.set_block_flags(p, set_int(state, "age", age + 1), fl::CLIENTS);
            return;
        }
        let n = names();
        let d = HORIZONTAL[fastrand::usize(0..4)];
        let q = rel(p, d);
        let below = self.bs(rel(q, DOWN));
        let (fruit, attached, support) = if kind::block(state) == n.pumpkin_stem {
            (n.pumpkin, n.attached_pumpkin_stem, "supports_pumpkin_stem_fruit")
        } else {
            (n.melon, n.attached_melon_stem, "supports_melon_stem_fruit")
        };
        if is_air(self.bs(q)) && in_tag(support, below) {
            self.set_and_update(q, default_of(fruit));
            let s = kind::set_str(default_of(attached), "facing", DIR_NAMES[d as usize]);
            self.set_and_update(p, s);
        }
    }

    // ---------- sugar cane, cactus, bamboo ----------

    fn sugar_cane_random_tick(&mut self, state: u16, p: P) {
        if !is_air(self.bs(rel(p, UP))) {
            return;
        }
        let block = kind::block(state);
        let mut height = 1;
        while kind::block(self.bs([p[0], p[1] - height, p[2]])) == block {
            height += 1;
        }
        if height < 3 {
            let age = int(state, "age");
            if age == 15 {
                self.set_and_update(rel(p, UP), default_of(block));
                self.set_block_flags(p, set_int(state, "age", 0), fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS);
            } else {
                self.set_block_flags(p, set_int(state, "age", age + 1), fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS);
            }
        }
    }

    fn sugar_cane_survives(&self, p: P) -> bool {
        let below = self.bs(rel(p, DOWN));
        if kind::block(below) == names().sugar_cane {
            return true;
        }
        if in_tag("supports_sugar_cane", below) {
            let b = rel(p, DOWN);
            for d in HORIZONTAL {
                let s = self.bs(rel(b, d));
                static FLUIDS: FluidTag = FluidTag::new("supports_sugar_cane_adjacently");
                if FLUIDS.has(behavior::fluid(s).0) || in_tag("supports_sugar_cane_adjacently", s) {
                    return true;
                }
            }
        }
        false
    }

    fn cactus_random_tick(&mut self, state: u16, p: P) {
        let above = rel(p, UP);
        if !is_air(self.bs(above)) {
            return;
        }
        let block = kind::block(state);
        let age = int(state, "age");
        let mut height = 1;
        while kind::block(self.bs([p[0], p[1] - height, p[2]])) == block {
            height += 1;
            if height == 3 && age == 15 {
                return;
            }
        }
        if age == 8 && self.cactus_survives(above) {
            let chance = if height >= 3 { 0.25 } else { 0.1 };
            if fastrand::f64() <= chance {
                self.set_and_update(above, default_of(names().cactus_flower));
            }
        } else if age == 15 && height < 3 {
            self.set_and_update(above, default_of(block));
            let s = set_int(state, "age", 0);
            self.set_block_flags(p, s, fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS);
            let top = self.bs(above);
            self.neighbor_changed_state(top, above, block, false);
        }
        if age < 15 {
            self.set_block_flags(p, set_int(state, "age", age + 1), fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS);
        }
    }

    /// `CactusBlock.canSurvive` (for a cactus at `p`).
    fn cactus_survives(&self, p: P) -> bool {
        for d in HORIZONTAL {
            let s = self.bs(rel(p, d));
            if behavior::solid(s) || behavior::fluid(s).0 == LAVA {
                return false;
            }
        }
        let below = self.bs(rel(p, DOWN));
        (kind::block(below) == names().cactus || in_tag("supports_cactus", below)) && !behavior::liquid(self.bs(rel(p, UP)))
    }

    fn bamboo_below(&self, p: P) -> i32 {
        let b = names().bamboo;
        let mut h = 0;
        while h < 16 && kind::block(self.bs([p[0], p[1] - h - 1, p[2]])) == b {
            h += 1;
        }
        h
    }

    fn bamboo_above(&self, p: P) -> i32 {
        let b = names().bamboo;
        let mut h = 0;
        while h < 16 && kind::block(self.bs([p[0], p[1] + h + 1, p[2]])) == b {
            h += 1;
        }
        h
    }

    /// `BambooStalkBlock.growBamboo`.
    fn grow_bamboo(&mut self, state: u16, p: P, height: i32) {
        let b = names().bamboo;
        let below_p = rel(p, DOWN);
        let below = self.bs(below_p);
        let two_p = [p[0], p[1] - 2, p[2]];
        let two = self.bs(two_p);
        let mut leaves = "none";
        if height >= 1 {
            let below_bamboo = kind::block(below) == b;
            if !below_bamboo || kind::value(below, "leaves") == Some("none") {
                leaves = "small";
            } else {
                leaves = "large";
                if kind::block(two) == b {
                    self.set_and_update(below_p, kind::set_str(below, "leaves", "small"));
                    self.set_and_update(two_p, kind::set_str(two, "leaves", "none"));
                }
            }
        }
        let age = if int(state, "age") != 1 && kind::block(two) != b { 0 } else { 1 };
        let stage = if (height < 11 || fastrand::f32() >= 0.25) && height != 15 { 0 } else { 1 };
        let mut s = default_of(b);
        s = set_int(s, "age", age);
        s = kind::set_str(s, "leaves", leaves);
        s = set_int(s, "stage", stage);
        self.set_and_update(rel(p, UP), s);
    }

    fn grow_bamboo_from_sapling(&mut self, p: P) {
        let s = kind::set_str(default_of(names().bamboo), "leaves", "small");
        self.set_and_update(rel(p, UP), s);
    }

    // ---------- farmland ----------

    fn farmland_random_tick(&mut self, state: u16, p: P) {
        let moisture = int(state, "moisture");
        if !self.near_water(p) && !self.is_raining_at(rel(p, UP)) {
            if moisture > 0 {
                self.set_block_flags(p, set_int(state, "moisture", moisture - 1), fl::CLIENTS);
            } else if !in_tag("maintains_farmland", self.bs(rel(p, UP))) && crate::data::blocks::stands_on(self.bs(rel(p, UP)), state) != Some(true) {
                self.turn_to_dirt(p);
            }
        } else if moisture < 7 {
            self.set_block_flags(p, set_int(state, "moisture", 7), fl::CLIENTS);
        }
    }

    /// `FarmlandBlock.isNearWater`: water within 4 blocks across and one up.
    fn near_water(&self, p: P) -> bool {
        let near = self.finds_water(p);
        #[cfg(test)]
        assert_eq!(near, (0..162).any(|i| behavior::fluid(self.bs([p[0] + i % 9 - 4, p[1] + i / 81, p[2] + i / 9 % 9 - 4])).0 == WATER), "water near {p:?}");
        near
    }

    fn finds_water(&self, p: P) -> bool {
        // The same water does for the fields around it.
        let hint = &self.eng.field_water[((p[0] >> 2 & 7) << 3 | (p[2] >> 2 & 7)) as usize];
        let w = hint.get();
        let near = |a: usize| (w[a] - p[a]).abs() <= 4;
        if near(0) && near(2) && (0..=1).contains(&(w[1] - p[1])) && behavior::fluid(self.bs(w)).0 == WATER {
            return true;
        }
        if !self.world.may_have_near(&self.near, [p[0] - 4, p[1], p[2] - 4], [p[0] + 4, p[1] + 1, p[2] + 4], |s| behavior::fluid(s).0 == WATER) {
            return false;
        }
        for y in 0..=1 {
            for x in -4..=4 {
                for z in -4..=4 {
                    let w = [p[0] + x, p[1] + y, p[2] + z];
                    if behavior::fluid(self.bs(w)).0 == WATER {
                        hint.set(w);
                        return true;
                    }
                }
            }
        }
        false
    }

    fn farmland_survives(&self, p: P) -> bool {
        let above = self.bs(rel(p, UP));
        !behavior::solid(above) || in_tag("maintains_farmland", above)
    }

    /// `FarmlandBlock.turnToBaseBlock`: what stands on it is lifted onto the full block.
    pub(super) fn turn_to_dirt(&mut self, p: P) {
        let (old, dirt) = (self.bs(p), default_of(names().dirt));
        self.push_entities_up(p, old, dirt);
        self.set_and_update(p, dirt);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx { state: Some(dirt), ..GameCtx::NONE });
    }

    // ---------- growing plants (kelp, weeping, twisting and cave vines) ----------

    fn vine_can_grow_into(&self, i: u8, s: u16) -> bool {
        match names().vines[i as usize].kind {
            VineKind::Kelp => kind::block(s) == names().water,
            _ => is_air(s),
        }
    }

    /// `getGrowIntoState`: one older (cave vines grow berries 11% of the time).
    fn vine_grow_into_state(&self, i: u8, state: u16) -> u16 {
        let age = int(state, "age");
        let s = set_int(state, "age", (age + 1) % 26);
        if names().vines[i as usize].kind == VineKind::Cave {
            kind::set_bool(s, "berries", fastrand::f32() < 0.11)
        } else {
            s
        }
    }

    pub(super) fn vine_kind_is_cave(&self, i: u8) -> bool {
        names().vines[i as usize].kind == VineKind::Cave
    }

    pub(super) fn vine_dir(&self, i: u8) -> u8 {
        names().vines[i as usize].dir
    }

    pub(super) fn vine_can_grow(&self, i: u8, s: u16) -> bool {
        self.vine_can_grow_into(i, s)
    }

    /// `BlockUtil.getTopConnectedBlock`: the head at the end of a body run.
    pub(super) fn vine_head_pos(&self, i: u8, p: P) -> Option<P> {
        let v = &names().vines[i as usize];
        let mut q = p;
        loop {
            q = rel(q, v.dir);
            if !self.in_height(q[1]) {
                return None;
            }
            let b = kind::block(self.bs(q));
            if b == v.head {
                return Some(q);
            }
            if b != v.body {
                return None;
            }
        }
    }

    /// `GrowingPlantHeadBlock.performBonemeal`: one block for kelp, a run for nether vines.
    pub(super) fn vine_bonemeal(&mut self, i: u8, state: u16, p: P) {
        let v = &names().vines[i as usize];
        let mut fwd = rel(p, v.dir);
        let mut age = (int(state, "age") + 1).min(25);
        let count = match v.kind {
            VineKind::Weeping | VineKind::Twisting => {
                let mut prob = 1.0f64;
                let mut n = 0;
                while fastrand::f64() < prob {
                    prob *= 0.826;
                    n += 1;
                }
                n
            }
            _ => 1,
        };
        let mut i_grown = 0;
        while i_grown < count && self.vine_can_grow_into(i, self.bs(fwd)) && self.in_height(fwd[1]) {
            self.set_and_update(fwd, set_int(state, "age", age));
            fwd = rel(fwd, v.dir);
            age = (age + 1).min(25);
            i_grown += 1;
        }
    }

    pub(super) fn bamboo_height_above(&self, p: P) -> i32 {
        self.bamboo_above(p)
    }

    pub(super) fn bamboo_height_below(&self, p: P) -> i32 {
        self.bamboo_below(p)
    }

    /// `BambooStalkBlock.performBonemeal`: one or two more stalks on top.
    pub(super) fn bamboo_bonemeal(&mut self, p: P) {
        let mut above = self.bamboo_above(p);
        let below = self.bamboo_below(p);
        let mut total = above + below + 1;
        let n = 1 + fastrand::i32(0..2);
        for _ in 0..n {
            let top = [p[0], p[1] + above, p[2]];
            let ts = self.bs(top);
            let g = rel(top, UP);
            if total >= 16 || int(ts, "stage") == 1 || !is_air(self.bs(g)) || !self.in_height(g[1]) {
                return;
            }
            self.grow_bamboo(ts, top, total);
            above += 1;
            total += 1;
        }
    }

    /// `GrowingPlantBlock.canSurvive`.
    fn vine_survives(&self, i: u8, p: P) -> bool {
        let v = &names().vines[i as usize];
        let at = rel(p, opposite(v.dir));
        let s = self.bs(at);
        if v.kind == VineKind::Kelp && in_tag("cannot_support_kelp", s) {
            return false;
        }
        let b = kind::block(s);
        b == v.head || b == v.body || sturdy(self.sup(at), v.dir)
    }

    /// A head placed in place of a body (`getStateForPlacement(random)`): a random age.
    fn vine_head_for(&self, i: u8, body: u16) -> u16 {
        let v = &names().vines[i as usize];
        let s = set_int(default_of(v.head), "age", fastrand::i32(0..25));
        if v.kind == VineKind::Cave {
            kind::set_bool(s, "berries", kind::get_bool(body, "berries"))
        } else {
            s
        }
    }

    fn vine_body_for(&self, i: u8, head: u16) -> u16 {
        let v = &names().vines[i as usize];
        let s = default_of(v.body);
        if v.kind == VineKind::Cave {
            kind::set_bool(s, "berries", kind::get_bool(head, "berries"))
        } else {
            s
        }
    }

    // ---------- vines ----------

    /// `MultifaceBlock.canAttachTo` (vanilla `VineBlock.isAcceptableNeighbour`).
    fn vine_acceptable(&self, p: P, dir: u8) -> bool {
        let s = self.bs(p);
        behavior::sturdy(self.sup(p), opposite(dir), Support::Full) || super::fluids::face_full(s, opposite(dir))
    }

    fn vine_can_support_at_face(&self, p: P, dir: u8) -> bool {
        if dir == DOWN {
            return false;
        }
        if self.vine_acceptable(rel(p, dir), dir) {
            return true;
        }
        if dir == UP {
            return false;
        }
        let above = self.bs(rel(p, UP));
        kind::block(above) == kind::block(self.bs(p)) && kind::get_bool(above, DIR_NAMES[dir as usize])
    }

    /// `VineBlock.getUpdatedState`: faces that lost their support go.
    fn vine_updated_state(&self, mut state: u16, p: P) -> u16 {
        let up = rel(p, UP);
        if kind::get_bool(state, "up") {
            state = kind::set_bool(state, "up", self.vine_acceptable(up, DOWN));
        }
        let vine = kind::block(state);
        for d in HORIZONTAL {
            let face = DIR_NAMES[d as usize];
            if kind::get_bool(state, face) {
                let mut ok = self.vine_can_support_at_face_of(vine, p, d);
                if !ok {
                    let above = self.bs(up);
                    ok = kind::block(above) == vine && kind::get_bool(above, face);
                }
                state = kind::set_bool(state, face, ok);
            }
        }
        state
    }

    /// `canSupportAtFace` for a vine block that may not be placed yet.
    fn vine_can_support_at_face_of(&self, vine: u16, p: P, dir: u8) -> bool {
        if dir == DOWN {
            return false;
        }
        if self.vine_acceptable(rel(p, dir), dir) {
            return true;
        }
        if dir == UP {
            return false;
        }
        let above = self.bs(rel(p, UP));
        kind::block(above) == vine && kind::get_bool(above, DIR_NAMES[dir as usize])
    }

    /// At most four of this block within 4 across and 1 up or down (vines and mushrooms).
    fn few_nearby(&self, p: P, block: u16) -> bool {
        let mut n = 0;
        for y in -1..=1 {
            for x in -4..=4 {
                for z in -4..=4 {
                    if kind::block(self.bs([p[0] + x, p[1] + y, p[2] + z])) == block {
                        n += 1;
                        if n > 4 {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    fn vine_random_tick(&mut self, state: u16, p: P, dice: &mut Rng) {
        if !vine_has_luck(dice) || !self.rules.bool("spread_vines") {
            return;
        }
        let vine = kind::block(state);
        let def = default_of(vine);
        let face = |d: u8| DIR_NAMES[d as usize];
        let has_faces = |s: u16| HORIZONTAL.iter().any(|&d| kind::get_bool(s, face(d)));
        let test = random_dir();
        let above = rel(p, UP);
        if axis(test) != 0 && !kind::get_bool(state, face(test)) {
            if !self.few_nearby(p, vine) {
                return;
            }
            let tp = rel(p, test);
            let edge = self.bs(tp);
            if is_air(edge) {
                let (cw, ccw) = (clockwise(test), counter_clockwise(test));
                let cw_has = kind::get_bool(state, face(cw));
                let ccw_has = kind::get_bool(state, face(ccw));
                let (cw_p, ccw_p) = (rel(tp, cw), rel(tp, ccw));
                if cw_has && self.vine_acceptable(cw_p, cw) {
                    self.set_block_flags(tp, kind::set_bool(def, face(cw), true), fl::CLIENTS);
                } else if ccw_has && self.vine_acceptable(ccw_p, ccw) {
                    self.set_block_flags(tp, kind::set_bool(def, face(ccw), true), fl::CLIENTS);
                } else {
                    let opp = opposite(test);
                    if cw_has && is_air(self.bs(cw_p)) && self.vine_acceptable(rel(p, cw), opp) {
                        self.set_block_flags(cw_p, kind::set_bool(def, face(opp), true), fl::CLIENTS);
                    } else if ccw_has && is_air(self.bs(ccw_p)) && self.vine_acceptable(rel(p, ccw), opp) {
                        self.set_block_flags(ccw_p, kind::set_bool(def, face(opp), true), fl::CLIENTS);
                    } else if fastrand::f32() < 0.05 && self.vine_acceptable(rel(tp, UP), UP) {
                        self.set_block_flags(tp, kind::set_bool(def, "up", true), fl::CLIENTS);
                    }
                }
            } else if self.vine_acceptable(tp, test) {
                self.set_block_flags(p, kind::set_bool(state, face(test), true), fl::CLIENTS);
            }
            return;
        }
        if test == UP && p[1] < self.dim().max_y() - 1 {
            if self.vine_can_support_at_face(p, UP) {
                self.set_block_flags(p, kind::set_bool(state, "up", true), fl::CLIENTS);
                return;
            }
            if is_air(self.bs(above)) {
                if !self.few_nearby(p, vine) {
                    return;
                }
                let mut s = state;
                for d in HORIZONTAL {
                    if fastrand::bool() || !self.vine_acceptable(rel(above, d), d) {
                        s = kind::set_bool(s, face(d), false);
                    }
                }
                if has_faces(s) {
                    self.set_block_flags(above, s, fl::CLIENTS);
                }
                return;
            }
        }
        if p[1] > self.dim().min_y() {
            let bp = rel(p, DOWN);
            let below = self.bs(bp);
            if is_air(below) || kind::block(below) == vine {
                let before = if is_air(below) { def } else { below };
                let mut after = before;
                for d in HORIZONTAL {
                    if fastrand::bool() && kind::get_bool(state, face(d)) {
                        after = kind::set_bool(after, face(d), true);
                    }
                }
                if before != after && has_faces(after) {
                    self.set_block_flags(bp, after, fl::CLIENTS);
                }
            }
        }
    }

    // ---------- grass and mycelium ----------

    /// `SpreadingSnowyBlock.randomTick`: dies to dirt under an opaque block or water, else
    /// spreads to dirt nearby in good light.
    fn spreading_random_tick(&mut self, state: u16, p: P, dice: &mut Rng) {
        let n = names();
        let above = self.bs(rel(p, UP));
        if !can_stay_alive(state, above, true) {
            self.set_and_update(p, default_of(n.dirt));
            return;
        }
        if self.max_local_raw_brightness(rel(p, UP)) >= 9 {
            let def = default_of(kind::block(state));
            for t in spreads_to(p, dice) {
                if kind::block(self.bs(t)) == n.dirt {
                    let ta = self.bs(rel(t, UP));
                    if takes(state, ta) {
                        self.set_and_update(t, kind::set_bool(def, "snowy", in_tag("snow", ta)));
                    }
                }
            }
        }
    }

    // ---------- leaves ----------

    /// `LeavesBlock.updateDistance`: one more than the nearest log or leaves.
    fn leaves_distance(&self, p: P) -> i32 {
        let mut d = 7;
        for dir in ALL_DIRS {
            d = d.min(leaf_distance_at(self.bs(rel(p, dir))) + 1);
            if d == 1 {
                break;
            }
        }
        d
    }

    // ---------- ice, copper, amethyst ----------

    /// `IceBlock.melt`.
    pub(super) fn melt_ice(&mut self, p: P) {
        self.game_event_at(GameEvent::BlockDestroy, p, GameCtx { source: None, state: Some(self.bs(p)) });
        if self.water_evaporates(p) {
            self.remove_block(p, false);
            return;
        }
        let water = default_of(names().water);
        self.set_and_update(p, water);
        self.neighbor_changed(p, names().water);
    }

    /// `ChangeOverTimeBlock.getNextState`: weathers only if no less weathered copper is within
    /// 4 blocks (Manhattan), and more readily next to more weathered copper.
    fn copper_next_state(&self, state: u16, p: P) -> Option<u16> {
        let age = copper_age(state);
        let (mut same, mut older) = (0u32, 0u32);
        for dx in -4i32..=4 {
            for dy in -4i32..=4 {
                for dz in -4i32..=4 {
                    if dx.abs() + dy.abs() + dz.abs() > 4 || (dx, dy, dz) == (0, 0, 0) {
                        continue;
                    }
                    let s = self.bs([p[0] + dx, p[1] + dy, p[2] + dz]);
                    if !is_weathering(s) {
                        continue;
                    }
                    let a = copper_age(s);
                    if a < age {
                        return None;
                    }
                    if a > age {
                        older += 1;
                    } else {
                        same += 1;
                    }
                }
            }
        }
        let chance = (older + 1) as f32 / (older + same + 1) as f32;
        let modifier = if age == 0 { 0.75 } else { 1.0 };
        if fastrand::f32() < chance * chance * modifier {
            copper_next(state)
        } else {
            None
        }
    }

    fn amethyst_random_tick(&mut self, p: P, dice: &mut Rng) {
        if !amethyst_has_luck(dice) {
            return;
        }
        let n = names();
        let d = ALL_DIRS[fastrand::usize(0..6)];
        let gp = rel(p, d);
        let s = self.bs(gp);
        let b = kind::block(s);
        let f = fluid::of(s);
        let facing = || kind::get_dir(s, "facing") == Some(d);
        // (`FluidState.isFull`: water that falls is full too.)
        let next = if is_air(s) || (b == n.water && f.amount == 8) {
            Some(n.buds[0])
        } else if b == n.buds[0] && facing() {
            Some(n.buds[1])
        } else if b == n.buds[1] && facing() {
            Some(n.buds[2])
        } else if b == n.buds[2] && facing() {
            Some(n.buds[3])
        } else {
            None
        };
        if let Some(next) = next {
            let mut t = kind::set_str(default_of(next), "facing", DIR_NAMES[d as usize]);
            t = kind::set_bool(t, "waterlogged", f.kind == WATER && f.source);
            self.set_and_update(gp, t);
        }
    }

    // ---------- shape updates and scheduled ticks ----------

    /// Shape updates of the plant blocks (None for other blocks).
    pub(super) fn plant_update_shape(&mut self, state: u16, p: P, dir: u8, nstate: u16) -> Option<u16> {
        let n = names();
        let air = || ids::AIR;
        Some(match plant(state) {
            Plant::Crop(_) => {
                if self.world.light_before(p[0], p[1], p[2]) >= 8 && in_tag("supports_crops", self.bs(rel(p, DOWN))) {
                    state
                } else {
                    air()
                }
            }
            Plant::AttachedStem => {
                let fruit = if kind::block(state) == n.attached_pumpkin_stem { n.pumpkin } else { n.melon };
                if kind::block(nstate) != fruit && kind::get_dir(state, "facing") == Some(dir) {
                    let stem = if kind::block(state) == n.attached_pumpkin_stem { n.pumpkin_stem } else { n.melon_stem };
                    set_int(default_of(stem), "age", 7)
                } else if in_tag(if kind::block(state) == n.attached_pumpkin_stem { "supports_pumpkin_stem" } else { "supports_melon_stem" }, self.bs(rel(p, DOWN))) {
                    state
                } else {
                    air()
                }
            }
            Plant::SugarCane => {
                if !self.sugar_cane_survives(p) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                state
            }
            Plant::Cactus => {
                if !self.cactus_survives(p) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                state
            }
            Plant::Farmland => {
                if dir == UP && !self.farmland_survives(p) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                state
            }
            Plant::Bamboo => {
                if !in_tag("supports_bamboo", self.bs(rel(p, DOWN))) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                if dir == UP && kind::block(nstate) == n.bamboo && int(nstate, "age") > int(state, "age") {
                    set_int(state, "age", (int(state, "age") + 1) % 2)
                } else {
                    state
                }
            }
            Plant::BambooSapling => {
                if !in_tag("supports_bamboo", self.bs(rel(p, DOWN))) {
                    air()
                } else if dir == UP && kind::block(nstate) == n.bamboo {
                    default_of(n.bamboo)
                } else {
                    state
                }
            }
            Plant::Head(i) => {
                let v = &n.vines[i as usize];
                if dir == opposite(v.dir) {
                    if !self.vine_survives(i, p) {
                        self.schedule_block(p, kind::block(state), 1, 0);
                    } else {
                        let g = kind::block(self.bs(rel(p, v.dir)));
                        if g == v.head || g == v.body {
                            return Some(self.vine_body_for(i, state));
                        }
                    }
                }
                let nb = kind::block(nstate);
                if dir != v.dir || (nb != v.head && nb != v.body) {
                    if v.fluid {
                        self.schedule_fluid(p, WATER, self.fluid_tick_delay(WATER));
                    }
                    state
                } else {
                    self.vine_body_for(i, state)
                }
            }
            Plant::Body(i) => {
                let v = &n.vines[i as usize];
                if dir == opposite(v.dir) && !self.vine_survives(i, p) {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                let nb = kind::block(nstate);
                if dir == v.dir && nb != v.body && nb != v.head {
                    return Some(self.vine_head_for(i, state));
                }
                if v.fluid {
                    self.schedule_fluid(p, WATER, self.fluid_tick_delay(WATER));
                }
                state
            }
            Plant::Vine => {
                if dir == DOWN {
                    return Some(state);
                }
                let s = self.vine_updated_state(state, p);
                if ["up", "north", "east", "south", "west"].iter().any(|f| kind::get_bool(s, f)) {
                    s
                } else {
                    air()
                }
            }
            Plant::Cocoa => {
                if kind::get_dir(state, "facing") == Some(dir) && !in_tag("supports_cocoa", nstate) {
                    air()
                } else {
                    state
                }
            }
            Plant::Leaves => {
                if kind::get_bool(state, "waterlogged") {
                    self.schedule_fluid(p, WATER, self.fluid_tick_delay(WATER));
                }
                if int(state, "distance") != leaf_distance_at(nstate) + 1 {
                    self.schedule_block(p, kind::block(state), 1, 0);
                }
                state
            }
            _ => return None,
        })
    }

    /// Scheduled ticks of the plant blocks; true if handled.
    pub(super) fn plant_tick(&mut self, state: u16, p: P) -> bool {
        match plant(state) {
            Plant::SugarCane => {
                if !self.sugar_cane_survives(p) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
            }
            Plant::Cactus => {
                if !self.cactus_survives(p) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
            }
            Plant::Bamboo => {
                if !in_tag("supports_bamboo", self.bs(rel(p, DOWN))) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
            }
            Plant::Head(i) | Plant::Body(i) => {
                if !self.vine_survives(i, p) {
                    self.destroy_block_world(p, true, UPDATE_LIMIT);
                }
            }
            Plant::Farmland => {
                if !self.farmland_survives(p) {
                    self.turn_to_dirt(p);
                }
            }
            Plant::Leaves => {
                let s = set_int(state, "distance", self.leaves_distance(p));
                if s != state {
                    self.set_and_update(p, s);
                }
            }
            _ => return self.flora_tick(state, p),
        }
        true
    }
}

/// A crop at an age (`getStateForAge`; a torchflower crop at age 2 is a torchflower).
fn crop_state_for_age(state: u16, k: CropKind, age: i32) -> u16 {
    if k == CropKind::Torchflower && age >= 2 {
        return default_of(names().torchflower);
    }
    set_int(default_of(kind::block(state)), "age", age)
}

/// `LeavesBlock.getDistanceAt`: logs count as 0, leaves as their distance, the rest 7.
fn leaf_distance_at(s: u16) -> i32 {
    if in_tag("prevents_nearby_leaf_decay", s) {
        return 0;
    }
    if plant(s) == Plant::Leaves {
        return int(s, "distance");
    }
    7
}

/// `SpreadingSnowyBlock.canStayAlive` / `NyliumBlock.canBeNylium`: the block above lets
/// enough light through its bottom face (one layer of snow always does, for grass).
fn can_stay_alive(state: u16, above: u16, snowy: bool) -> bool {
    if snowy {
        if kind::block(above) == names().snow && int(above, "layers") == 1 {
            return true;
        }
        let f = behavior::fluid(above);
        if f.0 != 0 && f.1 >= 8 {
            return false;
        }
    }
    light_dampening_into(state, above, UP) < 15
}

/// `LightEngine.getLightDampeningInto`: 16 when the two faces together close the gap (blocks
/// that occlude by their shape, a layer of snow too), else the upper block's own light dampening.
fn light_dampening_into(from: u16, to: u16, dir: u8) -> i32 {
    if crate::world::light::shape_occludes(from, to, dir as usize) {
        16
    } else {
        registry().info(to).dampening as i32
    }
}

/// Weathering copper blocks (any stage, waxed ones excluded).
fn is_weathering(s: u16) -> bool {
    let c = crate::data::items::block_extra(kind::block(s)).class;
    c.starts_with("WeatheringCopper") || c == "WeatheringLanternBlock" || c == "WeatheringLightningRodBlock"
}

/// 0 unaffected .. 3 oxidized, by the block name.
fn copper_age(s: u16) -> u8 {
    let n = registry().block_of(s).name;
    if n.starts_with("exposed_") {
        1
    } else if n.starts_with("weathered_") {
        2
    } else if n.starts_with("oxidized_") {
        3
    } else {
        0
    }
}

/// The next stage with the same properties.
fn copper_next(s: u16) -> Option<u16> {
    let r = registry();
    let next = r.block(&copper_next_name(r.block_of(s).name)?)?.default;
    Some(crate::world::worldgen::feature::state::with_properties_of(next, s))
}
