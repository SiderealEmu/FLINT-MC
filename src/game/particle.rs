//! Particle types (vanilla `ParticleTypes`) and their options, encoded for Java's
//! `ParticleTypes.STREAM_CODEC`, plus the closest Bedrock particle for each.

use crate::replay::pack::Known;
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;

/// A particle ready to send: the Java type id with its options, and the Bedrock name.
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Particle {
    pub ty: u16,
    /// Java wire form: type VarInt then the options.
    pub java: Vec<u8>,
    #[serde(deserialize_with = "crate::replay::pack::known")]
    pub bedrock: Known,
    /// `alwaysShow`: shown even with a Java client's particles set to minimal.
    pub always: bool,
}

/// The Bedrock "name" of crumbs that a command or a plugin asks for: Bedrock has no particle of
/// that kind to name, its server shows them as level events (`Particle::crumbs_of`).
pub const CRUMBS: &str = "crumbs";

/// What crumbs are of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Block(u16),
    Item(u16),
}

impl Particle {
    /// The same for a command: blocks' and items' crumbs are for Bedrock too. (Where the game
    /// itself makes some, Bedrock is told in its own way.)
    pub fn asked_for(mut self) -> Particle {
        if self.bedrock.is_empty() && self.crumbs_of().is_some() {
            self.bedrock = CRUMBS;
        }
        self
    }

    pub fn crumbs_of(&self) -> Option<Of> {
        let item = |n: &str| crate::data::items::item_id(n).map(Of::Item);
        let mut r = crate::net::buf::Reader::new(&self.java);
        let _ = r.var();
        match name(self.ty) {
            "block" | "falling_dust" => r.var().ok().map(|s| Of::Block(s as u16)),
            "item" => r.var().ok().map(|i| Of::Item(i as u16)),
            "item_slime" => item("slime_ball"),
            "item_cobweb" => item("cobweb"),
            _ => None,
        }
    }
}

/// Bedrock's dust in whatever colour it is given: the picture of its redstone dust, which is red.
const DUST: &str = "minecraft:falling_dust";

/// A Bedrock particle whose colour is up to whoever shows it. Told none, clients draw it black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coloured {
    pub bedrock: &'static str,
    /// The variable it takes the colour from.
    pub variable: &'static str,
    /// Red, green and blue, 0 to 1.
    pub rgb: [f32; 3],
}

impl Particle {
    /// The colour one of these has on Java, if Bedrock's has to be told. Some are one of two by
    /// chance, so each is to be asked for. `along_x`: its speed as Java is told it, a note's pitch.
    pub fn coloured(&self, along_x: f32) -> Option<Coloured> {
        let either = |a: [f32; 3], b: [f32; 3]| if fastrand::bool() { a } else { b };
        let bright = |rgb: [f32; 3]| {
            let all = fastrand::f32() * 0.4 + 0.6;
            rgb.map(|v| v * all * (fastrand::f32() * 0.2 + 0.8))
        };
        let (bedrock, variable, rgb) = match name(self.ty) {
            // (`GlowParticle` and its providers.)
            "wax_on" => (self.bedrock, "color", [0.91, 0.55, 0.08]),
            "wax_off" => (self.bedrock, "color", [1.0, 0.9, 1.0]),
            "scrape" => (self.bedrock, "color", either([0.29, 0.58, 0.51], [0.43, 0.77, 0.62])),
            "glow" => (self.bedrock, "color", either([0.6, 1.0, 0.8], [0.08, 0.4, 0.4])),
            "firework" => (self.bedrock, "color", [1.0; 3]),
            // (`NoteParticle`.)
            "note" => (self.bedrock, "note_color", [0.0, 1.0, 2.0].map(|third| (((along_x + third / 3.0) * std::f32::consts::TAU).sin() * 0.65 + 0.35).max(0.0))),
            // (`DustParticleBase`.) Redstone's own is red without being told.
            "dust" | "dust_color_transition" => {
                let [from, to] = self.dust()?;
                if [from, to] == [[1.0, 0.0, 0.0]; 2] {
                    return None;
                }
                // Bedrock's keeps one colour: each has one on the way from the first to the second.
                let t = fastrand::f32();
                (DUST, "color", bright([0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * t)))
            }
            _ => return None,
        };
        Some(Coloured { bedrock, variable, rgb })
    }

