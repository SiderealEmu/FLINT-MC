//! Environment attributes (vanilla `EnvironmentAttributeSystem`): how the sky, the light, the
//! sounds and some of the rules of a place are at a moment. A dimension's type says what they
//! are, its biomes change that, then its timelines by their clocks, then the weather, all of
//! which data packs can bring along.
//!
//! What dimensions, biomes and timelines say is read once, when the world opens. Most
//! attributes come out as one value for a whole dimension then, which costs nothing to ask
//! for; the others are worked out when somebody wants to know (`Now` is the moment).

use super::codec::of_json;
use super::env_format as format;
use super::mob::spawn::Settings;
use super::time::Time;
use crate::data::blocks::registry;
use crate::data::items::datapack_json;
use crate::data::start_files;
use crate::nbt::{Compound, Tag};
use crate::world::dim::Dim;
use crate::world::dimtype::PerType;
use std::sync::{Arc, OnceLock};

/// An attribute, by its place in vanilla's registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attr(u8);

/// What kind of value it has (`AttributeTypes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Bool,
    /// true, false or default.
    Tri,
    /// A number, or an angle in degrees.
    Float,
    Rgb,
    Argb,
    Moon,
    Activity,
    BedRule,
    Particle,
    Particles,
    Music,
    Sounds,
    Spawns,
}

pub struct Def {
    /// Without `minecraft:`.
    pub name: &'static str,
    pub kind: Kind,
    /// What a number has to stay within.
    pub range: Option<(f32, f32)>,
    /// Whether it can differ from place to place.
    pub positional: bool,
    default: fn() -> Val,
}

macro_rules! attributes {
    ($($id:ident $name:literal $kind:ident $range:expr, $default:expr;)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        enum Place { $($id),* }
        #[allow(dead_code)] // some only mean something to clients
        impl Attr { $(pub const $id: Attr = Attr(Place::$id as u8);)* }
        pub const ATTRIBUTES: &[Def] = &[$(Def { name: $name, kind: Kind::$kind, range: $range, positional: !matches!(Place::$id, Place::SKY_LIGHT_LEVEL | Place::FAST_LAVA), default: || $default }),*];
    };
}

const UNIT: Option<(f32, f32)> = Some((0.0, 1.0));
const NOT_NEGATIVE: Option<(f32, f32)> = Some((0.0, f32::INFINITY));

attributes! {
    FOG_COLOR "visual/fog_color" Rgb None, rgb(0);
    FOG_START_DISTANCE "visual/fog_start_distance" Float None, Val::Float(0.0);
    FOG_END_DISTANCE "visual/fog_end_distance" Float NOT_NEGATIVE, Val::Float(1024.0);
    SKY_FOG_END_DISTANCE "visual/sky_fog_end_distance" Float NOT_NEGATIVE, Val::Float(512.0);
    CLOUD_FOG_END_DISTANCE "visual/cloud_fog_end_distance" Float NOT_NEGATIVE, Val::Float(2048.0);
    WATER_FOG_COLOR "visual/water_fog_color" Rgb None, rgb(-16448205);
    WATER_FOG_START_DISTANCE "visual/water_fog_start_distance" Float None, Val::Float(-8.0);
    WATER_FOG_END_DISTANCE "visual/water_fog_end_distance" Float NOT_NEGATIVE, Val::Float(96.0);
    SKY_COLOR "visual/sky_color" Rgb None, rgb(0);
    SUNRISE_SUNSET_COLOR "visual/sunrise_sunset_color" Argb None, argb(0);
    CLOUD_COLOR "visual/cloud_color" Argb None, argb(0);
    CLOUD_HEIGHT "visual/cloud_height" Float None, Val::Float(192.33);
    SUN_ANGLE "visual/sun_angle" Float None, Val::Float(0.0);
    MOON_ANGLE "visual/moon_angle" Float None, Val::Float(0.0);
    STAR_ANGLE "visual/star_angle" Float None, Val::Float(0.0);
    MOON_PHASE "visual/moon_phase" Moon None, Val::Word("full_moon");
    STAR_BRIGHTNESS "visual/star_brightness" Float UNIT, Val::Float(0.0);
    HAS_SKY_OCCLUDER "visual/has_sky_occluder" Bool None, Val::Bool(false);
    BLOCK_LIGHT_TINT "visual/block_light_tint" Rgb None, rgb(-10100);
    SKY_LIGHT_COLOR "visual/sky_light_color" Rgb None, rgb(-1);
    SKY_LIGHT_FACTOR "visual/sky_light_factor" Float UNIT, Val::Float(1.0);
    NIGHT_VISION_COLOR "visual/night_vision_color" Rgb None, rgb(-6710887);
    AMBIENT_LIGHT_COLOR "visual/ambient_light_color" Rgb None, rgb(-16777216);
    DEFAULT_DRIPSTONE_PARTICLE "visual/default_dripstone_particle" Particle None, data(&[("type", Tag::String("minecraft:dripping_dripstone_water".into()))]);
    AMBIENT_PARTICLES "visual/ambient_particles" Particles None, Val::Particles(Arc::new([]));
    BACKGROUND_MUSIC "audio/background_music" Music None, data(&[]);
    MUSIC_VOLUME "audio/music_volume" Float UNIT, Val::Float(1.0);
    AMBIENT_SOUNDS "audio/ambient_sounds" Sounds None, data(&[]);
    FIREFLY_BUSH_SOUNDS "audio/firefly_bush_sounds" Bool None, Val::Bool(false);
    SKY_LIGHT_LEVEL "gameplay/sky_light_level" Float Some((0.0, 15.0)), Val::Float(15.0);
    CAN_START_RAID "gameplay/can_start_raid" Bool None, Val::Bool(true);
    WATER_EVAPORATES "gameplay/water_evaporates" Bool None, Val::Bool(false);
    BED_RULE "gameplay/bed_rule" BedRule None, bed_rule(&[("can_set_spawn", "always")], false);
    STRAW_BED_RULE "gameplay/straw_bed_rule" BedRule None, bed_rule(&[("can_set_spawn", "never")], true);
    RESPAWN_ANCHOR_WORKS "gameplay/respawn_anchor_works" Bool None, Val::Bool(false);
    NETHER_PORTAL_SPAWNS_PIGLINS "gameplay/nether_portal_spawns_piglin" Bool None, Val::Bool(false);
    FAST_LAVA "gameplay/fast_lava" Bool None, Val::Bool(false);
    INCREASED_FIRE_BURNOUT "gameplay/increased_fire_burnout" Bool None, Val::Bool(false);
    EYEBLOSSOM_OPEN "gameplay/eyeblossom_open" Tri None, Val::Word("default");
    TURTLE_EGG_HATCH_CHANCE "gameplay/turtle_egg_hatch_chance" Float UNIT, Val::Float(0.002);
    PIGLINS_ZOMBIFY "gameplay/piglins_zombify" Bool None, Val::Bool(true);
    SNOW_GOLEM_MELTS "gameplay/snow_golem_melts" Bool None, Val::Bool(false);
    CREAKING_ACTIVE "gameplay/creaking_active" Bool None, Val::Bool(false);
    SURFACE_SLIME_SPAWN_CHANCE "gameplay/surface_slime_spawn_chance" Float UNIT, Val::Float(0.0);
    CAT_WAKING_UP_GIFT_CHANCE "gameplay/cat_waking_up_gift_chance" Float UNIT, Val::Float(0.0);
    BEES_STAY_IN_HIVE "gameplay/bees_stay_in_hive" Bool None, Val::Bool(false);
    MONSTERS_BURN "gameplay/monsters_burn" Bool None, Val::Bool(false);
    CAN_PILLAGER_PATROL_SPAWN "gameplay/can_pillager_patrol_spawn" Bool None, Val::Bool(true);
    NATURAL_MOB_SPAWNS "gameplay/natural_mob_spawns" Spawns None, Val::Spawns(Arc::default());
    CREATURE_WORLD_GEN_SPAWN_PROBABILITY "gameplay/creature_world_gen_spawn_probability" Float Some((0.0, 0.9999999)), Val::Float(0.1);
    VILLAGER_ACTIVITY "gameplay/villager_activity" Activity None, Val::Word("idle");
    BABY_VILLAGER_ACTIVITY "gameplay/baby_villager_activity" Activity None, Val::Word("idle");
}

