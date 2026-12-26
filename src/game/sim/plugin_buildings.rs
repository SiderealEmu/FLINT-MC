//! Whole buildings that plugins copy, put down and keep (plugin API 0.94). Reading and writing the
//! files of other programs needs no world: src/plugin/buildings.rs.

use super::plugin_templates::{mirrored, own, turned};
use super::*;
use crate::plugin as pl;
use crate::plugin::buildings;
use crate::world::worldgen::feature::level::P;
use crate::world::worldgen::structure::template;

/// How many blocks a building may have that becomes a template.
const TEMPLATE_MOST: usize = 1 << 20;

impl Sim {
    pub(super) fn plug_copy_building(&mut self, from: pl::BlockPos, to: pl::BlockPos, entities: bool) -> Result<pl::Building, String> {
        let area = self.plug_read_blocks(from, to)?;
        let lo = [from.x.min(to.x), from.y.min(to.y), from.z.min(to.z)];
        let mut living = Vec::new();
        if entities {
            for e in self.things_in(lo, [area.width as i32, area.height as i32, area.depth as i32], false) {
                let mut data = e.nbt;
                for own in ["UUID", "Pos"] {
                    data.remove(own);
                }
                let [x, y, z] = e.pos;
                living.push(pl::BuildingEntity { x, y, z, data: super::plugins::snbt(data) });
            }
        }
        Ok(pl::Building { area, entities: living, offset: (0, 0, 0), name: String::new(), author: String::new(), unknown: Vec::new() })
    }

    pub(super) fn plug_place_building(&mut self, at: pl::BlockPos, b: &pl::Building, how: pl::AreaPlacing) -> Result<u32, String> {
        let living = buildings::only_living(b)?;
        let changed = self.plug_set_blocks(at, &b.area, how)?;
        if !b.entities.is_empty() {
            let pos = self.plug_block(at)?;
            let (mirror, rotation) = (mirrored(how.mirror), turned(how.turn));
            // (A template is turned about its corner: this one goes where the blocks went.)
            let bb = living.bounding_box_for(&template::Settings { mirror, rotation, ..Default::default() }, P::new(0, 0, 0));
            self.place_template_at(&living, [pos[0] - bb.min_x, pos[1] - bb.min_y, pos[2] - bb.min_z], mirror, rotation, 1.0, 0, false, false);
        }
        Ok(changed)
    }
}

pub(super) fn save(plugin: &str, name: &str, b: &pl::Building) -> Result<(), String> {
    let (id, _) = own(plugin, name)?;
    if b.area.blocks.len() > TEMPLATE_MOST {
        return Err(format!("{} blocks are too many for a template: at most {TEMPLATE_MOST}", b.area.blocks.len()));
    }
    template::store(&id, buildings::understood(b)?.template());
    if template::save(&id) { Ok(()) } else { Err(format!("cannot write {id} into the world's folder")) }
}
