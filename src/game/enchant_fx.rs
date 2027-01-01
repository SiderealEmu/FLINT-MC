//! What the enchantments of data packs do (vanilla's `EnchantmentEffectComponents`).
//!
//! Vanilla's own enchantments are written out where they matter (`ItemStack::enchantment`):
//! that costs nothing on a server without packs and keeps the busy paths short. A pack can
//! bring enchantments of its own, or give vanilla's other effects: those are read here into
//! ready-made tables, and the same places ask the tables too (`sim/enchant_fx.rs`). When
//! nothing of the kind is there `any()` is false and nobody looks any further.
//!
//! An enchantment that a pack writes anew counts as the pack's when its effects or the slots
//! it works in differ from vanilla's. An item with one of the packs' enchantments does
//! everything by the tables: `ItemStack::enchantment` says 0 for vanilla's on it.

use super::item::ItemStack;
use super::predicate::{self, Cond};
use crate::data::start_files;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::P;
use crate::world::worldgen::feature::predicate::BlockPred;
use crate::world::worldgen::feature::state::{self, StateP};
use crate::world::worldgen::providers::FloatP;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicPtr, Ordering};

type R<T> = Result<T, String>;

// ---------- the numbers ----------

/// `LevelBasedValue`: a number that depends on the enchantment's level.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum PerLevel {
    Const(f32),
    Linear { base: f32, step: f32 },
    Clamped { value: Box<PerLevel>, min: f32, max: f32 },
    Fraction(Box<PerLevel>, Box<PerLevel>),
    Squared(f32),
    Exponent(Box<PerLevel>, Box<PerLevel>),
    Lookup(Vec<f32>, Box<PerLevel>),
}

impl PerLevel {
    pub fn parse(v: &Value) -> R<PerLevel> {
        if let Some(n) = v.as_f64() {
            return Ok(PerLevel::Const(n as f32));
        }
        let sub = |k: &str| PerLevel::parse(field(v, k)?).map(Box::new);
        Ok(match kind_of(v, "enchantment_level_based_value_type")? {
            "linear" => PerLevel::Linear { base: float(v, "base")?, step: float(v, "per_level_above_first")? },
            "clamped" => {
                let (min, max) = (float(v, "min")?, float(v, "max")?);
                if max <= min {
                    return Err(format!("Max must be larger than min, min: {min:?}, max: {max:?}"));
                }
                PerLevel::Clamped { value: sub("value")?, min, max }
            }
            "fraction" => PerLevel::Fraction(sub("numerator")?, sub("denominator")?),
            "levels_squared" => PerLevel::Squared(float(v, "added")?),
            "exponent" => PerLevel::Exponent(sub("base")?, sub("power")?),
            "lookup" => PerLevel::Lookup(list(v, "values")?.iter().map(num).collect::<R<_>>()?, sub("fallback")?),
            t => return Err(unknown("enchantment_level_based_value_type", t)),
        })
    }

    pub fn at(&self, level: i32) -> f32 {
        match self {
            PerLevel::Const(v) => *v,
            PerLevel::Linear { base, step } => base + step * (level - 1) as f32,
            PerLevel::Clamped { value, min, max } => value.at(level).clamp(*min, *max),
            PerLevel::Fraction(n, d) => match d.at(level) {
                0.0 => 0.0,
                d => n.at(level) / d,
            },
            PerLevel::Squared(added) => (level * level) as f32 + added,
            PerLevel::Exponent(b, p) => (b.at(level) as f64).powf(p.at(level) as f64) as f32,
            PerLevel::Lookup(values, fallback) => match usize::try_from(level - 1).ok().and_then(|i| values.get(i)) {
                Some(v) => *v,
                None => fallback.at(level),
            },
        }
    }
}

/// `EnchantmentValueEffect`: what an effect makes of a number.
#[derive(Clone, Debug)]
pub enum Change {
    Add(PerLevel),
    Multiply(PerLevel),
    Set(PerLevel),
    /// Every one of so many is taken away with this chance (Unbreaking).
    RemoveBinomial(PerLevel),
    Exponential { base: PerLevel, exponent: PerLevel },
    AllOf(Vec<Change>),
}

impl Change {
    fn parse(v: &Value) -> R<Change> {
        let sub = |k: &str| PerLevel::parse(field(v, k)?);
        Ok(match kind_of(v, "enchantment_value_effect_type")? {
            "add" => Change::Add(sub("value")?),
            "multiply" => Change::Multiply(sub("factor")?),
            "set" => Change::Set(sub("value")?),
            "remove_binomial" => Change::RemoveBinomial(sub("chance")?),
            "exponential" => Change::Exponential { base: sub("base")?, exponent: sub("exponent")? },
            "all_of" => Change::AllOf(list(v, "effects")?.iter().map(Change::parse).collect::<R<_>>()?),
            t => return Err(unknown("enchantment_value_effect_type", t)),
        })
    }

    /// `process`; `rng` gives numbers from 0 to 1.
    pub fn apply(&self, level: i32, v: f32, rng: &mut dyn FnMut() -> f32) -> f32 {
        match self {
            Change::Add(x) => v + x.at(level),
            Change::Multiply(x) => v * x.at(level),
            Change::Set(x) => x.at(level),
            Change::RemoveBinomial(chance) => v - binomial(v, chance.at(level), rng) as f32,
            Change::Exponential { base, exponent } => (v as f64 * (base.at(level) as f64).powf(exponent.at(level) as f64)) as f32,
            Change::AllOf(l) => l.iter().fold(v, |v, c| c.apply(level, v, rng)),
        }
    }
}

/// How many of `n` go, each with chance `p`: counted one by one, or for very many drawn from
/// the bell curve that comes to the same.
fn binomial(n: f32, p: f32, rng: &mut dyn FnMut() -> f32) -> i32 {
    if n <= 128.0 || n * p < 20.0 || n * (1.0 - p) < 20.0 {
        let mut gone = 0;
        let mut i = 0;
        while (i as f32) < n {
            gone += (rng() < p) as i32;
            i += 1;
        }
        return gone;
    }
    let mean = (n * p).floor() as f64;
    let dev = ((n * p * (1.0 - p)) as f64).sqrt();
    let (a, b) = (1.0 - rng() as f64, rng() as f64);
    let bell = (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos();
    ((mean + bell * dev).round() as i32).clamp(0, n as i32)
}

// ---------- what an effect does in the world ----------

/// A sound event of a file.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Heard {
    pub id: String,
    /// How far it carries, if the file says so.
    pub range: Option<f32>,
}