impl Attr {
    /// By name, without `minecraft:`.
    pub fn by_name(name: &str) -> Option<Attr> {
        ATTRIBUTES.iter().position(|d| d.name == name).map(|i| Attr(i as u8))
    }

    pub fn def(self) -> &'static Def {
        &ATTRIBUTES[self.0 as usize]
    }

    pub fn default_value(self) -> Val {
        (self.def().default)()
    }
}

// ---------- values ----------

/// An attribute's value, or what a modifier is given.
#[derive(Clone, Debug)]
pub enum Val {
    Bool(bool),
    Float(f32),
    Rgb([f32; 3]),
    /// Red, green, blue and alpha.
    Argb([f32; 4]),
    /// A number to go to and how far (`FloatWithAlpha`), or how bright a grey and how far
    /// (`BlendToGray`).
    Two([f32; 2]),
    /// One of so many names.
    Word(&'static str),
    /// Something that is only ever replaced, the one way vanilla would store it.
    Data(Arc<Tag>),
    /// Particles in the air and how likely each is.
    Particles(Arc<[(Arc<Tag>, f32)]>),
    Spawns(Arc<Settings>),
}

/// `ARGB.vector3fFromRGB24`.
pub(super) fn rgb(c: i32) -> Val {
    let [_, r, g, b] = c.to_be_bytes();
    Val::Rgb([r, g, b].map(|v| v as f32 / 255.0))
}

/// `ARGB.vector4fFromARGB32`.
pub(super) fn argb(c: i32) -> Val {
    let [a, r, g, b] = c.to_be_bytes();
    Val::Argb([r, g, b, a].map(|v| v as f32 / 255.0))
}

fn data(fields: &[(&str, Tag)]) -> Val {
    Val::Data(Arc::new(Tag::Compound(Compound::of(fields.iter().map(|(k, v)| ((*k).into(), v.clone())).collect()))))
}

/// `BedRule.CAN_SLEEP_WHEN_DARK` and `DESTROY_ON_LEAVE`.
fn bed_rule(more: &[(&str, &str)], destroy_on_leave: bool) -> Val {
    let mut c = Compound::new();
    c.insert("can_sleep", Tag::String("when_dark".into()));
    for (k, v) in more {
        c.insert(*k, Tag::String((*v).into()));
    }
    if destroy_on_leave {
        c.insert("destroy_on_leave", Tag::Byte(1));
    }
    let mut text = Compound::new();
    text.insert("translate", Tag::String("block.minecraft.bed.no_sleep".into()));
    c.insert("error_message", Tag::Compound(text));
    // As every other one is: read, and stored again.
    let read = format::value(Attr::BED_RULE, &Tag::Compound(c)).val.expect("a bed rule");
    Val::Data(Arc::new(read))
}

/// Java's `Float.equals`: NaN is itself, and 0 is not -0.
fn same_float(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}

fn same_floats(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| same_float(*a, *b))
}

