//! Mob effects (vanilla `MobEffects`, `MobEffectInstance`): what each effect is, how a new
//! one merges with one already running, when it ticks, potions' effects, and how effects
//! are saved.

use crate::data::items;
use crate::nbt::{Compound, Tag};

// Registry ids (the `minecraft:mob_effect` order, which is also the Java network id).
pub const SPEED: u8 = 0;
pub const SLOWNESS: u8 = 1;
pub const HASTE: u8 = 2;
pub const MINING_FATIGUE: u8 = 3;
pub const STRENGTH: u8 = 4;
pub const INSTANT_HEALTH: u8 = 5;
pub const INSTANT_DAMAGE: u8 = 6;
pub const JUMP_BOOST: u8 = 7;
pub const REGENERATION: u8 = 9;
pub const RESISTANCE: u8 = 10;
pub const FIRE_RESISTANCE: u8 = 11;
pub const WATER_BREATHING: u8 = 12;
pub const INVISIBILITY: u8 = 13;
pub const HUNGER: u8 = 16;
pub const WEAKNESS: u8 = 17;
pub const POISON: u8 = 18;
pub const WITHER: u8 = 19;
pub const HEALTH_BOOST: u8 = 20;
pub const ABSORPTION: u8 = 21;
pub const SATURATION: u8 = 22;
pub const GLOWING: u8 = 23;
pub const LEVITATION: u8 = 24;
pub const LUCK: u8 = 25;
pub const UNLUCK: u8 = 26;
pub const SLOW_FALLING: u8 = 27;
pub const CONDUIT_POWER: u8 = 28;
pub const BAD_OMEN: u8 = 30;
pub const TRIAL_OMEN: u8 = 33;
pub const RAID_OMEN: u8 = 34;
pub const NAUSEA: u8 = 8;
pub const BLINDNESS: u8 = 14;
pub const NIGHT_VISION: u8 = 15;
pub const DOLPHINS_GRACE: u8 = 29;
pub const HERO_OF_THE_VILLAGE: u8 = 31;
pub const DARKNESS: u8 = 32;
pub const WIND_CHARGED: u8 = 35;
pub const WEAVING: u8 = 36;
pub const OOZING: u8 = 37;
pub const INFESTED: u8 = 38;
pub const BREATH_OF_THE_NAUTILUS: u8 = 39;
pub const FREEZING: u8 = 40;
/// Number of effects.
pub const COUNT: usize = 41;

/// Each effect's particle colour (RGB), whether it is beneficial (for the beacon and
/// tooltips: 1 good, 0 neutral, -1 harmful), and Bedrock's id (0: Bedrock lacks it).
const INFO: [(u32, i8, i32); 41] = [
    (3402751, 1, 1),    // speed
    (9154528, -1, 2),   // slowness
    (14270531, 1, 3),   // haste
    (4866583, -1, 4),   // mining_fatigue
    (16762624, 1, 5),   // strength
    (16262179, 1, 6),   // instant_health
    (11101546, -1, 7),  // instant_damage
    (16646020, 1, 8),   // jump_boost
    (5578058, -1, 9),   // nausea
    (13458603, 1, 10),  // regeneration
    (9520880, 1, 11),   // resistance
    (16750848, 1, 12),  // fire_resistance
    (10017472, 1, 13),  // water_breathing
    (16185078, 1, 14),  // invisibility
    (2039587, -1, 15),  // blindness
    (12779366, 1, 16),  // night_vision
    (5797459, -1, 17),  // hunger
    (4738376, -1, 18),  // weakness
    (8889187, -1, 19),  // poison
    (7561558, -1, 20),  // wither
    (16284963, 1, 21),  // health_boost
    (2445989, 1, 22),   // absorption
    (16262179, 1, 23),  // saturation
    (9740385, 0, 0),    // glowing
    (13565951, -1, 24), // levitation
    (5882118, 1, 0),    // luck
    (12624973, -1, 0),  // unluck
    (15978425, 1, 27),  // slow_falling
    (1950417, 1, 26),   // conduit_power
    (8954814, 1, 0),    // dolphins_grace
    (745784, 0, 28),    // bad_omen
    (4521796, 1, 29),   // hero_of_the_village
    (2696993, -1, 30),  // darkness
    (1484454, 0, 31),   // trial_omen
    (14565464, 0, 36),  // raid_omen
    (12438015, -1, 32), // wind_charged
    (7891290, -1, 33),  // weaving
    (10092451, -1, 34), // oozing
    (9214860, -1, 35),  // infested
    (65518, 1, 37),     // breath_of_the_nautilus
    (10415854, -1, 38), // freezing
];