/// The same by the sounds' names, for mobs, who know them by these alone.
static RANGES: std::sync::LazyLock<parking_lot::Mutex<HashMap<String, f32>>> = std::sync::LazyLock::new(Default::default);

pub fn sound_range(id: &str) -> Option<f32> {
    RANGES.lock().get(id).copied()
}

pub fn note_range(id: &str, range: Option<f32>) {
    match range {
        Some(r) => RANGES.lock().insert(id.to_string(), r),
        None => RANGES.lock().remove(id),
    };
}

/// How far a sound is heard (`SoundEvent.getRange`). `java`: the event's name; one a data pack
/// wrote out has its namespace.
pub fn sound_reach(java: &str, volume: f32) -> f64 {
    let said = if java.contains(':') { sound_range(java) } else { None };
    said.map_or_else(|| 16.0 * volume.max(1.0) as f64, f64::from)
}

/// A place a particle appears at along one axis.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// Anywhere in the box instead of at the feet.
    pub in_box: bool,
    pub offset: f32,
    pub scale: f32,
}

/// A particle's speed along one axis.
#[derive(Clone, Debug)]
pub struct Speed {
    pub of_movement: f32,
    pub base: FloatP,
}

/// `EnchantmentAttributeEffect`.
#[derive(Clone, Debug)]
pub struct AttrFx {
    /// The modifier's id, without the slot that is put behind it.
    pub id: String,
    pub attribute: u8,
    pub amount: PerLevel,
    /// 0 add, 1 multiply base, 2 multiply total.
    pub op: u8,
}

impl AttrFx {
    /// `idForSlot`.
    fn id_in(&self, slot: usize) -> String {
        format!("{}/{}", self.id, SLOTS[slot])
    }
}

/// `ExplodeEffect`.
#[derive(Debug)]
pub struct ExplodeFx {
    pub by_user: bool,
    pub damage: Option<super::DamageKind>,
    pub offset: [f64; 3],
    pub radius: PerLevel,
    pub fire: bool,
    pub interaction: &'static str,
    pub blast: &'static OwnBlast,
}

/// What an enchantment's blast does and how it looks (`Blast::Own`).
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct OwnBlast {
    pub damages: bool,
    pub knockback: Option<PerLevel>,
    /// The blocks it cannot pass; it goes through all others as through air.
    pub immune: Option<Vec<u16>>,
    pub small: Option<super::particle::Particle>,
    pub large: Option<super::particle::Particle>,
    /// (particle, scaling, speed, weight).
    pub block_particles: Vec<(super::particle::Particle, f32, f32, i32)>,
    pub sound: Option<Heard>,
}

impl PartialEq for OwnBlast {
    fn eq(&self, o: &OwnBlast) -> bool {
        std::ptr::eq(self, o)
    }
}

impl Eq for OwnBlast {}

/// `EnchantmentEntityEffect` and `EnchantmentLocationBasedEffect`.
pub enum Act {
    AllOf(Vec<Act>),
    Effect { ids: Vec<u8>, duration: [PerLevel; 2], amplifier: [PerLevel; 2] },
    WearItem(PerLevel),
    Damage { amount: [PerLevel; 2], kind: super::DamageKind },
    Explode(ExplodeFx),
    Ignite(PerLevel),
    Impulse { direction: [f64; 3], scale: [f64; 3], magnitude: PerLevel },
    Exhaust(PerLevel),
    Sound { sounds: Vec<Heard>, volume: FloatP, pitch: FloatP },
    ReplaceBlock { offset: [i32; 3], when: Option<BlockPred>, state: Arc<StateP>, event: Option<super::gameevent::GameEvent> },
    ReplaceDisk { radius: PerLevel, height: PerLevel, offset: [i32; 3], when: Option<BlockPred>, state: Arc<StateP>, event: Option<super::gameevent::GameEvent> },
    Function(String),
    SetProperties { properties: Vec<(String, String)>, offset: [i32; 3], event: Option<super::gameevent::GameEvent> },
    Particles { particle: super::particle::Particle, at: [Place; 2], speed: [Speed; 2], scale: FloatP },
    Summon { types: Vec<String>, join_team: bool },
    /// Only where the place matters (`location_changed`).
    Attribute(AttrFx),
}

impl Act {
    /// The attribute changes among an effect of a place.
    fn attributes(&self, f: &mut dyn FnMut(&AttrFx)) {
        match self {
            Act::Attribute(a) => f(a),
            Act::AllOf(l) => l.iter().for_each(|a| a.attributes(f)),
            _ => {}
        }
    }

    pub fn has_attribute(&self) -> bool {
        let mut any = false;
        self.attributes(&mut |_| any = true);
        any
    }