fn same_tag(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        (Tag::Float(a), Tag::Float(b)) => same_float(*a, *b),
        (Tag::Double(a), Tag::Double(b)) => a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()),
        (Tag::Compound(a), Tag::Compound(b)) => a.0.len() == b.0.len() && a.0.iter().all(|(k, v)| b.get(k).is_some_and(|w| same_tag(v, w))),
        (Tag::List(_, a), Tag::List(_, b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_tag(a, b)),
        _ => a == b,
    }
}

/// Whether particles are equal: those with a block, an item, a colour, a power, a delay or a
/// way to go are objects vanilla has no `equals` for, so no two of them ever are.
fn same_particle(a: &Tag, b: &Tag) -> bool {
    const ALONE: [&str; 17] = [
        "block",
        "block_marker",
        "block_crumble",
        "dust_pillar",
        "falling_dust",
        "dragon_breath",
        "dust",
        "dust_color_transition",
        "effect",
        "instant_effect",
        "entity_effect",
        "tinted_leaves",
        "flash",
        "item",
        "vibration",
        "shriek",
        "",
    ];
    let kind = a.as_compound().and_then(|c| c.str("type")).unwrap_or("");
    !ALONE.contains(&kind.strip_prefix("minecraft:").unwrap_or(kind)) && same_tag(a, b)
}

impl Val {
    /// Java's `equals`.
    pub fn same(&self, other: &Val) -> bool {
        match (self, other) {
            (Val::Bool(a), Val::Bool(b)) => a == b,
            (Val::Float(a), Val::Float(b)) => same_float(*a, *b),
            (Val::Rgb(a), Val::Rgb(b)) => same_floats(a, b),
            (Val::Argb(a), Val::Argb(b)) => same_floats(a, b),
            (Val::Word(a), Val::Word(b)) => a == b,
            (Val::Data(a), Val::Data(b)) => match a.as_compound().and_then(|c| c.str("type")) {
                Some(_) => same_particle(a, b),
                None => same_tag(a, b),
            },
            (Val::Particles(a), Val::Particles(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same_particle(&a.0, &b.0) && same_float(a.1, b.1)),
            // (`MobSpawnSettings` has no `equals`.)
            _ => false,
        }
    }

    pub fn as_bool(&self) -> bool {
        matches!(self, Val::Bool(true))
    }

    pub fn as_f32(&self) -> f32 {
        if let Val::Float(v) = self { *v } else { 0.0 }
    }

    /// How bright a moon phase is (`DimensionType.MOON_BRIGHTNESS_PER_PHASE`).
    pub fn moon_brightness(&self) -> f32 {
        const BRIGHTNESS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
        format::MOON_PHASES.iter().position(|p| *p == self.word()).map_or(0.0, |i| BRIGHTNESS[i])
    }

    pub fn word(&self) -> &'static str {
        if let Val::Word(w) = self { w } else { "" }
    }

    /// A value as `env_format` stores it.
    pub fn read(kind: Kind, t: &Tag) -> Val {
        let floats = || t.as_list().unwrap_or_default().iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect::<Vec<_>>();
        match kind {
            Kind::Bool => Val::Bool(t.as_i64().is_some_and(|v| v != 0)),
            Kind::Float => Val::Float(t.as_f64().unwrap_or(0.0) as f32),
            Kind::Rgb => Val::Rgb(floats().try_into().unwrap_or_default()),
            Kind::Argb => Val::Argb(floats().try_into().unwrap_or_default()),
            Kind::Tri | Kind::Moon | Kind::Activity => {
                let word = t.as_str().unwrap_or("");
                let word = word.strip_prefix("minecraft:").unwrap_or(word);
                Val::Word(format::words(kind).iter().find(|w| **w == word).copied().unwrap_or(""))
            }
            Kind::Particles => Val::Particles(
                t.as_list()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(Tag::as_compound)
                    .map(|c| (Arc::new(c.get("particle").cloned().unwrap_or(Tag::Byte(0))), c.float("probability").unwrap_or(0.0) as f32))
                    .collect(),
            ),
            Kind::Spawns => Val::Spawns(Arc::new(Settings::read(t))),
            Kind::BedRule | Kind::Particle | Kind::Music | Kind::Sounds => Val::Data(Arc::new(t.clone())),
        }
    }
}

// ---------- modifiers ----------

/// `AttributeModifier.OperationId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Override,
    AlphaBlend,
    Add,
    Subtract,
    Multiply,
    BlendToGray,
    Minimum,
    Maximum,
    And,
    Nand,
    Or,
    Nor,
    Xor,
    Xnor,
    Append,
    Overlay,
}

pub const OPS: [&str; 16] =
    ["override", "alpha_blend", "add", "subtract", "multiply", "blend_to_gray", "minimum", "maximum", "and", "nand", "or", "nor", "xor", "xnor", "append", "overlay"];

/// What a modifier is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Given {
    /// A value of the attribute.
    Value,
    Bool,
    Float,
    FloatWithAlpha,
    Rgb,
    Argb,
    Gray,
}

impl Op {
    pub fn by_name(name: &str) -> Option<Op> {
        use Op::*;
        const ALL: [Op; 16] = [Override, AlphaBlend, Add, Subtract, Multiply, BlendToGray, Minimum, Maximum, And, Nand, Or, Nor, Xor, Xnor, Append, Overlay];
        OPS.iter().position(|n| *n == name).map(|i| ALL[i])
    }