pub fn color(id: u8) -> u32 {
    INFO.get(id as usize).map_or(0, |i| i.0)
}

#[allow(dead_code)] // tooltips and mob AI (later)
pub fn category(id: u8) -> i8 {
    INFO.get(id as usize).map_or(0, |i| i.1)
}

pub fn bedrock_id(id: u8) -> i32 {
    INFO.get(id as usize).map_or(0, |i| i.2)
}

/// A Bedrock effect id as a Java one: Some(None) for 0 (no effect), None for ids Flint does
/// not know.
pub fn from_bedrock(id: i32) -> Option<Option<u8>> {
    if id == 0 {
        return Some(None);
    }
    INFO.iter().position(|i| i.2 == id).map(|i| Some(i as u8))
}

pub fn name(id: u8) -> &'static str {
    items::MOB_EFFECTS.get(id as usize).copied().unwrap_or("speed")
}

pub fn by_name(n: &str) -> Option<u8> {
    let n = n.strip_prefix("minecraft:").unwrap_or(n);
    items::MOB_EFFECTS.iter().position(|&e| e == n).map(|i| i as u8)
}

/// Effects that act once instead of lasting (instant health and damage, saturation).
pub fn is_instant(id: u8) -> bool {
    matches!(id, INSTANT_HEALTH | INSTANT_DAMAGE | SATURATION)
}

/// `4 << amplifier`, the health instant health gives (`HealOrHarmMobEffect`), as Java works it
/// out: from amplifier 29 on it turns over, and a tick of the effect then gives nothing.
pub fn heal_amount(amplifier: u8) -> i32 {
    4i32.wrapping_shl(amplifier as u32)
}

/// `6 << amplifier`, what instant damage takes.
pub fn harm_amount(amplifier: u8) -> i32 {
    6i32.wrapping_shl(amplifier as u32)
}

/// The attribute an effect changes: (attribute, modifier id, amount per level, operation
/// 0 add / 2 multiply total).
pub fn modifier(id: u8) -> Option<(&'static str, &'static str, f64, u8)> {
    Some(match id {
        SPEED => ("movement_speed", "effect.speed", 0.2f32 as f64, 2),
        SLOWNESS => ("movement_speed", "effect.slowness", -0.15f32 as f64, 2),
        HASTE => ("attack_speed", "effect.haste", 0.1f32 as f64, 2),
        MINING_FATIGUE => ("attack_speed", "effect.mining_fatigue", -0.1f32 as f64, 2),
        STRENGTH => ("attack_damage", "effect.strength", 3.0, 0),
        JUMP_BOOST => ("safe_fall_distance", "effect.jump_boost", 1.0, 0),
        WEAKNESS => ("attack_damage", "effect.weakness", -4.0, 0),
        HEALTH_BOOST => ("max_health", "effect.health_boost", 4.0, 0),
        ABSORPTION => ("max_absorption", "effect.absorption", 4.0, 0),
        LUCK => ("luck", "effect.luck", 1.0, 0),
        UNLUCK => ("luck", "effect.unluck", -1.0, 0),
        INVISIBILITY => ("waypoint_transmit_range", "effect.waypoint_transmit_range_hide", -1.0, 2),
        _ => return None,
    })
}

/// A running effect (vanilla `MobEffectInstance`). Duration -1 lasts forever.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub id: u8,
    pub amplifier: u8,
    pub duration: i32,
    pub ambient: bool,
    pub particles: bool,
    pub icon: bool,
    /// A weaker but longer effect of the same kind, which comes back when this one ends.
    pub hidden: Option<Box<Effect>>,
}

impl Effect {
    pub fn new(id: u8, duration: i32, amplifier: u8) -> Effect {
        Effect { id, amplifier, duration, ambient: false, particles: true, icon: true, hidden: None }
    }

    pub fn infinite(&self) -> bool {
        self.duration == -1
    }

    fn shorter_than(&self, o: &Effect) -> bool {
        !self.infinite() && (self.duration < o.duration || o.infinite())
    }

