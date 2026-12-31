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
use std::sync::atomic::{AtomicPtr, AtomicU32, AtomicUsize, Ordering::*};

/// A dimension: its place in the list of the world's dimensions, which is settled as the
/// world opens. Vanilla's three always come first; after the list come places for the worlds
/// plugins make while the server runs (`put`, `take_away`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Dim(u8);

/// How many worlds plugins can have made at a time.
pub const SPARE: usize = 64;

/// As many places as a `Dim` can name.
const PLACES: usize = 256;

/// What is settled about a dimension as it comes to be.
#[derive(Clone, Debug)]
struct Info {
    /// No two of these are the same, also of dimensions that had the same place.
    serial: u32,
    key: &'static str,
    /// The dimension type's id, without `minecraft:`.
    type_id: &'static str,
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
    /// Which of the worlds plugins ever made here it is (`Made::number`); 0 for all others.
    made: u64,
    /// What plugins know it by (`Dim::number`).
    number: u32,
}

/// The number of a dimension for plugins, which it keeps for good: they may write it down. Worlds
/// that plugins make are counted, those of data packs have it from their id.
fn number(at: usize, key: &str, made: u64) -> u32 {
    match (made, at) {
        (0, 0..3) => at as u32,
        // (FNV-1a. From half of all numbers on, so that it is none of the counted ones.)
        (0, _) => key.bytes().fold(0x811c_9dc5, |h: u32, b| (h ^ b as u32).wrapping_mul(0x0100_0193)) | 1 << 31,
        _ => (MADE_FROM + made as u32) & !(1 << 31),
    }
}
/// (Vanilla's three and what older servers called others stay below.)
const MADE_FROM: u32 = 1000;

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
    Info { serial: 1, key: "minecraft:overworld", type_id: "overworld", min_y: -64, height: 384, skylight: true, dragon: false, bedrock: Bedrock::Overworld, custom: None, there: true, made: 0, number: 0 },
    Info { serial: 2, key: "minecraft:the_nether", type_id: "the_nether", min_y: 0, height: 256, skylight: false, dragon: false, bedrock: Bedrock::Nether, custom: None, there: true, made: 0, number: 1 },
    Info { serial: 3, key: "minecraft:the_end", type_id: "the_end", min_y: 0, height: 256, skylight: true, dragon: true, bedrock: Bedrock::End, custom: None, there: true, made: 0, number: 2 },
];

/// A place where no dimension is.
static NOTHING: Info = Info { serial: 0, key: "flint:nothing", there: false, ..VANILLA_OVERWORLD };
const VANILLA_OVERWORLD: Info =
    Info { serial: 0, key: "", type_id: "overworld", min_y: -64, height: 384, skylight: true, dragon: false, bedrock: Bedrock::Overworld, custom: None, there: true, made: 0, number: u32::MAX };

/// Every place's dimension. An `Info` in here is never changed and never freed, so whoever
/// has one can keep it.
static INFOS: [AtomicPtr<Info>; PLACES] = {
    const EMPTY: AtomicPtr<Info> = AtomicPtr::new(&raw const NOTHING as *mut Info);
    let mut all = [EMPTY; PLACES];
    let mut i = 0;
    while i < VANILLA.len() {
        all[i] = AtomicPtr::new((&raw const VANILLA as *mut Info).wrapping_add(i));
        i += 1;
    }
    all
};
/// How many of the places are in use, those for plugins' worlds with them.
static COUNT: AtomicUsize = AtomicUsize::new(3 + SPARE);
/// Where the places for plugins' worlds begin.
static FIRST_SPARE: AtomicUsize = AtomicUsize::new(3);
static SERIAL: AtomicU32 = AtomicU32::new(4);

/// Something worked out once for each dimension, by whoever asks for it first.
pub struct PerDim<T: 'static>([AtomicPtr<(u32, T)>; PLACES]);

impl<T: Send + Sync> PerDim<T> {
    pub const fn new() -> Self {
        PerDim([const { AtomicPtr::new(std::ptr::null_mut()) }; PLACES])
    }

    #[inline]
    pub fn get(&self, d: Dim, make: impl FnOnce(Dim) -> T) -> &'static T {
        let serial = d.info().serial;
        // Safety: only `Box::leak`ed pointers are ever stored, so one that is there stays good.
        match unsafe { self.0[d.index()].load(Acquire).as_ref() } {
            Some((s, v)) if *s == serial => v,
            _ => {
                let made: &'static (u32, T) = Box::leak(Box::new((serial, make(d))));
                self.0[d.index()].store(&raw const *made as *mut _, Release);
                &made.1
            }
        }
    }
}

/// The build range a dimension type gives. Vanilla's rules for it (-2032 to 2032 at the most,
/// whole sections) are checked with the pack's other files (`DimensionType`'s constructor).
pub fn build_range(ty: &Value) -> Result<(i32, i32), String> {
    let num = |k: &str| ty.get(k).and_then(Value::as_i64).map(|v| v as i32).ok_or_else(|| format!("its dimension type has no {k}"));
    Ok((num("min_y")?, num("height")?))
}