    pub fn name(self) -> &'static str {
        OPS[self as usize]
    }

    /// What it is given for an attribute of a kind (`argumentCodec`). None: there is no such
    /// modifier for it.
    pub fn given(self, kind: Kind) -> Option<Given> {
        use Op::*;
        Some(match (self, kind) {
            (Override, _) | (Append, Kind::Particles) | (Overlay, Kind::Spawns) => Given::Value,
            (And | Nand | Or | Nor | Xor | Xnor, Kind::Bool) => Given::Bool,
            (AlphaBlend, Kind::Float) => Given::FloatWithAlpha,
            (Add | Subtract | Multiply | Minimum | Maximum, Kind::Float) => Given::Float,
            (AlphaBlend, Kind::Rgb | Kind::Argb) | (Multiply, Kind::Argb) => Given::Argb,
            (Add | Subtract, Kind::Rgb | Kind::Argb) | (Multiply, Kind::Rgb) => Given::Rgb,
            (BlendToGray, Kind::Rgb | Kind::Argb) => Given::Gray,
            _ => return None,
        })
    }

    /// `AttributeModifier.apply`.
    fn apply(self, on: Val, by: &Val) -> Val {
        match (self, on, by) {
            (Op::Override, _, by) => by.clone(),
            (op, Val::Bool(a), Val::Bool(b)) => Val::Bool(match op {
                Op::And => a && *b,
                Op::Nand => !(a && *b),
                Op::Or => a || *b,
                Op::Nor => !(a || *b),
                Op::Xor => a != *b,
                _ => a == *b,
            }),
            (_, Val::Float(a), Val::Two([to, how_far])) => Val::Float(lerp(*how_far, a, *to)),
            (op, Val::Float(a), Val::Float(b)) => Val::Float(match op {
                Op::Add => a + b,
                Op::Subtract => a - b,
                Op::Multiply => a * b,
                Op::Minimum => java_min(a, *b),
                _ => java_max(a, *b),
            }),
            (op, Val::Rgb(a), Val::Rgb(b)) => Val::Rgb(mixed(op, a, *b)),
            (op, Val::Argb([r, g, b, a]), Val::Rgb(by)) => {
                let [r, g, b] = mixed(op, [r, g, b], *by);
                Val::Argb([r, g, b, a])
            }
            (_, Val::Rgb(a), Val::Argb([r, g, b, how_far])) => Val::Rgb(if *how_far == 0.0 { a } else { blend(*how_far, a, [*r, *g, *b]) }),
            (Op::Multiply, Val::Argb(a), Val::Argb(b)) => Val::Argb(std::array::from_fn(|i| a[i] * b[i])),
            (_, Val::Argb(a), Val::Argb(b)) => Val::Argb(over(a, *b)),
            (_, Val::Rgb(a), Val::Two([brightness, factor])) => Val::Rgb(blend(*factor, a, gray(a, *brightness))),
            (_, Val::Argb([r, g, b, a]), Val::Two([brightness, factor])) => {
                let [r, g, b] = blend(*factor, [r, g, b], gray([r, g, b], *brightness));
                Val::Argb([r, g, b, a])
            }
            (Op::Append, Val::Particles(a), Val::Particles(b)) => {
                if b.is_empty() {
                    Val::Particles(a)
                } else if a.is_empty() {
                    Val::Particles(b.clone())
                } else {
                    Val::Particles(a.iter().chain(b.iter()).cloned().collect())
                }
            }
            (Op::Overlay, Val::Spawns(a), Val::Spawns(b)) => Val::Spawns(Settings::overlay(&a, b)),
            // (`env_format` lets nothing else through.)
            (_, on, _) => on,
        }
    }
}

/// `Mth.lerp`.
fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + t * (b - a)
}

/// JOML's `lerp`, which adds up the other way round.
fn blend<const N: usize>(t: f32, a: [f32; N], b: [f32; N]) -> [f32; N] {
    std::array::from_fn(|i| (b[i] - a[i]) * t + a[i])
}

/// Java's `Math.min` and `Math.max`: NaN stays, and -0 is below 0.
fn java_min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() { f32::NAN } else if a.total_cmp(&b).is_le() { a } else { b }
}

fn java_max(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() { f32::NAN } else if a.total_cmp(&b).is_ge() { a } else { b }
}

/// `ARGB.addRgb`, `subtractRgb` and `multiply`.
fn mixed(op: Op, a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| match op {
        Op::Add => java_min(a[i] + b[i], 1.0),
        Op::Subtract => java_max(a[i] - b[i], 0.0),
        _ => a[i] * b[i],
    })
}

/// `ARGB.alphaBlend` of colours that both have an alpha.
fn over(under: [f32; 4], top: [f32; 4]) -> [f32; 4] {
    let (d, s) = (under[3], top[3]);
    if s == 1.0 {
        return top;
    }
    if s == 0.0 {
        return under;
    }
    let a = s + d * (1.0 - s);
    let mix = |i: usize| (top[i] * s + under[i] * (a - s)) / a;
    [mix(0), mix(1), mix(2), a]
}

/// `ARGB.scaleRGB(ARGB.greyscale(..))`.
fn gray([r, g, b]: [f32; 3], brightness: f32) -> [f32; 3] {
    let v = r * 0.3 + g * 0.59 + b * 0.11;
    [(v * brightness).clamp(0.0, 1.0); 3]
}

/// `LerpFunction`: from one keyframe, or weather, to another. `steps`: how far one has to be on
/// the way for a value that cannot be in between to be the other.
fn between(t: f32, a: &Val, b: &Val, steps: f32) -> Val {
    match (a, b) {
        (Val::Float(a), Val::Float(b)) => Val::Float(lerp(t, *a, *b)),
        (Val::Two(a), Val::Two(b)) => Val::Two([lerp(t, a[0], b[0]), lerp(t, a[1], b[1])]),
        (Val::Rgb(a), Val::Rgb(b)) => Val::Rgb(blend(t, *a, *b)),
        (Val::Argb(a), Val::Argb(b)) => Val::Argb(blend(t, *a, *b)),
        (Val::Particles(from), Val::Particles(to)) if t != 0.0 && t != 1.0 => {
            Val::Particles(from.iter().map(|(p, v)| (p.clone(), v * (1.0 - t))).chain(to.iter().map(|(p, v)| (p.clone(), v * t))).collect())
        }
        (Val::Particles(_), Val::Particles(_)) => if t == 0.0 { a } else { b }.clone(),
        _ => if t >= steps { b } else { a }.clone(),
    }
}

