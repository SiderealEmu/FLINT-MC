//! `/place` (vanilla `PlaceCommand`): configured features, structures and templates placed
//! into the live world with the world generator's own code. The generator writes into proto
//! copies of the loaded chunks around a chunk (`Region`, a 3x3), which keeps a list of all it
//! does (`Deed`); then the same is done in the world.

use super::super::update::fl;
use super::*;
use crate::command::args::IdOrInline;
use crate::game::kind;
use crate::nbt::Compound;
use crate::world::pipeline::from_chunk_between;
use crate::world::worldgen::df::Anchors;
use crate::world::worldgen::feature::{self, level::{Deed, Fluid, FrozenWg, Log, P, Region, facts, has_block_entity}, shape::Voxels};
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::structure::{self, piece::{Mirror, Rotation}, template, BoundingBox};
use crate::world::worldgen::terrain::Proto;

/// Proto copies of the 3x3 chunks around a chunk. Chunks that are not loaded are empty
/// stand-ins whose changes are dropped.
struct Area {
    protos: Vec<Proto>,
    loaded: Vec<bool>,
}

/// How far from a template a block may be that its blocks look at as they are placed (next to
/// it, and next to that).
const LOOKS: i32 = 4;

fn at(p: P) -> [i32; 3] {
    [p.x, p.y, p.z]
}

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

