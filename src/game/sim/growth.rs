//! Growth that places worldgen features in the live world, as vanilla 26.4.1 calls
//! `Feature.place` on the ServerLevel: saplings growing trees (`TreeGrower`), huge mushrooms
//! and fungi, and the bone meal of grass blocks, nylium, moss and pale moss. Also the plants
//! around them that work on single blocks: mushroom spreading, mangrove propagules, azalea,
//! netherrack, rooted dirt, mangrove leaves, tall flowers and hanging moss.
//!
//! A feature runs on a worldgen `Region` copied from the 3x3 live chunks around the spot (every
//! feature grown here stays well inside it). The blocks it changed are then written into the
//! world with neighbour updates and client sync but no shape updates (flags 19, what
//! `TreeFeature` uses), block entity data and scheduled ticks included, and the unchanged
//! blocks touching them get shape updates both ways (`StructureTemplate.updateShapeAtEdge`).

use super::update::*;
use super::*;
use crate::data::blocks::{Sapling, Tree, flag, registry};
use crate::world::worldgen::feature::level::{self as wl, Region};
use crate::world::worldgen::feature::{self as wf, Features};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::layers::Layers;
use crate::world::worldgen::terrain::Proto;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::OnceLock;

/// Vanilla `TreeGrower`: weighted lists of configured feature names.
struct Grower {
    trees: &'static [(&'static str, i32)],
    mega: &'static [(&'static str, i32)],
    flowers: &'static [(&'static str, i32)],
    /// `shortestTreeType`: its trunk's base height is the room bone meal asks for.
    shortest: Option<&'static str>,
}

const OAK: Grower = Grower {
    trees: &[("oak", 9), ("fancy_oak", 1)],
    mega: &[],
    flowers: &[("oak_bees_005", 9), ("fancy_oak_bees_005", 1)],
    shortest: Some("oak"),
};
const SPRUCE: Grower = Grower { trees: &[("spruce", 1)], mega: &[("mega_spruce", 1), ("mega_pine", 1)], flowers: &[], shortest: Some("spruce") };
const MANGROVE: Grower = Grower { trees: &[("mangrove", 15), ("tall_mangrove", 85)], mega: &[], flowers: &[], shortest: Some("mangrove") };
const AZALEA: Grower = Grower { trees: &[("azalea_tree", 1)], mega: &[], flowers: &[], shortest: Some("azalea_tree") };
const BIRCH: Grower = Grower { trees: &[("birch", 1)], mega: &[], flowers: &[("birch_bees_005", 1)], shortest: Some("birch") };
const JUNGLE: Grower = Grower { trees: &[("jungle_tree_no_vine", 1)], mega: &[("mega_jungle_tree", 1)], flowers: &[], shortest: Some("jungle_tree_no_vine") };
const ACACIA: Grower = Grower { trees: &[("acacia", 1)], mega: &[], flowers: &[], shortest: Some("acacia") };
const CHERRY: Grower = Grower { trees: &[("cherry", 1)], mega: &[], flowers: &[("cherry_bees_005", 1)], shortest: Some("cherry") };
const DARK_OAK: Grower = Grower { trees: &[], mega: &[("dark_oak", 1)], flowers: &[], shortest: None };
const PALE_OAK: Grower = Grower { trees: &[], mega: &[("pale_oak_bonemeal", 1)], flowers: &[], shortest: None };
const POPLAR: Grower = Grower {
    trees: &[("red_poplar", 1), ("orange_poplar", 1), ("yellow_poplar", 1)],
    mega: &[],
    flowers: &[],
    shortest: Some("red_poplar"),
};

/// The tree grower of a sapling block (by name).
fn grower_of(state: u16) -> Option<&'static Grower> {
    Some(match registry().block_of(state).name {
        "oak_sapling" => &OAK,
        "spruce_sapling" => &SPRUCE,
        "birch_sapling" => &BIRCH,
        "jungle_sapling" => &JUNGLE,
        "acacia_sapling" => &ACACIA,
        "cherry_sapling" => &CHERRY,
        "dark_oak_sapling" => &DARK_OAK,
        "pale_oak_sapling" => &PALE_OAK,
        "mangrove_propagule" => &MANGROVE,
        "poplar_sapling" => &POPLAR,
        "azalea" | "flowering_azalea" => &AZALEA,
        _ => return None,
    })
}