/// A modifier and what it is given (`EnvironmentAttributeMap.Entry`).
#[derive(Clone, Debug)]
struct Entry {
    op: Op,
    by: Val,
}

/// What a dimension or a biome says of the attributes (`EnvironmentAttributeMap`), out of its
/// file. (Files that say something wrong never get here: they keep the server from starting.)
fn entries(json: &serde_json::Value) -> Vec<(Attr, Entry)> {
    let Some(map) = json.get("attributes") else { return Vec::new() };
    let read = of_json(|| format::map(&super::predicate::json_tag(map)));
    let Some(Tag::Compound(c)) = read.val else { return Vec::new() };
    c.0.iter()
        .filter_map(|(k, v)| {
            let a = Attr::by_name(k.strip_prefix("minecraft:").unwrap_or(k))?;
            let c = v.as_compound();
            let op = c.and_then(|c| Op::by_name(c.str("modifier")?));
            Some((
                a,
                match op.zip(c.and_then(|c| c.get("argument"))) {
                    Some((op, by)) => Entry { op, by: given(a, op, by) },
                    None => Entry { op: Op::Override, by: Val::read(a.def().kind, v) },
                },
            ))
        })
        .collect()
}

/// What a modifier is given, as `env_format` stores it.
fn given(a: Attr, op: Op, t: &Tag) -> Val {
    let two = |a: &str, b: &str, or: f32| {
        let c = t.as_compound();
        let get = |k: &str, or: f32| c.and_then(|c| c.float(k)).map_or(or, |v| v as f32);
        Val::Two([get(a, t.as_f64().unwrap_or(0.0) as f32), get(b, or)])
    };
    match op.given(a.def().kind) {
        Some(Given::Bool) => Val::read(Kind::Bool, t),
        Some(Given::Float) => Val::read(Kind::Float, t),
        Some(Given::Rgb) => Val::read(Kind::Rgb, t),
        Some(Given::Argb) => Val::read(Kind::Argb, t),
        Some(Given::FloatWithAlpha) => two("value", "alpha", 1.0),
        Some(Given::Gray) => two("brightness", "factor", 0.0),
        Some(Given::Value) | None => Val::read(a.def().kind, t),
    }
}

// ---------- timelines ----------

/// A point on a clock with a name (`ClockTimeMarker`).
#[derive(Clone, Debug)]
pub struct Marker {
    /// With its namespace.
    pub name: String,
    pub clock: usize,
    pub ticks: i32,
    pub period: Option<i32>,
    pub show_in_commands: bool,
    /// The id of the timeline it is from.
    pub timeline: String,
}

impl Marker {
    pub fn occurs_at(&self, total: i64) -> bool {
        self.ticks as i64 == self.period.map_or(total, |p| total % p as i64)
    }

    /// Where a clock at `total` moves to: the next time the marker comes round.
    pub fn resolve(&self, total: i64) -> i64 {
        match self.period {
            None => self.ticks as i64,
            Some(p) => {
                let d = self.ticks as i64 - total % p as i64;
                total + if d > 0 { d } else { p as i64 + d }
            }
        }
    }
}

/// A `timeline/*.json`: attributes that change with a clock, and points on it.
pub struct Timeline {
    /// With its namespace.
    pub id: String,
    pub clock: usize,
    pub period: Option<i32>,
    tracks: Vec<(Attr, Arc<Track>)>,
}

/// `AttributeTrack` and `KeyframeTrack`.
#[derive(Debug)]
struct Track {
    clock: usize,
    period: Option<i32>,
    op: Op,
    keys: Vec<(i32, Val)>,
    ease: super::ease::Ease,
}

impl Track {
    /// `KeyframeTrackSampler.sample`.
    fn at(&self, clocks: &Now) -> Val {
        let keys = &self.keys;
        let (first, last) = (&keys[0], &keys[keys.len() - 1]);
        if keys.len() == 1 {
            return first.1.clone();
        }
        let total = clocks.clock(self.clock);
        let t = self.period.map_or(total, |p| total.rem_euclid(p as i64));
        let period = self.period.unwrap_or(0) as i64;
        // The way from the last keyframe round to the first is there twice, before and after.
        let next = keys.iter().position(|k| t < k.0 as i64);
        let (from, a, to, b) = match next {
            Some(0) if self.period.is_some() => (last.0 as i64 - period, &last.1, first.0 as i64, &first.1),
            None if self.period.is_some() => (last.0 as i64, &last.1, first.0 as i64 + period, &first.1),
            Some(0) => return first.1.clone(),
            None => return last.1.clone(),
            Some(i) => (keys[i - 1].0 as i64, &keys[i - 1].1, keys[i].0 as i64, &keys[i].1),
        };
        if t <= from {
            return a.clone();
        }
        if t >= to {
            return b.clone();
        }
        let part = (t - from) as f32 / (to - from) as i32 as f32;
        between(self.ease.at(part), a, b, 1.0)
    }
}

/// The names of the world clocks: vanilla's two, then the data packs' in the order of their
/// ids. What a clock is told apart by everywhere is its place in this list.
pub fn clocks() -> &'static [String] {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut own: Vec<String> = start_files::ids("world_clock").map(start_files::full).collect();
        own.retain(|id| !super::time::CLOCKS.contains(&id.as_str()));
        own.sort_by(|a, b| start_files::id_order(a, b));
        super::time::CLOCKS.iter().map(|c| c.to_string()).chain(own).collect()
    })
}