    /// `here`: read as an effect of a place, which may be an attribute.
    fn parse(v: &Value, here: bool) -> R<Act> {
        let reg = if here { "enchantment_location_based_effect_type" } else { "enchantment_entity_effect_type" };
        let per = |k: &str| PerLevel::parse(field(v, k)?);
        let event = || -> R<Option<super::gameevent::GameEvent>> {
            let Some(e) = v.get("trigger_game_event") else { return Ok(None) };
            let id = text(e)?;
            super::gameevent::GameEvent::by_name(id).map(Some).ok_or_else(|| missing(id, "game_event"))
        };
        let right = |k: &str, format: &'static super::codec::C| match v.get(k) {
            Some(v) => super::codec::of_json(|| super::codec::read(format, &predicate::json_tag(v))).result().map(drop),
            None => Ok(()),
        };
        let kind = kind_of(v, reg)?;
        if matches!(kind, "replace_block" | "replace_disk" | "set_block_properties") {
            right("offset", &super::component_format::POS)?;
        }
        if matches!(kind, "replace_block" | "replace_disk") {
            right("predicate", &super::land_format::BLOCK_TEST)?;
            right("block_state", &super::land_format::PROVIDER)?;
        }
        let when = || v.get("predicate").map(BlockPred::parse).transpose();
        Ok(match kind {
            "all_of" => Act::AllOf(list(v, "effects")?.iter().map(|e| Act::parse(e, here)).collect::<R<_>>()?),
            "apply_mob_effect" => Act::Effect {
                ids: set(field(v, "to_apply")?, "mob_effect")?.iter().filter_map(|n| super::effect::by_name(n)).collect(),
                duration: [per("min_duration")?, per("max_duration")?],
                amplifier: [per("min_amplifier")?, per("max_amplifier")?],
            },
            "change_item_damage" => Act::WearItem(per("amount")?),
            "damage_entity" => Act::Damage { amount: [per("min_damage")?, per("max_damage")?], kind: damage_kind(field(v, "damage_type")?)? },
            "explode" => Act::Explode(explode(v)?),
            "ignite" => Act::Ignite(per("duration")?),
            "apply_impulse" => Act::Impulse { direction: vec3(field(v, "direction")?)?, scale: vec3(field(v, "coordinate_scale")?)?, magnitude: per("magnitude")? },
            "apply_exhaustion" => Act::Exhaust(per("amount")?),
            "play_sound" => {
                let sounds = match field(v, "sound")? {
                    Value::Array(a) => a.iter().map(sound).collect::<R<_>>()?,
                    one => vec![sound(one)?],
                };
                Act::Sound { sounds, volume: floats(field(v, "volume")?, 1.0e-5, 10.0)?, pitch: floats(field(v, "pitch")?, 1.0e-5, 2.0)? }
            }
            "replace_block" => Act::ReplaceBlock { offset: vec3i(v.get("offset"))?, when: when()?, state: state::provider(field(v, "block_state")?)?, event: event()? },
            "replace_disk" => Act::ReplaceDisk {
                radius: per("radius")?,
                height: per("height")?,
                offset: vec3i(v.get("offset"))?,
                when: when()?,
                state: state::provider(field(v, "block_state")?)?,
                event: event()?,
            },
            "run_function" => Act::Function(id_of(field(v, "function")?)?),
            "set_block_properties" => {
                let Value::Object(o) = field(v, "properties")? else { return Err(format!("Not a map: {v}")) };
                let properties = o
                    .iter()
                    .map(|(k, v)| {
                        let v = match v {
                            Value::String(s) => s.clone(),
                            _ => return Err(format!("Not a string: {v}")),
                        };
                        Ok((k.clone(), v))
                    })
                    .collect::<R<_>>()?;
                Act::SetProperties { properties, offset: vec3i(v.get("offset"))?, event: event()? }
            }
            "spawn_particles" => {
                let place = |k: &str| -> R<Place> {
                    let p = field(v, k)?;
                    let in_box = match text(field(p, "type")?)? {
                        "entity_position" => false,
                        "in_bounding_box" => true,
                        t => return Err(format!("Unknown element name: {t}")),
                    };
                    let scale = float_or(p, "scale", 1.0)?;
                    if scale <= 0.0 {
                        return Err(format!("Value must be positive: {scale:?}"));
                    }
                    if !in_box && scale != 1.0 {
                        return Err("Cannot scale an entity position coordinate source".into());
                    }
                    Ok(Place { in_box, offset: float_or(p, "offset", 0.0)?, scale })
                };
                let speed = |k: &str| -> R<Speed> {
                    let s = field(v, k)?;
                    Ok(Speed { of_movement: float_or(s, "movement_scale", 0.0)?, base: s.get("base").map_or(Ok(FloatP::Const(0.0)), FloatP::parse)? })
                };
                Act::Particles {
                    particle: particle(field(v, "particle")?)?,
                    at: [place("horizontal_position")?, place("vertical_position")?],
                    speed: [speed("horizontal_velocity")?, speed("vertical_velocity")?],
                    scale: v.get("speed").map_or(Ok(FloatP::Const(0.0)), FloatP::parse)?,
                }
            }
            "summon_entity" => Act::Summon { types: set(field(v, "entity")?, "entity_type")?, join_team: v.get("join_team").and_then(Value::as_bool).unwrap_or(false) },
            "attribute" if here => Act::Attribute(attribute(v)?),
            t => return Err(unknown(reg, t)),
        })
    }
}

/// An effect and what has to hold for it (`ConditionalEffect`).
pub struct When<T> {
    pub fx: T,
    pub cond: Option<Cond>,
}

impl<T> When<T> {
    fn parse(v: &Value, f: impl Fn(&Value) -> R<T>) -> R<When<T>> {
        let cond = v.get("requirements").map(|r| super::codec::of_json(|| predicate::condition(&predicate::json_tag(r)))).transpose()?;
        Ok(When { fx: f(field(v, "effect")?)?, cond })
    }
}

/// `EnchantmentTarget`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Attacker,
    DamagingEntity,
    Victim,
}

fn side(v: &Value) -> R<Side> {
    Ok(match text(v)? {
        "attacker" => Side::Attacker,
        "damaging_entity" => Side::DamagingEntity,
        "victim" => Side::Victim,
        s => return Err(format!("Unknown element name: {s}")),
    })
}

/// An effect of a blow (`TargetedConditionalEffect`): whose item carries it, who gets it.
pub struct Strike<T> {
    pub enchanted: Side,
    pub affected: Side,
    pub when: When<T>,
}

// ---------- an enchantment ----------

/// The numbers enchantments change, by vanilla's component names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum What {
    Protection,
    Damage,
    SmashPerBlock,
    Knockback,
    Armor,
    ItemDamage,
    AmmoUse,
    Piercing,
    Spread,
    Count,
    TridentReturn,
    FishingTime,
    FishingLuck,
    BlockXp,
    MobXp,
    RepairWithXp,
    /// These two have one effect without conditions.
    CrossbowTime,
    TridentSpin,
}