fn pick(list: &'static [(&'static str, i32)], r: &mut Random) -> Option<&'static str> {
    wf::pick_weighted(list, r).copied()
}

/// `TreeGrower.getMinimumHeight`: the base height of the shortest tree's trunk placer.
fn minimum_height(g: &Grower) -> i32 {
    let Some(name) = g.shortest else { return 0 };
    crate::data::items::datapack_json(&format!("worldgen/feature/{name}"))
        .and_then(|j| j.get("trunk_placer")?.get("base_height")?.as_i64())
        .unwrap_or(0) as i32
}

/// `AbstractHugeMushroomFeature.foliageRadius` of a configured feature.
fn foliage_radius(name: &str) -> i32 {
    crate::data::items::datapack_json(&format!("worldgen/feature/{name}")).and_then(|j| j.get("foliage_radius")?.as_i64()).unwrap_or(2) as i32
}

#[inline]
fn gp(p: P) -> wl::P {
    wl::P { x: p[0], y: p[1], z: p[2] }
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

/// Runs a configured feature by name.
fn place_configured(name: &str, l: &mut Region, r: &mut Random, p: wl::P) -> bool {
    match wf::configured_ref(name) {
        Ok(f) => f.place(Features::get(), l, r, p),
        Err(e) => {
            log::warn!("{e}");
            false
        }
    }
}

/// A template as a tree: turned any way, with the middle of its lowest layer where the sapling
/// is (or the four of them, `wide` 2). False when something is in its way, or it is no tree for
/// a sapling. Its air takes nothing away.
fn put_tree(id: &str, l: &mut Region, r: &mut Random, p: wl::P, wide: i32) -> bool {
    use crate::world::worldgen::structure::piece::{Mirror, Rotation, rotate_state};
    use crate::world::worldgen::structure::template;
    let Some(t) = template::find(id) else {
        log::warn!("a sapling cannot turn into the template {id}: there is none");
        return false;
    };
    let turn = [Rotation::None, Rotation::Cw90, Rotation::Cw180, Rotation::Ccw90][r.next_int_bound(4) as usize];
    // (A sapling's region is its chunk and those around it.)
    if t.size.x.max(t.size.z) > TREE_WIDE {
        log::warn!("a sapling cannot turn into the template {id}: it is {} x {} blocks wide, and {TREE_WIDE} are the most", t.size.x, t.size.z);
        return false;
    }
    let far = template::transform(wl::P::new(t.size.x - 1, 0, t.size.z - 1), Mirror::None, turn, wl::P::new(0, 0, 0));
    let start = |to: i32, at: i32| at - to.min(0) - (to.abs() + 1 - wide).div_euclid(2);
    let (x, z) = (start(far.x, p.x), start(far.z, p.z));
    let nothing = wl::block_index("structure_void");
    let Some(blocks) = t.palettes.first() else { return false };
    let blocks: Vec<(wl::P, u16)> = blocks
        .iter()
        .filter(|b| !is_air(b.state) && registry().block_index(b.state) != nothing)
        .map(|b| {
            let q = template::transform(b.pos, Mirror::None, turn, wl::P::new(0, 0, 0));
            (wl::P::new(x + q.x, p.y + q.y, z + q.z), rotate_state(b.state, turn))
        })
        .collect();
    let room = |q: wl::P| (l.min_y..l.min_y + l.height).contains(&q.y) && wf::tree::valid_tree_pos(l, q);
    if blocks.is_empty() || !blocks.iter().all(|&(q, _)| room(q)) {
        return false;
    }
    for (q, state) in blocks {
        l.set(q, state, fl::CLIENTS | fl::KNOWN_SHAPE);
    }
    true
}

/// What a feature changed, from below and from the north west.
fn changes(protos: &[Proto], before: &[Layers<u16>]) -> Vec<(P, u16)> {
    let mut changed: Vec<(P, u16)> = Vec::new();
    for (pr, old) in protos.iter().zip(before) {
        for (j, (&a, &b)) in old.iter().zip(pr.blocks.iter()).enumerate() {
            if a != b {
                changed.push(([pr.cx * 16 + (j & 15) as i32, pr.min_y + (j >> 8) as i32, pr.cz * 16 + ((j >> 4) & 15) as i32], b));
            }
        }
    }
    changed.sort_by_key(|(p, _)| (p[1], p[2], p[0]));
    changed
}

/// How wide a template can be that a sapling turns into.
const TREE_WIDE: i32 = 32;

// ---------- the bone meal flowers of each biome ----------

/// `BiomeGenerationSettings.getBoneMealFeatures`: the configured features in the
/// `can_spawn_from_bone_meal` tag among each biome's placed features and their sub-features.
/// (Vanilla looks once per biome, when bone meal is first used there: a /reload that changes
/// the tag comes too late for that biome.)
fn bonemeal_features(biome: usize) -> &'static [String] {
    static ALL: OnceLock<Vec<OnceLock<Vec<String>>>> = OnceLock::new();
    let biomes = crate::world::worldgen::biome::data();
    let all = ALL.get_or_init(|| biomes.iter().map(|_| OnceLock::new()).collect());
    let Some(of) = all.get(biome) else { return &[] };
    of.get_or_init(|| {
        let tag: HashSet<String> = crate::data::start_files::tag_ids("worldgen/feature", "can_spawn_from_bone_meal").unwrap_or_default().into_iter().collect();
        let mut out = Vec::new();
        for step in &biomes[biome].features {
            for name in step {
                collect_placed(&Value::String(name.clone()), &tag, &mut out, 0);
            }
        }
        out
    })
}

