//! What environment attributes, what dimensions and biomes say of them, and timelines have to
//! look like: vanilla's codecs of `AttributeTypes`, `EnvironmentAttributeMap` and `Timeline`,
//! as tables for `codec::read`.
//!
//! A value comes out as `envattr::Val::read` takes it: colours as lists of floats.

use super::codec::{C, C::*, D, F, F::*, Read, elements, floats, id, not, read, read_fields, string};
use super::component_format::{POS, RGB, SOUND, TEMPLATE, TEXT, WHOLE_ARGB};
use super::ease;
use super::envattr::{Attr, Given, Kind, OPS, Op};
use super::predicate::show;
use crate::command::snbt::java_float;
use crate::nbt::{Compound, Tag};

/// `Activity`, in the order of `mob::brain::Activity`.
pub const ACTIVITIES: [&str; 26] = [
    "core",
    "idle",
    "work",
    "play",
    "rest",
    "meet",
    "panic",
    "raid",
    "pre_raid",
    "hide",
    "fight",
    "celebrate",
    "admire_item",
    "avoid",
    "ride",
    "play_dead",
    "long_jump",
    "ram",
    "tongue",
    "swim",
    "lay_spawn",
    "sniff",
    "investigate",
    "roar",
    "emerge",
    "dig",
];
/// `MoonPhase`, in their order.
pub const MOON_PHASES: [&str; 8] = ["full_moon", "waning_gibbous", "third_quarter", "waning_crescent", "new_moon", "waxing_crescent", "first_quarter", "waxing_gibbous"];

/// The names values of a kind can have, without `minecraft:`.
pub fn words(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Tri => &["true", "false", "default"],
        Kind::Moon => &MOON_PHASES,
        Kind::Activity => &ACTIVITIES,
        _ => &[],
    }
}

/// An entry of the registry of environment attributes (`EnvironmentAttributes.CODEC`): its id.
pub fn attribute(t: &Tag) -> Read<Attr> {
    id(t).then(|id| match id.strip_prefix("minecraft:").and_then(Attr::by_name) {
        Some(a) => Read::ok(a),
        None => Read::fail(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:environment_attribute]: {id}")),
    })
}

/// `EnvironmentAttribute.valueCodec`.
pub fn value(a: Attr, t: &Tag) -> Read {
    let def = a.def();
    let read = read(codec(def.kind), t);
    let Some((lo, hi)) = def.range else { return read };
    read.then(|t| match t {
        // (`AttributeRange.ofFloat`.)
        Tag::Float(v) if !(v >= lo && v <= hi) => Read::fail(format!("{} is not in range [{}; {}]", number(v), number(lo), number(hi))),
        t => Read::ok(t),
    })
}

fn number(v: f32) -> String {
    java_float(v as f64, true)
}

fn codec(kind: Kind) -> &'static C {
    match kind {
        Kind::Bool => &Bool,
        Kind::Tri => &C::Own(tri_state),
        Kind::Float => &Float,
        Kind::Rgb => &C::Own(rgb),
        Kind::Argb => &C::Own(argb),
        Kind::Moon => &Enum(&MOON_PHASES),
        Kind::Activity => &Named("activity"),
        Kind::BedRule => &BED_RULE,
        Kind::Particle => &PARTICLE,
        Kind::Particles => &List(&Rec(&[Must("particle", PARTICLE), Must("probability", FloatOf(0.0, 1.0))])),
        Kind::Music => &Rec(&[May("default", MUSIC), May("creative", MUSIC), May("underwater", MUSIC)]),
        Kind::Sounds => &SOUNDS,
        Kind::Spawns => &SPAWNS,
    }
}

/// Activities, for `codec::known`.
pub fn is_activity(name: &str) -> bool {
    ACTIVITIES.contains(&name)
}

/// `TriState.CODEC`.
fn tri_state(t: &Tag) -> Read {
    super::codec::either(read(&Bool, t).map(|v| Tag::String(if v == Tag::Byte(0) { "false" } else { "true" }.into())), || read(&Enum(&["true", "false", "default"]), t))
}

// ---------- colours ----------

