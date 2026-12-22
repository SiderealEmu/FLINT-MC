//! Snow and ice from the weather, ported from vanilla 26.4.1 `ServerLevel.tickPrecipitation`:
//! still water freezes in cold biomes, snow layers pile up while it snows (up to the game
//! rule `max_snow_accumulation_height`), and cauldrons fill with rain or powder snow
//! (`CauldronBlock` / `LayeredCauldronBlock.handlePrecipitation`).

use super::update::*;
use super::*;
use crate::data::behavior::WATER;
use crate::data::blocks::{flag, registry};
use crate::world::chunk::HM_MOTION_BLOCKING;
use crate::world::worldgen::biome;

/// The overworld's sea level, as the rest of the sim uses it for temperatures.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Precip {
    None,
    Rain,
    Snow,
}

fn def(name: &str) -> u16 {
    registry().block(name).unwrap_or_else(|| panic!("no block {name}")).default
}

fn block_name(s: u16) -> &'static str {
    registry().block_of(s).name
}

fn in_tag(tag: &str, s: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(s)))
}

impl Sim {
    /// The `iceandsnow` part of `ServerLevel.tickChunk`: one try in 48 per random tick.
    pub(super) fn tick_precipitation_chunk(&mut self, cp: ChunkPos, speed: i32) {
        for _ in 0..speed {
            if fastrand::i32(0..48) == 0 {
                // Level.getBlockRandomPos (the y is unused: the heightmap decides).
                self.eng.rand_value = self.eng.rand_value.wrapping_mul(3).wrapping_add(1013904223);
                let v = self.eng.rand_value >> 2;
                self.tick_precipitation(cp.x * 16 + (v & 15), cp.z * 16 + (v >> 8 & 15));
            }
        }
    }

    /// The biome at a block of a loaded chunk.
    fn biome_at(&self, p: P) -> Option<biome::BiomeId> {
        self.world.with_loaded_chunk(ChunkPos::of_block(p[0], p[2]), |c| c.biome(p[0], p[1], p[2]))
    }

    /// `ServerLevel.tickPrecipitation`.
    pub(super) fn tick_precipitation(&mut self, x: i32, z: i32) {
        let Some(top) = self.world.with_loaded_chunk(ChunkPos::of_block(x, z), |c| c.top(HM_MOTION_BLOCKING, x, z)) else {
            return;
        };
        let top = [x, top, z];
        let below = rel(top, DOWN);
        let Some(b) = self.biome_at(top) else { return };
        if self.should_freeze(b, below) {
            self.set_and_update(below, def("ice"));
        }
        if !self.is_raining() {
            return;
        }
        let max = self.rules.int("max_snow_accumulation_height");
        if max > 0 && self.should_snow(b, top) {
            let s = self.bs(top);
            if block_name(s) == "snow" {
                let layers = kind::get_int(s, "layers");
                if layers < max.min(8) {
                    self.set_and_update(top, kind::set_int(s, "layers", layers + 1));
                }
            } else {
                self.set_and_update(top, def("snow"));
            }
        }
        let precip = precipitation_at(b, below, self.world.sea_level());
        if precip != Precip::None {
            let s = self.bs(below);
            self.handle_precipitation(s, below, precip);
        }
    }

    /// `Biome.shouldFreeze` (checking neighbours): still water under the open cold sky, not
    /// surrounded by water on all four sides, freezes.
    fn should_freeze(&self, b: biome::BiomeId, p: P) -> bool {
        if !biome::cold_enough_to_snow(b, p[0], p[1], p[2], self.world.sea_level()) {
            return false;
        }
        if !self.in_height(p[1]) || self.world.block_light(p[0], p[1], p[2]) >= 10 {
            return false;
        }
        let s = self.bs(p);
        let f = crate::game::fluid::of(s);
        if !(f.source && f.kind == WATER && kind::of(s) == Kind::Liquid) {
            return false;
        }
        let water = |q: P| crate::game::fluid::of(self.bs(q)).kind == WATER;
        !(water(rel(p, WEST)) && water(rel(p, EAST)) && water(rel(p, NORTH)) && water(rel(p, SOUTH)))
    }

    /// `Biome.shouldSnow`.
    fn should_snow(&self, b: biome::BiomeId, p: P) -> bool {
        if precipitation_at(b, p, self.world.sea_level()) != Precip::Snow {
            return false;
        }
        if !self.in_height(p[1]) || self.world.block_light(p[0], p[1], p[2]) >= 10 {
            return false;
        }
        let s = self.bs(p);
        (registry().info(s).has(flag::AIR) || block_name(s) == "snow") && self.snow_survives(p)
    }

    /// `SnowLayerBlock.canSurvive`.
    pub(super) fn snow_survives(&self, p: P) -> bool {
        let below = self.bs(rel(p, DOWN));
        if in_tag("snow_layer_cannot_survive_on", below) {
            return false;
        }
        if in_tag("snow_layer_can_survive_on", below) {
            return true;
        }
        super::fluids::face_full(below, UP) || (block_name(below) == "snow" && kind::get_int(below, "layers") == 8)
    }

    /// `Block.handlePrecipitation`: only cauldrons do anything.
    fn handle_precipitation(&mut self, s: u16, p: P, precip: Precip) {
        let hit = || match precip {
            Precip::Rain => fastrand::f32() < 0.05,
            Precip::Snow => fastrand::f32() < 0.1,
            Precip::None => false,
        };
        match block_name(s) {
            "cauldron" => {
                if hit() {
                    let to = if precip == Precip::Rain { "water_cauldron" } else { "powder_snow_cauldron" };
                    if let Some(b) = registry().block(to) {
                        self.set_and_update(p, b.default);
                        self.game_event_at(GameEvent::BlockChange, p, GameCtx::NONE);
                    }
                }
            }
            "water_cauldron" | "powder_snow_cauldron" => {
                let rain = block_name(s) == "water_cauldron";
                if hit() && kind::get_int(s, "level") != 3 && (precip == Precip::Rain) == rain {
                    let fuller = kind::set_int(s, "level", kind::get_int(s, "level") + 1);
                    self.set_and_update(p, fuller);
                    self.game_event_at(GameEvent::BlockChange, p, GameCtx::block(fuller));
                }
            }
            _ => {}
        }
    }
}

/// `Biome.getPrecipitationAt`.
fn precipitation_at(b: biome::BiomeId, p: P, sea_level: i32) -> Precip {
    if !biome::data().get(b as usize).is_some_and(|d| d.precipitation) {
        Precip::None
    } else if biome::cold_enough_to_snow(b, p[0], p[1], p[2], sea_level) {
        Precip::Snow
    } else {
        Precip::Rain
    }
}
