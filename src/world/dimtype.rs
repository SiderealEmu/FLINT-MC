//! What a dimension's type says (vanilla `DimensionType`): the rules a data pack can change
//! by replacing `dimension_type/*.json` or by giving a dimension another type. The build
//! height, sky light and the dragon fight are in `Dim`, where they are asked for all the time.

use super::dim::{Dim, PerDim};
use super::worldgen::providers::IntP;
use crate::data::blocks::registry;
use crate::game::kind;
use crate::data::items::datapack_json;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::BTreeMap;

pub struct DimType {
    /// The whole file.
    pub json: Value,
    pub has_ceiling: bool,
    pub fixed_time: bool,
    /// The world clock (its place in `envattr::clocks`) `/time` and sleeping go by.
    pub clock: Option<usize>,
    pub logical_height: i32,
    pub coordinate_scale: f64,
    /// The blocks fire never burns out on.
    infiniburn: Blocks,
    pub ambient_light: f32,
    pub monster_block_light_limit: i32,
    /// `monster_spawn_light_level`.
    pub monster_light: IntP,
}

enum Blocks {
    /// Without `minecraft:`.
    Tag(String),
    /// By the numbers of their kinds.
    These(Vec<u16>),
}

impl DimType {
    fn parse(json: Value) -> DimType {
        let num = |k: &str, d: f64| json.get(k).and_then(Value::as_f64).unwrap_or(d);
        let flag = |k: &str| json.get(k).and_then(Value::as_bool).unwrap_or(false);
        let short = |s: &str| s.strip_prefix("minecraft:").unwrap_or(s).to_string();
        let block = |v: &Value| Some(kind::block(registry().block(&short(v.as_str()?))?.default));
        let infiniburn = match &json["infiniburn"] {
            Value::String(s) if s.starts_with('#') => Blocks::Tag(short(&s[1..])),
            Value::Array(l) => Blocks::These(l.iter().filter_map(block).collect()),
            v => Blocks::These(block(v).into_iter().collect()),
        };
        DimType {
            has_ceiling: flag("has_ceiling"),
            fixed_time: flag("has_fixed_time"),
            clock: json.get("default_clock").and_then(Value::as_str).and_then(crate::game::envattr::clock_by_id),
            logical_height: num("logical_height", 384.0) as i32,
            coordinate_scale: num("coordinate_scale", 1.0),
            infiniburn,
            ambient_light: num("ambient_light", 0.0) as f32,
            monster_block_light_limit: num("monster_spawn_block_light_limit", 0.0) as i32,
            monster_light: IntP::parse(&json["monster_spawn_light_level"]).unwrap_or(IntP::Const(0)),
            json,
        }
    }

    /// The ids of the timelines the dimension goes by, in the order that counts: `timelines`
    /// is an id, a tag or a list of ids.
    pub fn timelines(&self) -> Vec<String> {
        let full = crate::data::start_files::full;
        match self.json.get("timelines") {
            Some(Value::String(s)) if s.starts_with('#') => crate::data::start_files::tag_ids("timeline", s).unwrap_or_default().iter().map(|id| full(id)).collect(),
            Some(Value::String(s)) => vec![full(s)],
            Some(Value::Array(l)) => l.iter().filter_map(Value::as_str).map(full).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether fire burns for ever on a block state.
    pub fn burns_forever(&self, state: u16) -> bool {
        match &self.infiniburn {
            Blocks::Tag(t) => crate::data::items::tags().block(t).is_some_and(|t| t.contains(kind::block(state))),
            Blocks::These(l) => l.contains(&kind::block(state)),
        }
    }

    pub fn attribute_of<'a>(json: &'a Value, name: &str) -> Option<&'a Value> {
        let a = json.get("attributes")?;
        a.get(format!("minecraft:{name}")).or_else(|| a.get(name))
    }
}

/// The id of a dimension's type, without `minecraft:`.
pub fn id(d: Dim) -> &'static str {
    d.type_id()
}

pub fn get(d: Dim) -> &'static DimType {
    static TYPES: PerType<DimType> = PerType::new();
    TYPES.get(d, |d| DimType::parse(datapack_json(&format!("dimension_type/{}", id(d))).unwrap_or_default()))
}

/// Something worked out once for each type a dimension can have, however many dimensions have
/// it and come and go. (The End itself is kept apart: it has no weather, whatever its type.)
pub struct PerType<T: 'static> {
    by_dim: PerDim<&'static T>,
    known: Mutex<BTreeMap<(&'static str, bool), &'static T>>,
}

impl<T: Send + Sync> PerType<T> {
    pub const fn new() -> Self {
        PerType { by_dim: PerDim::new(), known: Mutex::new(BTreeMap::new()) }
    }

    #[inline]
    pub fn get(&self, d: Dim, make: impl FnOnce(Dim) -> T) -> &'static T {
        self.by_dim.get(d, |d| {
            let key = (id(d), d == Dim::End);
            let have = self.known.lock().get(&key).copied();
            // (Making one may ask for things of the same kind.)
            have.unwrap_or_else(|| {
                let made = &*Box::leak(Box::new(make(d)));
                self.known.lock().entry(key).or_insert(made)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanillas_types() {
        let [o, n, e] = [Dim::Overworld, Dim::Nether, Dim::End].map(get);
        let day = |t: &DimType| t.timelines().contains(&"minecraft:day".to_string());
        assert_eq!((day(o), day(n), day(e)), (true, false, false));
        assert_eq!((o.fixed_time, n.fixed_time, e.fixed_time), (false, true, true));
        assert_eq!((o.logical_height, n.logical_height, e.logical_height), (384, 128, 256));
        assert_eq!((o.coordinate_scale, n.coordinate_scale, e.coordinate_scale), (1.0, 8.0, 1.0));
        assert!(!o.has_ceiling && n.has_ceiling && !e.has_ceiling);
        assert!(matches!((&o.monster_light, &n.monster_light, &e.monster_light), (IntP::Uniform(0, 7), IntP::Const(7), IntP::Const(15))));
        assert_eq!((o.monster_block_light_limit, n.monster_block_light_limit), (0, 15));
        assert_eq!((o.ambient_light, n.ambient_light, e.ambient_light), (0.0, 0.1, 0.25));
        let burns = |b: &str| [o, n, e].map(|t| t.burns_forever(registry().block(b).unwrap().default));
        assert_eq!((burns("netherrack"), burns("bedrock"), burns("stone")), ([true; 3], [false, false, true], [false; 3]));
    }
}