const WHATS: [&str; 18] = [
    "damage_protection",
    "damage",
    "smash_damage_per_fallen_block",
    "knockback",
    "armor_effectiveness",
    "item_damage",
    "ammo_use",
    "projectile_piercing",
    "projectile_spread",
    "projectile_count",
    "trident_return_acceleration",
    "fishing_time_reduction",
    "fishing_luck_bonus",
    "block_experience",
    "mob_experience",
    "repair_with_xp",
    "crossbow_charge_time",
    "trident_spin_attack_strength",
];

/// `CrossbowItem.ChargingSounds`.
pub struct Charging {
    pub start: Option<Heard>,
    pub mid: Option<Heard>,
    pub end: Option<Heard>,
}

/// Everything one enchantment does.
#[derive(Default)]
pub struct Fx {
    /// Its place in the registry (and in `enchant::all`).
    pub id: u16,
    /// The equipment slots it works in, a bit each (`SLOTS`).
    slots: u8,
    values: [Vec<When<Change>>; WHATS.len()],
    pub immunity: Vec<When<()>>,
    pub post_attack: Vec<Strike<Act>>,
    pub drops: Vec<Strike<Change>>,
    pub post_piercing: Vec<When<Act>>,
    pub hit_block: Vec<When<Act>>,
    pub spawned: Vec<When<Act>>,
    pub tick: Vec<When<Act>>,
    pub location: Vec<When<Act>>,
    pub attributes: Vec<AttrFx>,
    pub charging: Vec<Charging>,
    pub trident: Vec<Heard>,
    pub prevents_drop: bool,
    pub prevents_change: bool,
}

/// Equipment slots in vanilla's order (`EquipmentSlot.VALUES`).
pub const SLOTS: [&str; 8] = ["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"];

/// The slots of an `EquipmentSlotGroup`, a bit each.
fn slot_group(name: &str) -> R<u8> {
    Ok(match name {
        "any" => 0xff,
        "hand" => 0b11,
        "armor" => 0b0111_1100,
        _ => 1 << SLOTS.iter().position(|s| *s == name).ok_or_else(|| format!("Unknown element name: {name}"))?,
    })
}

fn slots_of(j: &Value) -> R<u8> {
    list(j, "slots")?.iter().try_fold(0, |m, s| Ok(m | slot_group(text(s)?)?))
}

impl Fx {
    /// Read the effects of an enchantment's file.
    pub fn parse(id: u16, j: &Value) -> R<Fx> {
        let mut fx = Fx { id, slots: slots_of(j)?, ..Fx::default() };
        let Some(effects) = j.get("effects") else { return Ok(fx) };
        let Value::Object(effects) = effects else { return Err(format!("Not a map: {effects}")) };
        for (key, v) in effects {
            let name = key.strip_prefix("minecraft:").unwrap_or(key);
            fx.component(name, v).map_err(|e| format!("effects: {name}: {e}"))?;
        }
        Ok(fx)
    }

    fn component(&mut self, name: &str, v: &Value) -> R<()> {
        let all = || v.as_array().ok_or_else(|| format!("Not a list: {v}"));
        let acts = |here: bool| all()?.iter().map(|e| When::parse(e, |f| Act::parse(f, here))).collect::<R<Vec<_>>>();
        if let Some(i) = WHATS.iter().position(|w| *w == name) {
            self.values[i] = if matches!(name, "crossbow_charge_time" | "trident_spin_attack_strength") {
                vec![When { fx: Change::parse(v)?, cond: None }]
            } else {
                all()?.iter().map(|e| When::parse(e, Change::parse)).collect::<R<_>>()?
            };
            return Ok(());
        }
        match name {
            "damage_immunity" => {
                self.immunity = all()?.iter().map(|e| When::parse(e, |_| Ok(()))).collect::<R<_>>()?;
            }
            "post_attack" => {
                self.post_attack = all()?
                    .iter()
                    .map(|e| Ok(Strike { enchanted: side(field(e, "enchanted")?)?, affected: side(field(e, "affected")?)?, when: When::parse(e, |f| Act::parse(f, false))? }))
                    .collect::<R<_>>()?;
            }
            "equipment_drops" => {
                self.drops = all()?
                    .iter()
                    .map(|e| match side(field(e, "enchanted")?)? {
                        Side::DamagingEntity => Err("Unknown element name: damaging_entity".into()),
                        s => Ok(Strike { enchanted: s, affected: Side::Victim, when: When::parse(e, Change::parse)? }),
                    })
                    .collect::<R<_>>()?;
            }
            "post_piercing_attack" => self.post_piercing = acts(false)?,
            "hit_block" => self.hit_block = acts(false)?,
            "projectile_spawned" => self.spawned = acts(false)?,
            "tick" => self.tick = acts(false)?,
            "location_changed" => self.location = acts(true)?,
            "attributes" => self.attributes = all()?.iter().map(attribute).collect::<R<_>>()?,
            "crossbow_charging_sounds" => {
                self.charging = all()?
                    .iter()
                    .map(|e| {
                        let s = |k: &str| e.get(k).map(sound).transpose();
                        Ok(Charging { start: s("start")?, mid: s("mid")?, end: s("end")? })
                    })
                    .collect::<R<_>>()?;
            }
            "trident_sound" => self.trident = all()?.iter().map(sound).collect::<R<_>>()?,
            "prevent_equipment_drop" => self.prevents_drop = true,
            "prevent_armor_change" => self.prevents_change = true,
            _ => return Err(unknown("enchantment_effect_component_type", name)),
        }
        Ok(())
    }

    pub fn values(&self, what: What) -> &[When<Change>] {
        &self.values[what as usize]
    }

    /// `matchingSlot`, by the slot's place in `SLOTS`.
    pub fn works_in(&self, slot: usize) -> bool {
        self.slots & 1 << slot != 0
    }
}

/// The equipment slots an enchantment works in, whoever brought it (`Enchantment.getSlotItems`).
pub fn slots(key: &str) -> u8 {
    let key = key.strip_prefix("minecraft:").unwrap_or(key);
    crate::data::items::datapack_json(&format!("enchantment/{key}")).and_then(|j| slots_of(&j).ok()).unwrap_or(0)
}

// ---------- the table ----------

