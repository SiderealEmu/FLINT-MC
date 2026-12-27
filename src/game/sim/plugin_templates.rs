//! Pieces of land kept as templates, and the land's own things put down, for plugins (plugin API
//! 0.66): what `/place`, structure blocks and bone meal do.

use super::plugins::state_string;
use super::*;
use crate::data::blocks::flag;
use crate::data::start_files::full;
use crate::plugin::{self as pl, own_names};
use crate::world::worldgen::feature::{
    self,
    level::{P, block_index},
};
use crate::world::worldgen::structure;
use crate::world::worldgen::structure::piece::{Mirror, Rotation, mirror_state, rotate_state};
use crate::world::worldgen::structure::template::{self, Template};

/// How long the side of a box to save may be, as with a structure block.
const SIDE_MAX: i32 = 48;

fn find(id: &str) -> Result<Arc<Template>, String> {
    // (`stall` is the plugin's own `shop:stall`, unless the game has one of that name.)
    template::find(&own_names::template(id)).ok_or_else(|| format!("there is no template {}", full(id)))
}

pub(super) fn turned(turn: pl::TemplateTurn) -> Rotation {
    match turn {
        pl::TemplateTurn::None => Rotation::None,
        pl::TemplateTurn::Right => Rotation::Cw90,
        pl::TemplateTurn::Around => Rotation::Cw180,
        pl::TemplateTurn::Left => Rotation::Ccw90,
    }
}

pub(super) fn mirrored(mirror: pl::TemplateMirror) -> Mirror {
    match mirror {
        pl::TemplateMirror::None => Mirror::None,
        pl::TemplateMirror::LeftRight => Mirror::LeftRight,
        pl::TemplateMirror::FrontBack => Mirror::FrontBack,
    }
}

pub(super) fn size(id: &str) -> Result<pl::Vec3, String> {
    let s = find(id)?.size;
    Ok(pl::Vec3 { x: s.x as f64, y: s.y as f64, z: s.z as f64 })
}

pub(super) fn blocks(id: &str, turn: pl::TemplateTurn, mirror: pl::TemplateMirror) -> Result<Vec<(pl::BlockPos, String)>, String> {
    let (t, r, m) = (find(id)?, turned(turn), mirrored(mirror));
    let list = t.palettes.first();
    let (n, most) = (list.map_or(0, |l| l.len()), SIDE_MAX.pow(3) as usize);
    if n > most {
        return Err(format!("{} has {n} blocks: {most} is the most that can be told", full(id)));
    }
    let nothing = block_index("structure_void");
    let there = list.into_iter().flat_map(|l| l.iter()).filter(|b| crate::data::blocks::registry().block_index(b.state) != nothing);
    let told = there.map(|b| {
        let p = template::transform(b.pos, m, r, P::new(0, 0, 0));
        (pl::BlockPos { dimension: pl::Dimension::Overworld, x: p.x, y: p.y, z: p.z }, state_string(rotate_state(mirror_state(b.state, m), r)))
    });
    Ok(told.collect())
}

/// The id of a template of a plugin's own, and its file.
pub(super) fn own(plugin: &str, name: &str) -> Result<(String, std::path::PathBuf), String> {
    let id = format!("{plugin}:{name}");
    let file = template::generated_path(&id).filter(|_| !name.is_empty()).ok_or_else(|| format!("\"{name}\" is no name for a template: lowercase letters, digits, - _ . and /, up to 236 letters between two /"))?;
    Ok((id, file))
}

pub(super) fn remove(plugin: &str, name: &str) -> Result<bool, String> {
    let (id, file) = own(plugin, name)?;
    if !file.is_file() {
        return Ok(false);
    }
    std::fs::remove_file(&file).map_err(|e| format!("cannot remove {id}: {e}"))?;
    template::forget(&id);
    Ok(true)
}

/// What the player of `/place` would read, for a plugin.
fn why(key: &'static str) -> String {
    match key {
        "argument.pos.unloaded" => "the land there is not loaded".into(),
        _ => "it cannot stand there".into(),
    }
}

impl Sim {
    /// Whether every chunk a box touches is loaded.
    pub(super) fn all_loaded(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        (lo[2] >> 4..=hi[2] >> 4).all(|z| (lo[0] >> 4..=hi[0] >> 4).all(|x| self.world.is_loaded(ChunkPos { x, z })))
    }

