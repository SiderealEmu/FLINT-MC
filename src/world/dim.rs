//! Dimensions (vanilla `LevelStem` keys): the overworld, the Nether, the End, and those data
//! packs add (`dimension/*.json`).
//!
//! Every dimension's chunks use the same storage (`world::min_y` and `world::height`): 24
//! sections from y -64 to 320, or more where a data pack's dimension reaches further. A
//! dimension's own build range is a window into that storage; the sections outside it stay
//! empty. Disk and network formats only ever see the window.

use serde_json::Value;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// A dimension: its place in the list of the world's dimensions, which is settled as the
/// world opens. Vanilla's three always come first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Dim(u8);

/// What is settled about a dimension as the world opens.
#[derive(Clone, Debug, PartialEq)]
struct Info {
    key: &'static str,
    min_y: i32,
    height: i32,
    skylight: bool,
    /// `has_ender_dragon_fight`.
    dragon: bool,
    /// Which of vanilla's three it looks like on Bedrock.
    bedrock: Bedrock,
    /// On Bedrock it is a dimension of its own (since 1.26.30 a server can have some), with
    /// this id, these lowest and highest blocks, and clouds at this height.
    custom: Option<Custom>,
    /// The world has it: one can be made without the Nether or the End.
    there: bool,
}

/// A dimension of a server's own, as Bedrock clients are told about it (`DimensionData`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Custom {
    pub id: i32,
    pub min_y: i32,
    pub height: i32,
    pub clouds: Option<i32>,
}

impl Custom {
    /// Mojang's server numbers them from here.
    const FIRST: i32 = 1000;
    /// Bedrock's dimensions stay between -512 and 512.
    const REACH: i32 = 512;

    /// The dimension with id `id` and a build range, as much of it as Bedrock can show.
    fn new(id: i32, min_y: i32, height: i32, ty: &Value) -> Option<Custom> {
        let (low, high) = (min_y.max(-Self::REACH), (min_y + height).min(Self::REACH));
        let look = |k: &str| super::dimtype::DimType::attribute_of(ty, k);
        // Clouds nobody could see (no colour, or one with no opacity) are none.
        let seen = look("visual/cloud_color").is_some_and(|c| c.as_str().is_none_or(|c| !(c.len() == 9 && c.starts_with("#00"))));
        let clouds = seen.then(|| look("visual/cloud_height").and_then(Value::as_f64).unwrap_or(192.33).clamp(-512.0, 512.0) as i32);
        (low < high).then_some(Custom { id, min_y: low, height: high - low, clouds })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bedrock {
    Overworld = 0,
    Nether = 1,
    End = 2,
}

static VANILLA: [Info; 3] = [
    Info { key: "minecraft:overworld", min_y: -64, height: 384, skylight: true, dragon: false, bedrock: Bedrock::Overworld, custom: None, there: true },
    Info { key: "minecraft:the_nether", min_y: 0, height: 256, skylight: false, dragon: false, bedrock: Bedrock::Nether, custom: None, there: true },
    Info { key: "minecraft:the_end", min_y: 0, height: 256, skylight: true, dragon: true, bedrock: Bedrock::End, custom: None, there: true },
];

/// The world's dimensions, where they are not just vanilla's as vanilla has them.
static OWN: OnceLock<Vec<Info>> = OnceLock::new();

fn infos() -> &'static [Info] {
    OWN.get().map_or(&VANILLA, |v| v)
}

/// The build range a dimension type gives. Vanilla's rules for it (-2032 to 2032 at the most,
/// whole sections) are checked with the pack's other files (`DimensionType`'s constructor).
pub fn build_range(ty: &Value) -> Result<(i32, i32), String> {
    let num = |k: &str| ty.get(k).and_then(Value::as_i64).map(|v| v as i32).ok_or_else(|| format!("its dimension type has no {k}"));
    Ok((num("min_y")?, num("height")?))
}

impl Info {
    fn new(at: usize, key: &str, ty: &Value, there: bool) -> Result<Info, String> {
        let flag = |k: &str| ty.get(k).and_then(Value::as_bool).unwrap_or(false);
        let (min_y, height) = build_range(ty)?;
        let skylight = flag("has_skylight");
        let known = VANILLA.iter().find(|i| i.key == key);
        // The sky decides which of its three dimensions it is like, as long as the blocks fit
        // into it. A Bedrock dimension of a server's own always has the overworld's sky, so
        // only what looks like the overworld becomes one.
        let fits = |top: i32| min_y >= 0 && min_y + height <= top;
        let skybox = ty.get("skybox").and_then(Value::as_str).unwrap_or("overworld");
        let bedrock = match known {
            Some(k) if k.bedrock != Bedrock::End || fits(256) => k.bedrock,
            _ if skybox == "end" && fits(256) => Bedrock::End,
            _ if skybox == "none" && !skylight && ty.get("logical_height").and_then(Value::as_i64).unwrap_or(384) <= 128 && min_y == 0 => Bedrock::Nether,
            _ => Bedrock::Overworld,
        };
        let own = known.is_none() && bedrock == Bedrock::Overworld;
        let custom = own.then(|| Custom::new(Custom::FIRST + at.saturating_sub(VANILLA.len()) as i32, min_y, height, ty)).flatten();
        let key = known.map_or_else(|| &*Box::leak(key.to_string().into_boxed_str()), |k| k.key);
        Ok(Info { key, min_y, height, skylight, dragon: flag("has_ender_dragon_fight"), bedrock, custom, there })
    }
}

/// Settle the world's dimensions, before anything asks about them.
pub fn install(dims: &[super::dimgen::Listed]) -> Result<(), String> {
    let list = dims.iter().enumerate().map(|(i, l)| Info::new(i, &l.key, &l.ty, l.there).map_err(|e| format!("{}: {e}", l.key))).collect::<Result<Vec<_>, _>>()?;
    if list.len() > u8::MAX as usize {
        return Err(format!("{} dimensions are more than Flint can run", list.len()));
    }
    if list != VANILLA {
        let low = list.iter().map(|i| i.min_y).min().unwrap_or(0);
        let high = list.iter().map(|i| i.min_y + i.height).max().unwrap_or(0);
        super::make_room(low, high);
        let _ = OWN.set(list);
    }
    Ok(())
}

impl std::fmt::Debug for Dim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.key())
    }
}