    /// The first and the last colour of dust.
    fn dust(&self) -> Option<[[f32; 3]; 2]> {
        let mut r = crate::net::buf::Reader::new(&self.java);
        r.var().ok()?;
        let mut next = || r.i32_be().ok().map(|c| [16, 8, 0].map(|by| (c >> by & 0xFF) as f32 / 255.0));
        let from = next()?;
        Some([from, if name(self.ty) == "dust" { from } else { next()? }])
    }
}

/// Whether what Java clients are told is crumbs of air, which they draw as nothing
/// (`TerrainParticle.createTerrainParticle`).
pub fn shows_nothing(java: &[u8]) -> bool {
    let (kind, rest) = java.split_at(varint_len(java));
    rest == [0] && crate::net::buf::Reader::new(kind).var().is_ok_and(|ty| matches!(name(ty as u16), "block" | "dust_pillar" | "block_crumble"))
}

pub fn by_name(name: &str) -> Option<u16> {
    let n = name.strip_prefix("minecraft:")?;
    NAMES.iter().position(|&x| x == n).map(|i| i as u16)
}

/// `BlockParticleOption(ParticleTypes.BLOCK, state)`: crumbs of a block.
pub fn of_block(state: u16) -> Particle {
    // (Where some Java client's look of it is an entity's, bits of what that holds; and of some others
    // the client would take the wrong ones.)
    let own = crate::plugin::content::get().filter(|_| crate::data::blocks::registry().is_custom(state));
    let held = own.and_then(|c| if crate::data::java_blocks::is_held_apart(state) { c.look_apart(state).map(|look| look.0) } else { c.bits(state) });
    if let (Some(stack), Some(ty)) = (held, by_name("minecraft:item")) {
        let mut java = Vec::new();
        java.var(ty as i32);
        write_item(&mut java, &stack);
        return Particle { ty, java, bedrock: bedrock_name(ty), always: false };
    }
    let ty = by_name("minecraft:block").unwrap_or(0);
    let mut java = Vec::with_capacity(4);
    java.var(ty as i32);
    java.var(crate::data::java_blocks::shown(state) as i32);
    Particle { ty, java, bedrock: bedrock_name(ty), always: false }
}

/// The Bedrock particle effect for a type, empty when there is none.
pub fn bedrock_name(ty: u16) -> &'static str {
    BEDROCK.get(ty as usize).copied().unwrap_or("")
}

pub fn name(ty: u16) -> &'static str {
    NAMES.get(ty as usize).copied().unwrap_or("")
}

/// Where a vibration particle flies to (vanilla `PositionSource`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VibrationDest {
    Block([i32; 3]),
    /// An entity, `y_offset` above its feet (a warden's ears).
    Entity { id: i32, y_offset: f32 },
}

/// The vibration particle (`VibrationParticleOption`): it reaches `dest` in `arrival` ticks.
pub fn vibration(dest: VibrationDest, arrival: i32) -> Particle {
    let ty = by_name("minecraft:vibration").expect("vibration particle");
    let mut b = Vec::with_capacity(16);
    b.var(ty as i32);
    match dest {
        VibrationDest::Block(p) => {
            b.var(0);
            b.i64_be(((p[0] as i64 & 0x3FF_FFFF) << 38) | ((p[2] as i64 & 0x3FF_FFFF) << 12) | (p[1] as i64 & 0xFFF));
        }
        VibrationDest::Entity { id, y_offset } => {
            b.var(1);
            b.var(id);
            b.f32_be(y_offset);
        }
    }
    b.var(arrival);
    Particle { ty, java: b, bedrock: bedrock_name(ty), always: false }
}