/// `ExtraCodecs.hexColor`.
fn hex(t: &Tag, digits: usize) -> Read<i32> {
    string(t).then(|s| {
        let Some(hex) = s.strip_prefix('#') else { return Read::fail("Hex color must begin with #") };
        let n = hex.encode_utf16().count();
        if n != digits {
            return Read::fail(format!("Hex color is wrong size, expected {digits} digits but got {n}"));
        }
        match u32::from_str_radix(hex, 16) {
            Ok(v) if !hex.starts_with('+') => Read::ok(v as i32),
            _ => Read::fail(format!("Invalid color value: {s}")),
        }
    })
}

fn list(v: &[f32]) -> Tag {
    Tag::List(5, v.iter().map(|v| Tag::Float(*v)).collect())
}

fn channels(c: i32) -> [f32; 4] {
    let [a, r, g, b] = c.to_be_bytes();
    [r, g, b, a].map(|v| v as f32 / 255.0)
}

/// `STRING_RGB_VEC3_COLOR`.
fn rgb(t: &Tag) -> Read {
    let whole = |c: i32| list(&channels(c)[..3]);
    super::codec::either(hex(t, 6).map(whole), || super::codec::either(floats(t, 3).map(|v| list(&v)), || super::codec::int(t).map(whole)))
}

/// `STRING_ARGB_VEC4_COLOR`: red, green, blue, alpha in a list, but the alpha first in a number.
fn argb(t: &Tag) -> Read {
    let whole = |c: i32| list(&channels(c));
    super::codec::either(hex(t, 8).map(whole), || super::codec::either(floats(t, 4).map(|v| list(&v)), || super::codec::int(t).map(whole)))
}

// ---------- the others ----------

const RULE: C = Enum(&["always", "when_dark", "never"]);
const BED_RULE: C = Rec(&[
    Must("can_sleep", RULE),
    Must("can_set_spawn", RULE),
    Or("destroy_on_use", Bool, D::Bool(false)),
    Or("destroy_on_leave", Bool, D::Bool(false)),
    May("error_message", TEXT),
]);

const MUSIC: C = Rec(&[Must("sound", SOUND), Must("min_delay", NotNegative), Must("max_delay", NotNegative), Or("replace_current_music", Bool, D::Bool(false))]);

const ADDITION: C = Rec(&[Must("sound", SOUND), Must("tick_chance", Double)]);
const SOUNDS: C = Rec(&[
    May("loop", SOUND),
    May("mood", Rec(&[Must("sound", SOUND), Must("tick_delay", Int), Must("block_search_extent", Int), Must("offset", Double)])),
    Or("additions", Compact(&List(&ADDITION), &ADDITION), D::Nothing),
]);

/// `ScalableParticleOptionsBase.SCALE`.
const SCALE: C = Then(&Float, |t| match t {
    Tag::Float(v) if !(0.01..=4.0).contains(&v) => Read::fail(format!("Value must be within range [0.01;4.0]: {}", number(v))),
    t => Read::ok(t),
});

/// `ParticleTypes.CODEC`.
const PARTICLE: C = By("type", &Named("particle_type"), particle_fields);

/// A particle's options, read as `/particle` does (`ParticleArgument.readParticle`).
pub fn particle_options(kind: &str, given: &Compound) -> Read<Compound> {
    read_fields(particle_fields(kind), given)
}

fn particle_fields(kind: &str) -> &'static [F] {
    match kind {
        "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => {
            &[Must("block_state", Either(&Either(&Named("block"), &By("id", &Named("block"), |_| &[Lenient("properties", Map(&Str, &ANY))])), &Named("block")))]
        }
        "geyser" | "geyser_plume" => &[Must("water_blocks", Positive)],
        "geyser_base" | "geyser_poof" => &[Must("water_blocks", Positive), Must("burst_impulse_base", Float)],
        "dragon_breath" => &[Or("power", Float, D::Float(1.0))],
        "dust" => &[Must("color", RGB), Must("scale", SCALE)],
        "dust_color_transition" => &[Must("from_color", RGB), Must("to_color", RGB), Must("scale", SCALE)],
        "effect" | "instant_effect" => &[Or("color", RGB, D::Int(-1)), Or("power", Float, D::Float(1.0))],
        "entity_effect" | "tinted_leaves" | "flash" => &[Must("color", WHOLE_ARGB)],
        "sculk_charge" => &[Must("roll", Float)],
        "item" => &[Must("item", TEMPLATE)],
        "vibration" => &[
            Must(
                "destination",
                Then(&By("type", &Named("position_source_type"), |kind| if kind == "block" { &[Must("pos", POS)] } else { &[Must("source_entity", UUID), Or("y_offset", Float, D::Float(0.0))] }), |t| {
                    if t.as_compound().and_then(|c| c.str("type")) == Some("minecraft:entity") { Read::fail("Entity position sources are not allowed") } else { Read::ok(t) }
                }),
            ),
            Must("arrival_in_ticks", Int),
        ],
        "trail" => &[Must("target", C::Own(|t| three(t))), Must("color", RGB), Must("duration", Positive)],
        "current_down" => &[Must("radius", NotNegativeF)],
        "bubble_column_up" => &[Or("pop_chance", FloatIn(0.0, 1.0), D::Float(0.0))],
        "shriek" => &[Must("delay", Int)],
        _ => &[],
    }
}
const UUID: C = C::Own(|t| super::codec::ints(t, 4));
const ANY: C = C::Own(|t| Read::ok(t.clone()));