    /// Merge a new effect of the same kind into this one (`update`); true if what the
    /// client shows changed.
    pub fn update(&mut self, new: &Effect) -> bool {
        let mut changed = false;
        if new.amplifier > self.amplifier {
            if new.shorter_than(self) {
                let prev = self.hidden.take();
                let mut old = self.clone();
                old.hidden = prev;
                self.hidden = Some(Box::new(old));
            }
            self.amplifier = new.amplifier;
            self.duration = new.duration;
            changed = true;
        } else if self.shorter_than(new) {
            if new.amplifier == self.amplifier {
                self.duration = new.duration;
                changed = true;
            } else {
                match &mut self.hidden {
                    None => {
                        let mut h = new.clone();
                        h.hidden = None;
                        self.hidden = Some(Box::new(h));
                    }
                    Some(h) => {
                        h.update(new);
                    }
                }
            }
        }
        if (!new.ambient && self.ambient) || changed {
            self.ambient = new.ambient;
            changed = true;
        }
        if new.particles != self.particles {
            self.particles = new.particles;
            changed = true;
        }
        if new.icon != self.icon {
            self.icon = new.icon;
            changed = true;
        }
        changed
    }

    /// Whether the effect acts this tick (`shouldApplyEffectTickThisTick`), given its
    /// remaining duration (or the entity's age for endless effects).
    pub fn acts(&self, tick_count: i32) -> bool {
        let every = |base: i32| {
            // (Java shifts by the lowest five bits.)
            let i = base >> (self.amplifier & 31);
            i <= 0 || tick_count % i == 0
        };
        match self.id {
            REGENERATION => every(50),
            POISON => every(25),
            WITHER => every(40),
            HUNGER | ABSORPTION | FREEZING | BAD_OMEN => true,
            // `RaidOmenMobEffect`: when it runs out.
            RAID_OMEN => tick_count == 1,
            id if is_instant(id) => tick_count >= 1,
            _ => false,
        }
    }

    fn tick_down(&mut self) {
        if let Some(h) = &mut self.hidden {
            h.tick_down();
        }
        if !self.infinite() && self.duration != 0 {
            self.duration -= 1;
        }
    }

    /// Count down one tick; when the effect runs out and a hidden one waits, that one takes
    /// over. Returns (still running, switched to the hidden one).
    pub fn count_down(&mut self) -> (bool, bool) {
        self.tick_down();
        let mut switched = false;
        if self.duration == 0 {
            if let Some(h) = self.hidden.take() {
                let h = *h;
                (self.duration, self.amplifier, self.ambient, self.particles, self.icon) = (h.duration, h.amplifier, h.ambient, h.particles, h.icon);
                self.hidden = h.hidden;
                switched = true;
            }
        }
        (self.infinite() || self.duration > 0, switched)
    }

    /// Scale the duration (a potion's `potion_duration_scale`), never below one tick.
    pub fn scaled(mut self, scale: f32) -> Effect {
        if !self.infinite() && self.duration != 0 {
            self.duration = ((self.duration as f32 * scale).floor() as i32).max(1);
        }
        self
    }

    /// From the vanilla codec (`id`, `amplifier`, `duration`, `ambient`, `show_particles`,
    /// `show_icon`, `hidden_effect`), as saved and as data packs write it.
    pub fn read(c: &Compound) -> Option<Effect> {
        let id = by_name(c.str("id")?)?;
        Some(Self::read_details(id, c, 0))
    }

    /// The `active_effects` of whoever `c` is saved for. One effect listed twice counts once,
    /// as the later one says: vanilla puts them into a map.
    pub fn read_all(c: &Compound) -> Vec<Effect> {
        let mut all: Vec<Effect> = Vec::new();
        for e in c.list("active_effects").unwrap_or(&[]).iter().filter_map(|t| Effect::read(t.as_compound()?)) {
            match all.iter_mut().find(|o| o.id == e.id) {
                Some(o) => *o = e,
                None => all.push(e),
            }
        }
        all
    }

    fn read_details(id: u8, c: &Compound, depth: u8) -> Effect {
        let particles = c.int("show_particles").map_or(true, |v| v != 0);
        Effect {
            id,
            // (`UNSIGNED_BYTE`: 128 and more are saved as negative bytes.)
            amplifier: c.int("amplifier").unwrap_or(0) as u8,
            duration: c.int("duration").unwrap_or(0) as i32,
            ambient: c.flag("ambient"),
            particles,
            icon: c.int("show_icon").map_or(particles, |v| v != 0),
            hidden: match c.get("hidden_effect") {
                Some(Tag::Compound(h)) if depth < 8 => Some(Box::new(Self::read_details(id, h, depth + 1))),
                _ => None,
            },
        }
    }