/// What every enchantment does, read once per set of data packs (empty without the packs').
#[derive(Default)]
struct Table {
    /// In registry order, vanilla's own too: an item with one of the packs' enchantments does
    /// everything it does by these tables, so that the effects run in vanilla's order.
    all: Vec<Fx>,
    by_id: HashMap<String, u16>,
    /// The enchantments a pack brought or gave other effects.
    packs: Vec<bool>,
    ticks: bool,
}

static TABLE: AtomicPtr<Table> = AtomicPtr::new(std::ptr::null_mut());

#[inline]
fn table() -> &'static Table {
    let t = TABLE.load(Ordering::Acquire);
    // Never freed: the table is made at the start and again by /reload, whose tags the
    // conditions in it name.
    if t.is_null() { build() } else { unsafe { &*t } }
}

#[cold]
fn build() -> &'static Table {
    let mut t = Table::default();
    let list = super::enchant::all();
    let vanilla = |key: &str| crate::vanilla::datapack().get(&format!("enchantment/{key}")).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let mut packs = vec![false; list.len()];
    for (key, j) in start_files::entries("enchantment") {
        let Some(e) = super::enchant::by_key(key) else { continue };
        // A pack's copy of a vanilla file that does the same stays vanilla's.
        packs[e.id as usize] = vanilla(key).is_none_or(|v| v.get("effects") != j.get("effects") || slots_of(&v) != slots_of(&j));
    }
    if packs.contains(&true) {
        for e in list {
            let j = crate::data::items::datapack_json(&format!("enchantment/{}", e.key)).unwrap_or_default();
            let fx = Fx::parse(e.id, &j).unwrap_or_else(|err| {
                log::error!("Enchantment {}: {err}", start_files::full(e.key));
                Fx { id: e.id, ..Fx::default() }
            });
            t.ticks |= !fx.tick.is_empty();
            t.by_id.insert(start_files::full(e.key), e.id);
            t.all.push(fx);
        }
        t.packs = packs;
    }
    let t = Box::into_raw(Box::new(t));
    match TABLE.compare_exchange(std::ptr::null_mut(), t, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => unsafe { &*t },
        Err(first) => {
            drop(unsafe { Box::from_raw(t) });
            unsafe { &*first }
        }
    }
}

/// The data packs' tags changed: read the conditions again when they are next needed.
pub fn reload() {
    if start_files::any() {
        TABLE.store(std::ptr::null_mut(), Ordering::Release);
    }
}

/// Whether a data pack brings any enchantment with effects of its own.
#[inline]
pub fn any() -> bool {
    !table().all.is_empty()
}

/// Whether one of the enchantments may do something every tick.
pub fn any_ticking() -> bool {
    table().ticks
}

/// The enchantments on an item with their levels, in the item's own order, when one of them
/// is a pack's; else nothing, and the engine's own rules say what the item does.
pub fn on(s: &ItemStack) -> Vec<(&'static Fx, i32)> {
    if !any() || s.is_empty() {
        return Vec::new();
    }
    let Some(Tag::Compound(c)) = s.component("enchantments") else { return Vec::new() };
    let levels = c.compound("levels").unwrap_or(c);
    let t = table();
    let list: Vec<_> = levels
        .0
        .iter()
        .filter_map(|(k, v)| {
            let id = *t.by_id.get(k).or_else(|| t.by_id.get(&start_files::full(k)))?;
            Some((&t.all[id as usize], v.as_i64()?.clamp(1, 255) as i32))
        })
        .collect();
    if list.iter().any(|(fx, _)| t.packs[fx.id as usize]) { list } else { Vec::new() }
}

/// Whether an item carries any of the packs' enchantments. (Asked of every slot of every mob in
/// every tick, and most are empty.)
#[inline]
pub fn has_any(s: &ItemStack) -> bool {
    !s.is_empty() && any() && carries(s)
}

fn carries(s: &ItemStack) -> bool {
    let Some(Tag::Compound(c)) = s.component("enchantments") else { return false };
    let t = table();
    c.compound("levels").unwrap_or(c).0.iter().any(|(k, _)| t.by_id.get(k).or_else(|| t.by_id.get(&start_files::full(k))).is_some_and(|id| t.packs[*id as usize]))
}

/// `EnchantmentHelper.has(PREVENT_EQUIPMENT_DROP)`: gone with whoever wore it.
pub fn prevents_drop(s: &ItemStack) -> bool {
    s.enchantment("vanishing_curse") > 0 || on(s).iter().any(|(f, _)| f.prevents_drop)
}

/// `EnchantmentHelper.has(PREVENT_ARMOR_CHANGE)`: cannot be taken off.
pub fn prevents_change(s: &ItemStack) -> bool {
    s.enchantment("binding_curse") > 0 || on(s).iter().any(|(f, _)| f.prevents_change)
}

/// `EnchantmentHelper.pickHighestLevel`: the entry for the level in the list of the
/// enchantment with the highest level that has one.
fn pick<T>(s: &ItemStack, of: impl Fn(&'static Fx) -> &'static [T]) -> Option<&'static T> {
    let mut best: Option<(&'static [T], i32)> = None;
    for (fx, level) in on(s) {
        let l = of(fx);
        if !l.is_empty() && best.is_none_or(|b| b.1 < level) {
            best = Some((l, level));
        }
    }
    best.map(|(l, level)| &l[(level as usize).min(l.len()) - 1])
}

pub fn charging_sounds(s: &ItemStack) -> Option<&'static Charging> {
    pick(s, |f| &f.charging)
}

pub fn trident_sound(s: &ItemStack) -> Option<&'static Heard> {
    pick(s, |f| &f.trident)
}

/// The changes without conditions (`modifyUnfilteredValue`): a crossbow's loading time, a
/// trident's spin.
pub fn plain(s: &ItemStack, what: What, mut v: f32, rng: &mut dyn FnMut() -> f32) -> f32 {
    for (fx, level) in on(s) {
        for w in fx.values(what) {
            v = w.fx.apply(level, v, rng);
        }
    }
    v
}