/// `Vec3.CODEC`.
fn three(t: &Tag) -> Read {
    read(&List(&Double), t).then(|l| match l.as_list().map_or(0, |l| l.len()) {
        3 => Read::ok(l),
        n if n < 3 => Read::fail("Input is not a list of 3 elements"),
        _ => Read::partial(l.as_list().map(|l| Tag::List(6, l[..3].to_vec())), "Input is not a list of 3 elements"),
    })
}

/// `MobSpawnSettings.CODEC`.
const SPAWNS: C = Rec(&[
    Must(
        "spawns_by_category",
        Map(
            &Enum(&["monster", "creature", "ambient", "axolotls", "underground_water_creature", "water_creature", "water_ambient", "misc"]),
            &List(&Rec(&[Must("type", Named("entity_type")), Must("count", COUNT), Must("weight", NotNegative)])),
        ),
    ),
    Must("spawn_costs", Map(&Named("entity_type"), &Rec(&[Must("energy_budget", Double), Must("charge", Double)]))),
]);

/// `ChatType.DIRECT_CODEC`.
pub fn chat_type(t: &Tag) -> Read {
    const DECORATION: C = Rec(&[
        Must("translation_key", Str),
        Must("parameters", List(&Enum(&["sender", "target", "content"]))),
        Or("style", C::Own(super::component_format::style), D::Empty),
    ]);
    read(&Rec(&[Must("chat", DECORATION), Must("narration", DECORATION)]), t)
}

/// `EnchantmentProvider.DIRECT_CODEC`.
pub fn enchantment_provider(t: &Tag) -> Read {
    const PROVIDER: C = By("type", &Named("enchantment_provider_type"), |kind| match kind {
        "single" => &[Must("enchantment", Reg("enchantment")), Must("level", COUNT)],
        "by_cost" => &[Must("enchantments", Set("enchantment")), Must("cost", COUNT)],
        _ => &[Must("enchantments", Set("enchantment")), Must("min_cost", IntIn(1, 10000)), Must("max_cost_span", IntIn(0, 10000))],
    });
    read(&PROVIDER, t)
}

/// `IntProviders.CODEC`.
const COUNT: C = C::Own(|t| read(&Either(&Int, &COUNTS), t));
const COUNTS: C = By("type", &Named("int_provider_type"), |kind| match kind {
    "constant" => &[Must("value", Int)],
    "clamped" => &[F::Own(|c| from_to(&[Must("source", COUNT), Must("min_inclusive", Int), Must("max_inclusive", Int)], c))],
    "weighted_list" => &[Must(
        "distribution",
        Then(&List(&Rec(&[Must("data", COUNT), Must("weight", NotNegative)])), |t| {
            let any = t.as_list().unwrap_or_default().iter().any(|e| e.as_compound().and_then(|c| c.int("weight")).is_some_and(|w| w > 0));
            if any { Read::ok(t) } else { Read::fail("Weighted list must contain at least one entry with non-zero weight") }
        }),
    )],
    "clamped_normal" => &[F::Own(|c| {
        read_fields(&[Must("mean", Float), Must("deviation", Float), Must("min_inclusive", Int), Must("max_inclusive", Int)], c).then(|c| larger(c, "min_inclusive", "max_inclusive"))
    })],
    "trapezoid" => &[F::Own(|c| {
        read_fields(&[Must("min", Int), Must("max", Int), Must("plateau", Int)], c).then(|c| larger(c, "min", "max")).then(|c| {
            let get = |k: &str| c.int(k).unwrap_or(0);
            if get("plateau") > get("max") - get("min") {
                return Read::fail(format!("Plateau can at most be the full span: [{}, {}]", get("min"), get("max")));
            }
            Read::ok(c)
        })
    })],
    // uniform, biased_to_bottom, very_biased_to_bottom
    _ => &[F::Own(|c| from_to(&[Must("min_inclusive", Int), Must("max_inclusive", Int)], c))],
});