/// `PlacedFeature.getFeatures` for a placed feature holder (a name or an inline definition).
fn collect_placed(v: &Value, tag: &HashSet<String>, out: &mut Vec<String>, depth: u32) {
    if depth > 8 {
        return;
    }
    let placed = match v {
        Value::String(s) => match crate::data::items::datapack_json(&format!("worldgen/placed_feature/{}", s.trim_start_matches("minecraft:"))) {
            Some(j) => j,
            None => return,
        },
        _ => v.clone(),
    };
    if let Some(f) = placed.get("feature") {
        collect_configured(f, tag, out, depth + 1);
    }
}

/// A configured feature holder and its `getSubFeatures`.
fn collect_configured(v: &Value, tag: &HashSet<String>, out: &mut Vec<String>, depth: u32) {
    let cfg = match v {
        Value::String(s) => {
            let name = s.trim_start_matches("minecraft:");
            if tag.contains(name) {
                out.push(name.to_string());
            }
            match crate::data::items::datapack_json(&format!("worldgen/feature/{name}")) {
                Some(j) => j,
                None => return,
            }
        }
        _ => v.clone(),
    };
    let list = |v: Option<&Value>| -> Vec<Value> {
        match v {
            Some(Value::Array(a)) => a.clone(),
            Some(x) => vec![x.clone()],
            None => Vec::new(),
        }
    };
    let ty = cfg.get("type").and_then(|t| t.as_str()).unwrap_or("").trim_start_matches("minecraft:");
    match ty {
        "random_selector" => {
            for e in list(cfg.get("features")) {
                if let Some(f) = e.get("feature") {
                    collect_placed(f, tag, out, depth);
                }
            }
            if let Some(d) = cfg.get("default") {
                collect_placed(d, tag, out, depth);
            }
        }
        "simple_random_selector" | "sequence" | "overlay" => {
            for e in list(cfg.get("features")) {
                collect_placed(&e, tag, out, depth);
            }
        }
        "random_boolean_selector" => {
            for k in ["feature_true", "feature_false"] {
                if let Some(f) = cfg.get(k) {
                    collect_placed(f, tag, out, depth);
                }
            }
        }
        "weighted_random_selector" => {
            for e in list(cfg.get("features")) {
                if let Some(f) = e.get("data") {
                    collect_placed(f, tag, out, depth);
                }
            }
        }
        _ => {}
    }
}

impl Sim {
    // ---------- features in the live world ----------

    /// Runs `f` on a worldgen region copied from the 3x3 loaded chunks around `center`; when it
    /// returns true the changes are written back. False if a chunk there is not loaded.
    pub(super) fn in_region(&mut self, center: P, f: impl FnOnce(&mut Region, &mut Random) -> bool) -> bool {
        self.in_region_if(center, |_, _| true, f)
    }

