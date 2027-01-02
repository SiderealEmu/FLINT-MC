//! Material rules (`worldgen/material_rule`): surface blocks, bedrock, deepslate, ore veins and
//! the biome-specific bands, evaluated per block like vanilla's `MaterialRuleContext`. Also
//! `MaterialSystem` (surface depth, clay bands) and the deprecated `SurfaceExtensions`.

use super::biome::{self, BiomeId};
use super::cells::Density;
use super::df::{Coord, DfRef, Loader};
use super::noise::{ColumnNoise, NoiseStack};
use super::providers::Whole;
use super::rand::{Positional, Random};
use super::router::RandomState;
use super::sampler::{Ctx, Sampler};
use super::volume::Volume;
use crate::data::blocks::registry;
use crate::data::generated as ids;
use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock};

mod rock;
pub use rock::Inside;

/// A material condition, resolved for one `RandomState`.
#[derive(Clone, PartialEq)]
enum Cond {
    Biome(Arc<[bool]>),
    Noise { slot: usize, is3d: bool, min: f64, max: f64 },
    VGrad { true_at: i32, false_at: i32, random: Positional },
    Y { anchor: i32, mul: i32, add_stone: bool },
    Water { offset: i32, mul: i32, add_stone: bool },
    Temperature,
    Steep,
    Not(Box<Cond>),
    Hole,
    AbovePrelim,
    StoneDepth { offset: i32, add_surface: bool, secondary: i32, ceiling: bool },
}

#[derive(Clone, PartialEq)]
enum Rule {
    Block(u16),
    Bandlands,
    Sequence(Vec<Rule>),
    If(Cond, Box<Rule>),
    OreVein { ore: u16, raw: u16, filler: u16, chance: f32, density: usize, richness: usize, gap: usize, random: Positional },
}

/// A density function read by a rule (`PrefillableDensityGetter`).
struct Getter {
    sampler: Arc<Sampler>,
    is2d: bool,
    /// It says where an ore vein is: only values above 0 count.
    of_vein: bool,
}

impl Cond {
    /// What it comes to in a biome, if that depends on nothing else.
    fn known_in(&self, b: BiomeId) -> Option<bool> {
        match self {
            Cond::Biome(set) => Some(set[b as usize]),
            Cond::Not(c) => c.known_in(b).map(|yes| !yes),
            _ => None,
        }
    }

    /// Whether it holds for a block, for those kinds that ask for nothing but its place and biome.
    /// How likely a gradient holds at a height between its ends.
    fn chance(y: i32, true_at: i32, false_at: i32) -> f64 {
        1.0 + ((y - true_at) as f64 / (false_at - true_at) as f64) * (0.0 - 1.0)
    }

    fn of_block(&self, x: i32, y: i32, z: i32, b: BiomeId, sea_level: i32) -> bool {
        match self {
            Cond::VGrad { true_at, false_at, random } => {
                if y <= *true_at {
                    return true;
                }
                if y >= *false_at {
                    return false;
                }
                (random.at(x, y, z).next_float() as f64) < Cond::chance(y, *true_at, *false_at)
            }
            Cond::Temperature => biome::cold_enough_to_snow(b, x, y, z, sea_level),
            _ => unreachable!("asks for more"),
        }
    }
}

impl Rule {
    /// What is left of it in a biome, None if nothing: a plugin with a hundred biomes has rules for
    /// each of them, of which a block needs those of its own.
    fn only_in(&self, b: BiomeId) -> Option<Rule> {
        self.left(&|c| c.known_in(b), true)
    }

    /// What is left of it where some conditions are known, with its ore veins or without them.
    fn left(&self, known: &dyn Fn(&Cond) -> Option<bool>, veins: bool) -> Option<Rule> {
        match self {
            Rule::Sequence(all) => {
                let mut left = Vec::new();
                for r in all {
                    match r.left(known, veins) {
                        Some(Rule::Sequence(of)) => left.extend(of),
                        Some(r) => left.push(r),
                        None => {}
                    }
                    // Nothing gets past one that always has an answer.
                    if matches!(left.last(), Some(Rule::Block(_) | Rule::Bandlands)) {
                        break;
                    }
                }
                if left.len() < 2 { left.pop() } else { Some(Rule::Sequence(left)) }
            }
            Rule::If(c, inner) => match known(c) {
                Some(true) => inner.left(known, veins),
                Some(false) => None,
                None => Some(Rule::If(c.clone(), Box::new(inner.left(known, veins)?))),
            },
            Rule::OreVein { .. } if !veins => None,
            r => Some(r.clone()),
        }
    }
}

/// The compiled rule set of one dimension and seed (`MaterialRule.compile` + `MaterialSystem`).
pub struct Rules {
    root: Rule,
    /// What is left of them in each biome, worked out when a block of it is first asked for.
    in_biome: Vec<OnceLock<Option<Rule>>>,
    /// The same for the inside of the rock, and the layers that these have among them.
    rocks: Vec<OnceLock<rock::Rock>>,
    rock_layers: Mutex<Vec<Arc<rock::Layers>>>,
    no_rock: rock::Layers,
    /// Whether any of them asks for the surface that the noise knows of.
    has_surface: bool,
    getters: Vec<Getter>,
    getter_keys: Vec<DfRef>,
    /// Getters in the order vanilla prefills them when it compiles the rules for a chunk.
    prefill: Vec<usize>,
    noises: Vec<(String, Arc<NoiseStack>)>,
    sea_level: i32,
    clay_bands: [u16; 192],
    clay_offset: Arc<NoiseStack>,
    surface: Arc<NoiseStack>,
    surface_secondary: Arc<NoiseStack>,
    noise_random: Positional,
    pub ext: Extensions,
    anchors: super::df::Anchors,
}

/// A stretch of a column of solid blocks, for `State::over`.
#[derive(Clone, Copy)]
pub struct Stretch {
    pub low: i32,
    pub high: i32,
    /// At the highest block (`State::update_y`): further down, one more and one less a block.
    pub stone_above: i32,
    pub stone_below: i32,
    pub water_height: i32,
    /// That of all its blocks (`State::biome_run`).
    pub biome: BiomeId,
}

impl Stretch {
    /// Whether its highest block is at `at` or above it. The stretch ends where the answer does.
    fn reaches(&mut self, at: i32) -> bool {
        let yes = self.high >= at;
        if yes {
            self.low = self.low.max(at);
        }
        yes
    }
}