fn from_to(fields: &[F], c: &Compound) -> Read<Compound> {
    read_fields(fields, c).then(|c| match (c.int("min_inclusive"), c.int("max_inclusive")) {
        (Some(a), Some(b)) if b < a => Read::fail(format!("Max must be at least min, min_inclusive: {a}, max_inclusive: {b}")),
        _ => Read::ok(c),
    })
}

fn larger(c: Compound, min: &str, max: &str) -> Read<Compound> {
    match (c.int(min), c.int(max)) {
        (Some(a), Some(b)) if b < a => Read::fail(format!("Max must be larger than min: [{a}, {b}]")),
        _ => Read::ok(c),
    }
}

// ---------- what is said of them ----------

/// `AttributeType.modifierCodec`.
fn modifier(kind: Kind, t: &Tag) -> Read<Op> {
    read(&Enum(&OPS), t).then(|t| {
        let name = t.as_str().unwrap_or("");
        match Op::by_name(name).filter(|op| op.given(kind).is_some()) {
            Some(op) => Read::ok(op),
            None => Read::fail(format!("Unknown element id: {}", name.to_uppercase())),
        }
    })
}

/// `AttributeModifier.argumentCodec`.
fn argument(a: Attr, op: Op, t: &Tag) -> Read {
    match op.given(a.def().kind) {
        Some(Given::Bool) => read(&Bool, t),
        Some(Given::Float) => read(&Float, t),
        Some(Given::Rgb) => rgb(t),
        Some(Given::Argb) => argb(t),
        Some(Given::Gray) => read(&Rec(&[Must("brightness", FloatOf(0.0, 1.0)), Must("factor", FloatOf(0.0, 1.0))]), t),
        // (`FloatWithAlpha`: one that goes all the way is only the number.)
        Some(Given::FloatWithAlpha) => read(
            &Either(
                &Float,
                &Then(&Rec(&[Must("value", Float), Or("alpha", FloatOf(0.0, 1.0), D::Float(1.0))]), |t| match t.as_compound() {
                    Some(c) if c.get("alpha").is_none() => Read::ok(c.get("value").cloned().unwrap_or(t)),
                    _ => Read::ok(t),
                }),
            ),
            t,
        ),
        Some(Given::Value) | None => value(a, t),
    }
}

/// `EnvironmentAttributeMap.Entry.createCodec`: a value, or a modifier and what it is given.
fn entry(a: Attr, t: &Tag) -> Read {
    super::codec::either(value(a, t), || {
        let Tag::Compound(c) = t else { return not("a map", t) };
        super::codec::field_with("modifier", c, |t| modifier(a.def().kind, t)).then(|op| {
            super::codec::field_with("argument", c, |t| argument(a, op, t)).map(|by| {
                if op == Op::Override {
                    return by;
                }
                let mut out = Compound::new();
                out.insert("modifier", Tag::String(op.name().into()));
                out.insert("argument", by);
                Tag::Compound(out)
            })
        })
    })
}

/// `EnvironmentAttributeMap.CODEC`.
pub fn map(t: &Tag) -> Read {
    by_attribute(t, entry)
}

/// `CODEC_ONLY_POSITIONAL`: what a biome says of the attributes.
pub fn biome_map(t: &Tag) -> Read {
    map(t).then(|t| {
        let positional = |id: &str| id.strip_prefix("minecraft:").and_then(Attr::by_name).is_none_or(|a| a.def().positional);
        let bad: Vec<&str> = t.as_compound().into_iter().flat_map(|c| &c.0).map(|(id, _)| id.as_str()).filter(|id| !positional(id)).collect();
        if bad.is_empty() { Read::ok(t) } else { Read::fail(format!("The following attributes cannot be positional: [{}]", bad.join(", "))) }
    })
}