/// A clock by its id, with or without `minecraft:`.
pub fn clock_by_id(id: &str) -> Option<usize> {
    let id = start_files::full(id);
    clocks().iter().position(|c| *c == id)
}

struct Timelines {
    all: Vec<Timeline>,
    markers: Vec<Marker>,
}

fn all_timelines() -> &'static Timelines {
    static ALL: OnceLock<Timelines> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut ids: Vec<String> = crate::vanilla::datapack()
            .names()
            .filter(|n| !start_files::gone(n))
            .filter_map(|n| n.strip_prefix("timeline/"))
            .chain(start_files::added("timeline/").filter_map(|n| n.strip_prefix("timeline/")))
            .map(start_files::full)
            .collect();
        ids.sort_by(|a, b| start_files::id_order(a, b));
        ids.dedup();
        let mut out = Timelines { all: Vec::new(), markers: Vec::new() };
        for id in ids {
            let file = datapack_json(&format!("timeline/{}", id.strip_prefix("minecraft:").unwrap_or(&id)));
            if let Some(Tag::Compound(c)) = file.and_then(|j| of_json(|| format::timeline(&super::predicate::json_tag(&j))).val) {
                let t = timeline(id, &c, &mut out.markers);
                out.all.push(t);
            }
        }
        out
    })
}

fn timeline(id: String, c: &Compound, markers: &mut Vec<Marker>) -> Timeline {
    let clock = c.str("clock").and_then(clock_by_id).unwrap_or(0);
    let period = c.int("period_ticks").map(|p| p as i32);
    for (name, m) in c.compound("time_markers").into_iter().flat_map(|c| &c.0) {
        let (ticks, show_in_commands) = match m.as_compound() {
            Some(m) => (m.int("ticks").unwrap_or(0) as i32, m.flag("show_in_commands")),
            None => (m.as_i64().unwrap_or(0) as i32, false),
        };
        markers.push(Marker { name: name.clone(), clock, ticks, period, show_in_commands, timeline: id.clone() });
    }
    let mut tracks = Vec::new();
    for (name, t) in c.compound("tracks").into_iter().flat_map(|c| &c.0) {
        let (Some(a), Some(t)) = (Attr::by_name(name.strip_prefix("minecraft:").unwrap_or(name)), t.as_compound()) else { continue };
        let op = t.str("modifier").and_then(Op::by_name).unwrap_or(Op::Override);
        let keys: Vec<(i32, Val)> = t
            .get("keyframes")
            .and_then(Tag::as_list)
            .unwrap_or_default()
            .iter()
            .filter_map(Tag::as_compound)
            .map(|k| (k.int("ticks").unwrap_or(0) as i32, given(a, op, k.get("value").unwrap_or(&Tag::Byte(0)))))
            .collect();
        if !keys.is_empty() {
            tracks.push((a, Arc::new(Track { clock, period, op, keys, ease: super::ease::Ease::read(t.get("ease")) })));
        }
    }
    Timeline { id, clock, period, tracks }
}

/// Every timeline, in the order of their ids.
pub fn timelines() -> &'static [Timeline] {
    &all_timelines().all
}

/// The time markers of every timeline.
pub fn markers() -> &'static [Marker] {
    &all_timelines().markers
}

/// A marker of a clock by name, with or without `minecraft:`.
pub fn marker(clock: usize, name: &str) -> Option<&'static Marker> {
    let name = start_files::full(name);
    markers().iter().find(|m| m.clock == clock && m.name == name)
}

// ---------- the weather ----------

/// `WeatherAttributes`: what rain and thunder do.
fn weather(a: Attr) -> Option<&'static [Entry; 2]> {
    static ALL: OnceLock<Vec<Option<[Entry; 2]>>> = OnceLock::new();
    ALL.get_or_init(|| {
        // `ARGB.colorFromFloat`, and back to floats.
        let byte = |v: f32| (v * 255.0).floor() / 255.0;
        let color = |r: f32, g: f32, b: f32| [byte(r), byte(g), byte(b)];
        let night = color(0.48, 0.48, 1.0);
        ATTRIBUTES
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let both = |op: Op, rain: Val, thunder: Val| Some([Entry { op, by: rain }, Entry { op, by: thunder }]);
                let with = |[r, g, b]: [f32; 3], a: f32| Val::Argb([r, g, b, a]);
                match Attr(i as u8) {
                    Attr::SKY_COLOR => both(Op::BlendToGray, Val::Two([0.6, 0.75]), Val::Two([0.24, 0.94])),
                    Attr::FOG_COLOR => both(Op::Multiply, Val::Rgb(color(0.5, 0.5, 0.6)), Val::Rgb(color(0.25, 0.25, 0.3))),
                    Attr::CLOUD_COLOR => both(Op::BlendToGray, Val::Two([0.24, 0.5]), Val::Two([0.095, 0.94])),
                    Attr::SKY_LIGHT_LEVEL => both(Op::AlphaBlend, Val::Two([4.0, 0.3125]), Val::Two([4.0, 0.52734375])),
                    Attr::SKY_LIGHT_COLOR => both(Op::AlphaBlend, with(night, byte(0.3125)), with(night, byte(0.52734375))),
                    Attr::SKY_LIGHT_FACTOR => both(Op::AlphaBlend, Val::Two([0.24, 0.3125]), Val::Two([0.24, 0.52734375])),
                    Attr::STAR_BRIGHTNESS => both(Op::Override, Val::Float(0.0), Val::Float(0.0)),
                    Attr::SUNRISE_SUNSET_COLOR => both(Op::Multiply, with(color(0.5, 0.5, 0.6), 1.0), with(color(0.25, 0.25, 0.3), 1.0)),
                    Attr::BEES_STAY_IN_HIVE => both(Op::Override, Val::Bool(true), Val::Bool(true)),
                    _ => None,
                }
            })
            .collect()
    })[a.0 as usize]
        .as_ref()
}