/// Parse a particle's options (vanilla `ParticleArgument.readParticle`: the type's codec
/// over the given compound, an empty one when none was written). Errors read like the
/// codec's.
pub fn parse(ty: u16, opts: Option<&Compound>) -> Result<Particle, String> {
    let empty = Compound::new();
    let c = opts.unwrap_or(&empty);
    let mut b = Vec::with_capacity(16);
    b.var(ty as i32);
    let n = name(ty);
    let need = |k: &str| c.get(k).ok_or_else(|| format!("No key {k} in MapLike[{}]", snbt(&Tag::Compound(c.clone()))));
    let float = |k: &str| -> Result<f32, String> { need(k)?.as_f64().map(|v| v as f32).ok_or_else(|| format!("Not a number: {}", need(k).map(snbt).unwrap_or_default())) };
    let opt_float = |k: &str, d: f32| -> Result<f32, String> {
        match c.get(k) {
            None => Ok(d),
            Some(t) => t.as_f64().map(|v| v as f32).ok_or_else(|| format!("Not a number: {}", snbt(t))),
        }
    };
    let int = |k: &str| -> Result<i32, String> { need(k)?.as_i64().map(|v| v as i32).ok_or_else(|| format!("Not a number: {}", need(k).map(snbt).unwrap_or_default())) };
    let positive = |k: &str| -> Result<i32, String> {
        let v = int(k)?;
        if v > 0 { Ok(v) } else { Err(format!("Value must be positive: {v}")) }
    };
    let scale = |k: &str| -> Result<f32, String> {
        let v = float(k)?;
        if (0.01..=4.0).contains(&v) { Ok(v) } else { Err(format!("Value must be within range [0.01;4.0]: {v}")) }
    };
    match n {
        "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => {
            let state = block_state(need("block_state")?)?;
            // These are a Java client's bytes: it is sent the state it knows.
            b.var(crate::data::java_blocks::shown(state) as i32);
        }
        "dust" => {
            b.i32_be(color(need("color")?, false)?);
            b.f32_be(scale("scale")?);
        }
        "dust_color_transition" => {
            b.i32_be(color(need("from_color")?, false)?);
            b.i32_be(color(need("to_color")?, false)?);
            b.f32_be(scale("scale")?);
        }
        "entity_effect" | "tinted_leaves" | "flash" => b.i32_be(color(need("color")?, true)?),
        "dragon_breath" => b.f32_be(opt_float("power", 1.0)?),
        "effect" | "instant_effect" => {
            b.i32_be(match c.get("color") {
                Some(t) => color(t, false)?,
                None => -1,
            });
            b.f32_be(opt_float("power", 1.0)?);
        }
        "item" => {
            let stack = item(need("item")?)?;
            write_item(&mut b, &stack);
        }
        "vibration" => {
            let d = need("destination")?.as_compound().ok_or("Not a map")?;
            match d.get("type").and_then(Tag::as_str).map(|s| s.strip_prefix("minecraft:").unwrap_or(s)) {
                Some("block") => {
                    let p = match d.get("pos") {
                        Some(Tag::IntArray(a)) if a.len() == 3 => [a[0], a[1], a[2]],
                        Some(Tag::List(_, l)) if l.len() == 3 => [0, 1, 2].map(|i| l[i].as_i64().unwrap_or(0) as i32),
                        _ => return Err(format!("No key pos in MapLike[{}]", snbt(&Tag::Compound(d.clone())))),
                    };
                    b.var(0);
                    let v = ((p[0] as i64 & 0x3FF_FFFF) << 38) | ((p[2] as i64 & 0x3FF_FFFF) << 12) | (p[1] as i64 & 0xFFF);
                    b.i64_be(v);
                }
                Some("entity") => return Err("Entity position sources are not allowed".into()),
                _ => return Err("Unknown registry key in ResourceKey[minecraft:root / minecraft:position_source_type]".into()),
            }
            b.var(int("arrival_in_ticks")?);
        }
        "trail" => {
            let target = need("target")?;
            let v = match target {
                Tag::List(_, l) if l.len() == 3 => [0, 1, 2].map(|i| l[i].as_f64().unwrap_or(0.0)),
                _ => return Err(format!("Not a list: {}", snbt(target))),
            };
            for x in v {
                b.f64_be(x);
            }
            b.i32_be(color(need("color")?, false)?);
            b.var(positive("duration")?);
        }
        "sculk_charge" => b.f32_be(float("roll")?),
        "shriek" => b.var(int("delay")?),
        "geyser" | "geyser_plume" => b.i32_be(positive("water_blocks")?),
        "geyser_base" | "geyser_poof" => {
            b.i32_be(positive("water_blocks")?);
            b.f32_be(float("burst_impulse_base")?);
        }
        "current_down" => {
            let r = float("radius")?;
            if r < 0.0 {
                return Err(format!("Value must be non-negative: {r}"));
            }
            b.f32_be(r);
        }
        "bubble_column_up" => {
            let p = opt_float("pop_chance", 0.0)?;
            if !(0.0..=1.0).contains(&p) {
                return Err(format!("Value {p} outside of range [0.0:1.0]"));
            }
            b.f32_be(p);
        }
        _ => {}
    }
    Ok(Particle { ty, java: b, bedrock: BEDROCK.get(ty as usize).copied().unwrap_or(""), always: false })
}