/// `dispatchedMap` over the attributes.
fn by_attribute(t: &Tag, each: impl Fn(Attr, &Tag) -> Read) -> Read {
    let key = |k: &str| attribute(&Tag::String(k.into())).map(|a| format!("minecraft:{}", a.def().name));
    let value = |k: &str, t: &Tag| Attr::by_name(k.strip_prefix("minecraft:").unwrap_or(k)).map_or_else(|| Read::fail(""), |a| each(a, t));
    super::codec::map(t, key, value, true, str::to_string)
}

// ---------- timelines ----------

/// `Timeline.DIRECT_CODEC`.
pub fn timeline(t: &Tag) -> Read {
    const MARKERS: C = Map(&Id, &Either(&NotNegative, &Rec(&[Must("ticks", NotNegative), Or("show_in_commands", Bool, D::Bool(false))])));
    const TIMELINE: C =
        Rec(&[Must("clock", Id), May("period_ticks", Positive), Or("tracks", C::Own(|t| by_attribute(t, track)), D::Empty), Or("time_markers", MARKERS, D::Empty)]);
    read(&TIMELINE, t).then(|t| {
        let Some((c, period)) = t.as_compound().and_then(|c| Some((c, c.int("period_ticks")?))) else { return Read::ok(t) };
        for (name, m) in c.compound("time_markers").into_iter().flat_map(|c| &c.0) {
            let ticks = m.as_i64().or_else(|| m.as_compound()?.int("ticks")).unwrap_or(0);
            if !(0..period).contains(&ticks) {
                return Read::fail(format!("Time Marker ResourceKey[minecraft:clock_time_marker / {name}] must be in range [0; {period})"));
            }
        }
        let mut wrong = None;
        for (_, track) in c.compound("tracks").into_iter().flat_map(|c| &c.0) {
            let late = keyframes(track).into_iter().find(|ticks| !(0..=period).contains(ticks));
            if let Some(ticks) = late {
                let e = format!("Keyframe at tick {ticks} must be in range [0; {period}]");
                wrong = Some(wrong.map_or(e.clone(), |w| format!("{e}; {w}")));
            }
        }
        match wrong {
            Some(e) => Read::partial(Some(t), e),
            None => Read::ok(t),
        }
    })
}

// ---------- dimension types ----------

/// `DimensionType.DIRECT_CODEC`. (Whether its clock and its timelines are there is another
/// question: data::entry_check.)
pub fn dimension_type(t: &Tag) -> Read {
    const TYPE: C = Rec(&[
        Or("has_fixed_time", Bool, D::Bool(false)),
        Must("has_skylight", Bool),
        Must("has_ceiling", Bool),
        Must("has_ender_dragon_fight", Bool),
        Must("coordinate_scale", C::Own(scale)),
        Must("min_y", IntOf(-2032, 2031)),
        Must("height", IntOf(16, 4064)),
        Must("logical_height", IntOf(0, 4064)),
        Must("infiniburn", C::Set("block")),
        Must("ambient_light", Float),
        Must("monster_spawn_light_level", Then(&COUNT, light_level)),
        Must("monster_spawn_block_light_limit", IntOf(0, 15)),
        Or("skybox", Enum(&["none", "overworld", "end"]), D::Str("overworld")),
        Or("cardinal_light", Enum(&["default", "nether"]), D::Str("default")),
        Or("attributes", C::Own(map), D::Empty),
        Or("timelines", C::Own(some_timelines), D::Nothing),
        May("default_clock", Id),
    ]);
    read(&TYPE, t).then(|ty| {
        let get = |k: &str| ty.as_compound().and_then(|c| c.int(k)).unwrap_or(0);
        let (min_y, height) = (get("min_y"), get("height"));
        let wrong = [
            (height < 16, "height has to be at least 16"),
            (min_y + height > 2032, "min_y + height cannot be higher than: 2032"),
            (get("logical_height") > height, "logical_height cannot be higher than height"),
            (height % 16 != 0, "height has to be multiple of 16"),
            (min_y % 16 != 0, "min_y has to be a multiple of 16"),
        ];
        match wrong.into_iter().find(|w| w.0) {
            Some((_, why)) => Read::fail(format!("Caught exception decoding {}: {why}", show(t))),
            None => Read::ok(ty),
        }
    })
}