/// What the rules give for the blocks of a stretch.
pub enum Found<'a> {
    /// The same for all of them.
    One(Option<u16>),
    /// From the lowest to the highest.
    Each(&'a [Option<u16>]),
}

/// The rules can only be asked block by block.
pub struct Varies;

/// A condition that each block of a stretch answers for itself, and which answer is wanted.
#[derive(Clone, Copy)]
struct Asked<'r> {
    cond: &'r Cond,
    want: bool,
}

/// What a block of a stretch becomes if the conditions `State::asked[from..to]` hold and no case
/// before this one did.
#[derive(Clone, Copy)]
struct Case {
    from: usize,
    to: usize,
    /// None: the clay band at its height.
    block: Option<u16>,
}

#[cfg(test)]
pub(crate) fn block_state(s: &str) -> Result<u16, String> {
    let (name, props) = match s.split_once('[') {
        Some((n, p)) => (n, p.trim_end_matches(']')),
        None => (s, ""),
    };
    let kv: Vec<(&str, &str)> = props.split(',').filter_map(|p| p.split_once('=')).collect();
    registry().state(name, |k| kv.iter().find(|(a, _)| *a == k).map(|(_, v)| *v)).ok_or_else(|| format!("unknown block {s}"))
}

fn biome_set(v: &Value) -> Result<Vec<bool>, String> {
    let mut set = vec![false; registry().biomes.len()];
    let mut add = |name: &str| -> Result<(), String> {
        if let Some(tag) = name.strip_prefix('#') {
            let members = crate::data::start_files::tag_ids("worldgen/biome", tag).ok_or_else(|| format!("unknown biome tag {tag}"))?;
            for b in members.iter().filter_map(|n| registry().biome(n)) {
                set[b as usize] = true;
            }
        } else {
            set[registry().biome(name).ok_or_else(|| format!("unknown biome {name}"))? as usize] = true;
        }
        Ok(())
    };
    match v {
        Value::String(s) => add(s)?,
        Value::Array(a) => {
            for e in a {
                add(e.as_str().unwrap_or(""))?;
            }
        }
        _ => return Err("bad biome_is".into()),
    }
    Ok(set)
}

struct Builder<'a> {
    rs: &'a RandomState,
    loader: &'a mut Loader,
    getters: Vec<Getter>,
    keys: Vec<DfRef>,
    prefilled: Vec<bool>,
    prefill: Vec<usize>,
    noises: Vec<(String, Arc<NoiseStack>)>,
    anchors: super::df::Anchors,
}

impl Builder<'_> {
    fn anchor(&self, v: Option<&Value>) -> Result<i32, String> {
        Ok(Coord::parse_anchor(v.ok_or("missing anchor")?).ok_or("bad anchor")?.resolve(&self.anchors))
    }

    fn getter(&mut self, v: &Value, prefill: bool) -> Result<usize, String> {
        let f = self.loader.parse(v)?;
        let i = match self.keys.iter().position(|k| **k == *f) {
            Some(i) => i,
            None => {
                let is2d = f.axes() & 2 == 0;
                self.getters.push(Getter { sampler: self.rs.sampler(&f), is2d, of_vein: false });
                self.keys.push(f);
                self.prefilled.push(false);
                self.keys.len() - 1
            }
        };
        if prefill && !self.prefilled[i] {
            self.prefilled[i] = true;
            self.prefill.push(i);
        }
        Ok(i)
    }

    fn cond(&mut self, v: &Value) -> Result<Cond, String> {
        if let Value::String(name) = v {
            let path = name.strip_prefix("minecraft:").unwrap_or(name);
            let j = crate::data::items::datapack_json(&format!("worldgen/material_condition/{path}")).ok_or_else(|| format!("unknown material condition {name}"))?;
            return self.cond(&j);
        }
        let ty = v.get("type").and_then(|t| t.as_str()).ok_or("condition without type")?;
        let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
        let int = |k: &str| v.get(k).and_then(|x| x.whole()).map(|x| x as i32).ok_or_else(|| format!("{ty}: missing {k}"));
        let boolean = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
        Ok(match ty {
            "biome" => Cond::Biome(biome_set(v.get("biome_is").ok_or("biome: missing biome_is")?)?.into()),
            "noise_threshold" => {
                let key = v.get("noise").and_then(|n| n.as_str()).ok_or("noise_threshold: missing noise")?;
                let key = if key.contains(':') { key.to_string() } else { format!("minecraft:{key}") };
                let slot = match self.noises.iter().position(|(k, _)| *k == key) {
                    Some(i) => i,
                    None => {
                        let n = self.rs.noise(self.loader, &key)?;
                        self.noises.push((key, n));
                        self.noises.len() - 1
                    }
                };
                Cond::Noise {
                    slot,
                    is3d: boolean("is_3d"),
                    min: v.get("min_threshold").and_then(|x| x.as_f64()).ok_or("missing min_threshold")?,
                    max: v.get("max_threshold").and_then(|x| x.as_f64()).ok_or("missing max_threshold")?,
                }
            }
            "vertical_gradient" => Cond::VGrad {
                true_at: self.anchor(v.get("true_at_and_below"))?,
                false_at: self.anchor(v.get("false_at_and_above"))?,
                random: self.rs.factory(&norm(v.get("random_name").and_then(|x| x.as_str()).ok_or("missing random_name")?)),
            },
            "y_above" => Cond::Y { anchor: self.anchor(v.get("anchor"))?, mul: int("surface_depth_multiplier")?, add_stone: boolean("add_stone_depth") },
            "water" => Cond::Water { offset: int("offset")?, mul: int("surface_depth_multiplier")?, add_stone: boolean("add_stone_depth") },
            "temperature" => Cond::Temperature,
            "steep" => Cond::Steep,
            "not" => Cond::Not(Box::new(self.cond(v.get("invert").ok_or("not: missing invert")?)?)),
            "hole" => Cond::Hole,
            "above_preliminary_surface" => Cond::AbovePrelim,
            "stone_depth" => Cond::StoneDepth {
                offset: int("offset")?,
                add_surface: boolean("add_surface_depth"),
                secondary: int("secondary_depth_range")?,
                ceiling: v.get("surface_type").and_then(|x| x.as_str()) == Some("ceiling"),
            },
            t => return Err(format!("unknown material condition type {t}")),
        })
    }

    fn rule(&mut self, v: &Value) -> Result<Rule, String> {
        if let Value::String(name) = v {
            let path = name.strip_prefix("minecraft:").unwrap_or(name);
            let j = crate::data::items::datapack_json(&format!("worldgen/material_rule/{path}")).ok_or_else(|| format!("unknown material rule {name}"))?;
            return self.rule(&j);
        }
        let ty = v.get("type").and_then(|t| t.as_str()).ok_or("rule without type")?;
        let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
        let st = |k: &str| super::feature::predicate::parse_state(v.get(k).ok_or_else(|| format!("{ty}: missing {k}"))?);
        Ok(match ty {
            "block" => Rule::Block(st("result_state")?),
            "bandlands" => Rule::Bandlands,
            "sequence" => {
                let seq = v.get("sequence").and_then(|s| s.as_array()).ok_or("sequence: missing sequence")?;
                let mut rules = Vec::new();
                for r in seq {
                    rules.push(self.rule(r)?);
                }
                if rules.len() == 1 { rules.pop().unwrap() } else { Rule::Sequence(rules) }
            }
            "condition" => {
                let c = self.cond(v.get("if_true").ok_or("condition: missing if_true")?)?;
                let r = self.rule(v.get("then_run").ok_or("condition: missing then_run")?)?;
                Rule::If(c, Box::new(r))
            }
            "ore_vein" => {
                let density = self.getter(v.get("density").ok_or("ore_vein: missing density")?, true)?;
                let richness = self.getter(v.get("richness").ok_or("ore_vein: missing richness")?, true)?;
                self.getters[density].of_vein = true;
                let gap = self.getter(v.get("filler_gap").ok_or("ore_vein: missing filler_gap")?, false)?;
                Rule::OreVein {
                    ore: st("ore_block")?,
                    raw: st("raw_ore_block")?,
                    filler: st("filler_block")?,
                    chance: v.get("raw_ore_chance").and_then(|x| x.as_f64()).unwrap_or(0.02) as f32,
                    density,
                    richness,
                    gap,
                    random: self.rs.factory("minecraft:ore"),
                }
            }
            t => return Err(format!("unknown material rule type {t}")),
        })
    }
}

