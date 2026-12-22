//! What a dimension's type says (vanilla `DimensionType`): the rules a data pack can change
//! by replacing `dimension_type/*.json` or by giving a dimension another type. The build
//! height, sky light and the dragon fight are in `Dim`, where they are asked for all the time.

use super::dim::Dim;
use crate::data::items::datapack_json;
use serde_json::Value;
use std::sync::OnceLock;

pub struct DimType {
    /// The whole file.
    pub json: Value,
    pub has_ceiling: bool,
    pub fixed_time: bool,
    /// The world clock (an index into `game::time::CLOCKS`) `/time` and sleeping go by.
    pub clock: Option<usize>,
    /// The type has the `minecraft:day` timeline: the sky and what follows it go by the
    /// overworld's clock.
    pub day: bool,
    pub logical_height: i32,
    pub coordinate_scale: f64,
    /// The block tag (without `minecraft:`) fire never burns out on.
    pub infiniburn: String,
    pub ambient_light: f32,
    pub monster_block_light_limit: i32,
    /// `monster_spawn_light_level` as an inclusive range.
    pub monster_light: (i32, i32),
    pub sky_light_level: f32,
    pub water_evaporates: bool,
    pub fast_lava: bool,
    pub piglins_zombify: bool,
    pub snow_golem_melts: bool,
    pub can_start_raid: bool,
    pub portal_piglins: bool,
}

impl DimType {
    fn parse(json: Value) -> DimType {
        let num = |k: &str, d: f64| json.get(k).and_then(Value::as_f64).unwrap_or(d);
        let flag = |k: &str| json.get(k).and_then(Value::as_bool).unwrap_or(false);
        let light = &json["monster_spawn_light_level"];
        let bound = |k: &str| light.get(k).and_then(Value::as_i64).unwrap_or(0) as i32;
        let monster_light = match light.as_i64() {
            Some(v) => (v as i32, v as i32),
            None if light.get("value").is_some() => (bound("value"), bound("value")),
            None => (bound("min_inclusive"), bound("max_inclusive")),
        };
        let is = |k: &str, d: bool| Self::attribute_of(&json, k).and_then(Value::as_bool).unwrap_or(d);
        let infiniburn = json["infiniburn"].as_str().unwrap_or("").trim_start_matches('#');
        DimType {
            has_ceiling: flag("has_ceiling"),
            fixed_time: flag("has_fixed_time"),
            clock: json.get("default_clock").and_then(Value::as_str).and_then(|c| crate::game::time::CLOCKS.iter().position(|n| n.strip_prefix("minecraft:") == Some(c.strip_prefix("minecraft:").unwrap_or(c)))),
            day: Self::has_timeline(&json, "day"),
            logical_height: num("logical_height", 384.0) as i32,
            coordinate_scale: num("coordinate_scale", 1.0),
            infiniburn: infiniburn.strip_prefix("minecraft:").unwrap_or(infiniburn).to_string(),
            ambient_light: num("ambient_light", 0.0) as f32,
            monster_block_light_limit: num("monster_spawn_block_light_limit", 0.0) as i32,
            monster_light,
            sky_light_level: Self::attribute_of(&json, "gameplay/sky_light_level").and_then(Value::as_f64).unwrap_or(15.0) as f32,
            water_evaporates: is("gameplay/water_evaporates", false),
            fast_lava: is("gameplay/fast_lava", false),
            piglins_zombify: is("gameplay/piglins_zombify", true),
            snow_golem_melts: is("gameplay/snow_golem_melts", false),
            can_start_raid: is("gameplay/can_start_raid", true),
            portal_piglins: is("gameplay/nether_portal_spawns_piglin", false),
            json,
        }
    }

    /// Whether a timeline (without `minecraft:`) is among the type's `timelines`: an id, a tag
    /// or a list of ids.
    fn has_timeline(json: &Value, name: &str) -> bool {
        let is = |id: &str| id.strip_prefix("minecraft:").unwrap_or(id) == name;
        match json.get("timelines") {
            Some(Value::String(s)) if s.starts_with('#') => crate::data::start_files::tag_ids("timeline", s).is_some_and(|l| l.iter().any(|id| is(id))),
            Some(Value::String(s)) => is(s),
            Some(Value::Array(l)) => l.iter().filter_map(Value::as_str).any(is),
            _ => false,
        }
    }

    pub fn attribute_of<'a>(json: &'a Value, name: &str) -> Option<&'a Value> {
        let a = json.get("attributes")?;
        a.get(format!("minecraft:{name}")).or_else(|| a.get(name))
    }

    /// An environment attribute the type sets ("gameplay/bed_rule").
    pub fn attribute(&self, name: &str) -> Option<&Value> {
        Self::attribute_of(&self.json, name)
    }
}

/// The dimensions' types where they are not vanilla's, as the world opened with them.
static IDS: OnceLock<Vec<String>> = OnceLock::new();

/// Settle which types the dimensions have (by id, without `minecraft:`), before anything
/// asks for them.
pub fn install(ids: Vec<String>) {
    let _ = IDS.set(ids);
}

/// The id of a dimension's type, without `minecraft:`.
pub fn id(d: Dim) -> &'static str {
    match IDS.get() {
        Some(ids) => &ids[d.index()],
        None => d.key().trim_start_matches("minecraft:"),
    }
}

pub fn get(d: Dim) -> &'static DimType {
    static TYPES: OnceLock<Vec<DimType>> = OnceLock::new();
    &TYPES.get_or_init(|| Dim::every().map(|d| DimType::parse(datapack_json(&format!("dimension_type/{}", id(d))).unwrap_or_default())).collect())[d.index()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanillas_types() {
        let [o, n, e] = [Dim::Overworld, Dim::Nether, Dim::End].map(get);
        assert_eq!((o.day, n.day, e.day), (true, false, false));
        assert_eq!((o.fixed_time, n.fixed_time, e.fixed_time), (false, true, true));
        assert_eq!((o.portal_piglins, n.portal_piglins, e.portal_piglins), (true, false, false));
        assert_eq!((o.logical_height, n.logical_height, e.logical_height), (384, 128, 256));
        assert_eq!((o.coordinate_scale, n.coordinate_scale, e.coordinate_scale), (1.0, 8.0, 1.0));
        assert!(!o.has_ceiling && n.has_ceiling && !e.has_ceiling);
        assert_eq!((o.monster_light, n.monster_light, e.monster_light), ((0, 7), (7, 7), (15, 15)));
        assert_eq!((o.monster_block_light_limit, n.monster_block_light_limit), (0, 15));
        assert_eq!((o.ambient_light, n.ambient_light, e.ambient_light), (0.0, 0.1, 0.25));
        assert_eq!((o.sky_light_level, n.sky_light_level), (15.0, 4.0));
        assert_eq!([o, n, e].map(|t| t.infiniburn.as_str()), ["infiniburn_overworld", "infiniburn_nether", "infiniburn_end"]);
        for t in [o, e] {
            assert!(!t.water_evaporates && !t.fast_lava && t.piglins_zombify && !t.snow_golem_melts && t.can_start_raid);
        }
        assert!(n.water_evaporates && n.fast_lava && !n.piglins_zombify && n.snow_golem_melts && !n.can_start_raid);
    }
}
