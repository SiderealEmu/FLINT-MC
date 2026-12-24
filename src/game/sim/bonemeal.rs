//! Bone meal (vanilla 26.4.1 `BoneMealItem`, `BonemealableBlock`) for players and
//! dispensers, and the plants players pick by hand (sweet berries, glow berries).

use super::plants::{CropKind, Plant, plant};
use super::update::*;
use super::*;
use crate::data::behavior;
use crate::data::blocks::{flag, registry};
use crate::game::fluid;

#[inline]
fn int(state: u16, name: &str) -> i32 {
    kind::value(state, name).and_then(|v| v.parse().ok()).unwrap_or(0)
}

#[inline]
fn set_int(state: u16, name: &str, v: i32) -> u16 {
    kind::set_str(state, name, &v.to_string())
}

#[inline]
fn in_tag(tag: &str, state: u16) -> bool {
    crate::data::items::tags().block(tag).is_some_and(|t| t.contains(kind::block(state)))
}

#[inline]
fn def(name: &str) -> u16 {
    registry().block(name).unwrap_or_else(|| panic!("no block {name}")).default
}

#[inline]
fn is_air(state: u16) -> bool {
    registry().info(state).has(flag::AIR)
}

#[inline]
fn class(state: u16) -> &'static str {
    crate::data::items::block_extra(kind::block(state)).class
}

/// `Mth.nextInt(random, 2, 5)`.
#[inline]
fn two_to_five() -> i32 {
    2 + fastrand::i32(0..4)
}

/// `NetherVines.getBlocksToGrowWhenBonemealed`.
fn nether_vine_count() -> i32 {
    let mut p = 1.0f64;
    let mut n = 0;
    while fastrand::f64() < p {
        p *= 0.826;
        n += 1;
    }
    n
}

impl Sim {
    /// `BoneMealItem.growCrop`: true if the block takes bone meal (the item is used up even
    /// when the growth roll fails).
    pub(super) fn grow_crop(&mut self, p: P) -> bool {
        let state = self.bs(p);
        if !self.bonemeal_valid(state, p) {
            return false;
        }
        if self.bonemeal_success(state) {
            self.perform_bonemeal(state, p);
        }
        true
    }