    pub fn from_json(v: &serde_json::Value) -> Option<Effect> {
        let id = by_name(v["id"].as_str()?)?;
        let particles = v["show_particles"].as_bool().unwrap_or(true);
        Some(Effect {
            id,
            amplifier: v["amplifier"].as_u64().unwrap_or(0).min(255) as u8,
            duration: v["duration"].as_i64().unwrap_or(0) as i32,
            ambient: v["ambient"].as_bool().unwrap_or(false),
            particles,
            icon: v["show_icon"].as_bool().unwrap_or(particles),
            hidden: None,
        })
    }

    pub fn write(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("id", Tag::String(format!("minecraft:{}", name(self.id))));
        self.write_details(&mut c);
        c
    }

    fn write_details(&self, c: &mut Compound) {
        // (`MobEffectInstance.Details`: what is as usual is left out, but for the icon.)
        if self.amplifier != 0 {
            c.insert("amplifier", Tag::Byte(self.amplifier as i8));
        }
        if self.duration != 0 {
            c.insert("duration", Tag::Int(self.duration));
        }
        if self.ambient {
            c.insert("ambient", Tag::Byte(1));
        }
        if !self.particles {
            c.insert("show_particles", Tag::Byte(0));
        }
        c.insert("show_icon", Tag::Byte(self.icon as i8));
        if let Some(h) = &self.hidden {
            let mut hc = Compound::new();
            h.write_details(&mut hc);
            c.insert("hidden_effect", Tag::Compound(hc));
        }
    }

    /// Java `update_mob_effect` flags: ambient 1, particles 2, icon 4, blend 8.
    pub fn java_flags(&self, blend: bool) -> u8 {
        self.ambient as u8 | (self.particles as u8) << 1 | (self.icon as u8) << 2 | (blend as u8) << 3
    }
}

/// What others see of a player's effects (vanilla `updateInvisibilityStatus` and
/// `updateGlowingStatus`): invisibility, the glowing outline and swirling particles.
#[derive(Clone, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Look {
    pub invisible: bool,
    /// In spectator mode: Java's own body is invisible then.
    pub spectator: bool,
    pub glowing: bool,
    /// Every visible effect is ambient (a beacon's): fewer, fainter particles.
    pub ambient: bool,
    /// Java particles: (particle type, ARGB colour; colour unused for plain particles).
    pub particles: Vec<(u16, u32)>,
    /// Bedrock's visible effects, packed 7 bits each (id << 1 | ambient).
    pub bedrock: i64,
    /// Fire does it no harm (Fire Resistance): on Bedrock it is not in flames either.
    #[serde(default)]
    pub fireproof: bool,
    /// Burning (shared flag 0) and ticks frozen (the shivering in powder snow), from the
    /// player's environment rather than its effects.
    pub on_fire: bool,
    pub frozen: i32,
    /// Gliding with an elytra (shared flag 7), also from the player rather than effects.
    pub gliding: bool,
    /// Sneaking, sprinting, swimming and the pose (sim/stance.rs).
    pub stance: super::stance::Stance,
    /// Health, which everyone sees (Java entity data 9): a player whose health reaches 0
    /// falls over on others' screens.
    pub health: f32,
    /// Arrows and bee stingers stuck in it (Java entity data 12 and 13).
    pub arrows: i32,
    pub stingers: i32,
    /// What a player's settings say (Java entity data 15 and 16): the main hand, and which
    /// layers of the skin show, a bit each.
    pub left_handed: bool,
    pub skin_parts: u8,
    /// Absorption hearts and the score on the death screen (Java entity data 17 and 18).
    pub absorption: f32,
    pub score: i32,
    /// How much air it is short of (Java entity data 1 is what it has).
    pub breathless: i32,
}

impl Look {
    /// Whether a Java client shows both alike (some of it is for Bedrock alone).
    pub fn same_for_java(&self, other: &Look) -> bool {
        let plain = |l: &Look| Look { bedrock: 0, fireproof: false, stance: super::stance::Stance { moving: false, ..l.stance }, ..l.clone() };
        plain(self) == plain(other)
    }
}

/// `LivingEntity.arrowCount` and `stingerCount`: what sticks in a player or a mob falls out
/// one by one, the sooner the more there is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stuck {
    /// `removeArrowTime` or `removeStingerTime`.
    timer: i32,
}

impl Stuck {
    /// One tick with `count` stuck: how many still are.
    pub fn tick(&mut self, count: i32) -> i32 {
        if count <= 0 {
            return count;
        }
        if self.timer <= 0 {
            self.timer = 20 * (30 - count);
        }
        self.timer -= 1;
        if self.timer <= 0 { count - 1 } else { count }
    }
}