/// What the packs' enchantments of victim and weapon make of a blow, worked out before it
/// lands (`Sim::fx_guard`).
#[derive(Default)]
pub struct Guard {
    /// `isImmuneToDamage`.
    pub immune: bool,
    /// `getDamageProtection` of everything worn, in place of the engine's own count.
    pub protection: Option<f32>,
    /// `modifyArmorEffectiveness`: what the weapon makes of the share armour takes.
    pub armor: Vec<(&'static Change, i32)>,
    /// `processEquipmentDropChance`: what both sides' equipment makes of a mob's chances to
    /// drop its own.
    pub drops: Vec<(&'static Change, i32)>,
    /// The attacker's weapon carries the packs', so its Looting is among these.
    pub weapon: bool,
}

impl Guard {
    pub fn armor(&self, share: f32, rng: &mut dyn FnMut() -> f32) -> f32 {
        self.armor.iter().fold(share, |v, (c, level)| c.apply(*level, v, rng))
    }

    pub fn drop_chance(&self, chance: f32, rng: &mut dyn FnMut() -> f32) -> f32 {
        self.drops.iter().fold(chance, |v, (c, level)| c.apply(*level, v, rng))
    }
}

/// What the packs' enchantments of a living entity are at (`LivingEntity`'s `lastPos`,
/// `lastEquipmentItems` and `activeLocationDependentEnchantments`).
#[derive(Clone, Debug)]
pub struct Worn {
    /// The block the entity was last looked at in.
    pub at: Option<[i32; 3]>,
    pub spectator: bool,
    /// By slot, what of the packs' was last there.
    pub seen: [ItemStack; 8],
    pub active: Vec<Active>,
}

impl Default for Worn {
    fn default() -> Worn {
        Worn { at: None, spectator: false, seen: std::array::from_fn(|_| ItemStack::EMPTY), active: Vec::new() }
    }
}

/// In place of an enchantment: what a data pack makes of the block in a sulfur cube.
pub const OF_A_CUBE: u16 = u16::MAX;

/// A list of effects of a place, as archetypes of sulfur cubes have it.
pub fn of_places(v: &Value) -> R<Vec<When<Act>>> {
    let l = v.as_array().ok_or_else(|| format!("Not a list: {v}"))?;
    l.iter().map(|e| When::parse(e, |f| Act::parse(f, true))).collect()
}

/// An effect of the place that is at work.
#[derive(Clone, Copy, Debug)]
pub struct Active {
    pub slot: u8,
    /// The enchantment (or `OF_A_CUBE`), and the effect's place in its list.
    pub id: u16,
    pub index: u16,
    pub level: i32,
}

impl Worn {
    pub fn is_active(&self, slot: usize, id: u16, index: usize) -> bool {
        self.active.iter().any(|a| (a.slot as usize, a.id, a.index as usize) == (slot, id, index))
    }

    /// The attributes the place's effects change: attribute, modifier id, amount, operation.
    pub fn modifiers(&self, out: &mut impl FnMut(u8, String, f64, u8)) {
        let t = table();
        for a in &self.active {
            let w = match a.id {
                OF_A_CUBE => super::mob::kinds::sulfur_cube::effect(a.index as usize),
                id => t.all.get(id as usize).and_then(|f| f.location.get(a.index as usize)),
            };
            if let Some(w) = w {
                w.fx.attributes(&mut |x| out(x.attribute, x.id_in(a.slot as usize), x.amount.at(a.level) as f64, x.op));
            }
        }
    }
}

/// The attributes the enchantments on an item change in a slot, by its place in `SLOTS`.
pub fn item_attributes(s: &ItemStack, slot: usize, out: &mut impl FnMut(u8, String, f64, u8)) {
    for (fx, level) in on(s) {
        if fx.works_in(slot) {
            for a in &fx.attributes {
                out(a.attribute, a.id_in(slot), a.amount.at(level) as f64, a.op);
            }
        }
    }
}

/// What is wrong with the effects of the packs' enchantments: (id, reason).
pub fn check_packs() -> Vec<(String, String)> {
    start_files::entries("enchantment").filter_map(|(id, j)| Some((id.to_string(), Fx::parse(0, &j).err()?))).collect()
}

// ---------- reading JSON ----------

/// A tag as the JSON it was read from (numbers, texts, lists and maps).
pub fn tag_json(t: &Tag) -> Value {
    match t {
        Tag::List(_, l) => Value::Array(l.iter().map(tag_json).collect()),
        Tag::Compound(c) => Value::Object(c.0.iter().map(|(k, v)| (k.to_string(), tag_json(v))).collect()),
        _ => t.as_str().map(Value::from).or_else(|| t.as_f64().map(Value::from)).unwrap_or(Value::Null),
    }
}

fn field<'a>(v: &'a Value, k: &str) -> R<&'a Value> {
    v.get(k).ok_or_else(|| format!("No key {k} in {v}"))
}

fn num(v: &Value) -> R<f32> {
    v.as_f64().map(|n| n as f32).ok_or_else(|| format!("Not a number: {v}"))
}

fn float(v: &Value, k: &str) -> R<f32> {
    num(field(v, k)?)
}

fn float_or(v: &Value, k: &str, d: f32) -> R<f32> {
    v.get(k).map_or(Ok(d), num)
}

fn text(v: &Value) -> R<&str> {
    v.as_str().ok_or_else(|| format!("Not a string: {v}"))
}

fn list<'a>(v: &'a Value, k: &str) -> R<&'a Vec<Value>> {
    let l = field(v, k)?;
    l.as_array().ok_or_else(|| format!("Not a list: {l}"))
}

/// The `type` of a record, without `minecraft:`.
fn kind_of<'a>(v: &'a Value, _registry: &str) -> R<&'a str> {
    let t = text(field(v, "type")?)?;
    Ok(t.strip_prefix("minecraft:").unwrap_or(t))
}

fn unknown(registry: &str, name: &str) -> String {
    format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:{registry}]: {}", start_files::full(name))
}

fn missing(id: &str, registry: &str) -> String {
    format!("Failed to get element {} from registry minecraft:{registry}", start_files::full(id))
}

fn id_of(v: &Value) -> R<String> {
    let s = text(v)?;
    crate::command::reader::valid_id(s).ok_or_else(|| format!("Not a valid resource location: {s}"))
}