    /// The same for a tree that grows out of the block at `p`, if the plugins let it.
    fn tree_in_region(&mut self, p: P, center: P, f: impl FnOnce(&mut Region, &mut Random) -> bool) -> bool {
        self.in_region_if(center, |s, changed| s.plugin_tree_grow(p, changed.iter().map(|&(q, _)| q)), f)
    }

    fn in_region_if(&mut self, center: P, may: impl FnOnce(&mut Self, &[(P, u16)]) -> bool, f: impl FnOnce(&mut Region, &mut Random) -> bool) -> bool {
        let cc = ChunkPos::of_block(center[0], center[2]);
        let mut protos: Vec<Proto> = Vec::with_capacity(9);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let cp = ChunkPos { x: cc.x + dx, z: cc.z + dz };
                let Some(c) = self.world.chunk_if_loaded(cp) else { return false };
                protos.push(crate::world::pipeline::from_chunk(&c, cp.x, cp.z));
            }
        }
        let before: Vec<Layers<u16>> = protos.iter().map(|p| p.blocks.clone()).collect();
        let mut rand = Random::legacy(fastrand::i64(..));
        let sea_level = self.world.sea_level();
        let dim = self.dim();
        let ok = {
            let mut region = Region {
                chunks: protos.iter_mut().collect(),
                cx: cc.x,
                cz: cc.z,
                r: 1,
                min_y: dim.min_y(),
                height: dim.height(),
                sea_level,
                seed: 0,
                anchors: self.world.anchors(),
                gen_depth: self.world.gen_depth(),
                random: Random::legacy(fastrand::i64(..)),
                frozen_wg: None,
                floors: Default::default(),
                log: None,
                shift: 0,
            };
            f(&mut region, &mut rand)
        };
        if !ok {
            return false;
        }
        let changed = changes(&protos, &before);
        if !may(self, &changed) {
            return false;
        }
        self.apply_region(&protos, &changed);
        true
    }

    /// Writes what a feature changed into the world.
    fn apply_region(&mut self, protos: &[Proto], changed: &[(P, u16)]) {
        for &(p, s) in changed {
            self.set_block_flags(p, s, fl::NEIGHBORS | fl::CLIENTS | fl::KNOWN_SHAPE);
        }
        for pr in protos {
            let at = |i: u32| -> P { [pr.cx * 16 + (i & 15) as i32, pr.min_y + (i >> 8) as i32, pr.cz * 16 + ((i >> 4) & 15) as i32] };
            for (&i, data) in &pr.extra.block_entities {
                if let Some(data) = data {
                    self.placed_data(at(i), data);
                }
            }
            for &(i, s, delay) in &pr.extra.block_ticks {
                self.schedule_block(at(i), kind::block(s), delay.max(1) as u32, 0);
            }
            for &(i, s, delay) in &pr.extra.fluid_ticks {
                let k = crate::game::fluid::of(s).kind;
                if k != 0 {
                    self.schedule_fluid(at(i), k, delay.max(1) as u32);
                }
            }
        }
        // StructureTemplate.updateShapeAtEdge (update mode 3).
        let set: HashSet<P> = changed.iter().map(|c| c.0).collect();
        for &(p, _) in changed {
            for d in ALL_DIRS {
                let q = rel(p, d);
                if set.contains(&q) {
                    continue;
                }
                let (ps, qs) = (self.bs(p), self.bs(q));
                let np = self.update_shape(ps, p, d, q, qs);
                if np != ps {
                    self.update_or_destroy(ps, np, p, fl::CLIENTS, UPDATE_LIMIT);
                }
                let (ps, qs) = (self.bs(p), self.bs(q));
                let nq = self.update_shape(qs, q, opposite(d), p, ps);
                if nq != qs {
                    self.update_or_destroy(qs, nq, q, fl::CLIENTS, UPDATE_LIMIT);
                }
            }
        }
    }

    // ---------- saplings and trees ----------

    /// `SaplingBlock.randomTick`.
    pub(super) fn sapling_random_tick(&mut self, state: u16, p: P) {
        if self.max_local_raw_brightness(rel(p, UP)) >= 9 && fastrand::i32(0..7) == 0 {
            self.advance_tree(state, p);
        }
    }

    /// `MangrovePropaguleBlock.randomTick`: planted ones grow (no light needed), hanging ones age.
    pub(super) fn propagule_random_tick(&mut self, state: u16, p: P) {
        if !kind::get_bool(state, "hanging") {
            if fastrand::i32(0..7) == 0 {
                self.advance_tree(state, p);
            }
        } else if propagule_age(state) < 4 {
            self.set_block_flags(p, kind::set_str(state, "age", &(propagule_age(state) + 1).to_string()), fl::CLIENTS);
        }
    }

    /// `SaplingBlock.advanceTree`.
    pub(super) fn advance_tree(&mut self, state: u16, p: P) {
        if kind::value(state, "stage") == Some("0") {
            self.set_block_flags(p, kind::set_str(state, "stage", "1"), fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS);
        } else if let Some(g) = grower_of(state) {
            self.grow_tree(g, state, p);
        }
    }

    /// `TreeGrower.growTree`.
    fn grow_tree(&mut self, g: &'static Grower, state: u16, p: P) -> bool {
        let mut r = Random::legacy(fastrand::i64(..));
        if let Some(mega) = pick(g.mega, &mut r) {
            if let Some((dx, dz)) = self.two_by_two(state, p) {
                let seed = r.next_long();
                let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(ox, oz)| [p[0] + dx + ox, p[1], p[2] + dz + oz]);
                let grew = self.tree_in_region(p, p, |l, rr| {
                    rr.set_seed(seed);
                    for q in four {
                        remove_sapling(l, gp(q));
                    }
                    place_configured(mega, l, rr, gp(four[0]))
                });
                if !grew {
                    self.saplings_are_back(&four);
                }
                return grew;
            }
        }
        let flowers = self.has_flowers(p);
        let list = if flowers && !g.flowers.is_empty() { g.flowers } else { g.trees };
        let Some(name) = pick(list, &mut r) else { return false };
        let seed = r.next_long();
        let grew = self.tree_in_region(p, p, |l, rr| {
            rr.set_seed(seed);
            remove_sapling(l, gp(p));
            place_configured(name, l, rr, gp(p))
        });
        if !grew {
            self.saplings_are_back(&[p]);
        }
        grew
    }

    /// `TreeGrower.resetSaplings`: vanilla takes saplings away before their tree is tried and puts
    /// them back when it finds no room. Nobody sees them gone, but what is beside them is asked:
    /// an observer notices, water beside a wet one has another turn.
    fn saplings_are_back(&mut self, saplings: &[P]) {
        for &p in saplings {
            self.update_neighbour_shapes(self.bs(p), p, fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS, UPDATE_LIMIT - 1);
        }
    }

    /// A plugin's sapling turns into one of its trees, if there is room for that one; four in a
    /// square into one of the big ones, if there are any.
    pub(super) fn plugin_tree(&mut self, sapling: &'static Sapling, state: u16, p: P) -> bool {
        let mut r = Random::legacy(fastrand::i64(..));
        let square = self.two_by_two(state, p).filter(|_| !sapling.big.is_empty());
        let (list, corner, wide) = match square {
            Some((dx, dz)) => (sapling.big, [p[0] + dx, p[1], p[2] + dz], 2),
            None => (sapling.trees, p, 1),
        };
        let Some(tree) = wf::pick_weighted(list, &mut r) else { return false };
        let seed = r.next_long();
        self.tree_in_region(p, corner, |l, rr| {
            rr.set_seed(seed);
            for (ox, oz) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().filter(|&(ox, oz)| ox < wide && oz < wide) {
                remove_sapling(l, gp([corner[0] + ox, corner[1], corner[2] + oz]));
            }
            match *tree {
                Tree::Feature(id) => place_configured(id, l, rr, gp(corner)),
                Tree::Template(id) => put_tree(id, l, rr, gp(corner), wide),
            }
        })
    }

    /// `TreeGrower.findTwoByTwoSaplingPos`: the corner offset of a 2x2 of this sapling.
    fn two_by_two(&self, state: u16, p: P) -> Option<(i32, i32)> {
        let b = kind::block(state);
        for dx in [0, -1] {
            for dz in [0, -1] {
                if [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|&(ox, oz)| kind::block(self.bs([p[0] + dx + ox, p[1], p[2] + dz + oz])) == b) {
                    return Some((dx, dz));
                }
            }
        }
        None
    }

    /// `TreeGrower.hasFlowers`: a flower within 2 blocks sideways and 1 up or down.
    fn has_flowers(&self, p: P) -> bool {
        for x in -2..=2 {
            for y in -1..=1 {
                for z in -2..=2 {
                    if in_tag("flowers", self.bs([p[0] + x, p[1] + y, p[2] + z])) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `TreeGrower.canGrow`.
    fn tree_can_grow(&self, g: &Grower, state: u16, p: P) -> bool {
        let mut r = Random::legacy(fastrand::i64(..));
        let flowers = self.has_flowers(p);
        let tree = pick(if flowers && !g.flowers.is_empty() { g.flowers } else { g.trees }, &mut r);
        let mega = pick(g.mega, &mut r);
        if tree.is_none() && mega.is_some() { self.two_by_two(state, p).is_some() } else { true }
    }

    // ---------- huge mushrooms, fungi and the rest of bone meal ----------

    /// `MushroomBlock.randomTick`: spreading in the dark.
    pub(super) fn mushroom_random_tick(&mut self, state: u16, p: P) {
        if fastrand::i32(0..25) != 0 {
            return;
        }
        let b = kind::block(state);
        let mut n = 0;
        for x in -4..=4 {
            for y in -1..=1 {
                for z in -4..=4 {
                    if kind::block(self.bs([p[0] + x, p[1] + y, p[2] + z])) == b {
                        n += 1;
                    }
                }
            }
        }
        if n > 4 {
            return;
        }
        let step = |q: P| -> P {
            let dx = fastrand::i32(0..3) - 1;
            let dy = fastrand::i32(0..2) - fastrand::i32(0..2);
            let dz = fastrand::i32(0..3) - 1;
            [q[0] + dx, q[1] + dy, q[2] + dz]
        };
        let mut pos = p;
        let mut off = step(pos);
        for _ in 0..4 {
            if self.mushroom_can_spread_to(off) {
                pos = off;
            }
            off = step(pos);
        }
        if self.mushroom_can_spread_to(off) {
            self.set_block_flags(off, state, fl::CLIENTS);
        }
    }

    /// `MushroomBlock.canSpreadTo`.
    fn mushroom_can_spread_to(&self, p: P) -> bool {
        if !self.in_height(p[1]) || !is_air(self.bs(p)) {
            return false;
        }
        let below = self.bs(rel(p, DOWN));
        if in_tag("overrides_mushroom_light_requirement", below) {
            return true;
        }
        self.raw_brightness(p) < 13 && crate::data::behavior::sturdy(self.sup(rel(p, DOWN)), UP, crate::data::behavior::Support::Center)
    }

    /// `isValidBonemealTarget` of the blocks here (None: not one of them).
    pub(super) fn growth_bonemeal_valid(&self, state: u16, p: P) -> Option<bool> {
        let up = rel(p, UP);
        let down = rel(p, DOWN);
        Some(match class_of(state) {
            "SaplingBlock" => {
                let g = grower_of(state)?;
                self.tree_can_grow(g, state, p) && self.in_height(p[1] + minimum_height(g))
            }
            "MangrovePropaguleBlock" => {
                if kind::get_bool(state, "hanging") {
                    propagule_age(state) < 4
                } else {
                    self.tree_can_grow(&MANGROVE, state, p) && self.in_height(p[1] + minimum_height(&MANGROVE))
                }
            }
            "AzaleaBlock" => self.in_height(p[1] + minimum_height(&AZALEA) + 2) && crate::game::fluid::of(self.bs(up)).kind == 0,
            "MushroomBlock" => {
                let name = if registry().block_of(state).name == "red_mushroom" { "huge_red_mushroom" } else { "huge_brown_mushroom" };
                self.in_height(p[1] + 4 + foliage_radius(name))
            }
            "NetherFungusBlock" => {
                let need = if registry().block_of(state).name == "warped_fungus" { "warped_nylium" } else { "crimson_nylium" };
                registry().block_of(self.bs(down)).name == need && self.in_height(up[1])
            }
            "BonemealableFeaturePlacerBlock" => is_air(self.bs(up)),
            "NyliumBlock" | "GrassBlock" => is_air(self.bs(up)) && self.in_height(up[1]),
            "NetherrackBlock" => registry().info(self.bs(up)).has(flag::SKYLIGHT_DOWN) && self.nylium_near(p).is_some(),
            "RootedDirtBlock" => is_air(self.bs(down)) && self.in_height(down[1]),
            "TallFlowerBlock" => true,
            "MangroveLeavesBlock" => is_air(self.bs(down)),
            "HangingMossBlock" => {
                let g = rel(self.hanging_moss_tip(state, p), DOWN);
                is_air(self.bs(g)) && self.in_height(g[1])
            }
            _ => return None,
        })
    }

    /// `isBonemealSuccess` of the blocks here.
    pub(super) fn growth_bonemeal_success(&self, state: u16) -> bool {
        match class_of(state) {
            "SaplingBlock" | "AzaleaBlock" => fastrand::f32() < 0.45,
            "MangrovePropaguleBlock" => {
                if kind::get_bool(state, "hanging") {
                    propagule_age(state) < 4
                } else {
                    fastrand::f32() < 0.45
                }
            }
            "MushroomBlock" | "NetherFungusBlock" => fastrand::f32() < 0.4,
            _ => true,
        }
    }

    /// `performBonemeal` of the blocks here.
    pub(super) fn growth_perform_bonemeal(&mut self, state: u16, p: P) {
        let up = rel(p, UP);
        let down = rel(p, DOWN);
        match class_of(state) {
            "SaplingBlock" => self.advance_tree(state, p),
            "MangrovePropaguleBlock" => {
                if kind::get_bool(state, "hanging") && propagule_age(state) < 4 {
                    self.set_block_flags(p, kind::set_str(state, "age", &(propagule_age(state) + 1).to_string()), fl::CLIENTS);
                } else {
                    self.advance_tree(state, p);
                }
            }
            "AzaleaBlock" => {
                self.grow_tree(&AZALEA, state, p);
            }
            "MushroomBlock" => {
                let name = if registry().block_of(state).name == "red_mushroom" { "huge_red_mushroom" } else { "huge_brown_mushroom" };
                // It is gone while it is tried, for all to see.
                self.remove_block(p, false);
                if !self.tree_in_region(p, p, |l, r| place_configured(name, l, r, gp(p))) {
                    self.set_and_update(p, state);
                }
            }
            "NetherFungusBlock" => {
                let name = if registry().block_of(state).name == "warped_fungus" { "warped_fungus_planted" } else { "crimson_fungus_planted" };
                self.tree_in_region(p, p, |l, r| place_configured(name, l, r, gp(p)));
            }
            "BonemealableFeaturePlacerBlock" => {
                let name = if registry().block_of(state).name == "pale_moss_block" { "pale_moss_patch_bonemeal" } else { "moss_patch_bonemeal" };
                self.in_region(p, |l, r| place_configured(name, l, r, gp(up)));
            }
            "NyliumBlock" => {
                if self.in_height(up[1]) {
                    self.in_region(p, |l, r| place_configured("nylium_bonemeal", l, r, gp(up)));
                }
            }
            "GrassBlock" => self.grass_bonemeal(p),
            "NetherrackBlock" => {
                let s = match self.nylium_near(p).unwrap_or_default() {
                    (true, true) => {
                        if fastrand::bool() {
                            def("warped_nylium")
                        } else {
                            def("crimson_nylium")
                        }
                    }
                    (true, false) => def("warped_nylium"),
                    (false, true) => def("crimson_nylium"),
                    _ => return,
                };
                self.set_and_update(p, s);
            }
            "RootedDirtBlock" => {
                self.set_and_update(down, def("hanging_roots"));
            }
            "TallFlowerBlock" => {
                if let Some(item) = crate::data::items::item_id(registry().block_of(state).name) {
                    self.pop_resource(p[0], p[1], p[2], ItemStack::new(item, 1));
                }
            }
            "MangroveLeavesBlock" => {
                let s = kind::set_str(kind::set_str(def("mangrove_propagule"), "hanging", "true"), "age", "0");
                self.set_block_flags(down, s, fl::CLIENTS);
            }
            "HangingMossBlock" => {
                let tip = rel(self.hanging_moss_tip(state, p), DOWN);
                if is_air(self.bs(tip)) {
                    self.set_and_update(tip, kind::set_str(state, "tip", "true"));
                }
            }
            _ => {}
        }
    }

    /// Whether there is any `#nylium` in the 3x3x3 around a block, and if so whether warped
    /// and crimson nylium are among it.
    fn nylium_near(&self, p: P) -> Option<(bool, bool)> {
        let (mut any, mut warped, mut crimson) = (false, false, false);
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let s = self.bs([p[0] + x, p[1] + y, p[2] + z]);
                    if !in_tag("nylium", s) {
                        continue;
                    }
                    any = true;
                    match registry().block_of(s).name {
                        "warped_nylium" => warped = true,
                        "crimson_nylium" => crimson = true,
                        _ => {}
                    }
                }
            }
        }
        any.then_some((warped, crimson))
    }

    /// `HangingMossBlock.getTip`: the lowest hanging moss of the column.
    fn hanging_moss_tip(&self, state: u16, p: P) -> P {
        let b = kind::block(state);
        let mut q = rel(p, DOWN);
        while kind::block(self.bs(q)) == b {
            q = rel(q, DOWN);
        }
        rel(q, UP)
    }

    /// `GrassBlock.performBonemeal`: short grass and the biome's flowers around the block.
    fn grass_bonemeal(&mut self, p: P) {
        self.in_region(p, |l, r| {
            let grass = wl::block_index("grass_block");
            let short_grass = wl::block_index("short_grass");
            let tall_grass = wl::default_state("tall_grass");
            let above = gp(p).above();
            'attempt: for attempt in 0..128 {
                let mut t = above;
                for _ in 0..attempt / 16 {
                    let dx = r.next_int_between(-1, 1);
                    let dy = r.next_int_between(-1, 1) * r.next_int_bound(3) / 2;
                    let dz = r.next_int_between(-1, 1);
                    t = t.offset(dx, dy, dz);
                    if wl::block_of(l.get(t.below())) != grass || wl::facts().collision_full_block(l.get(t)) {
                        continue 'attempt;
                    }
                }
                // placeBonemealEffect.
                let ts = l.get(t);
                if wl::block_of(ts) == short_grass && r.next_float() < 0.1 {
                    // TallGrassBlock bone meal.
                    if wf::survive::can_survive(l, t, tall_grass) && l.is_air(t.above()) && !l.is_outside_build_height(t.y + 1) {
                        wf::basic::place_double_plant(l, tall_grass, t, 2);
                    }
                }
                if wl::is_air(ts) && !l.is_outside_build_height(t.y) {
                    if r.next_float() < 0.125 {
                        let list = bonemeal_features(l.biome(t) as usize);
                        if list.is_empty() {
                            continue;
                        }
                        let name = &list[r.next_int_bound(list.len() as i32) as usize];
                        place_configured(name, l, r, t);
                    } else if let Ok(f) = wf::placed_ref("grass_bonemeal") {
                        f.place(Features::get(), l, r, t, false);
                    }
                }
            }
            true
        });
    }
}