const PARTICLE_ENTITY_EFFECT: u16 = 28;
const PARTICLE_FREEZING: u16 = 31;
const PARTICLE_SMALL_GUST: u16 = 33;
const PARTICLE_INFESTED: u16 = 41;
const PARTICLE_ITEM_SLIME: u16 = 63;
const PARTICLE_ITEM_COBWEB: u16 = 64;
const PARTICLE_RAID_OMEN: u16 = 123;
const PARTICLE_TRIAL_OMEN: u16 = 124;

/// Whether a Java particle type carries a colour (`entity_effect` does).
pub fn particle_has_color(ty: u16) -> bool {
    ty == PARTICLE_ENTITY_EFFECT
}

/// Whether a Java particle type carries a power (`dragon_breath` does: `PowerParticleOption`).
/// Entity data keeps it as the bits of a float in `Particle.color`.
pub fn particle_has_power(ty: u16) -> bool {
    crate::game::particle::name(ty) == "dragon_breath"
}

pub fn look(effects: &[Effect]) -> Look {
    let mut l = Look { ambient: !effects.is_empty(), ..Look::default() };
    for e in effects {
        match e.id {
            INVISIBILITY => l.invisible = true,
            GLOWING => l.glowing = true,
            FIRE_RESISTANCE => l.fireproof = true,
            _ => {}
        }
        if !e.particles {
            continue;
        }
        if !e.ambient {
            l.ambient = false;
        }
        let ty = match e.id {
            RAID_OMEN => PARTICLE_RAID_OMEN,
            TRIAL_OMEN => PARTICLE_TRIAL_OMEN,
            FREEZING => PARTICLE_FREEZING,
            WIND_CHARGED => PARTICLE_SMALL_GUST,
            INFESTED => PARTICLE_INFESTED,
            OOZING => PARTICLE_ITEM_SLIME,
            WEAVING => PARTICLE_ITEM_COBWEB,
            _ => PARTICLE_ENTITY_EFFECT,
        };
        let alpha: u32 = if e.ambient { 38 } else { 255 };
        l.particles.push((ty, alpha << 24 | color(e.id)));
    }
    l.bedrock = bedrock_swirls(effects);
    l
}

/// Whether Bedrock has particles for an effect: bad omen and darkness are not seen there.
pub fn swirls_on_bedrock(id: u8) -> bool {
    !matches!(id, BAD_OMEN | DARKNESS)
}

/// The effects a Bedrock client draws around a body (actor data 131): the eight with the
/// lowest ids, as Mojang's server packs them, the lowest first and so in the highest bits.
fn bedrock_swirls(effects: &[Effect]) -> i64 {
    let mut shown: Vec<i64> =
        effects.iter().filter(|e| e.particles && swirls_on_bedrock(e.id) && bedrock_id(e.id) > 0).map(|e| (bedrock_id(e.id) as i64) << 1 | e.ambient as i64).collect();
    shown.sort_unstable();
    shown.iter().take(8).fold(0, |all, one| all << 7 | one)
}

/// An `on_consume_effects` entry (vanilla `ConsumeEffect`), from the item data (JSON) or
/// a stack's own `consumable` component (NBT).
#[derive(Clone, Debug)]
pub enum Consume {
    Apply { effects: Vec<Effect>, probability: f32 },
    Remove(Vec<u8>),
    ClearAll,
    /// `directional`: a trail of particles from where it was to where it went.
    Teleport { diameter: f32, directional: bool },
    Sound(String),
}

fn effect_ids_json(v: &serde_json::Value) -> Vec<u8> {
    match v {
        serde_json::Value::String(s) => by_name(s).into_iter().collect(),
        serde_json::Value::Array(a) => a.iter().filter_map(|x| by_name(x.as_str()?)).collect(),
        _ => Vec::new(),
    }
}

fn effect_ids_nbt(t: Option<&Tag>) -> Vec<u8> {
    match t {
        Some(Tag::String(s)) => by_name(s).into_iter().collect(),
        Some(Tag::List(_, l)) => l.iter().filter_map(|x| match x {
            Tag::String(s) => by_name(s),
            _ => None,
        }).collect(),
        _ => Vec::new(),
    }
}