fn snbt(t: &Tag) -> String {
    crate::command::snbt::to_snbt(t)
}

/// `ItemStackTemplate`: the item, the count, then the component patch.
fn write_item(b: &mut Vec<u8>, stack: &crate::game::ItemStack) {
    let mut tmp = Vec::new();
    stack.write_java_plain(&mut tmp);
    let skip = varint_len(&tmp) + varint_len(&tmp[varint_len(&tmp)..]);
    b.var(stack.id as i32);
    b.var(stack.count as i32);
    b.extend_from_slice(&tmp[skip..]);
}

fn varint_len(b: &[u8]) -> usize {
    b.iter().position(|x| x & 0x80 == 0).map_or(b.len(), |i| i + 1)
}

/// `ExtraCodecs.RGB_COLOR_CODEC` / `ARGB_COLOR_CODEC`: an int, or floats 0..1.
pub fn color(t: &Tag, alpha: bool) -> Result<i32, String> {
    if let Some(v) = t.as_i64().filter(|_| !matches!(t, Tag::Float(_) | Tag::Double(_))) {
        return Ok(v as i32);
    }
    let n = if alpha { 4 } else { 3 };
    let l: Vec<f32> = match t {
        Tag::List(_, l) => l.iter().filter_map(|x| x.as_f64()).map(|v| v as f32).collect(),
        Tag::IntArray(a) => a.iter().map(|&v| v as f32).collect(),
        _ => return Err(format!("Not a number: {}", snbt(t))),
    };
    if l.len() != n {
        return Err(format!("Input is not a list of {n} elements"));
    }
    let ch = |v: f32| ((v * 255.0).floor() as i32) & 0xFF;
    let a = if alpha { ch(l[3]) } else { 255 };
    Ok(a << 24 | ch(l[0]) << 16 | ch(l[1]) << 8 | ch(l[2]))
}