fn weathered(a: Attr, mut v: Val, rain: f32, thunder: f32) -> Val {
    let Some(by) = weather(a) else { return v };
    for (entry, much) in by.iter().zip([rain - thunder, thunder]) {
        if much > 0.0 {
            let there = entry.op.apply(v.clone(), &entry.by);
            v = between(much, &v, &there, 0.0);
        }
    }
    v
}

// ---------- the system ----------

/// What the attributes of a dimension depend on besides the place: its clocks and weather.
#[derive(Clone, Debug, PartialEq)]
pub struct Now {
    pub dim: Dim,
    clocks: [i64; 2],
    /// The clocks data packs brought.
    more: Option<Arc<[i64]>>,
    rain: f32,
    thunder: f32,
}

impl Now {
    pub fn of(dim: Dim, time: &Time) -> Now {
        let clock = |i: usize| time.clock_in(dim, i).total;
        let (rain, thunder) = match time.skies.everywhere(dim) {
            _ if !dim.has_weather() => (0.0, 0.0),
            Some((rain, thunder)) => (rain, rain * thunder),
            None if time.skies.of(dim).is_none() => (time.rain_level(), time.thunder_level()),
            // (Where it only rains here and there, the place would have to be known.)
            None => (0.0, 0.0),
        };
        Now { dim, clocks: [clock(0), clock(1)], more: (time.clocks.len() > 2).then(|| (2..time.clocks.len()).map(clock).collect()), rain, thunder }
    }

    /// A fair day, `day_time` ticks into the world.
    #[cfg(test)]
    pub fn on_day(dim: Dim, day_time: i64) -> Now {
        let mut t = Time::default();
        t.clocks[super::time::OVERWORLD].total = day_time;
        Now::of(dim, &t)
    }

    fn clock(&self, i: usize) -> i64 {
        match i {
            0 | 1 => self.clocks[i],
            _ => self.more.as_ref().and_then(|m| m.get(i - 2)).copied().unwrap_or(0),
        }
    }

    /// `ServerClockManager.isAtTimeMarker`.
    pub fn is_at(&self, m: &Marker) -> bool {
        m.occurs_at(self.clock(m.clock))
    }

    /// An attribute at a place, whose biome is only looked up if that matters.
    pub fn at(&self, a: Attr, biome: impl FnOnce() -> u8) -> Val {
        let s = sampler(self.dim, a);
        if s.fixed() { s.base.clone() } else { s.value(a, s.by_biome.then(biome), Some(self)) }
    }

    /// An attribute of the dimension as such (`getDimensionValue`): what biomes say of it does
    /// not count.
    pub fn everywhere(&self, a: Attr) -> Val {
        let s = sampler(self.dim, a);
        if s.fixed() { s.base.clone() } else { s.value(a, None, Some(self)) }
    }
}

/// An attribute's value where only the dimension type has a say in it, which is most often so.
pub fn fixed(d: Dim, a: Attr) -> Option<&'static Val> {
    let s = sampler(d, a);
    s.fixed().then_some(&s.base)
}

/// Whether an attribute changes with time or the weather in a dimension.
pub fn by_clock(d: Dim, a: Attr) -> bool {
    let s = sampler(d, a);
    !s.tracks.is_empty() || s.weather
}

/// An attribute while the world is made: no clock runs and there is no weather yet
/// (`WorldGenRegion.environmentAttributes`).
pub fn in_worldgen(d: Dim, a: Attr, biome: u8) -> Val {
    let s = sampler(d, a);
    if s.by_biome { s.value(a, Some(biome), None) } else { s.base.clone() }
}

/// How an attribute comes about in a dimension.
struct Sampler {
    /// What the dimension's type makes of the default.
    base: Val,
    /// Whether any biome says something of it.
    by_biome: bool,
    tracks: Vec<Arc<Track>>,
    weather: bool,
}

impl Sampler {
    #[inline]
    fn fixed(&self) -> bool {
        !self.by_biome && self.tracks.is_empty() && !self.weather
    }

    fn value(&self, a: Attr, biome: Option<u8>, now: Option<&Now>) -> Val {
        let mut v = self.base.clone();
        if let Some(e) = biome.and_then(|b| biome_entries(a).get(b as usize)?.as_ref()) {
            v = e.op.apply(v, &e.by);
        }
        if let Some(now) = now {
            for t in &self.tracks {
                v = t.op.apply(v, &t.at(now));
            }
            if self.weather {
                v = weathered(a, v, now.rain, now.thunder);
            }
        }
        sane(a, v)
    }
}

/// `AttributeRange.sanitize`.
fn sane(a: Attr, v: Val) -> Val {
    match (v, a.def().range) {
        (Val::Float(v), Some((lo, hi))) => Val::Float(if v.is_nan() { v } else { v.clamp(lo, hi) }),
        (v, _) => v,
    }
}

/// What each biome says of an attribute, by Flint's biome ids; empty if none does.
fn biome_entries(a: Attr) -> &'static [Option<Entry>] {
    static ALL: OnceLock<Vec<Vec<Option<Entry>>>> = OnceLock::new();
    &ALL.get_or_init(|| {
        let biomes = &registry().biomes;
        let mut all: Vec<Vec<Option<Entry>>> = vec![Vec::new(); ATTRIBUTES.len()];
        for (b, (name, _)) in biomes.iter().enumerate() {
            for (a, e) in datapack_json(&format!("worldgen/biome/{name}")).iter().flat_map(entries) {
                let list = &mut all[a.0 as usize];
                list.resize(biomes.len(), None);
                list[b] = Some(e);
            }
        }
        all
    })[a.0 as usize]
}