    pub(super) fn plug_place_template(&mut self, id: &str, at: pl::BlockPos, how: pl::TemplatePlacing) -> Result<(), String> {
        let t = find(id)?;
        if !(0.0..=1.0).contains(&how.integrity) {
            return Err(format!("integrity is 0.0 to 1.0, not {}", how.integrity));
        }
        let pos = self.plug_block(at)?;
        let (mirror, rotation) = (mirrored(how.mirror), turned(how.turn));
        let bb = t.bounding_box_for(&template::Settings { mirror, rotation, ..Default::default() }, P::new(pos[0], pos[1], pos[2]));
        if !self.all_loaded([bb.min_x, 0, bb.min_z], [bb.max_x, 0, bb.max_z]) {
            return Err(why("argument.pos.unloaded"));
        }
        // (Nothing at all of it is what was asked for, too.)
        if self.place_template_at(&t, pos, mirror, rotation, how.integrity, 0, false, !how.entities) || how.integrity < 1.0 {
            Ok(())
        } else {
            Err(format!("{} is empty", full(id)))
        }
    }

    pub(super) fn plug_save_template(&mut self, plugin: &str, name: &str, from: pl::BlockPos, to: pl::BlockPos, entities: bool) -> Result<(), String> {
        let (id, _) = own(plugin, name)?;
        if from.dimension != to.dimension {
            return Err("the two corners are in different dimensions".into());
        }
        let (a, b) = (self.plug_block(from)?, self.plug_block(to)?);
        let lo: [i32; 3] = std::array::from_fn(|i| a[i].min(b[i]));
        let hi: [i32; 3] = std::array::from_fn(|i| a[i].max(b[i]));
        let size: [i32; 3] = std::array::from_fn(|i| hi[i] - lo[i] + 1);
        if size.iter().any(|&s| s > SIDE_MAX) {
            return Err(format!("a box of {} x {} x {} blocks: {SIDE_MAX} a side is the most", size[0], size[1], size[2]));
        }
        if !self.all_loaded(lo, hi) {
            return Err(why("argument.pos.unloaded"));
        }
        let t = self.template_from_world(lo, size, entities, "", block_index("structure_void"));
        template::store(&id, t);
        if template::save(&id) { Ok(()) } else { Err(format!("cannot write {id} into the world's folder")) }
    }

    pub(super) fn plug_place_feature(&mut self, id: &str, at: pl::BlockPos) -> Result<(), String> {
        let id = &*own_names::own(id, |n| crate::data::items::datapack_json(&format!("worldgen/feature/{}", n.strip_prefix("minecraft:").unwrap_or(n))).is_some());
        let f = feature::configured_ref(id).map_err(|_| format!("there is no feature {}", full(id)))?;
        let pos = self.plug_block(at)?;
        self.grow_feature(&*f, pos).map_err(why)
    }

    pub(super) fn plug_place_structure(&mut self, id: &str, at: pl::BlockPos) -> Result<(), String> {
        let id = &*own_names::own(id, |n| structure::registry().def(n).is_some());
        let d = structure::registry().def(id).ok_or_else(|| {
            if find(id).is_ok() {
                return format!("{id} is a template and not a structure: `place-template` places it");
            }
            crate::plugin::near::of("structure", &full(id), "worldgen/structure")
        })?;
        let pos = self.plug_block(at)?;
        self.build_structure(d, pos).map_err(why)
    }

    /// One of the turns that blocks get by lot (`BlockState.randomTick`).
    pub(super) fn plug_random_tick(&mut self, at: pl::BlockPos) -> bool {
        let Ok(p) = self.plug_block(at) else { return false };
        let state = self.world.get_block(p[0], p[1], p[2]);
        let turns = registry().info(state).has(flag::RANDOM_TICKS);
        if turns {
            self.random_tick(state, p);
        }
        turns
    }

    pub(super) fn plug_bone_meal(&mut self, at: pl::BlockPos) -> bool {
        let Ok(p) = self.plug_block(at) else { return false };
        let used = self.grow_crop(p) || self.grow_water_plant(p, None);
        if used {
            self.bonemeal_particles(p);
        }
        used
    }
}