fn vec3(v: &Value) -> R<[f64; 3]> {
    let a = v.as_array().filter(|a| a.len() == 3).ok_or_else(|| format!("Input is not a list of 3 doubles: {v}"))?;
    let n = |i: usize| a[i].as_f64().ok_or_else(|| format!("Not a number: {}", a[i]));
    Ok([n(0)?, n(1)?, n(2)?])
}

fn vec3i(v: Option<&Value>) -> R<[i32; 3]> {
    let P { x, y, z } = crate::world::worldgen::feature::predicate::vec3(v)?;
    Ok([x, y, z])
}

/// Names in a holder set (`#tag`, one id, a list), without `minecraft:`.
pub fn set(v: &Value, registry: &'static str) -> R<Vec<String>> {
    let strip = |s: String| s.strip_prefix("minecraft:").map(str::to_string).unwrap_or(s);
    Ok(predicate::holder_set(&predicate::json_tag(v), registry)?.0.into_iter().map(strip).collect())
}

pub fn sound(v: &Value) -> R<Heard> {
    super::codec::of_json(|| super::codec::read(&super::component_format::SOUND, &predicate::json_tag(v))).result()?;
    let id = match v {
        Value::Object(o) => o.get("sound_id").ok_or_else(|| format!("No key sound_id in {v}")).and_then(id_of)?,
        _ => id_of(v)?,
    };
    let range = v.get("range").and_then(Value::as_f64).map(|r| r as f32);
    note_range(&id, range);
    Ok(Heard { id, range })
}

/// A number provider whose results stay within bounds (`FloatProviders.codec`).
fn floats(v: &Value, min: f32, max: f32) -> R<FloatP> {
    let p = FloatP::parse(v)?;
    let (lo, hi) = match &p {
        FloatP::Const(c) => (*c, *c),
        FloatP::Uniform(a, b) => (*a, *b),
        FloatP::ClampedNormal { min, max, .. } | FloatP::Trapezoid { min, max, .. } => (*min, *max),
    };
    if lo < min {
        return Err(format!("Value provider too low: {min:?} [{lo:?}-{hi:?}]"));
    }
    if hi > max {
        return Err(format!("Value provider too high: {max:?} [{lo:?}-{hi:?}]"));
    }
    Ok(p)
}

fn particle(v: &Value) -> R<super::particle::Particle> {
    let name = kind_of(v, "particle_type")?;
    let ty = super::particle::by_name(&start_files::full(name)).ok_or_else(|| unknown("particle_type", name))?;
    let opts = match predicate::json_tag(v) {
        Tag::Compound(c) => c,
        _ => Compound::new(),
    };
    super::particle::parse(ty, Some(&opts))
}

fn damage_kind(v: &Value) -> R<super::DamageKind> {
    let id = id_of(v)?;
    super::DamageKind::by_name(&id).ok_or_else(|| missing(&id, "damage_type"))
}

fn attribute(v: &Value) -> R<AttrFx> {
    let name = text(field(v, "attribute")?)?;
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let attribute = super::attribute::NAMES.iter().position(|n| *n == short).ok_or_else(|| missing(name, "attribute"))? as u8;
    let op = text(field(v, "operation")?)?;
    let op = super::attribute::OPERATIONS.iter().position(|o| *o == op).ok_or_else(|| format!("Unknown element name: {op}"))? as u8;
    Ok(AttrFx { id: id_of(field(v, "id")?)?, attribute, amount: PerLevel::parse(field(v, "amount")?)?, op })
}