    /// `BoneMealItem.growWaterPlant`: seagrass (and in warm oceans coral) around a water
    /// source. True if the block is full water.
    pub(super) fn grow_water_plant(&mut self, p: P, face: Option<u8>) -> bool {
        let n = water_names();
        let start = self.bs(p);
        // (Falling water is full too.)
        if kind::block(start) != n.water || fluid::of(start).amount < 8 {
            return false;
        }
        'attempt: for j in 0..128 {
            let mut t = p;
            let mut grow = def("seagrass");
            for _ in 0..j / 16 {
                t = [t[0] + fastrand::i32(0..3) - 1, t[1] + (fastrand::i32(0..3) - 1) * fastrand::i32(0..3) / 2, t[2] + fastrand::i32(0..3) - 1];
                if behavior::full_block_shape(self.bs(t)) {
                    continue 'attempt;
                }
            }
            if self.produces_corals(t) {
                if j == 0 && face.is_some_and(|f| f >= 2) {
                    if let Some(b) = random_in_tag("wall_corals") {
                        grow = kind::set_str(registry().blocks[b as usize].default, "facing", crate::game::place::DIR_NAMES[face.unwrap() as usize]);
                    }
                } else if fastrand::i32(0..4) == 0 {
                    if let Some(b) = random_in_tag("underwater_bonemeals") {
                        grow = registry().blocks[b as usize].default;
                    }
                }
            }
            if in_tag("wall_corals", grow) && kind::value(grow, "facing").is_some() {
                let mut d = 0;
                while !self.survives_here(grow, t) && d < 4 {
                    grow = kind::set_str(grow, "facing", crate::game::place::DIR_NAMES[HORIZONTAL[fastrand::usize(0..4)] as usize]);
                    d += 1;
                }
            }
            if self.survives_here(grow, t) {
                let ts = self.bs(t);
                if kind::block(ts) == n.water && fluid::of(ts).amount == 8 {
                    self.set_and_update(t, grow);
                } else if kind::block(ts) == n.seagrass && kind::block(self.bs(rel(t, UP))) == n.water && fastrand::i32(0..10) == 0 {
                    self.perform_bonemeal(ts, t);
                }
            }
        }
        true
    }

    /// `BiomeTags.PRODUCES_CORALS_FROM_BONEMEAL`.
    fn produces_corals(&self, p: P) -> bool {
        let b = self.world.with_loaded_chunk(ChunkPos::of_block(p[0], p[2]), |c| c.biome(p[0], p[1], p[2]));
        b.is_some_and(|b| crate::game::mob::spawn::biome_in(b, "produces_corals_from_bonemeal"))
    }

    /// Whether a state could stay at a position (`canSurvive` of the placement code).
    pub(super) fn survives_here(&self, state: u16, p: P) -> bool {
        crate::game::place::can_survive(&self.world, p[0], p[1], p[2], state)
    }

    /// `isValidBonemealTarget`.
    fn bonemeal_valid(&mut self, state: u16, p: P) -> bool {
        if registry().is_custom(state) {
            return self.plugin_bonemeal_valid(state, p);
        }
        if let Some(v) = self.growth_bonemeal_valid(state, p) {
            return v;
        }
        if let Some(v) = self.flora_bonemeal_valid(state, p) {
            return v;
        }
        let up = rel(p, UP);
        match plant(state) {
            Plant::Crop(k) => int(state, "age") < max_age(k),
            Plant::Stem => int(state, "age") != 7,
            Plant::SweetBerry => int(state, "age") < 3,
            Plant::Cocoa => int(state, "age") < 2,
            Plant::Head(i) => {
                if self.vine_kind_is_cave(i) {
                    return !kind::get_bool(state, "berries");
                }
                let g = rel(p, self.vine_dir(i));
                self.vine_can_grow(i, self.bs(g)) && self.in_height(g[1])
            }
            Plant::Body(i) => {
                if self.vine_kind_is_cave(i) {
                    return !kind::get_bool(state, "berries");
                }
                match self.vine_head_pos(i, p) {
                    Some(h) => {
                        let g = rel(h, self.vine_dir(i));
                        self.vine_can_grow(i, self.bs(g)) && self.in_height(g[1])
                    }
                    None => false,
                }
            }
            Plant::Bamboo => {
                let above = self.bamboo_height_above(p);
                let below = self.bamboo_height_below(p);
                let g = [p[0], p[1] + above + 1, p[2]];
                above + below + 1 < 16 && int(self.bs([p[0], p[1] + above, p[2]]), "stage") != 1 && self.in_height(g[1]) && is_air(self.bs(g))
            }
            Plant::BambooSapling => is_air(self.bs(up)) && self.in_height(up[1]),
            _ => match class(state) {
                "TallGrassBlock" => {
                    let grown = if registry().block_of(state).name == "fern" { def("large_fern") } else { def("tall_grass") };
                    self.survives_here(grown, p) && is_air(self.bs(up)) && self.in_height(up[1])
                }
                "BushBlock" | "FireflyBushBlock" => self.spreadable_neighbour(p, registry().blocks[kind::block(state) as usize].default, false).is_some(),
                "ShortDryGrassBlock" => true,
                "TallDryGrassBlock" => self.spreadable_neighbour(p, def("short_dry_grass"), false).is_some(),
                "SeaPickleBlock" => kind::get_bool(state, "waterlogged") && in_tag("coral_blocks", self.bs(rel(p, DOWN))),
                "SeagrassBlock" => kind::block(self.bs(up)) == water_names().water,
                "FlowerBedBlock" => true,
                _ => false,
            },
        }
    }

    /// `isBonemealSuccess` (always for the blocks handled here).
    fn bonemeal_success(&self, state: u16) -> bool {
        self.growth_bonemeal_success(state)
    }

    /// `performBonemeal`.
    fn perform_bonemeal(&mut self, state: u16, p: P) {
        if registry().is_custom(state) && self.plugin_perform_bonemeal(state, p) {
            return;
        }
        if super::growth::handles(state) {
            return self.growth_perform_bonemeal(state, p);
        }
        if super::flora::handles(state) {
            return self.flora_perform_bonemeal(state, p);
        }
        match plant(state) {
            Plant::Crop(k) => {
                let inc = match k {
                    CropKind::Wheat => two_to_five(),
                    CropKind::Beetroot => two_to_five() / 3,
                    CropKind::Torchflower => 1,
                };
                let age = (int(state, "age") + inc).min(max_age(k));
                let s = if k == CropKind::Torchflower && age >= 2 { def("torchflower") } else { set_int(registry().blocks[kind::block(state) as usize].default, "age", age) };
                self.set_block_flags(p, s, fl::CLIENTS);
            }
            Plant::Stem => {
                let age = (int(state, "age") + two_to_five()).min(7);
                let s = set_int(state, "age", age);
                self.set_block_flags(p, s, fl::CLIENTS);
                if age == 7 {
                    self.random_tick(s, p);
                }
            }
            Plant::SweetBerry => {
                let s = set_int(state, "age", (int(state, "age") + 1).min(3));
                self.set_block_flags(p, s, fl::CLIENTS);
            }
            Plant::Cocoa => {
                let s = set_int(state, "age", int(state, "age") + 1);
                self.set_block_flags(p, s, fl::CLIENTS);
            }
            Plant::Head(i) if self.vine_kind_is_cave(i) => {
                self.set_block_flags(p, kind::set_bool(state, "berries", true), fl::CLIENTS);
            }
            Plant::Body(i) if self.vine_kind_is_cave(i) => {
                self.set_block_flags(p, kind::set_bool(state, "berries", true), fl::CLIENTS);
            }
            Plant::Head(i) => self.vine_bonemeal(i, state, p),
            Plant::Body(i) => {
                if let Some(h) = self.vine_head_pos(i, p) {
                    let hs = self.bs(h);
                    self.vine_bonemeal(i, hs, h);
                }
            }
            Plant::Bamboo => self.bamboo_bonemeal(p),
            Plant::BambooSapling => {
                let s = kind::set_str(def("bamboo"), "leaves", "small");
                self.set_and_update(rel(p, UP), s);
            }
            _ => match class(state) {
                "TallGrassBlock" => {
                    let grown = if registry().block_of(state).name == "fern" { def("large_fern") } else { def("tall_grass") };
                    self.place_double_plant(grown, p, fl::CLIENTS);
                }
                "BushBlock" | "FireflyBushBlock" => {
                    let s = registry().blocks[kind::block(state) as usize].default;
                    if let Some(q) = self.spreadable_neighbour(p, s, true) {
                        self.set_and_update(q, s);
                    }
                }
                "ShortDryGrassBlock" => {
                    self.set_and_update(p, def("tall_dry_grass"));
                }
                "TallDryGrassBlock" => {
                    let s = def("short_dry_grass");
                    if let Some(q) = self.spreadable_neighbour(p, s, true) {
                        self.set_and_update(q, s);
                    }
                }
                "SeaPickleBlock" => self.sea_pickle_bonemeal(state, p),
                "SeagrassBlock" => {
                    let lower = def("tall_seagrass");
                    self.set_block_flags(p, lower, fl::CLIENTS);
                    self.set_block_flags(rel(p, UP), kind::set_str(lower, "half", "upper"), fl::CLIENTS);
                }
                "FlowerBedBlock" => {
                    let amount = int(state, "flower_amount");
                    if amount < 4 {
                        self.set_block_flags(p, set_int(state, "flower_amount", amount + 1), fl::CLIENTS);
                    } else if let Some(item) = crate::data::items::item_id(registry().block_of(state).name) {
                        self.pop_resource(p[0], p[1], p[2], ItemStack::new(item, 1));
                    }
                }
                _ => {}
            },
        }
    }

    /// `DoublePlantBlock.placeAt`.
    pub(super) fn place_double_plant(&mut self, state: u16, lower: P, flags: u32) {
        let upper = rel(lower, UP);
        let water = |s: &Sim, q: P| behavior::fluid(s.bs(q)).0 == behavior::WATER;
        let mut l = kind::set_str(state, "half", "lower");
        if kind::value(l, "waterlogged").is_some() {
            l = kind::set_bool(l, "waterlogged", water(self, lower));
        }
        let mut u = kind::set_str(state, "half", "upper");
        if kind::value(u, "waterlogged").is_some() {
            u = kind::set_bool(u, "waterlogged", water(self, upper));
        }
        self.set_block_flags(lower, l, flags);
        self.set_block_flags(upper, u, flags);
    }

    /// `BonemealableBlock.getSpreadableNeighbourPos`: an empty side where the block could
    /// stand (sides in a random order when `shuffle`).
    fn spreadable_neighbour(&self, p: P, state: u16, shuffle: bool) -> Option<P> {
        let mut dirs = HORIZONTAL;
        if shuffle {
            fastrand::shuffle(&mut dirs);
        }
        dirs.into_iter().map(|d| rel(p, d)).find(|&q| is_air(self.bs(q)) && self.survives_here(state, q))
    }

    fn sea_pickle_bonemeal(&mut self, state: u16, p: P) {
        let water = water_names().water;
        let (mut z_span, mut z_off, mut count) = (1, 0, 0);
        let x_start = p[0] - 2;
        for x in 0..5 {
            for z in 0..z_span {
                let end_y = 2 + p[1] - 1;
                for y in end_y - 2..end_y {
                    let q = [x_start + x, y, p[2] - z_off + z];
                    if q != p && fastrand::i32(0..6) == 0 && kind::block(self.bs(q)) == water && in_tag("coral_blocks", self.bs(rel(q, DOWN))) {
                        let s = set_int(def("sea_pickle"), "pickles", fastrand::i32(0..4) + 1);
                        self.set_and_update(q, s);
                    }
                }
            }
            if count < 2 {
                z_span += 2;
                z_off += 1;
            } else {
                z_span -= 2;
                z_off -= 1;
            }
            count += 1;
        }
        self.set_block_flags(p, set_int(state, "pickles", 4), fl::CLIENTS);
    }

    // ---------- picking by hand ----------

    /// Right-clicking a plant with berries (`useWithoutItem` / `useItemOn`): true if used.
    pub(super) fn plant_use(&mut self, p: P, state: u16, held: &ItemStack, by: Option<i32>) -> bool {
        let (table, java, bedrock, new) = match plant(state) {
            Plant::SweetBerry => {
                let age = int(state, "age");
                // Bone meal on a growing bush grows it instead.
                if age < 3 && held.info().name == "bone_meal" {
                    return false;
                }
                if age <= 1 {
                    return false;
                }
                ("harvest/sweet_berry_bush", "block.sweet_berry_bush.pick_berries", "block.sweet_berry_bush.pick", set_int(state, "age", 1))
            }
            Plant::Head(i) | Plant::Body(i) if self.vine_kind_is_cave(i) => {
                if !kind::get_bool(state, "berries") {
                    return false;
                }
                ("harvest/cave_vine", "block.cave_vines.pick_berries", "pick_berries.cave_vines", kind::set_bool(state, "berries", false))
            }
            _ => return false,
        };
        let drops = self.harvest_loot(table, state, p, None, by);
        for d in drops {
            self.pop_resource(p[0], p[1], p[2], d);
        }
        let pitch = 0.8 + fastrand::f32() * 0.4;
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        self.broadcast_near(at, 16.0, Event::Sound { java, bedrock: "", pos: at, volume: 1.0, pitch });
        self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: bedrock, extra: -1, state: 0, entity: "" });
        self.set_block_flags(p, new, fl::CLIENTS);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::by_block(by, new));
        true
    }

    /// What pollen makes of a crop (`BeeGrowCropGoal.tick`): one step older, or berries on a
    /// cave vine. None if it does not grow.
    pub(super) fn bee_grown(&mut self, state: u16, p: P) -> Option<u16> {
        if !crate::game::mob::kinds::bee::BEE_GROWABLES.has(kind::block(state)) {
            return None;
        }
        match plant(state) {
            Plant::Crop(k) => {
                let age = int(state, "age") + 1;
                (age <= max_age(k)).then(|| if k == CropKind::Torchflower && age == 2 { def("torchflower") } else { set_int(registry().blocks[kind::block(state) as usize].default, "age", age) })
            }
            Plant::Stem => (int(state, "age") < 7).then(|| set_int(state, "age", int(state, "age") + 1)),
            Plant::SweetBerry => (int(state, "age") < 3).then(|| set_int(state, "age", int(state, "age") + 1)),
            Plant::Head(_) | Plant::Body(_) => {
                if !self.bonemeal_valid(state, p) {
                    return None;
                }
                self.perform_bonemeal(state, p);
                Some(self.bs(p))
            }
            _ => None,
        }
    }

    /// Particles for a bone meal use (level event 1505; Bedrock "crop growth" particles).
    pub(super) fn bonemeal_particles(&self, p: P) {
        let [x, y, z] = p;
        self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x, y, z, java: 1505, bedrock: 0, data: 15 });
        self.broadcast_near(pos_f(p), 64.0, Event::LevelEvent { x, y, z, java: 0, bedrock: 2005, data: 0 });
    }
}

fn max_age(k: CropKind) -> i32 {
    match k {
        CropKind::Wheat => 7,
        CropKind::Beetroot => 3,
        CropKind::Torchflower => 2,
    }
}

struct WaterNames {
    water: u16,
    seagrass: u16,
}

fn water_names() -> &'static WaterNames {
    static N: std::sync::OnceLock<WaterNames> = std::sync::OnceLock::new();
    N.get_or_init(|| WaterNames { water: kind::block(def("water")), seagrass: kind::block(def("seagrass")) })
}

/// `getRandomElementOf(tag)`: a random block in a tag.
fn random_in_tag(tag: &str) -> Option<u16> {
    let t = crate::data::items::tags().block(tag)?;
    let all: Vec<u16> = (0..registry().blocks.len() as u16).filter(|&b| t.contains(b)).collect();
    (!all.is_empty()).then(|| all[fastrand::usize(0..all.len())])
}
