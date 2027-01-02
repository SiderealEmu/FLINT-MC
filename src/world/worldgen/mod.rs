//! Vanilla terrain generation, ported from 26.4.1 so the same seed gives the same world.

pub mod aquifer;
#[cfg(test)]
pub(crate) mod bench;
pub mod biome;
pub mod blend;
mod bound;
pub mod carver;
mod cells;
mod column;
pub mod df;
pub mod edges;
pub mod far;
pub mod feature;
pub mod interval;
pub mod layers;
pub mod material;
pub mod mth;
mod nearest;
pub mod noise;
pub mod own;
pub mod own_biomes;
mod own_ground;
pub mod providers;
pub mod rand;
pub mod router;
pub mod sampler;
pub mod spline;
pub mod structure;
pub mod terrain;
pub mod upscale;
pub mod volume;
pub mod waters;
pub mod zoom;

/// Whether Flint can use every world generation file the data packs brought: (registry, id,
/// what is wrong) for each it cannot. Reads each file the way the generator does. The format of data
/// packs' files is known to be right (`data::entry_check`), that of plugins' only so far as it is
/// asked for here.
pub fn check_packs() -> Vec<(&'static str, String, String)> {
    use crate::data::blocks::{MAX_BIOMES, registry};
    use crate::data::start_files::{entries, ids};
    use serde_json::Value;
    let mut out: Vec<(&'static str, String, String)> = Vec::new();
    let mut check = |reg: &'static str, f: &mut dyn FnMut(&str, &Value) -> Result<(), String>| {
        for (id, v) in entries(reg) {
            if let Err(e) = f(id, &v) {
                out.push((reg, id.to_string(), e));
            }
        }
    };
    let vanilla = |id: &str| crate::vanilla::datapack().contains(&format!("worldgen/biome/{id}"));
    let new_biomes = ids("worldgen/biome").filter(|id| !vanilla(id)).count();
    let old_biomes = crate::vanilla::datapack().names().filter(|n| n.starts_with("worldgen/biome/")).count();
    if old_biomes + new_biomes > MAX_BIOMES {
        check("worldgen/biome", &mut |id, _| if registry().biome(id).is_some() { Ok(()) } else { Err(format!("a world can have {MAX_BIOMES} biomes at most")) });
        return out;
    }
    let mut loader = df::Loader::default();
    check("worldgen/noise", &mut |id, _| loader.noise(id).map(|_| ()));
    check("worldgen/density_function", &mut |id, _| loader.named(id).map(|_| ()));
    // A generator compiles its noise settings, the material rules among them.
    let fixed = || biome::Source::Fixed(0);
    check("worldgen/noise_settings", &mut |id, v| {
        let int = |k: &str| v.get("noise").and_then(|n| n.get(k)).and_then(|x| providers::Whole::whole(x)).ok_or_else(|| format!("No key {k}"));
        let (min_y, height) = (int("min_y")?, int("height")?);
        if height < 0 || height % 16 != 0 || min_y % 16 != 0 {
            return Err("min_y and height have to be multiples of 16".into());
        }
        terrain::Generator::new(id, fixed(), 0, super::min_y(), super::height()).map(|_| ())
    });
    if ids("worldgen/material_rule").next().is_some() || ids("worldgen/material_condition").next().is_some() {
        match terrain::Generator::new("overworld", fixed(), 0, super::min_y(), super::height()) {
            Ok(g) => {
                let rule = |v: Value| {
                    let mut l = df::Loader::default();
                    material::Rules::new(&g.rs, &mut l, &v, g.settings.sea_level, g.settings.anchors()).map(|_| ())
                };
                check("worldgen/material_rule", &mut |id, _| rule(Value::from(id)));
                check("worldgen/material_condition", &mut |id, _| {
                    rule(serde_json::json!({"type": "minecraft:condition", "if_true": id, "then_run": {"type": "minecraft:sequence", "sequence": []}}))
                });
            }
            Err(e) => check("worldgen/material_rule", &mut |_, _| Err(e.clone())),
        }
    }
    check("worldgen/carver", &mut |_, v| carver::Carver::parse(v).map(|_| ()));
    check("worldgen/block_state_provider", &mut |id, _| feature::state::provider_ref(id).map(|_| ()));
    let known_types = feature::unported_types();
    check("worldgen/feature", &mut |id, _| {
        feature::configured_ref(id)?;
        feature::unported_types().iter().find(|t| !known_types.contains(t)).map_or(Ok(()), |t| Err(format!("unknown feature type {t}")))
    });
    check("worldgen/placed_feature", &mut |id, _| feature::placed_ref(id).map(|_| ()));
    check("worldgen/processor_list", &mut |id, _| structure::template::processor_list(&Value::from(id)).map(|_| ()));
    check("worldgen/template_pool", &mut |id, _| structure::jigsaw::check_pool(id));
    check("worldgen/structure", &mut |_, v| structure::check_def(v));
    check("worldgen/structure_set", &mut |_, v| structure::check_set(v));
    check("worldgen/biome", &mut |id, v| biome::check(id, v));
    check("worldgen/multi_noise_biome_source_parameter_list", &mut |_, v| super::dimgen::check_parameter_list(v));
    check("worldgen/world_preset", &mut |_, v| super::dimgen::check_preset(v));
    check("dimension", &mut |_, v| super::dimgen::parse_stem(v).map(|_| ()));
    out
}