#[cfg(test)]
pub(super) fn place_named_for_tests(name: &str, l: &mut Region, r: &mut Random, p: P) -> bool {
    place_configured(name, l, r, gp(p))
}

/// `TreeGrower.removeSapling`: what is left is the sapling's fluid (or air).
fn remove_sapling(l: &mut Region, p: wl::P) {
    let rest = crate::game::fluid::legacy_block(l.get(p));
    l.set(p, rest, fl::CLIENTS | fl::KNOWN_SHAPE);
}

#[inline]
fn propagule_age(state: u16) -> i32 {
    kind::value(state, "age").and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Whether bone meal on this block is handled here.
pub(super) fn handles(state: u16) -> bool {
    matches!(
        class_of(state),
        "SaplingBlock"
            | "MangrovePropaguleBlock"
            | "AzaleaBlock"
            | "MushroomBlock"
            | "NetherFungusBlock"
            | "BonemealableFeaturePlacerBlock"
            | "NyliumBlock"
            | "GrassBlock"
            | "NetherrackBlock"
            | "RootedDirtBlock"
            | "TallFlowerBlock"
            | "MangroveLeavesBlock"
            | "HangingMossBlock"
    )
}

#[inline]
fn class_of(state: u16) -> &'static str {
    crate::data::items::block_extra(kind::block(state)).class
}