pub fn consume_from_json(s: &str) -> Vec<Consume> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(s) else { return Vec::new() };
    list.iter()
        .filter_map(|v| {
            let ty = v["type"].as_str()?;
            Some(match ty.strip_prefix("minecraft:").unwrap_or(ty) {
                "apply_effects" => Consume::Apply {
                    effects: v["effects"].as_array().map_or_else(Vec::new, |a| a.iter().filter_map(Effect::from_json).collect()),
                    probability: v["probability"].as_f64().unwrap_or(1.0) as f32,
                },
                "remove_effects" => Consume::Remove(effect_ids_json(&v["effects"])),
                "clear_all_effects" => Consume::ClearAll,
                "teleport_randomly" => Consume::Teleport { diameter: v["diameter"].as_f64().unwrap_or(16.0) as f32, directional: v["directional_particles"].as_bool().unwrap_or(true) },
                "play_sound" => Consume::Sound(v["sound"].as_str().or_else(|| v["sound"]["sound_id"].as_str())?.to_string()),
                _ => return None,
            })
        })
        .collect()
}

pub fn consume_from_nbt(list: &[Tag]) -> Vec<Consume> {
    list.iter()
        .filter_map(|t| {
            let c = t.as_compound()?;
            let ty = c.str("type")?;
            Some(match ty.strip_prefix("minecraft:").unwrap_or(ty) {
                "apply_effects" => Consume::Apply {
                    effects: c.list("effects").map_or_else(Vec::new, |l| l.iter().filter_map(|e| Effect::read(e.as_compound()?)).collect()),
                    probability: c.float("probability").unwrap_or(1.0) as f32,
                },
                "remove_effects" => Consume::Remove(effect_ids_nbt(c.get("effects"))),
                "clear_all_effects" => Consume::ClearAll,
                "teleport_randomly" => Consume::Teleport { diameter: c.float("diameter").unwrap_or(16.0) as f32, directional: c.int("directional_particles") != Some(0) },
                "play_sound" => Consume::Sound(match c.get("sound") {
                    Some(Tag::String(s)) => s.clone(),
                    Some(Tag::Compound(s)) => s.str("sound_id")?.to_string(),
                    _ => return None,
                }),
                _ => return None,
            })
        })
        .collect()
}

/// What an item in a hand does for one about to die (`death_protection`); `None` for those that
/// save nobody.
pub fn death_protection(item: &super::ItemStack) -> Option<Vec<Consume>> {
    if let Some(own) = item.component("death_protection") {
        return Some(own.as_compound().and_then(|c| c.list("death_effects")).map(consume_from_nbt).unwrap_or_default());
    }
    let removed = item.components.as_ref().is_some_and(|c| c.get("!minecraft:death_protection").is_some());
    if item.info().name != "totem_of_undying" || removed {
        return None;
    }
    let effects = vec![Effect::new(REGENERATION, 900, 1), Effect::new(ABSORPTION, 100, 1), Effect::new(FIRE_RESISTANCE, 800, 0)];
    Some(vec![Consume::ClearAll, Consume::Apply { effects, probability: 1.0 }])
}

/// The effects a potion item gives (its `potion_contents`), durations scaled.
pub fn potion_effects(contents: Option<&Tag>, scale: f32) -> Vec<Effect> {
    let mut out = Vec::new();
    let (potion, custom) = match contents {
        Some(Tag::String(p)) => (Some(p.as_str()), None),
        Some(Tag::Compound(c)) => (c.str("potion"), c.get("custom_effects")),
        _ => (None, None),
    };
    if let Some(p) = potion {
        let p = p.strip_prefix("minecraft:").unwrap_or(p);
        if let Some((_, list)) = POTIONS.iter().find(|(k, _)| *k == p) {
            out.extend(list.iter().map(|&(id, d, a)| Effect::new(id, d, a)));
        }
    }
    if let Some(Tag::List(_, l)) = custom {
        out.extend(l.iter().filter_map(|t| Effect::read(t.as_compound()?)));
    }
    out.into_iter().map(|e| e.scaled(scale)).collect()
}

/// Whether there is such a potion (no namespace).
pub fn is_potion(name: &str) -> bool {
    POTIONS.iter().any(|(k, _)| *k == name)
}

/// The potion of a potion item (its `potion_contents`), without its namespace.
pub fn potion_in(contents: Option<&Tag>) -> Option<&str> {
    let potion = match contents? {
        Tag::String(p) => p.as_str(),
        Tag::Compound(c) => c.str("potion")?,
        _ => return None,
    };
    Some(potion.strip_prefix("minecraft:").unwrap_or(potion))
}