impl Info {
    fn new(at: usize, l: &super::dimgen::Listed) -> Result<Info, String> {
        let super::dimgen::Listed { key, type_id, ty, there, made } = l;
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
        // Clients are told of a server's own dimensions as they join, so a world that a plugin
        // makes while they play is shown as the one of their three that it is like.
        let own = known.is_none() && bedrock == Bedrock::Overworld && *made == 0;
        let custom = own.then(|| Custom::new(Custom::FIRST + at.saturating_sub(VANILLA.len()) as i32, min_y, height, ty)).flatten();
        let keep = |s: &str| &*Box::leak(s.to_string().into_boxed_str());
        let key = known.map_or_else(|| keep(key), |k| k.key);
        let type_id = VANILLA.iter().map(|i| i.type_id).find(|t| *t == type_id).unwrap_or_else(|| keep(type_id));
        Ok(Info { serial: SERIAL.fetch_add(1, Relaxed), key, type_id, min_y, height, skylight, dragon: flag("has_ender_dragon_fight"), bedrock, custom, there: *there, made: *made, number: number(at, key, *made) })
    }
}

/// Settle the world's dimensions, before anything asks about them.
pub fn install(dims: &[super::dimgen::Listed]) -> Result<(), String> {
    let list = dims.iter().enumerate().map(|(i, l)| Info::new(i, l).map_err(|e| format!("{}: {e}", l.key))).collect::<Result<Vec<_>, _>>()?;
    if list.len() + SPARE > PLACES {
        return Err(format!("{} dimensions are more than Flint can run", list.len()));
    }
    let low = list.iter().map(|i| i.min_y).min().unwrap_or(0);
    let high = list.iter().map(|i| i.min_y + i.height).max().unwrap_or(0);
    super::make_room(low, high);
    COUNT.store(list.len() + SPARE, Release);
    FIRST_SPARE.store(list.len(), Release);
    for (i, info) in list.into_iter().enumerate() {
        INFOS[i].store(Box::leak(Box::new(info)), Release);
    }
    Ok(())
}

/// A dimension made while the server runs, in a place `free` agrees to (nobody may have kept
/// anything of the one that was there before): it is there from now on.
pub fn put(l: &super::dimgen::Listed, mut free: impl FnMut(Dim) -> bool) -> Result<Dim, String> {
    let info = Info::new(0, l)?; // (its number is for Bedrock dimensions, which these are not)
    let (low, high) = (super::min_y(), super::min_y() + super::height());
    if info.min_y < low || info.min_y + info.height > high {
        return Err(format!("{} is as high as {} to {}: this server's worlds reach from {low} to {high} at the most", l.type_id, info.min_y, info.min_y + info.height));
    }
    let places = Dim::every().skip(FIRST_SPARE.load(Acquire)).filter(|d| !d.there());
    // One that was never used, else the one that was given up first.
    let d = places.filter(|&d| free(d)).min_by_key(|d| d.info().serial).ok_or_else(|| format!("plugins have {SPARE} worlds already"))?;
    INFOS[d.index()].store(Box::leak(Box::new(info)), Release);
    Ok(d)
}

/// The dimension is not there any more. What asks about it is told the same as before, until
/// another gets its place.
pub fn take_away(d: Dim) {
    if d.is_spare() && d.there() {
        let gone = Info { there: false, serial: SERIAL.fetch_add(1, Relaxed), ..d.info().clone() };
        INFOS[d.index()].store(Box::leak(Box::new(gone)), Release);
    }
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
        // Safety: what is in there is a static or `Box::leak`ed, and never changed.
        unsafe { &*INFOS[self.0 as usize].load(Acquire) }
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
                Dim::all().find(|d| found(d.key()))
            }
        }
        .filter(|d| d.there())
    }

    /// Every dimension the world has, in vanilla's tick order.
    pub fn all() -> impl DoubleEndedIterator<Item = Dim> + Clone {
        Dim::every().filter(|d| d.there())
    }

    /// `all`, with those of vanilla's three the world was made without and the places for
    /// plugins' worlds: what tables by `index` are made for.
    pub fn every() -> impl DoubleEndedIterator<Item = Dim> + ExactSizeIterator + Clone {
        (0..COUNT.load(Acquire)).map(|i| Dim(i as u8))
    }

    /// The dimension with a number (`index`), if the world has one with it.
    pub fn from_index(i: usize) -> Option<Dim> {
        Dim::all().find(|d| d.index() == i)
    }

    /// Whether this is a place for the worlds plugins make while the server runs.
    pub fn is_spare(self) -> bool {
        self.index() >= FIRST_SPARE.load(Acquire)
    }

    /// What plugins know the dimension by, now and after every restart. No other gets it, also when a
    /// world is removed and another gets its id.
    pub fn number(self) -> u32 {
        self.info().number
    }

    /// The dimension that has this number, or a place where none is: nothing comes of what a plugin
    /// does there. (Somewhere else would be worse.)
    pub fn from_number(n: u32) -> Dim {
        // Where one was found the last time: plugins ask for the same few again and again.
        static FOUND: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];
        let known = &FOUND[n as usize % FOUND.len()];
        let is = |d: &Dim| d.number() == n && d.there();
        if let Some(d) = Dim::from_index(known.load(Relaxed)).filter(is).or_else(|| Dim::all().find(is)) {
            known.store(d.index(), Relaxed);
            return d;
        }
        let gone = |d: &Dim| !d.there();
        Dim::every().rev().find(|d| gone(d) && d.number() == n).or_else(|| Dim::every().rev().find(gone)).unwrap_or(Dim::Overworld)
    }

    /// Which of the worlds plugins ever made here this is, 0 for a dimension of the game's or a
    /// data pack's: a world can have the id of one that was removed, but never its number.
    pub fn made(self) -> u64 {
        self.info().made
    }

    /// The dimension type's id, without `minecraft:`.
    pub fn type_id(self) -> &'static str {
        self.info().type_id
    }

    /// Whether the world has the dimension: it always has the overworld, and the Nether and
    /// the End unless the world preset it was made with has none. One a plugin made is there
    /// until it is removed.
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