/// `Codec.doubleRange(1.0E-5F, 3.0E7)`.
fn scale(t: &Tag) -> Read {
    let (lo, hi) = (1.0e-5f32 as f64, 3.0e7);
    read(&Double, t).then(|t| match t {
        Tag::Double(v) if !(lo..=hi).contains(&v) => Read::fail(format!("Value {} outside of range [{}:{}]", java_float(v, false), java_float(lo, false), java_float(hi, false))),
        t => Read::ok(t),
    })
}

/// Some timelines, there or not.
fn some_timelines(t: &Tag) -> Read {
    let tag = string(t).then(|s| match s.strip_prefix('#') {
        Some(name) => id(&Tag::String(name.into())).map(|id| Tag::String(format!("#{id}"))),
        None => Read::fail("Not a tag id"),
    });
    super::codec::either(tag, || super::codec::either(read(&List(&Id), t), || read(&Id, t)))
}

/// `IntProviders.codec(0, 15)`.
fn light_level(t: Tag) -> Read {
    let (lo, hi) = range(&t);
    if lo < 0 {
        Read::fail(format!("Value provider too low: 0 [{lo}-{hi}]"))
    } else if hi > 15 {
        Read::fail(format!("Value provider too high: 15 [{lo}-{hi}]"))
    } else {
        Read::ok(t)
    }
}

/// `minInclusive` and `maxInclusive` of an int provider.
fn range(t: &Tag) -> (i64, i64) {
    let Some(c) = t.as_compound() else { return (t.as_i64().unwrap_or(0), t.as_i64().unwrap_or(0)) };
    let get = |k: &str| c.int(k).unwrap_or(0);
    match c.str("type").map(|s| s.strip_prefix("minecraft:").unwrap_or(s)) {
        Some("constant") => (get("value"), get("value")),
        Some("trapezoid") => (get("min"), get("max")),
        Some("clamped") => {
            let (lo, hi) = c.get("source").map_or((0, 0), range);
            (lo.max(get("min_inclusive")), hi.min(get("max_inclusive")))
        }
        Some("weighted_list") => {
            let all = c.get("distribution").and_then(Tag::as_list).unwrap_or_default().iter().filter_map(|e| Some(range(e.as_compound()?.get("data")?)));
            all.fold((i32::MAX as i64, i32::MIN as i64), |(lo, hi), (a, b)| (lo.min(a), hi.max(b)))
        }
        _ => (get("min_inclusive"), get("max_inclusive")),
    }
}

/// The ticks of a track's keyframes.
fn keyframes(track: &Tag) -> Vec<i64> {
    let list = track.as_compound().and_then(|c| c.get("keyframes")).and_then(Tag::as_list).unwrap_or_default();
    list.iter().filter_map(|k| k.as_compound()?.int("ticks")).collect()
}

/// `AttributeTrack.createCodec`.
fn track(a: Attr, t: &Tag) -> Read {
    let Tag::Compound(c) = t else { return not("a map", t) };
    let op = c.get("modifier").map_or(Read::ok(Op::Override), |t| modifier(a.def().kind, t));
    op.then(|op| {
        let frames = super::codec::field_with("keyframes", c, |t| {
            let Some(items) = elements(t) else { return not("a list", t) };
            let (mut out, mut err): (Vec<Tag>, Option<String>) = (Vec::new(), None);
            for e in items.iter() {
                let r = keyframe(a, op, e);
                if let Some(e) = r.err {
                    err = Some(err.map_or(e.clone(), |w| format!("{e}; {w}")));
                }
                out.extend(r.val);
            }
            Read { val: Some(super::codec::list_of(out)), err }.then(in_order)
        });
        frames.then(|frames| {
            let ease = c.get("ease").map_or(Read::ok(None), |t| read(&EASE, t).map(Some));
            ease.map(|ease| {
                let mut out = Compound::new();
                if op != Op::Override {
                    out.insert("modifier", Tag::String(op.name().into()));
                }
                out.insert("keyframes", frames);
                if let Some(e) = ease.filter(|e| e.as_str() != Some("linear")) {
                    out.insert("ease", e);
                }
                Tag::Compound(out)
            })
        })
    })
}

fn keyframe(a: Attr, op: Op, t: &Tag) -> Read {
    let Tag::Compound(c) = t else { return not("a map", t) };
    let ticks = super::codec::field("ticks", &NotNegative, c);
    let value = super::codec::field_with("value", c, |t| argument(a, op, t));
    let err = match (value.err, ticks.err) {
        (Some(a), Some(b)) => Some(format!("{a}; {b}")),
        (a, b) => a.or(b),
    };
    let both = ticks.val.zip(value.val).map(|(ticks, value)| {
        let mut out = Compound::new();
        out.insert("ticks", ticks);
        out.insert("value", value);
        Tag::Compound(out)
    });
    Read { val: both, err }
}