fn explode(v: &Value) -> R<ExplodeFx> {
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let interaction = match text(field(v, "block_interaction")?)? {
        "none" => "none",
        "block" => "block",
        "mob" => "mob",
        "tnt" => "tnt",
        "trigger" => "trigger",
        s => return Err(format!("Unknown element name: {s}")),
    };
    let look = |k: &str| v.get(k).map(particle).transpose();
    let mut blocks = Vec::new();
    for e in v.get("block_particles").and_then(Value::as_array).into_iter().flatten() {
        let weight = e.get("weight").and_then(Value::as_i64).ok_or_else(|| format!("No key weight in {e}"))? as i32;
        let d = e.get("data").unwrap_or(e);
        blocks.push((particle(field(d, "particle")?)?, float_or(d, "scaling", 1.0)?, float_or(d, "speed", 1.0)?, weight));
    }
    let damage = v.get("damage_type").map(damage_kind).transpose()?;
    let own = OwnBlast {
        damages: damage.is_some(),
        knockback: v.get("knockback_multiplier").map(PerLevel::parse).transpose()?,
        immune: match v.get("immune_blocks") {
            Some(b) => {
                let r = crate::data::blocks::registry();
                Some(set(b, "block")?.iter().filter_map(|n| r.block(n)).map(|b| r.block_index(b.default)).collect())
            }
            None => None,
        },
        small: look("small_particle")?,
        large: look("large_particle")?,
        block_particles: blocks,
        sound: v.get("sound").map(sound).transpose()?,
    };
    Ok(ExplodeFx {
        by_user: flag("attribute_to_user"),
        damage,
        offset: v.get("offset").map_or(Ok([0.0; 3]), vec3)?,
        radius: PerLevel::parse(field(v, "radius")?)?,
        fire: flag("create_fire"),
        interaction,
        blast: Box::leak(Box::new(own)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn per(v: Value) -> PerLevel {
        PerLevel::parse(&v).unwrap()
    }

    /// `SoundEvent`: by its name, or written out with how far it carries.
    #[test]
    fn sounds_say_how_far_they_carry() {
        let far = sound(&json!({"sound_id": "test:far", "range": 48})).unwrap();
        assert_eq!((far.id.as_str(), far.range), ("test:far", Some(48.0)));
        assert_eq!((sound_range("test:far"), sound_range("minecraft:entity.pig.hurt")), (Some(48.0), None));
        assert_eq!(sound(&json!({"sound_id": "test:far"})).unwrap().range, None);
        assert_eq!(sound_range("test:far"), None);
    }

    #[test]
    fn numbers_by_level() {
        assert_eq!(per(json!(3)).at(7), 3.0);
        let linear = json!({"type": "minecraft:linear", "base": 1.0, "per_level_above_first": 0.5});
        assert_eq!(per(linear.clone()).at(1), 1.0);
        assert_eq!(per(linear.clone()).at(5), 3.0);
        assert_eq!(per(json!({"type": "clamped", "value": linear, "min": 0.0, "max": 2.0})).at(9), 2.0);
        assert_eq!(per(json!({"type": "minecraft:levels_squared", "added": 1.0})).at(4), 17.0);
        assert_eq!(per(json!({"type": "minecraft:fraction", "numerator": linear, "denominator": 0.0})).at(4), 0.0);
        assert_eq!(per(json!({"type": "minecraft:exponent", "base": 2.0, "power": linear})).at(3), 4.0);
        let lookup = per(json!({"type": "minecraft:lookup", "values": [1.2, 1.75], "fallback": linear}));
        assert_eq!((lookup.at(1), lookup.at(2), lookup.at(3)), (1.2, 1.75, 2.0));
        assert!(PerLevel::parse(&json!({"type": "clamped", "value": 1.0, "min": 2.0, "max": 2.0})).unwrap_err().starts_with("Max must be larger"));
        assert!(PerLevel::parse(&json!({"type": "nope"})).is_err());
    }

    #[test]
    fn changes_of_a_number() {
        let mut half = || 0.5;
        let c = |v: Value| Change::parse(&v).unwrap();
        assert_eq!(c(json!({"type": "add", "value": 2})).apply(1, 3.0, &mut half), 5.0);
        assert_eq!(c(json!({"type": "minecraft:multiply", "factor": 2})).apply(1, 3.0, &mut half), 6.0);
        assert_eq!(c(json!({"type": "set", "value": 1.5})).apply(1, 3.0, &mut half), 1.5);
        assert_eq!(c(json!({"type": "exponential", "base": 2, "exponent": 3})).apply(1, 3.0, &mut half), 24.0);
        assert_eq!(c(json!({"type": "all_of", "effects": [{"type": "add", "value": 1}, {"type": "multiply", "factor": 3}]})).apply(1, 1.0, &mut half), 6.0);
        // Everything goes when the chance is above the number drawn, nothing when below.
        assert_eq!(c(json!({"type": "remove_binomial", "chance": 0.6})).apply(1, 4.0, &mut half), 0.0);
        assert_eq!(c(json!({"type": "remove_binomial", "chance": 0.4})).apply(1, 4.0, &mut half), 4.0);
        // Many at once: near the share that goes.
        let mut rng = fastrand::Rng::with_seed(5);
        let left = c(json!({"type": "remove_binomial", "chance": 0.25})).apply(1, 4000.0, &mut || rng.f32());
        assert!((2850.0..3150.0).contains(&left), "{left}");
    }

    /// Every file of vanilla's own reads, and what it says is what the engine has written out.
    #[test]
    fn vanilla_files_read() {
        let mut n = 0;
        for e in super::super::enchant::all() {
            let j = crate::data::items::datapack_json(&format!("enchantment/{}", e.key)).unwrap();
            let fx = Fx::parse(e.id, &j).unwrap_or_else(|err| panic!("{}: {err}", e.key));
            n += 1;
            let value = |what: What, level: i32| fx.values(what).iter().fold(0.0, |v, w| w.fx.apply(level, v, &mut || 0.5));
            match e.key {
                "sharpness" => assert_eq!(value(What::Damage, 5), 3.0),
                "protection" => assert_eq!((value(What::Protection, 4), fx.works_in(5), fx.works_in(0)), (4.0, true, false)),
                "breach" => assert!((value(What::Armor, 4) + 0.6).abs() < 1e-6),
                "density" => assert_eq!(value(What::SmashPerBlock, 5), 2.5),
                "quick_charge" => assert_eq!((value(What::CrossbowTime, 3), fx.charging.len()), (-0.75, 3)),
                "riptide" => assert_eq!((value(What::TridentSpin, 3), fx.trident.len()), (3.0, 3)),
                "multishot" => assert_eq!((value(What::Count, 1), value(What::Spread, 1)), (2.0, 10.0)),
                "lure" => assert_eq!(value(What::FishingTime, 3), 15.0),
                "thorns" => assert_eq!((fx.post_attack.len(), fx.post_attack[0].enchanted, fx.post_attack[0].affected), (1, Side::Victim, Side::Attacker)),
                "wind_burst" => assert!(matches!(&fx.post_attack[0].when.fx, Act::Explode(x) if x.radius.at(1) == 3.5 && super::super::Blast::Own(x.blast, 2).knockback() == 1.75 && !x.blast.immune.as_ref().unwrap().is_empty())),
                "frost_walker" => assert!(fx.immunity.len() == 1 && matches!(fx.location[0].fx, Act::ReplaceDisk { .. }) && fx.location[0].cond.is_some()),
                "soul_speed" => assert!(!fx.location.is_empty() && fx.tick.len() == 2),
                "lunge" => assert!(!fx.post_piercing.is_empty()),
                "flame" => assert!(matches!(fx.spawned[0].fx, Act::Ignite(_))),
                "looting" => assert_eq!(fx.drops.len(), 1),
                "efficiency" => assert_eq!((fx.attributes[0].attribute, fx.attributes[0].amount.at(5)), (super::super::attribute::MINING_EFFICIENCY, 26.0)),
                "binding_curse" => assert!(fx.prevents_change && !fx.prevents_drop),
                "vanishing_curse" => assert!(fx.prevents_drop && !fx.prevents_change),
                _ => {}
            }
        }
        assert_eq!(n, 43);
    }

    #[test]
    fn broken_effects_are_told() {
        let bad = |fx: Value| Fx::parse(0, &json!({"slots": ["any"], "effects": fx})).err().unwrap();
        assert!(bad(json!({"minecraft:damage": [{"effect": {"type": "minecraft:add"}}]})).contains("No key value"));
        assert!(bad(json!({"minecraft:nonsense": []})).contains("enchantment_effect_component_type"));
        assert!(bad(json!({"minecraft:tick": [{"effect": {"type": "minecraft:attribute"}}]})).contains("minecraft:attribute"));
        assert!(Fx::parse(0, &json!({"slots": ["tail"]})).is_err());
    }
}