fn full(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

impl Sim {
    pub(super) fn cmd_place(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        match path.get(1).copied().unwrap_or("") {
            "feature" => self.place_feature(a, src),
            "structure" => self.place_structure(a, src),
            "template" => self.place_template(a, src),
            _ => self.place_jigsaw(a, src),
        }
    }

    /// `BlockPos.containing(source position)`, or the loaded `pos` argument.
    fn place_pos(&self, a: &Args, name: &str, src: &Source) -> CResult<[i32; 3]> {
        if a.has(name) {
            self.arg_loaded_pos(a, name, src)
        } else {
            Ok([src.pos[0].floor() as i32, src.pos[1].floor() as i32, src.pos[2].floor() as i32])
        }
    }

    /// Vanilla `checkLoaded`: every chunk from min to max is loaded.
    fn check_loaded(&self, min: (i32, i32), max: (i32, i32)) -> Result<(), &'static str> {
        for cz in min.1..=max.1 {
            for cx in min.0..=max.0 {
                if !self.chunk_there(ChunkPos { x: cx, z: cz }) {
                    return Err("argument.pos.unloaded");
                }
            }
        }
        Ok(())
    }

    fn place_feature(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let (feature, name) = match a.get("feature") {
            Some(Arg::Inline(IdOrInline::Id(id))) => {
                let f = feature::configured_ref(id).map_err(|_| CmdError::tr("argument.resource_or_id.no_such_element", vec![t(&full(id)), t("minecraft:worldgen/feature")]))?;
                (f, Some(full(id)))
            }
            Some(Arg::Inline(IdOrInline::Inline(tag))) => {
                let json = crate::game::predicate::tag_json(tag);
                let f = feature::configured(&json).map_err(|e| CmdError::tr("argument.resource_or_id.failed_to_parse", vec![t(&e)]))?;
                (f, None)
            }
            _ => return Err(CmdError::key("commands.place.feature.failed")),
        };
        let pos = self.place_pos(a, "pos", src)?;
        self.grow_feature(&*feature, pos).map_err(CmdError::key)?;
        let (x, y, z) = (Text::plain(pos[0].to_string()), Text::plain(pos[1].to_string()), Text::plain(pos[2].to_string()));
        let msg = match name {
            Some(n) => Text::tr("commands.place.feature.success", vec![t(&n), x, y, z]),
            None => Text::tr("commands.place.feature.success.inline", vec![x, y, z]),
        };
        ok!(self, src, msg, true);
        Ok(1)
    }

    /// A feature into the world at `pos`, or the message that says why not.
    pub(in crate::game::sim) fn grow_feature(&mut self, feature: &feature::Feature, pos: [i32; 3]) -> Result<(), &'static str> {
        let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
        self.check_loaded((cx - 1, cz - 1), (cx + 1, cz + 1))?;
        let mut random = Random::legacy(fastrand::i64(..));
        let placed = self.with_gen_region(cx, cz, |l| feature.place(feature::Features::get(), l, &mut random, P::new(pos[0], pos[1], pos[2])));
        if placed == Some(true) { Ok(()) } else { Err("commands.place.feature.failed") }
    }

    fn place_structure(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let id = a.str("structure").unwrap_or("");
        let reg = structure::registry();
        let Some(d) = reg.def(id) else {
            return Err(CmdError::tr("argument.resource.not_found", vec![t(&full(id)), t("minecraft:worldgen/structure")]));
        };
        let pos = self.place_pos(a, "pos", src)?;
        self.build_structure(d, pos).map_err(CmdError::key)?;
        let (x, y, z) = (Text::plain(pos[0].to_string()), Text::plain(pos[1].to_string()), Text::plain(pos[2].to_string()));
        ok!(self, src, Text::tr("commands.place.structure.success", vec![t(&full(id)), x, y, z]), true);
        Ok(1)
    }

    /// Structure `d` of the registry into the world, from the chunk of `pos`, or the message that
    /// says why not.
    pub(in crate::game::sim) fn build_structure(&mut self, d: usize, pos: [i32; 3]) -> Result<(), &'static str> {
        const FAILED: &str = "commands.place.structure.failed";
        let world = self.world.clone();
        let Some(g) = world.structure_generator() else { return Err(FAILED) };
        // Vanilla `Structure.generate` with a biome check that always passes.
        let Some(mut start) = structure::generate_anywhere(g, d, pos[0] >> 4, pos[2] >> 4) else { return Err(FAILED) };
        let bb = start.bounding_box();
        let (min, max) = ((bb.min_x >> 4, bb.min_z >> 4), (bb.max_x >> 4, bb.max_z >> 4));
        self.check_loaded(min, max)?;
        let mut random = Random::legacy(fastrand::i64(..));
        for cz in min.1..=max.1 {
            for cx in min.0..=max.0 {
                let cbb = BoundingBox::new(cx * 16, self.dim().min_y(), cz * 16, cx * 16 + 15, self.dim().max_y(), cz * 16 + 15);
                self.with_gen_region(cx, cz, |l| start.place_in_chunk(l, g, &mut random, &cbb));
            }
        }
        Ok(())
    }

    fn place_template(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let id = a.str("template").unwrap_or("");
        let name = full(id);
        let Some(tpl) = template::find(&name) else {
            return Err(CmdError::tr("commands.place.template.invalid", vec![t(&name)]));
        };
        let pos = self.place_pos(a, "pos", src)?;
        let size = tpl.size;
        self.check_loaded((pos[0] >> 4, pos[2] >> 4), ((pos[0] + size.x) >> 4, (pos[2] + size.z) >> 4)).map_err(CmdError::key)?;
        let word = |name: &str| match a.get(name) {
            Some(Arg::Enum(v)) => *v,
            _ => "none",
        };
        let rotation = match word("rotation") {
            "clockwise_90" => Rotation::Cw90,
            "180" => Rotation::Cw180,
            "counterclockwise_90" => Rotation::Ccw90,
            _ => Rotation::None,
        };
        let mirror = match word("mirror") {
            "left_right" => Mirror::LeftRight,
            "front_back" => Mirror::FrontBack,
            _ => Mirror::None,
        };
        let integrity = a.float("integrity").unwrap_or(1.0);
        let strict = a.path().last() == Some(&"strict");
        let seed = a.int("seed").unwrap_or(0) as i64;
        let settings = template::Settings { mirror, rotation, known_shape: strict, ..Default::default() };
        let bb = tpl.bounding_box_for(&settings, P::new(pos[0], pos[1], pos[2]));
        self.check_loaded((bb.min_x >> 4, bb.min_z >> 4), (bb.max_x >> 4, bb.max_z >> 4)).map_err(CmdError::key)?;
        if !self.place_template_at(&tpl, pos, mirror, rotation, integrity, seed, strict, false) {
            return Err(CmdError::key("commands.place.template.failed"));
        }
        let (x, y, z) = (Text::plain(pos[0].to_string()), Text::plain(pos[1].to_string()), Text::plain(pos[2].to_string()));
        ok!(self, src, Text::tr("commands.place.template.success", vec![t(&name), x, y, z]), true);
        Ok(1)
    }

    /// `StructureBlockEntity.placeStructure` (also `/place template`): a template into the
    /// world at `pos`. False when nothing could be placed (no blocks, chunks not loaded).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::game::sim) fn place_template_at(&mut self, tpl: &template::Template, pos: [i32; 3], mirror: Mirror, rotation: Rotation, integrity: f32, seed: i64, strict: bool, ignore_entities: bool) -> bool {
        // `StructureBlockEntity.createRandom`: seed 0 means a random one.
        let seed = if seed == 0 { fastrand::i64(..) } else { seed };
        let mut settings = template::Settings { mirror, rotation, known_shape: strict, ignore_entities, ..Default::default() };
        if integrity < 1.0 {
            settings.processors = vec![std::sync::Arc::new(template::Processor::BlockRot(None, integrity))];
            settings.shared_random = true;
        }
        let p = P::new(pos[0], pos[1], pos[2]);
        let bb = tpl.bounding_box_for(&settings, p);
        let (min, max) = ((bb.min_x >> 4, bb.min_z >> 4), (bb.max_x >> 4, bb.max_z >> 4));
        // Vanilla places into the live world; here one region covers the template's chunks
        // and one more on every side (shape updates read and fix the neighbours).
        let near = bb.inflated(LOOKS, LOOKS, LOOKS);
        let flags = 2 | if strict { 816 } else { 0 };
        let (cx, cz) = ((min.0 + max.0).div_euclid(2), (min.1 + max.1).div_euclid(2));
        let r = (cx - min.0).max(max.0 - cx).max(cz - min.1).max(max.1 - cz) + 1;
        let mut rand = Random::legacy(seed);
        self.with_gen_area(cx, cz, r, Some(near), |l| tpl.place_in_world(l, p, p, &settings, &mut rand, flags)) == Some(true)
    }

    fn place_jigsaw(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let pool = a.str("pool").unwrap_or("");
        if crate::data::items::datapack_json(&format!("worldgen/template_pool/{}", strip(pool))).is_none() {
            return Err(CmdError::tr("argument.resource.not_found", vec![t(&full(pool)), t("minecraft:worldgen/template_pool")]));
        }
        let target = full(a.str("target").unwrap_or(""));
        let max_depth = a.int("max_depth").unwrap_or(0);
        let pos = self.place_pos(a, "position", src)?;
        let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
        self.check_loaded((cx, cz), (cx, cz)).map_err(CmdError::key)?;
        if !self.jigsaw_generate_at(&full(pool), &target, max_depth, pos, false) {
            return Err(CmdError::key("commands.place.jigsaw.failed"));
        }
        let (x, y, z) = (Text::plain(pos[0].to_string()), Text::plain(pos[1].to_string()), Text::plain(pos[2].to_string()));
        ok!(self, src, Text::tr("commands.place.jigsaw.success", vec![x, y, z]), true);
        Ok(1)
    }

    /// `JigsawPlacement.generateJigsaw` (`/place jigsaw` and the jigsaw block's Generate
    /// button): a structure grown from a pool's start piece, its jigsaw named `target` put
    /// at `pos`. `keep_jigsaws` leaves the jigsaw blocks in place. False when nothing came
    /// of it.
    pub(super) fn jigsaw_generate_at(&mut self, pool: &str, target: &str, max_depth: i32, pos: [i32; 3], keep_jigsaws: bool) -> bool {
        let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
        let world = self.world.clone();
        let Some(g) = world.structure_generator() else { return false };
        let reg = structure::registry();
        let Some(def) = reg.defs.first() else { return false };
        let mut gc = structure::Gc::new(g, def, cx, cz);
        let p = P::new(pos[0], pos[1], pos[2]);
        let Some(mut pieces) = structure::jigsaw::generate_from_pool(&mut gc, pool, target, max_depth, p, keep_jigsaws) else { return false };
        // Vanilla places every piece with an infinite box, loading the chunks it writes to.
        let Some(bb) = BoundingBox::encapsulating(pieces.iter().map(|p| *p.bb())) else { return false };
        let (min, max) = ((bb.min_x >> 4, bb.min_z >> 4), (bb.max_x >> 4, bb.max_z >> 4));
        for z in min.1..=max.1 {
            for x in min.0..=max.0 {
                world.read_chunk(ChunkPos { x, z }, |_| ());
            }
        }
        let mut random = Random::legacy(fastrand::i64(..));
        for z in min.1..=max.1 {
            for x in min.0..=max.0 {
                let cbb = BoundingBox::new(x * 16, self.dim().min_y(), z * 16, x * 16 + 15, self.dim().max_y(), z * 16 + 15);
                if !pieces.iter().any(|p| p.bb().intersects(&cbb)) {
                    continue;
                }
                self.with_gen_region(x, z, |l| {
                    for piece in pieces.iter_mut().filter(|p| p.bb().intersects(&cbb)) {
                        piece.place(l, g, &mut random, &cbb, p);
                    }
                });
            }
        }
        true
    }

    // ---------------------------------------------------------------- the region

    /// The generator's seed, sea level and height anchors.
    fn gen_params(&self) -> (i64, i32, Anchors) {
        match self.world.generator() {
            Some(g) => (g.seed, g.settings.sea_level, g.settings.anchors()),
            None => (self.cmd.seed, -63, self.world.anchors()),
        }
    }

    fn gen_area(&self, cx: i32, cz: i32, r: i32, only: Option<BoundingBox>) -> Area {
        let w = 2 * r + 1;
        let mut protos = Vec::with_capacity((w * w) as usize);
        let mut loaded = Vec::with_capacity((w * w) as usize);
        let ys = only.map_or(i32::MIN..=i32::MAX, |b| b.min_y..=b.max_y);
        for i in 0..w * w {
            let (x, z) = (cx + i % w - r, cz + i / w - r);
            let wanted = only.is_none_or(|b| b.max_x >> 4 >= x && b.min_x >> 4 <= x && b.max_z >> 4 >= z && b.min_z >> 4 <= z);
            let there = if wanted { self.world.with_loaded_chunk(ChunkPos { x, z }, |c| from_chunk_between(c, x, z, ys.clone())) } else { None };
            loaded.push(there.is_some());
            match there {
                Some(p) => protos.push(p),
                None => {
                    let d = self.world.dim();
                    let mut p = Proto::new(x, z, d.min_y(), d.height());
                    p.prime();
                    protos.push(p);
                }
            }
        }
        Area { protos, loaded }
    }

    /// Run generator code on the 3x3 chunks around a chunk and do what it did in the world.
    pub(in crate::game::sim) fn with_gen_region<R>(&mut self, cx: i32, cz: i32, f: impl FnOnce(&mut Region) -> R) -> Option<R> {
        self.with_gen_area(cx, cz, 1, None, f)
    }

    /// `with_gen_region` over the (2r + 1)² chunks around a chunk. With `only`, the generator
    /// needs nothing outside of that box: what is there may be air to it, and is left alone.
    pub(super) fn with_gen_area<R>(&mut self, cx: i32, cz: i32, r: i32, only: Option<BoundingBox>, f: impl FnOnce(&mut Region) -> R) -> Option<R> {
        let w = 2 * r + 1;
        if !self.world.is_loaded(ChunkPos { x: cx, z: cz }) && !(0..w * w).any(|i| self.world.is_loaded(ChunkPos { x: cx + i % w - r, z: cz + i / w - r })) {
            return None;
        }
        let mut area = self.gen_area(cx, cz, r, only);
        let (seed, sea_level, anchors) = self.gen_params();
        // The worldgen heightmaps these chunks have been asked for since they loaded.
        let mut frozen = FrozenWg::new();
        for p in &area.protos {
            if let Some(maps) = self.world.wg_heights(ChunkPos { x: p.cx, z: p.cz }) {
                frozen.insert((p.cx, p.cz), maps);
            }
        }
        let (out, frozen, log) = {
            let mut region = Region {
                chunks: area.protos.iter_mut().collect(),
                cx,
                cz,
                r,
                // The level's own range (the Nether and End are 0..256).
                min_y: self.world.dim().min_y(),
                height: self.world.dim().height(),
                sea_level,
                seed,
                anchors,
                gen_depth: self.world.gen_depth(),
                random: Random::legacy(fastrand::i64(..)),
                frozen_wg: Some(std::cell::RefCell::new(frozen)),
                floors: Default::default(),
                log: Some(Log::default()),
                shift: 0,
            };
            let out = f(&mut region);
            (out, region.frozen_wg.take().map(|f| f.into_inner()).unwrap_or_default(), region.log.take().map_or_else(Vec::new, |l| l.deeds))
        };
        for ((x, z), maps) in frozen {
            self.world.set_wg_heights(ChunkPos { x, z }, maps);
        }
        self.apply_gen(area, log);
        Some(out)
    }

    /// What the generator did, done in the world, then its ticks and entities. Every write goes through
    /// the world's `setBlock` in the order the generator made it, with its own flags: vanilla's
    /// generator code writes straight into the live level, so a fence or a pane connects to what
    /// stands next to it at that moment and a wall torch with nothing behind it drops when a
    /// neighbour is set.
    fn apply_gen(&mut self, area: Area, deeds: Vec<Deed>) {
        for deed in deeds {
            match deed {
                Deed::Set(p, s, flags) => {
                    if self.world.is_loaded(ChunkPos::of_block(p.x, p.z)) {
                        self.set_block_flags(at(p), s, flags);
                    }
                }
                Deed::Data(p, data) => {
                    if self.world.is_loaded(ChunkPos::of_block(p.x, p.z)) {
                        self.placed_data(at(p), &data);
                    }
                }
                Deed::Edge(shape, flags) => template::Ground::edge(self, &shape, flags),
                Deed::Lay(blocks, how) => template::lay(self, blocks.into_iter(), how, None, None),
            }
        }
        for (p, _) in area.protos.iter().zip(&area.loaded).filter(|(_, l)| **l) {
            let (bx, bz) = (p.cx * 16, p.cz * 16);
            let min_y = p.min_y;
            let at = |i: u32| [bx + (i & 15) as i32, min_y + (i >> 8) as i32, bz + ((i >> 4) & 15) as i32];
            for &(i, s, d) in &p.extra.block_ticks {
                self.schedule_block(at(i), kind::block(s), d.max(0) as u32, 0);
            }
            for &(i, s, d) in &p.extra.fluid_ticks {
                let k = crate::data::behavior::fluid(s).0;
                if k != 0 {
                    self.schedule_fluid(at(i), k, d.max(0) as u32);
                }
            }
            let mut dice = Default::default();
            for e in &p.extra.entities {
                let id = self.add_generated(e, &mut dice);
                // (Vanilla turns it after its data are read, which bring what they say into one full turn, and
                // a frame to how it hangs.)
                if let (Some(id), Some([yaw, pitch])) = (id, e.numbers::<2>("Rotation").map(|v| v.map(|n| n as f32)))
                    && (yaw.abs() >= 360.0 || self.mob(id).is_some_and(|m| matches!(m.ty, mob::types_gen::id::ITEM_FRAME | mob::types_gen::id::GLOW_ITEM_FRAME)))
                {
                    self.turn_ent(id, [yaw, pitch]);
                    if let Some(m) = self.mob_mut(id) {
                        m.ai.look.held = false;
                    }
                }
            }
        }
    }

    /// A block that generator code has put into the live world reads its data. (A template may
    /// say more than the block keeps, or say it in another way.)
    pub(in crate::game::sim) fn placed_data(&mut self, pos: [i32; 3], data: &Compound) {
        let Some(ty) = crate::data::block_entities::of_block(registry().block_of(self.bs(pos)).name) else { return };
        let mut c = data.clone();
        for k in ["id", "x", "y", "z"] {
            c.remove(k);
        }
        self.containers.remove(&pos);
        crate::game::container::settle_items(ty, &mut c);
        match ty {
            "lectern" => self.lectern_loaded(pos, &mut c),
            "sign" | "hanging_sign" => self.sign_loaded(pos, &mut c),
            _ => {}
        }
        self.world.set_block_entity(pos[0], pos[1], pos[2], ty, c);
        self.listener_loaded(pos);
        match ty {
            "command_block" => self.command_block_loaded(pos, None),
            "structure_block" | "jigsaw" => return self.game_master_block_loaded(pos),
            _ => {}
        }
        self.mark_data(pos);
    }
}