/// `KeyframeTrack.validateKeyframes`.
fn in_order(t: Tag) -> Read {
    let ticks: Vec<i64> = t.as_list().unwrap_or_default().iter().filter_map(|k| k.as_compound()?.int("ticks")).collect();
    let Some(&end) = ticks.last() else { return Read::fail("Keyframes must not be empty") };
    if !ticks.is_sorted() {
        return Read::fail("Keyframes must be ordered by ticks field");
    }
    if ticks.len() > 1 {
        // (Vanilla begins with the last one's, so that one may be there once less in a circle.)
        let (mut same, mut last) = (0, end);
        for t in ticks {
            if t == last {
                same += 1;
                if same > 2 {
                    return Read::fail(format!("More than 2 keyframes on same tick: {t}"));
                }
            } else {
                same = 0;
            }
            last = t;
        }
    }
    Read::ok(t)
}

/// `EasingType.CODEC`.
const EASE: C = Either(
    &C::Own(|t| string(t).then(|s| if ease::NAMES.contains(&s.as_str()) { Read::ok(Tag::String(s)) } else { Read::fail(format!("Unknown element id: {s}")) })),
    &Rec(&[Must(
        "cubic_bezier",
        Then(&ListOf(&Float, 4, 4), |t| {
            let at = |i: usize| t.as_list().and_then(|l| l.get(i)).and_then(Tag::as_f64).unwrap_or(0.0);
            for (i, name) in [(0, "x1"), (2, "x2")] {
                if at(i) < 0.0 || at(i) > 1.0 {
                    return Read::fail(format!("{name} must be in range [0; 1]"));
                }
            }
            Read::ok(t)
        }),
    )]),
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::codec::of_json;
    use crate::game::predicate::json_tag;
    use serde_json::{Value, json};

    fn wrong(format: fn(&Tag) -> Read, v: Value) -> String {
        of_json(|| format(&json_tag(&v))).err.unwrap_or_default()
    }

    /// What a vanilla server says of the same files.
    #[test]
    fn mistakes_are_told_like_vanilla() {
        let track = |attr: &str, t: Value| json!({"clock": "minecraft:overworld", "period_ticks": 10, "tracks": {attr: t}});
        let level = |t: Value| wrong(timeline, track("gameplay/sky_light_level", t));
        assert_eq!(level(json!({"keyframes": [{"ticks": 5, "value": 1}, {"ticks": 2, "value": 3}]})).split(" missed").next(), Some("Keyframes must be ordered by ticks field"));
        assert_eq!(level(json!({"keyframes": [{"ticks": 5, "value": 1}, {"ticks": 11, "value": 3}]})), "Keyframe at tick 11 must be in range [0; 10]");
        assert_eq!(level(json!({"modifier": "and", "keyframes": []})), "Unknown element id: AND missed input: {\"gameplay/sky_light_level\":{\"keyframes\":[],\"modifier\":\"and\"}}");
        assert!(level(json!({"keyframes": [{"ticks": 5, "value": 99}]})).starts_with("99.0 is not in range [0.0; 15.0]; Keyframes must not be empty"));
        assert_eq!(wrong(timeline, json!({"clock": 5})), "Not a string: 5");
        assert_eq!(wrong(biome_map, json!({"gameplay/fast_lava": true})), "The following attributes cannot be positional: [minecraft:gameplay/fast_lava]");
        let mut ty = crate::data::items::datapack_json("dimension_type/overworld").unwrap();
        assert_eq!(wrong(dimension_type, ty.clone()), "");
        ty["monster_spawn_light_level"] = json!({"type": "uniform", "min_inclusive": 0, "max_inclusive": 17});
        ty["has_ceiling"] = json!(1);
        assert_eq!(wrong(dimension_type, ty.clone()), "Value provider too high: 15 [0-17]; Not a boolean: 1");
        (ty["monster_spawn_light_level"], ty["has_ceiling"], ty["height"]) = (json!(3), json!(false), json!(256));
        assert!(wrong(dimension_type, ty).ends_with("}: logical_height cannot be higher than height"));
    }
}