fn sampler(d: Dim, a: Attr) -> &'static Sampler {
    static ALL: PerType<Vec<Sampler>> = PerType::new();
    &ALL.get(d, samplers)[a.0 as usize]
}

fn samplers(d: Dim) -> Vec<Sampler> {
    let ty = crate::world::dimtype::get(d);
    let mut said = entries(&ty.json);
    let timelines: Vec<&Timeline> = ty.timelines().iter().filter_map(|id| timelines().iter().find(|t| t.id == *id)).collect();
    (0..ATTRIBUTES.len() as u8)
        .map(Attr)
        .map(|a| {
            let own = said.iter().position(|(b, _)| *b == a).map(|i| said.swap_remove(i).1);
            let default = (a.def().default)();
            let mut s = Sampler {
                base: own.map_or(default.clone(), |e| e.op.apply(default, &e.by)),
                by_biome: !biome_entries(a).is_empty(),
                tracks: timelines.iter().flat_map(|t| t.tracks.iter().filter(|(b, _)| *b == a).map(|(_, t)| t.clone())).collect(),
                weather: d.has_weather() && weather(a).is_some(),
            };
            if s.fixed() {
                s.base = sane(a, s.base);
            }
            s
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(n: &Now, a: Attr) -> f32 {
        n.everywhere(a).as_f32()
    }

    /// The sky of the overworld through a day, as vanilla's `day.json` and the weather have it.
    #[test]
    fn a_day_in_the_overworld() {
        let darken = |time: i64, rain: f32, thunder: f32| (15.0 - number(&Now { rain, thunder, ..Now::on_day(Dim::Overworld, time) }, Attr::SKY_LIGHT_LEVEL)) as i32;
        assert_eq!([(6000, 0.0, 0.0), (18000, 0.0, 0.0), (6000, 1.0, 0.0), (6000, 1.0, 1.0)].map(|(t, r, th)| darken(t, r, th)), [0, 11, 3, 5]);
        let day = |t| Now::on_day(Dim::Overworld, t);
        let burn = |t| day(t).everywhere(Attr::MONSTERS_BURN).as_bool();
        assert_eq!([6000, 18000, 23460].map(burn), [true, false, true]);
        let sun = |t| number(&day(t), Attr::SUN_ANGLE).rem_euclid(360.0);
        assert!(sun(6000) < 0.01 || sun(6000) > 359.99, "{}", sun(6000));
        assert!((sun(18000) - 180.0).abs() < 0.5 && (270.0..360.0).contains(&sun(0)));
        // Every day has its moon.
        assert_eq!([0, 24000, 24000 * 4, 24000 * 8].map(|t| day(t).everywhere(Attr::MOON_PHASE).word()), ["full_moon", "waning_gibbous", "new_moon", "full_moon"]);
        // Villagers' days.
        assert_eq!([10, 3000, 9000, 13000].map(|t| day(t).everywhere(Attr::VILLAGER_ACTIVITY).word()), ["idle", "work", "meet", "rest"]);
        assert!(day(18000).everywhere(Attr::BEES_STAY_IN_HIVE).as_bool() && !day(6000).everywhere(Attr::BEES_STAY_IN_HIVE).as_bool());
    }

    /// What does not change all the time costs nothing to ask for.
    #[test]
    fn most_attributes_are_settled() {
        for d in [Dim::Overworld, Dim::Nether, Dim::End] {
            for a in [Attr::FAST_LAVA, Attr::WATER_EVAPORATES, Attr::PIGLINS_ZOMBIFY, Attr::BED_RULE, Attr::CAN_START_RAID] {
                assert!(fixed(d, a).is_some(), "{d:?} {a:?}");
            }
        }
        assert!(fixed(Dim::Overworld, Attr::SKY_LIGHT_LEVEL).is_none() && by_clock(Dim::Overworld, Attr::SKY_LIGHT_LEVEL));
        assert_eq!([Dim::Overworld, Dim::Nether, Dim::End].map(|d| fixed(d, Attr::FAST_LAVA).unwrap().as_bool()), [false, true, false]);
        let melts = |b: &str| Now::on_day(Dim::Overworld, 0).at(Attr::SNOW_GOLEM_MELTS, || registry().biome(b).unwrap()).as_bool();
        assert_eq!((melts("desert"), melts("plains")), (true, false));
    }

    /// Every file of vanilla's is understood to the last field.
    #[test]
    fn vanillas_files_are_read() {
        assert_eq!(clocks().len(), 2);
        let ids: Vec<&str> = timelines().iter().map(|t| t.id.as_str()).collect();
        assert!(ids.contains(&"minecraft:day") && ids.contains(&"minecraft:moon"), "{ids:?}");
        assert!(timelines().iter().all(|t| !t.tracks.is_empty() || markers().iter().any(|m| m.timeline == t.id)));
        assert_eq!(marker(0, "noon").map(|m| (m.ticks, m.show_in_commands)), Some((6000, true)));
        for name in crate::vanilla::datapack().names().filter(|n| n.starts_with("worldgen/biome/") || n.starts_with("dimension_type/")) {
            let json = datapack_json(name.trim_end_matches(".json")).unwrap();
            let said = json.get("attributes").and_then(|a| a.as_object()).map_or(0, |a| a.len());
            assert_eq!(entries(&json).len(), said, "{name}");
        }
    }
}