/// A live world: whatever stands beside a template hears of its blocks, and may go before the next one comes.
impl template::Ground for Sim {
    fn block(&self, p: P) -> u16 {
        self.bs(at(p))
    }
    fn fluid_at(&self, p: P) -> Fluid {
        facts().fluid(self.bs(at(p)))
    }
    fn put(&mut self, p: P, state: u16, flags: u32) -> bool {
        self.world.is_loaded(ChunkPos::of_block(p.x, p.z)) && self.set_block_flags(at(p), state, flags)
    }
    fn keeps_data(&self, p: P) -> bool {
        has_block_entity(self.bs(at(p)))
    }
    fn put_data(&mut self, p: P, data: Compound) {
        self.placed_data(at(p), &data);
    }
    fn flood(&mut self, p: P, state: u16) {
        self.place_liquid(at(p), state, crate::game::fluid::of(kind::default_state("water")));
    }
    fn edge(&mut self, shape: &Voxels, flags: u32) {
        shape.faces(|p, d| self.shape_face(at(p), d as u8, flags & !fl::NEIGHBORS));
    }
    fn settle(&mut self, p: P, flags: u32) {
        let p = at(p);
        let s = self.bs(p);
        let new = self.update_from_neighbour_shapes(s, p);
        if new != s {
            self.set_block_flags(p, new, flags & !fl::NEIGHBORS | fl::KNOWN_SHAPE);
        }
        self.update_neighbors_at(p, kind::block(new));
    }
    fn data_changed(&mut self, p: P) {
        self.data_put(at(p));
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::redstone_tests::sim;
    use super::*;
    use crate::world::worldgen::feature::level::Hm;

    fn run(s: &mut Sim, line: &str) -> String {
        s.console_command(line, false).join("\n")
    }

    /// Vanilla's `FlatLevelSource` answers for the ground in a superflat world, so `/place`
    /// builds structures there too, and on the grass (y -60), not at the noise's heights.
    #[test]
    fn structures_go_into_a_superflat_world() {
        let mut s = sim("place-flat");
        assert!(s.world.generator().is_none(), "the test world is superflat");
        run(&mut s, "forceload add -64 -64 127 127");
        let out = run(&mut s, "place jigsaw minecraft:village/plains/town_centers minecraft:bottom 1 40 -60 40");
        assert!(out.contains("Generated jigsaw at 40, -60, 40"), "{out}");
        let above: usize = (8..72).flat_map(|x| (8..72).map(move |z| (x, z))).filter(|&(x, z)| s.bs([x, -60, z]) != 0).count();
        assert!(above > 5, "a meeting point stands on the grass ({above} blocks at y -60)");
        let out = run(&mut s, "place structure minecraft:igloo 8 -60 -40");
        assert!(out.contains("Generated structure \"minecraft:igloo\" at 8, -60, -40"), "{out}");
        // The igloo's floor replaces the grass (one below the surface), in every chunk it spans.
        let snow = crate::data::blocks::registry().block("snow_block").unwrap().base;
        let floor: Vec<i32> = (-16..32).flat_map(|x| (-64..-16).map(move |z| (x, z))).filter(|&(x, z)| s.bs([x, -61, z]) == snow).map(|(x, _)| x >> 4).collect();
        assert!(floor.len() > 20, "an igloo floor in the ground ({} blocks)", floor.len());
        let raised = (-16..32).flat_map(|x| (-64..-16).map(move |z| (x, z))).filter(|&(x, z)| s.bs([x, -60, z]) == snow && s.bs([x, -61, z]) != snow).count();
        assert!(raised < 10, "the floor is level: no part of it a block up ({raised})");
    }

    /// What a template says of a block is read by the block, as if somebody had typed it: the
    /// lines of an old sign come out the way a new one keeps them, and an item gets its count.
    #[test]
    fn blocks_of_templates_read_their_data() {
        use crate::nbt::Tag;
        use crate::world::worldgen::structure::template::{self, Template};
        let mut s = sim("place-template-data");
        run(&mut s, "forceload add 0 0 15 15");
        let text = r#"{size:[2,1,1],entities:[],palette:[{id:"minecraft:oak_sign"},{id:"minecraft:barrel"}],blocks:[
            {pos:[0,0,0],state:0,nbt:{id:"minecraft:sign",x:5,odd:1b,front_text:{messages:[{text:"Built by"},{text:"me",color:"red"},{text:""},""]}}},
            {pos:[1,0,0],state:1,nbt:{Items:[{Slot:3b,id:"stone"}]}}]}"#;
        let Ok(Tag::Compound(c)) = crate::command::snbt::parse_str(text) else { panic!("{text}") };
        template::store("flint:odd_data", Template::from_nbt(&c));
        let out = run(&mut s, "place template flint:odd_data 4 -60 4");
        assert!(out.contains("Loaded template"), "{out}");
        let sign = run(&mut s, "data get block 4 -60 4");
        assert!(sign.contains(r#"messages: ["Built by", {"#) && !sign.contains("odd"), "{sign}");
        let barrel = run(&mut s, "data get block 5 -60 4 Items");
        assert!(barrel.contains("count: 1") && barrel.contains("minecraft:stone"), "{barrel}");
        template::forget("flint:odd_data");
    }

    /// What stands beside a new template hears of it, and its own blocks do too: a lamp of the
    /// template beside a redstone block of the world lights up, and the other way round, dust gets its
    /// power, but not if it is placed strictly. Campfires and candles that come into water go out.
    #[test]
    fn templates_are_heard_of() {
        use crate::nbt::Tag;
        use crate::world::worldgen::structure::template::{self, Template};
        let mut s = sim("place-template-heard");
        run(&mut s, "forceload add 0 0 15 15");
        let text = r#"{size:[3,1,2],entities:[],palette:[{id:"minecraft:redstone_lamp"},{id:"minecraft:redstone_block"},{id:"minecraft:redstone_wire"},
            {id:"minecraft:campfire",properties:{lit:"true"}},{id:"minecraft:candle",properties:{lit:"true"}},{id:"minecraft:stone"}],blocks:[
            {pos:[0,0,0],state:0},{pos:[1,0,0],state:5},{pos:[2,0,0],state:1},{pos:[0,0,1],state:3},{pos:[1,0,1],state:4},{pos:[2,0,1],state:2}]}"#;
        let Ok(Tag::Compound(c)) = crate::command::snbt::parse_str(text) else { panic!("{text}") };
        template::store("flint:heard", Template::from_nbt(&c));
        for (y, how) in [(-60, ""), (-50, " none none 1 1 strict")] {
            run(&mut s, &format!("fill 3 {0} 3 9 {0} 6 stone", y - 1));
            run(&mut s, &format!("setblock 3 {y} 4 redstone_block"));
            run(&mut s, &format!("setblock 7 {y} 4 redstone_lamp"));
            run(&mut s, &format!("fill 4 {y} 5 5 {y} 5 water"));
            let out = run(&mut s, &format!("place template flint:heard 4 {y} 4{how}"));
            assert!(out.contains("Loaded template"), "{out}");
            let mut is = |x: i32, z: i32, b: &str| run(&mut s, &format!("execute if block {x} {y} {z} {b}")) == "Test passed";
            // (A strict one hears of the water that comes to the campfire beside it.)
            let heard = how.is_empty();
            assert_eq!([is(4, 4, "redstone_lamp[lit=true]"), is(7, 4, "redstone_lamp[lit=true]"), is(6, 5, "redstone_wire[power=15]")], [true, heard, heard], "{how}");
            assert!(is(4, 5, "campfire[lit=false,waterlogged=true]") && is(5, 5, "candle[lit=false,waterlogged=true]"), "{how}");
        }
        // A rail with nothing below it pops off as the pane on it fills with water, before any comes to the rail.
        let text = r#"{size:[1,2,1],entities:[],palette:[{id:"minecraft:rail"},{id:"minecraft:glass_pane"}],blocks:[{pos:[0,0,0],state:0},{pos:[0,1,0],state:1}]}"#;
        let Ok(Tag::Compound(c)) = crate::command::snbt::parse_str(text) else { panic!("{text}") };
        template::store("flint:heard", Template::from_nbt(&c));
        run(&mut s, "setblock 11 -49 10 water");
        run(&mut s, "place template flint:heard 10 -50 10 none none 1 1 strict");
        for b in ["10 -49 10 glass_pane[waterlogged=true]", "10 -50 10 air"] {
            assert_eq!(run(&mut s, &format!("execute if block {b}")), "Test passed", "{b}");
        }
        template::forget("flint:heard");
    }

    /// What a block holds falls out when a template takes its place, whether somebody looked into it before or not;
    /// a strict one and `/setblock` lose it, as vanilla does, and `/setblock ... destroy` lets it fall once.
    #[test]
    fn what_a_replaced_block_holds_falls_out() {
        use crate::nbt::Tag;
        use crate::world::worldgen::structure::template::{self, Template};
        let mut s = sim("place-over-held");
        run(&mut s, "forceload add 0 0 15 15");
        let Ok(Tag::Compound(c)) = crate::command::snbt::parse_str(r#"{size:[1,1,1],entities:[],palette:[{id:"minecraft:stone"}],blocks:[{pos:[0,0,0],state:0}]}"#) else { panic!() };
        template::store("flint:over_held", Template::from_nbt(&c));
        let dirt = |slot: i32| format!(r#"{{Items:[{{Slot:{slot}b,id:"dirt",count:3}}]}}"#);
        let blocks = [
            (format!("chest{}", dirt(20)), "dirt"),
            (format!("waxed_copper_chest{}", dirt(1)), "dirt"),
            (format!("barrel{}", dirt(1)), "dirt"),
            (format!("hopper[enabled=false]{}", dirt(1)), "dirt"),
            (format!("dispenser{}", dirt(1)), "dirt"),
            (format!("brewing_stand{}", dirt(1)), "dirt"),
            (format!("furnace{}", dirt(1)), "dirt"),
            (format!("campfire[lit=false]{}", dirt(1)), "dirt"),
            (format!("chiseled_bookshelf[slot_1_occupied=true]{}", dirt(1)), "dirt"),
            (format!("oak_shelf{}", dirt(1)), "dirt"),
            ("decorated_pot{item:{id:\"dirt\",count:3}}".into(), "dirt"),
            ("jukebox[has_record=true]{RecordItem:{id:\"music_disc_cat\",count:1}}".into(), "music_disc_cat"),
            ("lectern[has_book=true]{Book:{id:\"written_book\",count:1}}".into(), "written_book"),
            // (The box keeps what is in it, and what lies in suspicious sand is gone with it.)
            (format!("red_shulker_box{}", dirt(1)), ""),
            ("suspicious_sand{LootTable:\"minecraft:archaeology/desert_well\"}".into(), ""),
        ];
        for (block, item) in &blocks {
            for (looked, how, falls) in [
                (false, "place template flint:over_held 5 -50 5", true),
                (true, "place template flint:over_held 5 -50 5", true),
                (true, "place template flint:over_held 5 -50 5 none none 1 1 strict", false),
                (false, "setblock 5 -50 5 stone", false),
                (true, "setblock 5 -50 5 stone", false),
                (true, "setblock 5 -50 5 stone destroy", true),
            ] {
                run(&mut s, &format!("setblock 5 -50 5 {block} strict"));
                if looked {
                    s.load_container([5, -50, 5]);
                }
                run(&mut s, how);
                assert_eq!(run(&mut s, "execute if block 5 -50 5 stone"), "Test passed", "{block} {how}");
                // (The block itself may drop by breaking.)
                let out = run(&mut s, "execute if entity @e[type=item,nbt=!{Item:{id:\"minecraft:red_shulker_box\"}}]");
                let held = run(&mut s, &format!("execute if entity @e[type=item,nbt={{Item:{{id:\"minecraft:{item}\"}}}}]"));
                let once = if falls && !item.is_empty() { "Test passed. Count: 1" } else { "Test failed" };
                assert_eq!(held, once, "{block} {how} (looked into: {looked})");
                assert!(!item.is_empty() || out == "Test failed", "{block} {how} (looked into: {looked}): {out}");
                run(&mut s, "kill @e");
            }
        }
        template::forget("flint:over_held");
    }

    /// Frames of a template that is turned or mirrored look the new way, at the yaw vanilla leaves them with
    /// (seen on a vanilla server). Who rode an entity of the template does not come along.
    #[test]
    fn frames_turn_with_their_template() {
        use crate::nbt::Tag;
        use crate::world::worldgen::structure::template::{self, Template};
        let mut s = sim("place-frames");
        run(&mut s, "forceload add 0 0 47 47");
        let text = r#"{size:[8,7,12],palette:[{id:"minecraft:air"}],blocks:[{pos:[0,0,0],state:0}],entities:[
            {pos:[2.5d,0.0d,5.5d],blockPos:[2,0,5],nbt:{id:"minecraft:pig",NoAI:1b,NoGravity:1b,Tags:["r"],Passengers:[{id:"minecraft:chicken",Tags:["r"]}]}},
            {pos:[3.96875d,1.5d,3.5d],blockPos:[3,1,3],nbt:{id:"minecraft:item_frame",Facing:4b,Fixed:1b,Tags:["r","a"],block_pos:[I;6,-57,3],Rotation:[90f,0f]}},
            {pos:[2.5d,1.5d,8.03125d],blockPos:[2,1,8],nbt:{id:"minecraft:glow_item_frame",Facing:3b,Fixed:1b,Tags:["r","b"],block_pos:[I;5,-57,8],Rotation:[0f,0f]}}]}"#;
        let Ok(Tag::Compound(c)) = crate::command::snbt::parse_str(text) else { panic!("{text}") };
        template::store("flint:frames", Template::from_nbt(&c));
        for (how, a, b) in [
            ("none none", ([3.96875, 3.5], 90.0, 4), ([2.5, 8.03125], 0.0, 3)),
            ("clockwise_90 none", ([-2.5, 3.96875], -270.0, 2), ([-7.03125, 2.5], 360.0, 4)),
            ("180 front_back", ([3.96875, -2.5], 270.0, 4), ([2.5, -7.03125], -360.0, 2)),
            ("counterclockwise_90 left_right", ([-2.5, -2.03125], -90.0, 2), ([-7.96875, -1.5], -360.0, 5)),
            ("none front_back", ([-2.96875, 3.5], -90.0, 5), ([-1.5, 8.03125], 0.0, 3)),
            ("none left_right", ([3.96875, -2.5], 90.0, 4), ([2.5, -7.03125], -180.0, 2)),
        ] {
            run(&mut s, &format!("place template flint:frames 20 -58 20 {how}"));
            assert_eq!(run(&mut s, "execute if entity @e[tag=r]"), "Test passed. Count: 3", "{how}");
            for (tag, ([x, z], yaw, facing)) in [("a", a), ("b", b)] {
                let mut get = |path: &str| run(&mut s, &format!("data get entity @e[tag={tag},limit=1] {path}")).split_once("data: ").unwrap().1.to_string();
                let is = (get("Pos"), get("Rotation[0]"), get("Facing"));
                assert_eq!(is, (format!("[{:?}d, -56.5d, {:?}d]", 20.0 + x, 20.0 + z), format!("{yaw:?}f"), format!("{facing}b")), "{tag} {how}");
            }
            run(&mut s, "kill @e[tag=r]");
        }
        template::forget("flint:frames");
        // A structure block keeps the riders with who carries them only.
        run(&mut s, "summon pig 30 -58 30 {NoAI:1b,NoGravity:1b,Passengers:[{id:\"chicken\"}]}");
        let t = s.template_from_world([28, -60, 28], [5, 6, 5], true, "", 0);
        let kept: Vec<_> = t.entities.iter().map(|e| (e.nbt.str("id"), e.nbt.list("Passengers").map_or(0, |l| l.len()))).collect();
        assert_eq!(kept, [(Some("minecraft:pig"), 1), (None, 0)]);
    }

    /// A block that a command or a template gives data is heard of, however strictly it is put there: a comparator
    /// on nothing looks again and pops off, and a sensor hears a shelf that is filled.
    #[test]
    fn data_of_new_blocks_are_heard_of() {
        use crate::nbt::Tag;
        use crate::world::worldgen::structure::template::{self, Template};
        let mut s = sim("place-data-heard");
        run(&mut s, "forceload add 0 0 15 15");
        run(&mut s, "setblock 1 -45 1 chest");
        let mut stays = |line: &str| {
            run(&mut s, "fill 0 -50 0 15 -49 15 air strict");
            run(&mut s, "setblock 5 -50 5 comparator strict");
            run(&mut s, line);
            run(&mut s, "execute if block 5 -50 5 comparator") == "Test passed"
        };
        assert!(stays("setblock 6 -50 5 chest strict"));
        assert!(stays("setblock 6 -50 5 chest{Items:[]} strict"), "nothing it did not have");
        assert!(!stays("setblock 6 -50 5 chest{Items:[{Slot:0b,id:\"stone\"}]} strict"));
        assert!(!stays("fill 6 -50 5 6 -50 6 chest{Items:[{Slot:0b,id:\"stone\"}]} strict"));
        assert!(!stays("clone 1 -45 1 1 -45 1 6 -50 5 strict"));
        assert!(!stays("setblock 5 -50 4 white_banner{patterns:[{pattern:\"cross\",color:\"red\"}]} strict"));
        let text = r#"{size:[1,1,1],entities:[],palette:[{id:"minecraft:oak_shelf"}],blocks:[{pos:[0,0,0],state:0,nbt:{id:"minecraft:shelf",Items:[]}}]}"#;
        let Ok(Tag::Compound(c)) = crate::command::snbt::parse_str(text) else { panic!("{text}") };
        template::store("flint:shelf", Template::from_nbt(&c));
        for (line, hears) in [("setblock 8 -50 8 oak_shelf", false), ("place template flint:shelf 8 -50 8", true), ("clone 1 -40 1 1 -40 1 8 -50 8 strict", true), ("setblock 8 -50 8 oak_shelf{Items:[{Slot:1b,id:\"stone\"}]}", true)] {
            run(&mut s, "setblock 1 -40 1 oak_shelf");
            run(&mut s, "setblock 8 -50 8 air");
            run(&mut s, "setblock 8 -50 10 sculk_sensor");
            s.run_tick();
            run(&mut s, line);
            for _ in 0..4 {
                s.run_tick();
            }
            assert_eq!(run(&mut s, "execute if block 8 -50 10 sculk_sensor[sculk_sensor_phase=active]") == "Test passed", hears, "{line}");
            run(&mut s, "setblock 8 -50 10 air");
        }
        // A sensor that reads data forgets what it heard before: here the torch that it leaves without a foothold.
        for (block, hears) in [("sculk_sensor", true), ("sculk_sensor{last_vibration_frequency:3}", false)] {
            run(&mut s, "fill 8 -50 10 8 -49 10 air strict");
            run(&mut s, "setblock 8 -50 10 stone");
            run(&mut s, "setblock 8 -49 10 torch");
            run(&mut s, &format!("setblock 8 -50 10 {block}"));
            assert_eq!(run(&mut s, "execute if block 8 -49 10 air"), "Test passed");
            let heard = run(&mut s, "data get block 8 -50 10 listener.selector.event.game_event");
            assert_eq!(heard.ends_with("\"minecraft:block_destroy\""), hears, "{block}: {heard}");
        }
        // A new crafter goes by its block, and a vault that thinks has a comparator without a floor fall.
        run(&mut s, "setblock 3 -45 1 crafter[triggered=true] strict");
        assert!(run(&mut s, "data get block 3 -45 1 triggered").ends_with(": 1"));
        run(&mut s, "setblock 5 -45 1 vault[vault_state=unlocking] strict");
        run(&mut s, "setblock 6 -45 1 stone strict");
        run(&mut s, "setblock 7 -45 1 comparator strict");
        s.run_tick();
        assert_eq!(run(&mut s, "execute if block 7 -45 1 comparator"), "Test failed");
        // A copy has heard what the first one has.
        run(&mut s, "fill 8 -50 10 8 -49 10 air strict");
        run(&mut s, "setblock 8 -50 10 stone");
        run(&mut s, "setblock 8 -49 10 torch");
        run(&mut s, "setblock 8 -50 10 sculk_sensor");
        run(&mut s, "clone 8 -50 10 8 -50 10 8 -50 14 strict");
        let heard = run(&mut s, "data get block 8 -50 14 listener.selector.event.game_event");
        assert!(heard.ends_with("\"minecraft:block_destroy\""), "{heard}");
        template::forget("flint:shelf");
    }

    /// The generator is only shown what is near a template. With all of the land before it, it
    /// would do the same: here among odd blocks of all kinds.
    #[test]
    fn templates_look_at_no_more_than_what_is_near() {
        let mut s = sim("place-near");
        run(&mut s, "forceload add -16 -16 111 111");
        run(&mut s, "forceload add 144 -16 271 111");
        let states = crate::data::blocks::registry().state_count() as u16;
        let mut rng = fastrand::Rng::with_seed(16);
        let names: Vec<String> = template::ids().into_iter().filter(|id| id.starts_with("minecraft:")).step_by(41).collect();
        assert!(names.len() > 20, "{} templates", names.len());
        let mut placed = 0;
        for name in names {
            let t = template::find(&name).unwrap();
            // (Which one of several palettes is a matter of the place.)
            if t.palettes.len() != 1 {
                continue;
            }
            let settings = template::Settings {
                mirror: [Mirror::None, Mirror::LeftRight, Mirror::FrontBack][rng.usize(..3)],
                rotation: [Rotation::None, Rotation::Cw90, Rotation::Cw180, Rotation::Ccw90][rng.usize(..4)],
                ignore_entities: true,
                ..Default::default()
            };
            let (at, strict, seed) = (P::new(rng.i32(44..52), rng.i32(-60..0), rng.i32(44..52)), rng.bool(), rng.i64(1..));
            let bb = t.bounding_box_for(&settings, at);
            let around = || {
                let (b, y) = (bb.inflated(2, 2, 2), bb.min_y.max(-58) - 2);
                (b.min_x..=b.max_x).flat_map(move |x| (y..=b.max_y).flat_map(move |y| (b.min_z..=b.max_z).map(move |z| [x, y, z])))
            };
            let odd: Vec<([i32; 3], u16)> = around().filter_map(|p| (rng.u8(..) < 60).then(|| (p, rng.u16(..states)))).collect();
            for &([x, y, z], b) in &odd {
                s.world.set_block(x, y, z, b);
                s.world.set_block(x + 160, y, z, b);
            }
            let far = P::new(at.x + 160, at.y, at.z);
            let some = s.place_template_at(&t, [at.x, at.y, at.z], settings.mirror, settings.rotation, 1.0, seed, strict, true);
            let mut rand = Random::legacy(seed);
            let flags = 2 | if strict { 816 } else { 0 };
            let settings = template::Settings { known_shape: strict, ..settings };
            let all = s.with_gen_area((bb.min_x + bb.max_x + 320) >> 5, (bb.min_z + bb.max_z) >> 5, 3, None, |l| t.place_in_world(l, far, far, &settings, &mut rand, flags));
            assert_eq!(Some(some), all, "{name}");
            placed += some as usize;
            for [x, y, z] in around() {
                let (near, whole) = (s.bs([x, y, z]), s.bs([x + 160, y, z]));
                assert_eq!(near, whole, "{name} at {at:?}, {strict}: {} at {:?}", crate::game::sim::plugins::state_string(whole), [x, y, z]);
            }
            for [x, y, z] in around() {
                s.world.set_block(x, y, z, 0);
                s.world.set_block(x + 160, y, z, 0);
            }
        }
        assert!(placed > 20, "{placed} placed");
    }

    /// A live chunk makes its worldgen heightmaps when they are first read and never
    /// updates them (`ChunkAccess.getHeightmap`, `LevelChunk.setBlockState`): what a
    /// structure reads as the ground stays what it was, whatever is built meanwhile.
    #[test]
    fn worldgen_heights_stay_as_first_read() {
        let mut s = sim("place-frozen");
        run(&mut s, "forceload add 0 0 31 31");
        let stone = crate::data::blocks::registry().block("stone").unwrap().base;
        let first = s
            .with_gen_region(0, 0, |l| {
                let h = l.height_at(Hm::WorldSurfaceWg, 5, 5);
                l.set(P::new(5, h, 5), stone, 3);
                l.set(P::new(6, h, 5), stone, 3);
                // In the same pass too: the map was made at the first read.
                assert_eq!(l.height_at(Hm::WorldSurfaceWg, 5, 5), h);
                h
            })
            .unwrap();
        assert_eq!(first, -60);
        assert_eq!(s.bs([5, -60, 5]), stone);
        let (read, beside, live, other) = s
            .with_gen_region(0, 0, |l| (l.height_at(Hm::WorldSurfaceWg, 5, 5), l.height_at(Hm::WorldSurfaceWg, 6, 5), l.height_at(Hm::WorldSurface, 5, 5), l.height_at(Hm::OceanFloorWg, 5, 5)))
            .unwrap();
        assert_eq!((read, beside), (-60, -60), "the whole chunk's map is from the first read");
        assert_eq!(live, -59, "the final heightmaps follow the blocks");
        assert_eq!(other, -59, "each worldgen map is made on its own first read");
    }

    /// `Block.canSupportCenter`: a torch stands on a fence post or a wall, also once the
    /// fence connects to a neighbour; a slab's lower half holds none.
    #[test]
    fn torches_stand_on_fence_posts() {
        let mut s = sim("place-torch");
        for (i, post) in ["oak_fence", "cobblestone_wall", "glass_pane", "iron_bars"].iter().enumerate() {
            let x = 4 + 4 * i as i32;
            run(&mut s, &format!("setblock {x} -60 4 {post}"));
            run(&mut s, &format!("setblock {x} -59 4 torch"));
            run(&mut s, &format!("setblock {} -60 4 stone", x + 1));
            assert!(run(&mut s, &format!("execute if block {x} -59 4 torch")).contains("passed"), "a torch on {post}");
        }
        // A torch checks its support only when the block below changes (`BaseTorchBlock`).
        run(&mut s, "setblock 4 -60 8 oak_slab");
        run(&mut s, "setblock 4 -59 8 torch");
        run(&mut s, "setblock 5 -59 8 stone");
        assert!(run(&mut s, "execute if block 4 -59 8 torch").contains("passed"), "a change beside it leaves the torch");
        run(&mut s, "setblock 4 -60 8 spruce_slab");
        assert!(run(&mut s, "execute if block 4 -59 8 torch").contains("failed"), "no torch on a lower slab");
    }

    /// Vanilla's shape updates are per side (`IronBarsBlock`, `WallTorchBlock.updateShape`):
    /// a bar changes only the side whose neighbour changed, and a wall torch with nothing
    /// behind it stays until that side changes. Checked against a vanilla server.
    #[test]
    fn shape_updates_change_only_the_side_that_changed() {
        let mut s = sim("place-shape-sides");
        run(&mut s, "forceload add 0 0");
        run(&mut s, "setblock 0 10 0 iron_bars[east=true,west=true]");
        run(&mut s, "setblock 1 10 0 iron_bars[east=true,west=true]");
        run(&mut s, "setblock 1 11 0 cobblestone_wall");
        for x in [0, 1] {
            let out = run(&mut s, &format!("execute if block {x} 10 0 iron_bars[east=true,west=true,north=false,south=false]"));
            assert!(out.contains("passed"), "the bar at x {x} keeps both sides: {out}");
        }
        run(&mut s, "setblock 5 10 0 wall_torch[facing=east]");
        run(&mut s, "setblock 5 11 0 stone");
        run(&mut s, "setblock 5 10 1 stone");
        assert!(run(&mut s, "execute if block 5 10 0 wall_torch").contains("passed"), "only the wall behind counts");
        run(&mut s, "setblock 4 10 0 glass");
        run(&mut s, "setblock 4 10 0 air");
        assert!(run(&mut s, "execute if block 5 10 0 air").contains("passed"), "the torch drops when its side changes");
    }
}