fn norm(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn generate_bands(r: &mut Random) -> [u16; 192] {
    let terracotta = registry().state("terracotta", |_| None).unwrap();
    let col = |c: &str| registry().state(&format!("{c}_terracotta"), |_| None).unwrap();
    let (orange, yellow, brown, red, white, light_gray) = (col("orange"), col("yellow"), col("brown"), col("red"), col("white"), col("light_gray"));
    let mut b = [terracotta; 192];
    let mut i = 0usize;
    while i < 192 {
        i += r.next_int_bound(5) as usize + 1;
        if i < 192 {
            b[i] = orange;
        }
        i += 1;
    }
    let mut make = |r: &mut Random, base: i32, s: u16| {
        let n = r.next_int_between(6, 15);
        for _ in 0..n {
            let width = base + r.next_int_bound(3);
            let start = r.next_int_bound(192);
            let mut p = 0;
            while start + p < 192 && p < width {
                b[(start + p) as usize] = s;
                p += 1;
            }
        }
    };
    make(r, 1, yellow);
    make(r, 2, brown);
    make(r, 1, red);
    let whites = r.next_int_between(9, 15);
    let mut i = 0;
    let mut start = 0i32;
    while i < whites && start < 192 {
        b[start as usize] = white;
        if start - 1 > 0 && r.next_bool() {
            b[(start - 1) as usize] = light_gray;
        }
        if start + 1 < 192 && r.next_bool() {
            b[(start + 1) as usize] = light_gray;
        }
        i += 1;
        start += r.next_int_bound(16) + 4;
    }
    b
}

impl Rules {
    pub fn new(rs: &RandomState, loader: &mut Loader, rule: &Value, sea_level: i32, anchors: super::df::Anchors) -> Result<Self, String> {
        let mut b = Builder { rs, loader, getters: Vec::new(), keys: Vec::new(), prefilled: Vec::new(), prefill: Vec::new(), noises: Vec::new(), anchors };
        let root = b.rule(rule)?;
        let Builder { getters, keys, prefill, noises, .. } = b;
        let mut bands_random = rs.random.from_hash("minecraft:clay_bands");
        Ok(Rules {
            has_surface: root.asks_surface(),
            root,
            in_biome: registry().biomes.iter().map(|_| OnceLock::new()).collect(),
            rocks: registry().biomes.iter().map(|_| OnceLock::new()).collect(),
            rock_layers: Mutex::default(),
            no_rock: rock::Layers::default(),
            getters,
            getter_keys: keys,
            prefill,
            noises,
            sea_level,
            clay_bands: generate_bands(&mut bands_random),
            clay_offset: rs.noise(loader, "minecraft:clay_bands_offset")?,
            surface: rs.noise(loader, "minecraft:surface")?,
            surface_secondary: rs.noise(loader, "minecraft:surface_secondary")?,
            noise_random: rs.random,
            ext: Extensions::new(rs, loader, sea_level)?,
            anchors,
        })
    }

    pub fn sea_level(&self) -> i32 {
        self.sea_level
    }

    fn in_biome(&self, b: BiomeId) -> Option<&Rule> {
        self.in_biome[b as usize].get_or_init(|| self.root.only_in(b)).as_ref()
    }

    #[inline]
    fn rock(&self, b: BiomeId) -> &rock::Rock {
        let heights = self.anchors.min_y..self.anchors.min_y + self.anchors.height;
        self.rocks[b as usize].get_or_init(|| rock::Rock::new(self.in_biome(b), heights, self.surface_secondary.bound(), &self.rock_layers))
    }

    fn surface_depth(&self, x: i32, z: i32) -> i32 {
        let n = self.surface.get(x as f64, 0.0, z as f64) as f64;
        (n * 2.75 + 3.0 + self.noise_random.at(x, 0, z).next_double() * 0.25) as i32
    }

    fn band(&self, x: i32, y: i32, z: i32) -> u16 {
        self.band_at(y, self.band_offset(x, z))
    }

    /// How much higher the clay bands of a column are than those of others.
    fn band_offset(&self, x: i32, z: i32) -> i32 {
        ((self.clay_offset.get(x as f64, 0.0, z as f64) * 4.0) as f64 + 0.5).floor() as i32
    }

    fn band_at(&self, y: i32, offset: i32) -> u16 {
        self.clay_bands[(y + offset + 192).rem_euclid(192) as usize]
    }

    pub fn getter_count(&self) -> usize {
        self.getter_keys.len()
    }
}

/// Per-chunk evaluation state (`MaterialRuleContext`).
pub struct State<'r> {
    rules: &'r Rules,
    prelim: Arc<Sampler>,
    vol: Volume,
    vol2d: Volume,
    prelim_buf: Option<Vec<f32>>,
    getters: Vec<(Option<Density<'r>>, i64, f32)>,
    /// The other prefilled getters: they are looked at in an ore vein only, and get their values
    /// for the chunk's volume when the first is asked for.
    waiting: Vec<bool>,
    /// Prefilled getters with no value above zero anywhere in the chunk's volume: an ore
    /// vein reading one of these can never start inside the volume.
    never_positive: Vec<bool>,
    /// Ore vein rules give nothing at all (far terrain, see `State::without_veins`).
    veins_off: bool,
    /// The current column is one of the prefilled volume's columns (set by `update_xz`).
    xz_in_volume: bool,
    noise2d: Vec<(i64, f64)>,
    noise3d: Vec<(i64, f64)>,
    /// What stays the same down a column of each of those noises.
    noise3d_columns: Vec<ColumnNoise>,
    /// Of the stretch that `over` is about: what its blocks are asked one by one, what comes of the
    /// answers, a noise's values and what the blocks become.
    asked: Vec<Asked<'r>>,
    cases: Vec<Case>,
    /// (Each noise's own; empty until a block of the stretch asks for it.)
    noise_runs: Vec<Vec<f32>>,
    holds: Vec<bool>,
    each: Vec<Option<u16>>,
    update_xz: i64,
    update_y: i64,
    pub block_x: i32,
    pub block_z: i32,
    grad_x: i32,
    grad_z: i32,
    surface_depth: i32,
    secondary: (i64, f64),
    min_surface: (i64, i32),
    /// See `open_everywhere`.
    open: bool,
    /// See `dug_to`.
    dug: i32,
    biome: Option<BiomeId>,
    /// Which biomes the chunk has (`see_biomes`).
    biomes: Vec<BiomeId>,
    /// What is below the surface, if it is the same in all of these.
    below: Option<&'r rock::Layers>,
    /// What `lay` has put down in the chunk.
    laid: [rock::Laid<'r>; 2],
    /// Of each density of an ore vein: a column (as `update_xz`) and `vein_ends` there.
    vein_ends: Vec<(i64, usize, (i32, i32))>,
    /// The last answer of `biome_run`: the column (as `update_xz`), its lowest and highest
    /// block and their biome.
    run: (i64, i32, i32, BiomeId),
    pub block_y: i32,
    water_height: i32,
    stone_below: i32,
    stone_above: i32,
}

impl<'r> State<'r> {
    /// Compiling the rules for a chunk: prefill the ore vein densities over `vol` (the noise
    /// chunk's volume up to its highest block) through the chunk's caching context.
    pub fn new(rules: &'r Rules, rs: &RandomState, ctx: &mut Ctx, vol: Volume) -> Self {
        Self::build(rules, rs, ctx, vol, true)
    }

    /// The chunk is done: gives its buffers back.
    pub fn release(self, ctx: &mut Ctx) {
        self.getters.into_iter().filter_map(|g| g.0).for_each(|d| d.release(ctx));
        ctx.release_grids(0);
    }

    fn build(rules: &'r Rules, rs: &RandomState, ctx: &mut Ctx, vol: Volume, prefill: bool) -> Self {
        let vol2d = Volume::stepped(vol.size_x, 1, vol.size_z, vol.min_x, 0, vol.min_z, vol.step_x, 1, vol.step_z);
        let start = -9223372036854775807i64;
        let mut getters: Vec<(Option<Density>, i64, f32)> = rules.getters.iter().map(|_| (None, start, 0.0)).collect();
        let mut never_positive = vec![false; rules.getters.len()];
        let mut waiting = vec![false; rules.getters.len()];
        for &g in rules.prefill.iter().filter(|_| prefill) {
            let gv = &rules.getters[g];
            if gv.of_vein {
                getters[g].0 = Density::above_zero(&gv.sampler, ctx, if gv.is2d { &vol2d } else { &vol });
                never_positive[g] = getters[g].0.is_none();
            } else {
                waiting[g] = true;
            }
        }
        let prelim = rs.router[super::router::SURFACE_LEVEL].clone();
        State {
            rules,
            prelim,
            vol,
            vol2d,
            prelim_buf: None,
            getters,
            waiting,
            never_positive,
            veins_off: false,
            xz_in_volume: false,
            noise2d: vec![(start - 1, 0.0); rules.noises.len()],
            noise3d: vec![(start - 1, 0.0); rules.noises.len()],
            noise3d_columns: vec![ColumnNoise::default(); rules.noises.len()],
            asked: Vec::new(),
            cases: Vec::new(),
            noise_runs: vec![Vec::new(); rules.noises.len()],
            holds: Vec::new(),
            each: Vec::new(),
            update_xz: start,
            update_y: start,
            block_x: 0,
            block_z: 0,
            grad_x: 0,
            grad_z: 0,
            surface_depth: 0,
            secondary: (start - 1, 0.0),
            min_surface: (start - 1, 0),
            open: false,
            dug: i32::MAX,
            biome: None,
            biomes: Vec::new(),
            below: None,
            laid: [(&rules.no_rock, 0..0), (&rules.no_rock, 0..0)],
            vein_ends: Vec::new(),
            run: (start - 1, 0, 0, 0),
            block_y: 0,
            water_height: 0,
            stone_below: 0,
            stone_above: 0,
        }
    }

    /// A state for far terrain: the material rules without ore veins (their densities are
    /// not prefilled), over the chunk-wide columns of `vol`.
    pub fn without_veins(rules: &'r Rules, rs: &RandomState, vol: Volume) -> Self {
        let mut ctx = Ctx::uncached();
        let mut st = Self::build(rules, rs, &mut ctx, vol, false);
        st.veins_off = true;
        st
    }

    pub fn update_xz(&mut self, x: i32, z: i32, grad_x: i32, grad_z: i32) {
        self.update_xz += 1;
        self.update_y += 1;
        self.block_x = x;
        self.block_z = z;
        self.grad_x = grad_x;
        self.grad_z = grad_z;
        self.surface_depth = self.rules.surface_depth(x, z);
        let v = &self.vol;
        self.xz_in_volume = v.step_x == 1
            && v.step_y == 1
            && v.step_z == 1
            && (x - v.min_x) as u32 <= (v.size_x - 1) as u32
            && (z - v.min_z) as u32 <= (v.size_z - 1) as u32;
    }

    pub fn update_y(&mut self, stone_above: i32, stone_below: i32, water_height: i32, y: i32) {
        self.update_y += 1;
        self.biome = None;
        self.block_y = y;
        self.water_height = water_height;
        self.stone_below = stone_below;
        self.stone_above = stone_above;
    }

    fn secondary(&mut self) -> f64 {
        if self.secondary.0 != self.update_xz {
            self.secondary = (self.update_xz, self.rules.surface_secondary.get(self.block_x as f64, 0.0, self.block_z as f64) as f64);
        }
        self.secondary.1
    }

    /// Wherever stone is open above there is a surface, however deep: the noise knows nothing
    /// of this land.
    pub fn open_everywhere(&mut self) {
        self.open = true;
    }

    /// The surface of this column was dug down to a height for a structure, below which it is still
    /// surface (`i32::MAX`: it was not). Goes before `update_xz`.
    pub fn dug_to(&mut self, y: i32) {
        self.dug = y;
    }

    #[inline]
    pub fn min_surface_level(&mut self, ctx: &mut Ctx) -> i32 {
        if self.min_surface.0 != self.update_xz {
            let level = if self.open { i32::MIN } else { self.surface_from(ctx) };
            self.min_surface = (self.update_xz, level);
        }
        self.min_surface.1
    }

    fn surface_from(&mut self, ctx: &mut Ctx) -> i32 {
        let level = match self.vol2d.index_of_block(self.block_x, 0, self.block_z) {
            Some(i) => self.levels(ctx)[i],
            None => self.prelim.sample_value(ctx, self.block_x, 0, self.block_z),
        };
        ((level as f64).floor() as i32 + self.surface_depth - 8).min(self.dug)
    }

    /// The surface that the noise knows of, in each column of the chunk.
    fn levels(&mut self, ctx: &mut Ctx) -> &[f32] {
        self.prelim_buf.get_or_insert_with(|| {
            let mut b = vec![0f32; self.vol2d.size()];
            self.prelim.sample_volume(ctx, &mut b, &self.vol2d);
            b
        })
    }

    fn get_density(&mut self, ctx: &mut Ctx, g: usize) -> f32 {
        let Getter { sampler, is2d, .. } = &self.rules.getters[g];
        let y = if *is2d { 0 } else { self.block_y };
        if self.waiting[g] {
            self.waiting[g] = false;
            self.getters[g].0 = Some(Density::nothing_yet(sampler, ctx, if *is2d { &self.vol2d } else { &self.vol }));
        }
        if let Some(d) = &mut self.getters[g].0
            && let Some(i) = d.index_of_block(self.block_x, y, self.block_z)
        {
            return d.ask(ctx, i);
        }
        let upd = if *is2d { self.update_xz } else { self.update_y };
        if upd != self.getters[g].1 {
            self.getters[g].1 = upd;
            self.getters[g].2 = sampler.sample_value(ctx, self.block_x, self.block_y, self.block_z);
        }
        self.getters[g].2
    }

    fn test(&mut self, ctx: &mut Ctx, c: &Cond, biomes: &dyn Fn(i32, i32, i32) -> BiomeId) -> bool {
        match c {
            Cond::Biome(set) => set[self.biome(biomes) as usize],
            Cond::Noise { slot, is3d, min, max } => {
                let v = if *is3d {
                    let s = &mut self.noise3d[*slot];
                    if s.0 != self.update_y {
                        *s = (self.update_y, self.noise3d_columns[*slot].get(&self.rules.noises[*slot].1, self.block_x, self.block_y, self.block_z) as f64);
                    }
                    s.1
                } else {
                    let s = &mut self.noise2d[*slot];
                    if s.0 != self.update_xz {
                        *s = (self.update_xz, self.rules.noises[*slot].1.get(self.block_x as f64, 0.0, self.block_z as f64) as f64);
                    }
                    s.1
                };
                v >= *min && v <= *max
            }
            Cond::VGrad { .. } => c.of_block(self.block_x, self.block_y, self.block_z, 0, self.rules.sea_level),
            Cond::Y { anchor, mul, add_stone } => self.block_y + if *add_stone { self.stone_above } else { 0 } >= anchor + self.surface_depth * mul,
            Cond::Water { offset, mul, add_stone } => {
                self.water_height == i32::MIN || self.block_y + if *add_stone { self.stone_above } else { 0 } >= self.water_height + offset + self.surface_depth * mul
            }
            Cond::Temperature => {
                let b = self.biome(biomes);
                c.of_block(self.block_x, self.block_y, self.block_z, b, self.rules.sea_level)
            }
            Cond::Steep => self.grad_x <= -4 || self.grad_z >= 4,
            Cond::Not(c) => !self.test(ctx, c, biomes),
            Cond::Hole => self.surface_depth <= 0,
            Cond::AbovePrelim => self.block_y >= self.min_surface_level(ctx),
            Cond::StoneDepth { ceiling, .. } => {
                let depth = if *ceiling { self.stone_below } else { self.stone_above };
                depth <= self.stone_depth(c)
            }
        }
    }

    /// The most stone above (or below) a block that a `StoneDepth` condition lets through.
    fn stone_depth(&mut self, c: &Cond) -> i32 {
        let Cond::StoneDepth { offset, add_surface, secondary, .. } = c else { return 0 };
        let sd = if *add_surface { self.surface_depth } else { 0 };
        let sec = if *secondary == 0 {
            0
        } else {
            let s = self.secondary();
            let t = (s - -1.0) / (1.0 - -1.0);
            (0.0 + t * (*secondary as f64 - 0.0)) as i32
        };
        1 + offset + sd + sec
    }

    fn biome(&mut self, biomes: &dyn Fn(i32, i32, i32) -> BiomeId) -> BiomeId {
        match self.biome {
            Some(b) => b,
            None => {
                let b = biomes(self.block_x, self.block_y, self.block_z);
                self.biome = Some(b);
                b
            }
        }
    }

    /// `RuleEvaluator.tryApply` of the root rule; `None` keeps the stone from the noise.
    pub fn apply(&mut self, ctx: &mut Ctx, biomes: &dyn Fn(i32, i32, i32) -> BiomeId) -> Option<u16> {
        #[cfg(test)]
        if ONE_BY_ONE.get() {
            return self.eval(ctx, &self.rules.root, biomes);
        }
        let b = match self.biomes[..] {
            [only] => *self.biome.insert(only),
            _ => self.biome(biomes),
        };
        let rule = self.rule_at(ctx, b, self.block_y, self.stone_below, self.water_height).0?;
        self.eval(ctx, rule, biomes)
    }

    /// The biomes the chunk's blocks are in: with only one, `biome_run` need not look.
    pub fn see_biomes(&mut self, all: &super::zoom::Biomes) {
        let seen = &mut self.biomes;
        seen.clear();
        for section in 0..all.sections() {
            all.each_of(section, |b| {
                if !seen.contains(&b) {
                    seen.push(b);
                }
            });
        }
        let mut below = seen.iter().map(|&b| &self.rules.rock(b).below);
        let first = below.next();
        self.below = first.filter(|first| below.all(|b| Arc::ptr_eq(b, first))).map(|b| &**b);
    }

    /// The biome of this column's block at `y`, and how far down, to `low` at most, the blocks
    /// below have the same one.
    /// (`all`: those of the chunk's blocks, from `min_y` up; beyond them it is as at their end.)
    #[inline]
    pub fn biome_run(&mut self, y: i32, low: i32, all: &super::zoom::Biomes, min_y: i32) -> (BiomeId, i32) {
        if let [only] = self.biomes[..] {
            return (only, low);
        }
        self.run_of_many(y, low, all, min_y)
    }

    /// `biome_run` in a chunk of several biomes.
    fn run_of_many(&mut self, y: i32, low: i32, all: &super::zoom::Biomes, min_y: i32) -> (BiomeId, i32) {
        let (column, from, to, biome) = self.run;
        // (What is known of a run holds for each part of it.)
        let known = column == self.update_xz && (from..=to).contains(&y);
        let place = |y: i32| ((y.clamp(min_y, min_y + all.len() as i32 / 256 - 1) - min_y) << 8 | (self.block_z & 15) << 4 | self.block_x & 15) as usize;
        let (biome, mut end) = if known { (biome, from) } else { (all[place(y)], y) };
        if end > low {
            let at = place(end);
            let below = at as i32 >> 8;
            let same = all.same_below(at, (end - low).min(below) as usize) as i32;
            end = if same == below { low } else { end - same };
        }
        self.run = (self.update_xz, end, y, biome);
        (biome, end.max(low))
    }

    /// What `apply` gives for the blocks of a stretch, from its highest one down to where the answer
    /// changes for all below: `low` moves up to there. Most of the ground is one block over and
    /// over, and where a noise mixes two, the noise is all that is left to ask of each block.
    pub fn over(&mut self, ctx: &mut Ctx, s: &mut Stretch) -> Result<Found<'_>, Varies> {
        #[cfg(test)]
        if ONE_BY_ONE.get() {
            return Err(Varies);
        }
        self.asked.clear();
        self.cases.clear();
        let (rule, low) = self.rule_at(ctx, s.biome, s.high, s.stone_below, s.water_height);
        s.low = s.low.max(low);
        if let Some(rule) = rule {
            self.collect(ctx, rule, s, 0..0)?;
        }
        match self.cases[..] {
            [] => Ok(Found::One(None)),
            [Case { from, to, block: Some(b) }] if from == to => Ok(Found::One(Some(b))),
            _ => {
                self.ask_each(s);
                Ok(Found::Each(&self.each))
            }
        }
    }

    /// Adds what a rule gives for the blocks of a stretch to `cases`, for those blocks for which
    /// the conditions `given` hold (a range of `asked`). Whether it gives something for all these.
    fn collect(&mut self, ctx: &mut Ctx, r: &'r Rule, s: &mut Stretch, given: std::ops::Range<usize>) -> Result<bool, Varies> {
        match r {
            Rule::Block(_) | Rule::Bandlands => {
                let block = if let Rule::Block(b) = r { Some(*b) } else { None };
                self.cases.push(Case { from: given.start, to: given.end, block });
                Ok(true)
            }
            Rule::Sequence(rs) => {
                for child in rs {
                    if self.collect(ctx, child, s, given.clone())? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Rule::If(c, inner) => {
                let (mut c, mut want) = (c, true);
                while let Cond::Not(of) = c {
                    (c, want) = (of, !want);
                }
                match self.test_over(ctx, c, s) {
                    Some(yes) if yes == want => self.collect(ctx, inner, s, given),
                    Some(_) => Ok(false),
                    None => {
                        let from = self.asked.len();
                        self.asked.extend_from_within(given);
                        self.asked.push(Asked { cond: c, want });
                        let all = from..self.asked.len();
                        self.collect(ctx, inner, s, all)?;
                        Ok(false)
                    }
                }
            }
            Rule::OreVein { density, .. } => {
                if self.veins_off {
                    return Ok(false);
                }
                s.low = s.high - self.no_vein(*density, s.low, s.high).ok_or(Varies)? + 1;
                Ok(false)
            }
        }
    }

    /// How many of a column's blocks from `low` to `high` have no ore vein, counted from the highest down:
    /// its density is not above zero there. None if the highest has one, or if nothing is known of it.
    fn no_vein(&self, density: usize, low: i32, high: i32) -> Option<i32> {
        if self.never_positive[density] && self.xz_in_volume && low >= self.vol.min_y && high <= self.vol.max_y() {
            return Some(high - low + 1);
        }
        let (Some(d), false) = (&self.getters[density].0, self.rules.getters[density].is2d) else { return None };
        let at = |y: i32| d.index_of_block(self.block_x, y, self.block_z);
        let (Some(a), Some(b), 1) = (at(low), at(high), self.vol.step_y) else { return None };
        let none = d.run(a, b).iter().rev().take_while(|&&d| d <= 0.0).count() as i32;
        (none > 0).then_some(none)
    }

    /// `test` for the blocks of a stretch, which ends where the answer does. None if each block has
    /// its own.
    fn test_over(&mut self, ctx: &mut Ctx, c: &Cond, s: &mut Stretch) -> Option<bool> {
        match c {
            Cond::Biome(set) => Some(set[s.biome as usize]),
            Cond::Noise { is3d: true, .. } | Cond::Temperature => None,
            Cond::VGrad { true_at, false_at, .. } => {
                if s.high <= *true_at {
                    Some(true)
                } else {
                    s.reaches(true_at.saturating_add(1));
                    if s.reaches(*false_at) { Some(false) } else { None }
                }
            }
            Cond::Y { anchor, mul, add_stone } => {
                let at = anchor + self.surface_depth * mul;
                // (`block_y + stone_above` is the same all the way down.)
                Some(if *add_stone { s.high + s.stone_above >= at } else { s.reaches(at) })
            }
            Cond::Water { offset, mul, add_stone } => {
                if s.water_height == i32::MIN {
                    return Some(true);
                }
                let at = s.water_height + offset + self.surface_depth * mul;
                Some(if *add_stone { s.high + s.stone_above >= at } else { s.reaches(at) })
            }
            Cond::Not(c) => self.test_over(ctx, c, s).map(|b| !b),
            Cond::AbovePrelim => {
                let at = self.min_surface_level(ctx);
                Some(s.reaches(at))
            }
            Cond::StoneDepth { ceiling, .. } => {
                let most = self.stone_depth(c);
                Some(if *ceiling {
                    // Less and less stone below.
                    s.stone_below <= most || !s.reaches(s.high - (s.stone_below - most) + 1)
                } else {
                    s.stone_above <= most && s.reaches(s.high - (most - s.stone_above))
                })
            }
            // The same in the whole column.
            Cond::Noise { is3d: false, .. } | Cond::Steep | Cond::Hole => Some(self.test(ctx, c, &|_, _, _| 0)),
        }
    }

    /// Asks the blocks of a stretch what is left in `asked` and goes by the `cases`: into `each`.
    fn ask_each(&mut self, s: &Stretch) {
        let (x, z) = (self.block_x, self.block_z);
        let many = (s.high - s.low + 1) as usize;
        self.each.clear();
        self.each.resize(many, None);
        self.noise_runs.iter_mut().for_each(Vec::clear);
        // The last case first: those before it go over what it gave.
        for case in self.cases.iter().rev() {
            self.holds.clear();
            self.holds.resize(many, true);
            for a in &self.asked[case.from..case.to] {
                if !self.holds.contains(&true) {
                    break;
                }
                match a.cond {
                    Cond::Noise { slot, min, max, .. } => {
                        // Cases often ask the same noise: for other values, or for one inside another.
                        let run = &mut self.noise_runs[*slot];
                        if run.is_empty() {
                            run.resize(many, 0.0);
                            self.noise3d_columns[*slot].run(&self.rules.noises[*slot].1, x, s.low, z, run);
                        }
                        for (h, v) in self.holds.iter_mut().zip(&*run) {
                            let v = *v as f64;
                            *h &= (v >= *min && v <= *max) == a.want;
                        }
                    }
                    c => {
                        for (h, y) in self.holds.iter_mut().zip(s.low..) {
                            *h = *h && c.of_block(x, y, z, s.biome, self.rules.sea_level) == a.want;
                        }
                    }
                }
            }
            let offset = if case.block.is_none() { self.rules.band_offset(x, z) } else { 0 };
            for ((to, h), y) in self.each.iter_mut().zip(&self.holds).zip(s.low..) {
                if *h {
                    *to = case.block.or_else(|| Some(self.rules.band_at(y, offset)));
                }
            }
        }
    }

    fn eval(&mut self, ctx: &mut Ctx, mut r: &Rule, biomes: &dyn Fn(i32, i32, i32) -> BiomeId) -> Option<u16> {
        loop {
            match r {
                Rule::Block(b) => return Some(*b),
                Rule::Bandlands => return Some(self.rules.band(self.block_x, self.block_y, self.block_z)),
                Rule::Sequence(rs) => {
                    for child in rs {
                        // Children that give nothing (a false condition, a dead ore vein)
                        // are by far the common case: reject them here without a call.
                        let mut c = child;
                        let found = loop {
                            match c {
                                Rule::If(cond, inner) => {
                                    if !self.test(ctx, cond, biomes) {
                                        break None;
                                    }
                                    c = inner;
                                }
                                Rule::OreVein { density, .. } if self.veins_off || (self.never_positive[*density] && self.in_volume()) => break None,
                                _ => break self.eval(ctx, c, biomes),
                            }
                        };
                        if found.is_some() {
                            return found;
                        }
                    }
                    return None;
                }
                Rule::If(c, inner) => {
                    if !self.test(ctx, c, biomes) {
                        return None;
                    }
                    r = inner;
                }
                Rule::OreVein { density, .. } => {
                    // No vein density above zero anywhere in the prefilled volume: `d <= 0.0`
                    // below holds for every block in it, so the rule gives nothing.
                    if self.veins_off || (self.never_positive[*density] && self.in_volume()) {
                        return None;
                    }
                    return self.ore_vein(ctx, r);
                }
            }
        }
    }

    /// The current block is inside the volume the getters were prefilled over.
    #[inline]
    fn in_volume(&self) -> bool {
        self.xz_in_volume && (self.block_y - self.vol.min_y) as u32 <= (self.vol.size_y - 1) as u32
    }

    #[inline(never)]
    fn ore_vein(&mut self, ctx: &mut Ctx, r: &Rule) -> Option<u16> {
        let Rule::OreVein { ore, raw, filler, chance, density, richness, gap, random } = r else { return None };
        let d = self.get_density(ctx, *density);
        if d <= 0.0 {
            return None;
        }
        let mut rnd = random.at(self.block_x, self.block_y, self.block_z);
        if rnd.next_float() > d {
            return None;
        }
        let rich = self.get_density(ctx, *richness);
        if rnd.next_float() < rich && self.get_density(ctx, *gap) < 0.0 {
            Some(if rnd.next_float() < *chance { *raw } else { *ore })
        } else {
            Some(*filler)
        }
    }
}

/// `SurfaceExtensions`: eroded badlands pillars and frozen ocean icebergs.
pub struct Extensions {
    sea_level: i32,
    random: Positional,
    pillar: Arc<NoiseStack>,
    pillar_roof: Arc<NoiseStack>,
    badlands_surface: Arc<NoiseStack>,
    iceberg_pillar: Arc<NoiseStack>,
    iceberg_roof: Arc<NoiseStack>,
    iceberg_surface: Arc<NoiseStack>,
}

impl Extensions {
    fn new(rs: &RandomState, loader: &mut Loader, sea_level: i32) -> Result<Self, String> {
        Ok(Extensions {
            sea_level,
            random: rs.random,
            pillar: rs.noise(loader, "minecraft:badlands_pillar")?,
            pillar_roof: rs.noise(loader, "minecraft:badlands_pillar_roof")?,
            badlands_surface: rs.noise(loader, "minecraft:badlands_surface")?,
            iceberg_pillar: rs.noise(loader, "minecraft:iceberg_pillar")?,
            iceberg_roof: rs.noise(loader, "minecraft:iceberg_pillar_roof")?,
            iceberg_surface: rs.noise(loader, "minecraft:iceberg_surface")?,
        })
    }

    /// `extendErodedBadlands` on a noise column (`blocks[y - min_y]`, SOLID/AIR/fluid).
    pub fn eroded_badlands(&self, col: &mut [u16], top_index: &mut i32, min_y: i32, x: i32, z: i32) {
        use super::aquifer::{AIR, SOLID};
        let buffer = (self.badlands_surface.get(x as f64, 0.0, z as f64) as f64 * 8.25)
            .abs()
            .min((self.pillar.get(x as f64 * 0.2, 0.0, z as f64 * 0.2) * 15.0) as f64);
        if buffer <= 0.0 {
            return;
        }
        let floor = (self.pillar_roof.get(x as f64 * 0.75, 0.0, z as f64 * 0.75) as f64 * 1.5).abs();
        let top = 64.0 + (buffer * buffer * 2.5).min((floor * 50.0).ceil() + 24.0);
        let max_y = min_y + col.len() as i32 - 1;
        let start = (top.floor() as i32).min(max_y);
        let get = |col: &[u16], y: i32| -> u16 {
            let i = y - min_y;
            if i >= 0 && (i as usize) < col.len() { col[i as usize] } else { AIR }
        };
        if min_y + *top_index + 1 <= start {
            let mut y = start;
            while y >= min_y {
                let b = get(col, y);
                if b == SOLID {
                    break;
                }
                if b == ids::WATER {
                    return;
                }
                y -= 1;
            }
            let mut y = start;
            while y >= min_y && get(col, y) == AIR {
                col[(y - min_y) as usize] = SOLID;
                *top_index = (*top_index).max(y - min_y);
                y -= 1;
            }
        }
    }

    /// `extendFrozenOcean` on the chunk's blocks. `get`/`set` read and write the column.
    pub fn frozen_ocean(&self, min_surface: i32, b: BiomeId, x: i32, z: i32, height: i32, get: &mut dyn FnMut(i32) -> u16, set: &mut dyn FnMut(i32, u16)) {
        let iceberg = (self.iceberg_surface.get(x as f64, 0.0, z as f64) as f64 * 8.25)
            .abs()
            .min((self.iceberg_pillar.get(x as f64 * 1.28, 0.0, z as f64 * 1.28) * 15.0) as f64);
        if iceberg <= 1.8 {
            return;
        }
        let roof = (self.iceberg_roof.get(x as f64 * 1.17, 0.0, z as f64 * 1.17) as f64 * 1.5).abs();
        let mut top = (iceberg * iceberg * 1.2).min((roof * 40.0).ceil() + 14.0);
        if biome::temperature(b, x, self.sea_level, z, self.sea_level) > 0.1 {
            top -= 2.0;
        }
        if top <= 2.0 {
            return;
        }
        let bottom = self.sea_level as f64 - top - 7.0;
        top += self.sea_level as f64;
        let ext_top = top;
        let mut r = self.random.at(x, 0, z);
        let max_snow_depth = 2 + r.next_int_bound(4);
        let min_snow_height = self.sea_level + 18 + r.next_int_bound(10);
        let mut snow_depth = 0;
        let snow_block = registry().state("snow_block", |_| None).unwrap();
        let packed_ice = registry().state("packed_ice", |_| None).unwrap();
        let mut y = height.max(ext_top as i32 + 1);
        while y >= min_surface {
            let block = get(y);
            let air = registry().info(block).has(crate::data::blocks::flag::AIR);
            if (air && y < ext_top as i32 && r.next_double() > 0.01) || (block == ids::WATER && y > bottom as i32 && y < self.sea_level && r.next_double() > 0.15) {
                if snow_depth <= max_snow_depth && y > min_snow_height {
                    set(y, snow_block);
                    snow_depth += 1;
                } else {
                    set(y, packed_ice);
                }
            }
            y -= 1;
        }
    }
}

fn _anchors(r: &Rules) -> super::df::Anchors {
    r.anchors
}

#[cfg(test)]
thread_local! {
    static ONE_BY_ONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this thread asks all the rules for each block by itself, as vanilla does.
#[cfg(test)]
pub(super) fn one_by_one(yes: bool) {
    ONE_BY_ONE.set(yes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::biome::Source;
    use crate::world::worldgen::cells::has_cells;
    use crate::world::worldgen::terrain::Generator;

    /// The ore veins' densities found cell by cell are those of all blocks wherever a vein is, and
    /// 0 or less where none is; what else a vein asks for is the same number.
    #[test]
    fn veins_by_cell_are_the_same() {
        let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
        assert!(g.rules.prefill.iter().all(|&slot| has_cells(&g.rules.getters[slot].sampler)));
        let (mut blocks, mut chunks, mut without) = (0, 0, 0);
        for at in 0..24 {
            let vol = Volume::blocks(16, 133, 16, (at * 37 - 400) << 4, -64, (at * at * 11 - 900) << 4);
            let mut ctx = Ctx::cached();
            let mut st = State::new(&g.rules, &g.rs, &mut ctx, vol);
            for &slot in &g.rules.prefill {
                let mut full = vec![0f32; vol.size()];
                g.rules.getters[slot].sampler.sample_volume(&mut Ctx::cached(), &mut full, &vol);
                let of_vein = g.rules.getters[slot].of_vein;
                chunks += of_vein as i32;
                without += st.never_positive[slot] as i32;
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..133 {
                            let v = full[vol.index(x, y, z)];
                            (st.block_x, st.block_y, st.block_z) = (vol.block_x(x), vol.block_y(y), vol.block_z(z));
                            st.update_xz += 1;
                            st.update_y += 1;
                            if of_vein && v <= 0.0 {
                                assert!(st.never_positive[slot] || st.get_density(&mut ctx, slot) <= 0.0);
                            } else {
                                assert!(!st.never_positive[slot]);
                                assert_eq!(st.get_density(&mut ctx, slot).to_bits(), v.to_bits(), "chunk {at}, block {x} {y} {z}");
                                blocks += of_vein as i32;
                            }
                        }
                    }
                }
            }
            st.release(&mut ctx);
            assert!(ctx.grids.is_empty());
        }
        eprintln!("{blocks} blocks of veins; {without} of {chunks} chunks have none");
        assert!(blocks > 0 && without > 0);
    }
}