#[allow(non_upper_case_globals)]
impl Dim {
    pub const Overworld: Dim = Dim(0);
    pub const Nether: Dim = Dim(1);
    pub const End: Dim = Dim(2);
}

impl Dim {
    #[inline]
    fn info(self) -> &'static Info {
        &infos()[self.0 as usize]
    }

    /// The dimension's id (`minecraft:the_nether`...).
    pub fn key(self) -> &'static str {
        self.info().key
    }

    /// From an id, with or without the namespace, or a pre-1.16 numeric id (0, -1, 1).
    pub fn from_key(s: &str) -> Option<Dim> {
        match s {
            "0" => Some(Dim::Overworld),
            "-1" => Some(Dim::Nether),
            "1" => Some(Dim::End),
            _ => {
                let found = |k: &str| k == s || k.strip_prefix("minecraft:") == Some(s);
                infos().iter().position(|i| found(i.key)).map(|i| Dim(i as u8))
            }
        }
        .filter(|d| d.there())
    }

    /// Every dimension the world has, in vanilla's tick order.
    pub fn all() -> impl DoubleEndedIterator<Item = Dim> + Clone {
        Dim::every().filter(|d| d.there())
    }

    /// `all`, with those of vanilla's three the world was made without: what tables by
    /// `index` are made for.
    pub fn every() -> impl DoubleEndedIterator<Item = Dim> + ExactSizeIterator + Clone {
        (0..infos().len()).map(|i| Dim(i as u8))
    }

    /// Whether the world has the dimension: it always has the overworld, and the Nether and
    /// the End unless the world preset it was made with has none.
    pub fn there(self) -> bool {
        self.info().there
    }

    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }

    /// Whether this is one of vanilla's three.
    pub fn is_vanilla(self) -> bool {
        self.index() < VANILLA.len()
    }

    /// `Level.canHaveWeather`.
    pub fn has_weather(self) -> bool {
        self.has_skylight() && !super::dimtype::get(self).has_ceiling && self != Dim::End
    }

    /// The one of vanilla's three it is shown as to those who only know these.
    pub fn looks_like(self) -> Dim {
        match self.info().bedrock {
            Bedrock::Overworld => Dim::Overworld,
            Bedrock::Nether => Dim::Nether,
            Bedrock::End => Dim::End,
        }
    }

    /// The Bedrock dimension it is shown as: one of the client's three, or one of the
    /// server's own (`bedrock_custom`).
    pub fn bedrock_id(self) -> i32 {
        self.info().custom.map_or(self.info().bedrock as i32, |c| c.id)
    }

    /// What Bedrock clients are told of it, if it is none of their three.
    pub fn bedrock_custom(self) -> Option<Custom> {
        self.info().custom
    }

    #[inline]
    pub fn min_y(self) -> i32 {
        self.info().min_y
    }

    #[inline]
    pub fn height(self) -> i32 {
        self.info().height
    }

    /// One past the highest block a player can place.
    #[inline]
    pub fn max_y(self) -> i32 {
        self.min_y() + self.height()
    }

    /// `logical_height`: portals and teleports stay below it.
    pub fn logical_height(self) -> i32 {
        super::dimtype::get(self).logical_height
    }

    #[inline]
    pub fn has_skylight(self) -> bool {
        self.info().skylight
    }

    /// Whether the ender dragon is fought here (`has_ender_dragon_fight`).
    pub fn has_dragon_fight(self) -> bool {
        self.info().dragon
    }

    pub fn has_ceiling(self) -> bool {
        super::dimtype::get(self).has_ceiling
    }

    /// Distances scale by this when travelling between dimensions.
    pub fn coordinate_scale(self) -> f64 {
        super::dimtype::get(self).coordinate_scale
    }

    /// Whether `y` is inside the build range.
    #[inline]
    pub fn contains_y(self, y: i32) -> bool {
        (self.min_y()..self.max_y()).contains(&y)
    }

    /// The storage index of the range's lowest section.
    pub fn first_section(self) -> usize {
        ((self.min_y() - super::min_y()) >> 4) as usize
    }

    /// How many sections the range has.
    pub fn sections(self) -> usize {
        (self.height() >> 4) as usize
    }

    /// The range's sections, as storage indices.
    pub fn section_range(self) -> Range<usize> {
        self.first_section()..self.first_section() + self.sections()
    }

    /// The range's light sections (one more below and above), as storage light indices.
    pub fn light_range(self) -> Range<usize> {
        self.first_section()..self.first_section() + self.sections() + 2
    }

    /// Storage heightmaps count from `world::min_y()`; vanilla's from the dimension's `min_y`.
    pub fn heightmap_offset(self) -> u16 {
        (self.min_y() - super::min_y()) as u16
    }

    /// The bits a height takes in a packed heightmap (`Heightmap`: ceillog2(height + 1)).
    pub fn heightmap_bits(self) -> u8 {
        (u32::BITS - (self.height() as u32).leading_zeros()) as u8
    }

    /// The light engine's coordinates (light.rs) of the range's light sections.
    pub fn light_ly(self) -> Range<i32> {
        let r = self.light_range();
        r.start as i32 * 16..r.end as i32 * 16
    }

    /// The sections a Bedrock client keeps, as storage indices: its own three dimensions have
    /// fixed heights, whatever the dimension shown as one of them has (its Nether is 128
    /// blocks tall).
    pub fn bedrock_range(self) -> Range<usize> {
        let (low, sections) = match (self.info().custom, self.info().bedrock) {
            (Some(c), _) => (c.min_y, (c.height >> 4) as usize),
            (None, Bedrock::Overworld) => (-64, 24),
            (None, Bedrock::Nether) => (0, 8),
            (None, Bedrock::End) => (0, 16),
        };
        let first = ((low - super::min_y()) >> 4) as usize;
        first..first + sections
    }

    /// The folder holding the dimension's `region`, `entities` and `poi` folders:
    /// `dimensions/<namespace>/<name>`, or the older layout of vanilla's three if only that
    /// exists.
    pub fn folder(self, world: &Path) -> PathBuf {
        let (ns, name) = self.key().split_once(':').unwrap_or(("minecraft", self.key()));
        let modern = world.join("dimensions").join(ns).join(name);
        let legacy = match self {
            Dim::Overworld => world.to_path_buf(),
            Dim::Nether => world.join("DIM-1"),
            Dim::End => world.join("DIM1"),
            _ => return modern,
        };
        if !modern.exists() && legacy.join("region").exists() { legacy } else { modern }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows() {
        assert_eq!(Dim::Overworld.section_range(), 0..24);
        assert_eq!(Dim::Nether.section_range(), 4..20);
        assert_eq!(Dim::End.light_range(), 4..22);
        assert_eq!(Dim::Nether.heightmap_offset(), 64);
        assert_eq!((Dim::Overworld.heightmap_bits(), Dim::Nether.heightmap_bits()), (9, 9));
        assert_eq!((Dim::Overworld.bedrock_range(), Dim::Nether.bedrock_range(), Dim::End.bedrock_range()), (0..24, 4..12, 4..20));
        assert!(Dim::every().all(|d| d.bedrock_custom().is_none()));
        assert_eq!(Dim::from_key("minecraft:the_end"), Some(Dim::End));
        assert_eq!(Dim::from_key("-1"), Some(Dim::Nether));
    }

    /// Bedrock is told as much of a dimension's height as it can show, and of its clouds.
    #[test]
    fn dimensions_of_a_servers_own_on_bedrock() {
        let sky = |v: Value| serde_json::json!({ "attributes": v });
        let of = |min_y, height, ty: &Value| Custom::new(1000, min_y, height, ty).map(|c| (c.min_y, c.height, c.clouds));
        assert_eq!(of(-64, 384, &sky(serde_json::json!({}))), Some((-64, 384, None)));
        let clouds = sky(serde_json::json!({"minecraft:visual/cloud_color": "#ccffffff", "minecraft:visual/cloud_height": 100.5}));
        assert_eq!(of(-128, 1024, &clouds), Some((-128, 640, Some(100))));
        assert_eq!(of(-2032, 4064, &sky(serde_json::json!({"minecraft:visual/cloud_color": "#00ffffff"}))), Some((-512, 1024, None)));
        assert_eq!(of(512, 256, &clouds), None);
    }
}