/// `PotionContents.is`: whether a potion item's potion is in a tag.
pub fn potion_is(contents: Option<&Tag>, tag: &str) -> bool {
    potion_in(contents).is_some_and(|p| crate::game::predicate::in_tag("potion", tag, &format!("minecraft:{p}")))
}

/// `Potion.hasInstantEffects` of a potion item's potion.
pub fn potion_is_instant(contents: Option<&Tag>) -> bool {
    potion_in(contents).and_then(|p| POTIONS.iter().find(|(k, _)| *k == p)).is_some_and(|(_, list)| list.iter().any(|e| is_instant(e.0)))
}

/// The ARGB particle colour of a set of effects (`PotionContents.getColorOptional`):
/// colours averaged, weighted by level. Those that show no particles are left out by the caller.
pub fn mix_color(effects: &[(u8, u8)]) -> Option<u32> {
    let (mut r, mut g, mut b, mut w) = (0u32, 0u32, 0u32, 0u32);
    for &(id, amp) in effects {
        let c = color(id);
        let k = amp as u32 + 1;
        r += k * (c >> 16 & 255);
        g += k * (c >> 8 & 255);
        b += k * (c & 255);
        w += k;
    }
    (w > 0).then(|| 0xff00_0000 | (r / w) << 16 | (g / w) << 8 | b / w)
}

/// Vanilla `Potions`: each potion's effects as (effect id, duration, amplifier).
pub static POTIONS: &[(&str, &[(u8, i32, u8)])] = &[
    ("water", &[]),
    ("mundane", &[]),
    ("thick", &[]),
    ("awkward", &[]),
    ("night_vision", &[(15, 3600, 0)]),
    ("long_night_vision", &[(15, 9600, 0)]),
    ("invisibility", &[(13, 3600, 0)]),
    ("long_invisibility", &[(13, 9600, 0)]),
    ("leaping", &[(7, 3600, 0)]),
    ("long_leaping", &[(7, 9600, 0)]),
    ("strong_leaping", &[(7, 1800, 1)]),
    ("fire_resistance", &[(11, 3600, 0)]),
    ("long_fire_resistance", &[(11, 9600, 0)]),
    ("swiftness", &[(0, 3600, 0)]),
    ("long_swiftness", &[(0, 9600, 0)]),
    ("strong_swiftness", &[(0, 1800, 1)]),
    ("slowness", &[(1, 1800, 0)]),
    ("long_slowness", &[(1, 4800, 0)]),
    ("strong_slowness", &[(1, 400, 3)]),
    ("turtle_master", &[(1, 400, 3), (10, 400, 2)]),
    ("long_turtle_master", &[(1, 800, 3), (10, 800, 2)]),
    ("strong_turtle_master", &[(1, 400, 5), (10, 400, 3)]),
    ("water_breathing", &[(12, 3600, 0)]),
    ("long_water_breathing", &[(12, 9600, 0)]),
    ("healing", &[(5, 1, 0)]),
    ("strong_healing", &[(5, 1, 1)]),
    ("harming", &[(6, 1, 0)]),
    ("strong_harming", &[(6, 1, 1)]),
    ("poison", &[(18, 900, 0)]),
    ("long_poison", &[(18, 1800, 0)]),
    ("strong_poison", &[(18, 432, 1)]),
    ("regeneration", &[(9, 900, 0)]),
    ("long_regeneration", &[(9, 1800, 0)]),
    ("strong_regeneration", &[(9, 450, 1)]),
    ("strength", &[(4, 3600, 0)]),
    ("long_strength", &[(4, 9600, 0)]),
    ("strong_strength", &[(4, 1800, 1)]),
    ("weakness", &[(17, 1800, 0)]),
    ("long_weakness", &[(17, 4800, 0)]),
    ("luck", &[(25, 6000, 0)]),
    ("slow_falling", &[(27, 1800, 0)]),
    ("long_slow_falling", &[(27, 4800, 0)]),
    ("wind_charged", &[(35, 3600, 0)]),
    ("weaving", &[(36, 3600, 0)]),
    ("oozing", &[(37, 3600, 0)]),
    ("infested", &[(38, 3600, 0)]),
    ("freezing", &[(40, 900, 0)]),
    ("long_freezing", &[(40, 1800, 0)]),
];