/// A block state from its codec forms: `"minecraft:stone"` or `{id, properties}`.
fn block_state(t: &Tag) -> Result<u16, String> {
    let reg = crate::data::blocks::registry();
    let (name, props): (&str, Option<&Compound>) = match t {
        Tag::String(s) => (s.as_str(), None),
        Tag::Compound(c) => (c.get("id").and_then(Tag::as_str).ok_or("No key id in MapLike")?, c.get("properties").and_then(Tag::as_compound)),
        _ => return Err(format!("Not a string: {}", snbt(t))),
    };
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let def = reg.block(short).ok_or_else(|| format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: {name}"))?;
    Ok(match props {
        None => def.default,
        Some(p) => reg.state(def.name, |k| p.get(k).and_then(Tag::as_str)).unwrap_or(def.default),
    })
}

/// `ItemStackTemplate.CODEC`: an item id, or `{id, count, components}`.
fn item(t: &Tag) -> Result<crate::game::ItemStack, String> {
    let s = match t {
        Tag::String(s) => {
            let id = s.strip_prefix("minecraft:").and_then(crate::data::items::item_id).ok_or_else(|| format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: {s}"))?;
            crate::game::ItemStack::new(id, 1)
        }
        Tag::Compound(c) => crate::game::ItemStack::from_nbt(c),
        _ => return Err(format!("Not a string: {}", snbt(t))),
    };
    if s.is_empty() {
        return Err("Item must not be minecraft:air".into());
    }
    Ok(s)
}

// Generated from vanilla 26.4.1's particle_type registry (protocol order) and Geyser's
// particle mappings (Bedrock particle names; "" when vanilla Bedrock has none).
pub static NAMES: [&str; 128] = [
    "angry_villager", "block", "block_marker", "bubble", "sulfur_bubbles", "noxious_gas",
    "noxious_gas_cloud", "geyser", "geyser_base", "geyser_poof", "geyser_plume", "cloud",
    "copper_fire_flame", "crit", "damage_indicator", "dragon_breath", "dripping_lava", "falling_lava",
    "landing_lava", "dripping_water", "falling_water", "dust", "dust_color_transition", "effect",
    "elder_guardian", "enchanted_hit", "enchant", "end_rod", "entity_effect", "explosion_emitter",
    "explosion", "freezing", "gust", "small_gust", "gust_emitter_large", "gust_emitter_small",
    "sonic_boom", "falling_dust", "firework", "fishing", "flame", "infested",
    "cherry_leaves", "pale_oak_leaves", "red_poplar_leaves", "orange_poplar_leaves", "yellow_poplar_leaves", "tinted_leaves",
    "sculk_soul", "sculk_charge", "sculk_charge_pop", "soul_fire_flame", "soul", "flash",
    "happy_villager", "composter", "heart", "instant_effect", "item", "vibration",
    "trail", "pause_mob_growth", "reset_mob_growth", "item_slime", "item_cobweb", "large_smoke",
    "lava", "mycelium", "note", "poof", "portal", "rain",
    "smoke", "white_smoke", "sneeze", "spit", "squid_ink", "sweep_attack",
    "totem_of_undying", "underwater", "splash", "witch", "bubble_pop", "current_down",
    "bubble_column_up", "nautilus", "dolphin", "campfire_cosy_smoke", "campfire_signal_smoke", "dripping_honey",
    "falling_honey", "landing_honey", "falling_nectar", "falling_spore_blossom", "ash", "crimson_spore",
    "warped_spore", "spore_blossom_air", "dripping_obsidian_tear", "falling_obsidian_tear", "landing_obsidian_tear", "reverse_portal",
    "white_ash", "small_flame", "snowflake", "dripping_dripstone_lava", "falling_dripstone_lava", "dripping_dripstone_water",
    "falling_dripstone_water", "glow_squid_ink", "glow", "wax_on", "wax_off", "electric_spark",
    "scrape", "shriek", "egg_crack", "dust_plume", "trial_spawner_detection", "trial_spawner_detection_ominous",
    "vault_connection", "dust_pillar", "ominous_spawning", "raid_omen", "trial_omen", "block_crumble",
    "firefly", "sulfur_cube_goo",
];
pub static BEDROCK: [&str; 128] = [
    "minecraft:villager_angry",
    "",
    "",
    "minecraft:basic_bubble_particle_manual",
    "minecraft:sulfur_bubble_particle",
    "minecraft:noxious_gas_particle",
    "",
    "",
    "",
    "",
    "",
    "minecraft:water_evaporation_bucket_emitter",
    "minecraft:green_flame_particle",
    "minecraft:critical_hit_emitter",
    "",
    "minecraft:dragon_breath_lingering",
    "minecraft:lava_drip_particle",
    "minecraft:lava_drip_particle",
    "",
    "minecraft:water_drip_particle",
    "minecraft:water_splash_particle",
    "minecraft:redstone_wire_dust_particle",
    "minecraft:redstone_wire_dust_particle",
    "",
    "",
    "",
    "minecraft:enchanting_table_particle",
    "minecraft:endrod",
    "",
    "minecraft:huge_explosion_emitter",
    "minecraft:large_explosion",
    "",
    "minecraft:wind_charged_emitter",
    "minecraft:wind_charged_emitter",
    "minecraft:breeze_wind_explosion_emitter",
    "minecraft:wind_explosion_emitter",
    "minecraft:sonic_explosion",
    "",
    "minecraft:sparkler_emitter",
    "minecraft:water_wake_particle",
    "minecraft:basic_flame_particle",
    "minecraft:infested_emitter",
    "minecraft:cherry_leaves_particle",
    "minecraft:pale_oak_leaves_particle",
    "minecraft:red_poplar_leaves_particle",
    "minecraft:orange_poplar_leaves_particle",
    "minecraft:yellow_poplar_leaves_particle",
    "",
    "minecraft:sculk_soul_particle",
    "",
    "",
    "minecraft:blue_flame_particle",
    "minecraft:soul_particle",
    "",
    "minecraft:villager_happy",
    "minecraft:villager_happy",
    "minecraft:heart_particle",
    "",
    "",
    "",
    "",
    "minecraft:pause_mob_growth",
    "minecraft:reset_mob_growth",
    "",
    "",
    "minecraft:water_evaporation_actor_emitter",
    "minecraft:lava_particle",
    "minecraft:mycelium_dust_particle",
    "minecraft:note_particle",
    "minecraft:explosion_manual",
    "minecraft:mob_portal",
    "minecraft:rain_splash_particle",
    "minecraft:basic_smoke_particle",
    "minecraft:white_smoke_particle",
    "minecraft:sneeze",
    "minecraft:llama_spit_smoke",
    "minecraft:squid_ink_bubble",
    "",
    "minecraft:totem_particle",
    "",
    "minecraft:water_splash_particle_manual",
    "minecraft:witchspell_emitter",
    "minecraft:bubble_column_bubble",
    "minecraft:bubble_column_down_particle",
    "minecraft:bubble_column_up_particle",
    "",
    "minecraft:dolphin_move_particle",
    "minecraft:campfire_smoke_particle",
    "minecraft:campfire_tall_smoke_particle",
    "minecraft:honey_drip_particle",
    "minecraft:honey_drip_particle",
    "",
    "minecraft:nectar_drip_particle",
    "minecraft:spore_blossom_shower_particle",
    "",
    "",
    "",
    "minecraft:spore_blossom_ambient_particle",
    "minecraft:obsidian_tear_particle",
    "minecraft:obsidian_tear_particle",
    "",
    "minecraft:portal_reverse_particle",
    "",
    "minecraft:candle_flame_particle",
    "minecraft:snowflake_particle",
    "minecraft:stalactite_lava_drip_particle",
    "minecraft:stalactite_lava_drip_particle",
    "minecraft:stalactite_water_drip_particle",
    "minecraft:stalactite_water_drip_particle",
    "minecraft:squid_ink_bubble",
    "minecraft:glow_particle",
    "minecraft:wax_particle",
    "minecraft:wax_particle",
    "minecraft:electric_spark_particle",
    "minecraft:wax_particle",
    "minecraft:shriek_particle",
    "minecraft:villager_happy",
    "minecraft:dust_plume",
    "minecraft:trial_spawner_detection",
    "minecraft:trial_spawner_detection_ominous",
    "minecraft:vault_connection_particle",
    "minecraft:smash_ground_particle",
    "minecraft:ominous_spawning_particle",
    "minecraft:raid_omen_ambient",
    "minecraft:trial_omen_emitter",
    "minecraft:creaking_crumble_body",
    "minecraft:firefly_particle",
    "minecraft:sulfur_cube_goo",
];

#[cfg(test)]
mod crumb_tests {
    use super::*;

    #[test]
    fn commands_crumbs_are_for_bedrock_too() {
        let asked = |n: &str, opts: &str| {
            let opts = crate::command::snbt::parse_str(opts).ok().unwrap();
            parse(by_name(&format!("minecraft:{n}")).unwrap(), opts.as_compound()).unwrap().asked_for()
        };
        let id = |n| crate::data::items::item_id(n).unwrap();
        let stone = asked("block", "{block_state:\"minecraft:stone\"}");
        assert_eq!((stone.bedrock, stone.crumbs_of()), (CRUMBS, Some(Of::Block(1))));
        assert_eq!(asked("item", "{item:{id:\"minecraft:apple\"}}").crumbs_of(), Some(Of::Item(id("apple"))));
        assert_eq!(asked("item_slime", "{}").crumbs_of(), Some(Of::Item(id("slime_ball"))));
        assert_eq!(asked("flame", "{}").bedrock, "minecraft:basic_flame_particle");
        assert_eq!(of_block(1).bedrock, "", "the game tells Bedrock itself");
    }

    #[test]
    fn no_particle_is_black_on_bedrock_for_want_of_a_colour() {
        // Those of Bedrock's own that take their colour from a variable nothing else sets (its
        // resource pack, 1.26.71).
        let asks = [("minecraft:wax_particle", "color"), ("minecraft:glow_particle", "color"), ("minecraft:sparkler_emitter", "color"), ("minecraft:note_particle", "note_color")];
        for (ty, name) in BEDROCK.iter().enumerate().filter(|(ty, _)| !NAMES[*ty].starts_with("dust")) {
            let one = Particle { ty: ty as u16, java: vec![], bedrock: name, always: false };
            let told = one.coloured(0.0).map(|c| (c.bedrock, c.variable));
            assert_eq!(told, asks.iter().find(|a| a.0 == *name).copied(), "{}", NAMES[ty]);
            assert!(one.coloured(0.0).is_none_or(|c| c.rgb.iter().any(|v| *v > 0.3)), "{}", NAMES[ty]);
        }
        let asked = |n: &str, opts: &str, along_x: f32| {
            let opts = crate::command::snbt::parse_str(opts).ok().unwrap();
            parse(by_name(&format!("minecraft:{n}")).unwrap(), opts.as_compound()).unwrap().coloured(along_x)
        };
        // A note's colour is its pitch: green for the lowest, and blue eight steps on.
        let note = |pitch: f32| asked("note", "{}", pitch / 24.0).unwrap().rgb.map(|v| (v * 100.0).round());
        assert_eq!((note(0.0), note(16.0)), ([35.0, 91.0, 0.0], [0.0, 35.0, 91.0]));
        // Dust is as bright as chance has it, but keeps its colour; redstone's own is red already.
        assert_eq!(asked("dust", "{color:[1.0,0.0,0.0],scale:1.0}", 0.0), None);
        let blue = asked("dust", "{color:[0.0,0.0,1.0],scale:1.0}", 0.0).unwrap();
        assert!(blue.bedrock == DUST && blue.rgb[..2] == [0.0; 2] && (0.47..=1.0).contains(&blue.rgb[2]), "{blue:?}");
        let both = asked("dust_color_transition", "{from_color:[0.0,1.0,0.0],to_color:[0.0,1.0,1.0],scale:1.0}", 0.0).unwrap();
        assert!(both.rgb[0] == 0.0 && both.rgb[1] > 0.4, "{both:?}");
    }
}