/// `BlockUtil.clampedPackDifferenceInPosition` with a radius of 127: how far `to` is from
/// `from`, as the level event for a teleport (2017) carries it.
pub fn pack_difference(from: [i32; 3], to: [i32; 3]) -> i32 {
    let d = |a: usize| ((to[a] as i64 - from[a] as i64).clamp(-127, 127) as i32 + 127) & 0xff;
    d(0) << 16 | d(1) << 8 | d(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measured on Mojang's server (script `effects` of tools/bedrock_diff): the lowest id comes
    /// first, eight are shown, and neither hidden ones nor bad omen and darkness.
    #[test]
    fn bedrock_draws_eight_effects() {
        let ids = |l: Look| {
            let bits = l.bedrock;
            (0..9).rev().map(|i| bits >> (7 * i) & 127).filter(|&b| b != 0).map(|b| b >> 1).collect::<Vec<_>>()
        };
        let given = |list: &[&str]| list.iter().map(|n| Effect::new(by_name(n).unwrap(), 600, 0)).collect::<Vec<_>>();
        assert_eq!(ids(look(&given(&["strength", "speed", "haste"]))), [1, 3, 5]);
        let ten = ["haste", "night_vision", "water_breathing", "slow_falling", "jump_boost", "weakness", "slowness", "speed", "regeneration", "health_boost"];
        assert_eq!(ids(look(&given(&ten))), [1, 2, 3, 8, 10, 13, 16, 18]);
        let mut some = given(&["speed", "bad_omen", "darkness", "raid_omen", "strength", "fire_resistance"]);
        some[0].particles = false;
        let l = look(&some);
        assert!(l.fireproof);
        assert_eq!(ids(l), [5, 12, 36]);
    }

    /// The saved form as vanilla writes it: what is as usual is left out, and strong effects
    /// come back as strong as they were.
    #[test]
    fn effects_are_saved_short() {
        let plain = Effect::new(by_name("speed").unwrap(), 600, 0).write();
        assert_eq!((plain.0.len(), plain.int("duration"), plain.int("show_icon")), (3, Some(600), Some(1)));
        let strong = Effect { ambient: true, particles: false, icon: false, ..Effect::new(1, -1, 200) };
        assert_eq!(strong.write().int("amplifier"), Some(-56));
        assert_eq!(Effect::read(&strong.write()), Some(strong));
    }

    #[test]
    fn effect_tables() {
        assert_eq!(items::MOB_EFFECTS.len(), INFO.len());
        assert_eq!(name(ABSORPTION), "absorption");
        assert_eq!(name(FREEZING), "freezing");
        assert_eq!(POTIONS.len(), items::POTION_TYPES.len());
        assert!(POTIONS.iter().zip(items::POTION_TYPES).all(|((a, _), b)| a == b), "potion order matches the registry");
        let e = potion_effects(Some(&Tag::String("minecraft:strong_swiftness".into())), 1.0);
        assert_eq!(e, vec![Effect::new(SPEED, 1800, 1)]);
    }

    #[test]
    fn an_effect_listed_twice_counts_once() {
        let one = |level: i32| Tag::Compound(Compound::of(vec![("id".into(), Tag::String("speed".into())), ("amplifier".into(), Tag::Byte(level as i8))]));
        let all = Effect::read_all(&Compound::of(vec![("active_effects".into(), Tag::List(10, vec![one(1), one(3)]))]));
        assert_eq!(all.iter().map(|e| (e.id, e.amplifier)).collect::<Vec<_>>(), [(SPEED, 3)]);
    }

    #[test]
    fn merging_like_vanilla() {
        // A stronger, shorter effect hides the weaker, longer one, which comes back.
        let mut e = Effect::new(SPEED, 100, 0);
        assert!(e.update(&Effect::new(SPEED, 10, 1)));
        assert_eq!((e.amplifier, e.duration), (1, 10));
        for _ in 0..9 {
            assert_eq!(e.count_down(), (true, false));
        }
        assert_eq!(e.count_down(), (true, true));
        assert_eq!((e.amplifier, e.duration), (0, 90));
        // The same level only ever extends.
        assert!(!e.update(&Effect::new(SPEED, 20, 0)));
        assert!(e.update(&Effect::new(SPEED, 200, 0)));
        assert_eq!(e.duration, 200);
        let saved = Effect::read(&e.write()).unwrap();
        assert_eq!(saved, e);
        // Regeneration I heals every 50 ticks, II every 25.
        assert!(Effect::new(REGENERATION, 50, 0).acts(50) && !Effect::new(REGENERATION, 49, 0).acts(49));
        assert!(Effect::new(REGENERATION, 25, 1).acts(25));
    }
}
