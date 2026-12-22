//! Damage types (the `damage_type` registry): vanilla's and those data packs add, and the tags
//! that decide how each one is applied.

use crate::nbt::Tag;
use serde_json::Value;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// Why something took damage: a damage type (what the death message says and how armor,
/// effects and enchantments apply). An index into a list that is settled before the world
/// opens: vanilla's types, which have names here, then the data packs' own. So a `match` on
/// one needs an answer for the others; ask what the type says or one of its tags instead
/// where vanilla does.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct DamageKind(u16);

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident $id:literal,)*) => {
        #[repr(u16)]
        enum Number { $($name),* }

        /// Vanilla's damage types by name, for a `match` over many of them.
        #[allow(non_upper_case_globals)]
        pub mod kinds {
            use super::{DamageKind, Number};
            $($(#[$doc])* pub const $name: DamageKind = DamageKind(Number::$name as u16);)*
        }

        #[allow(non_upper_case_globals)]
        impl DamageKind {
            $($(#[$doc])* pub const $name: DamageKind = kinds::$name;)*
        }

        const VANILLA: &[&str] = &[$($id),*];
    };
}

kinds! {
    Generic "generic",
    Fall "fall",
    /// `out_of_world`.
    Void "out_of_world",
    Starve "starve",
    PlayerAttack "player_attack",
    /// `generic_kill` (/kill).
    Kill "generic_kill",
    /// Standing in a lit campfire.
    Campfire "campfire",
    /// Poison, instant damage.
    Magic "magic",
    Wither "wither",
    Arrow "arrow",
    BadRespawnPoint "bad_respawn_point",
    Cactus "cactus",
    Cramming "cramming",
    DragonBreath "dragon_breath",
    Drown "drown",
    DryOut "dry_out",
    EnderPearl "ender_pearl",
    Explosion "explosion",
    FallingAnvil "falling_anvil",
    FallingBlock "falling_block",
    FallingStalactite "falling_stalactite",
    Fireball "fireball",
    Fireworks "fireworks",
    FlyIntoWall "fly_into_wall",
    Freeze "freeze",
    HotFloor "hot_floor",
    InFire "in_fire",
    InWall "in_wall",
    IndirectMagic "indirect_magic",
    Lava "lava",
    LightningBolt "lightning_bolt",
    MaceSmash "mace_smash",
    MobAttack "mob_attack",
    MobAttackNoAggro "mob_attack_no_aggro",
    MobProjectile "mob_projectile",
    OnFire "on_fire",
    OutsideBorder "outside_border",
    PlayerExplosion "player_explosion",
    SonicBoom "sonic_boom",
    Spear "spear",
    Spit "spit",
    Stalagmite "stalagmite",
    Sting "sting",
    SulfurCubeHot "sulfur_cube_hot",
    SweetBerryBush "sweet_berry_bush",
    Thorns "thorns",
    Thrown "thrown",
    Trident "trident",
    UnattributedFireball "unattributed_fireball",
    WindCharge "wind_charge",
    WitherSkull "wither_skull",
}

/// `DamageScaling`: whether the world's difficulty changes what players take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scaling {
    Never,
    /// Only when a mob is behind it.
    ByMobs,
    Always,
}

/// `DeathMessageType`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeathType {
    Default,
    FallVariants,
    Intentional,
}

/// A damage type as its file has it.
struct Type {
    /// Without `minecraft:`.
    name: &'static str,
    message_id: &'static str,
    scaling: Scaling,
    exhaustion: f32,
    hurt_sound: &'static str,
    death: DeathType,
}

impl Type {
    fn read(name: &'static str) -> Type {
        // (What is wrong with a data pack's file has stopped the start before this.)
        let file = crate::data::items::datapack_json(&format!("damage_type/{name}")).unwrap_or_default();
        let text = |k: &str| file.get(k).and_then(Value::as_str).unwrap_or_default();
        Type {
            name,
            message_id: Box::leak(text("message_id").to_string().into_boxed_str()),
            scaling: match text("scaling") {
                "never" => Scaling::Never,
                "always" => Scaling::Always,
                _ => Scaling::ByMobs,
            },
            exhaustion: file.get("exhaustion").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            hurt_sound: match text("effects") {
                "drowning" => "entity.player.hurt_drown",
                "burning" => "entity.player.hurt_on_fire",
                "poking" => "entity.player.hurt_sweet_berry_bush",
                "freezing" => "entity.player.hurt_freeze",
                _ => "entity.player.hurt",
            },
            death: match text("death_message_type") {
                "fall_variants" => DeathType::FallVariants,
                "intentional_game_design" => DeathType::Intentional,
                _ => DeathType::Default,
            },
        }
    }
}

/// Every damage type there is, read once.
fn types() -> &'static [Type] {
    static TYPES: OnceLock<Vec<Type>> = OnceLock::new();
    TYPES.get_or_init(|| {
        use crate::data::start_files;
        let mut own: Vec<&str> = start_files::added("damage_type/").filter_map(|p| p.strip_prefix("damage_type/")).collect();
        own.sort_by(|a, b| start_files::id_order(a, b));
        VANILLA.iter().copied().chain(own).map(Type::read).collect()
    })
}

impl std::fmt::Debug for DamageKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(VANILLA.get(self.0 as usize).copied().unwrap_or_else(|| self.name()))
    }
}

impl DamageKind {
    /// Vanilla's and the data packs'.
    pub fn all() -> impl Iterator<Item = DamageKind> {
        (0..types().len() as u16).map(DamageKind)
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }

    fn info(self) -> &'static Type {
        &types()[self.index()]
    }

    /// The damage type's registry name (without `minecraft:`).
    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// The whole registry name.
    pub fn id(self) -> String {
        crate::data::start_files::full(self.name())
    }

    /// By name, with or without `minecraft:`.
    pub fn by_name(name: &str) -> Option<DamageKind> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        types().iter().position(|t| t.name == name).map(|i| DamageKind(i as u16))
    }

    /// What the death message is called: "death.attack.<this>".
    pub fn message_id(self) -> &'static str {
        self.info().message_id
    }

    pub fn death_type(self) -> DeathType {
        self.info().death
    }

    pub fn scaling(self) -> Scaling {
        self.info().scaling
    }

    /// Hunger the victim gets.
    pub fn exhaustion(self) -> f32 {
        self.info().exhaustion
    }

    /// The cry of a hurt player (`DamageEffects.sound`).
    pub fn hurt_sound(self) -> &'static str {
        self.info().hurt_sound
    }

    /// A holder set of damage types as saved: `#tag`, one id, or a list of ids.
    pub fn holder_set(t: &Tag) -> Vec<String> {
        match t {
            Tag::String(s) => vec![s.clone()],
            Tag::List(_, l) => l.iter().filter_map(|x| if let Tag::String(s) = x { Some(s.clone()) } else { None }).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether a holder set as item components write it (`#tag`, an id or several) has this
    /// type.
    pub fn is_in(self, set: &[String]) -> bool {
        set.iter().any(|e| match e.strip_prefix('#') {
            Some(tag) => match TAGS.iter().position(|t| *t == tag.strip_prefix("minecraft:").unwrap_or(tag)) {
                Some(i) => self.tagged(i),
                None => super::predicate::tag_members("damage_type", tag).is_some_and(|l| l.contains(&self.id())),
            },
            None => e.strip_prefix("minecraft:").unwrap_or(e) == self.name(),
        })
    }

    fn tagged(self, tag: usize) -> bool {
        tag_bits()[self.index()].load(Ordering::Relaxed) >> tag & 1 != 0
    }
}

macro_rules! tags {
    ($($(#[$doc:meta])* $ask:ident $tag:literal,)*) => {
        #[allow(non_camel_case_types)]
        enum TagNumber { $($ask),* }

        const TAGS: &[&str] = &[$($tag),*];

        /// Vanilla's damage type tags, which data packs may change.
        impl DamageKind {
            $($(#[$doc])* pub fn $ask(self) -> bool {
                self.tagged(TagNumber::$ask as usize)
            })*
        }
    };
}

tags! {
    always_hurts_ender_dragons "always_hurts_ender_dragons",
    always_kills_armor_stands "always_kills_armor_stands",
    always_most_significant_fall "always_most_significant_fall",
    always_triggers_silverfish "always_triggers_silverfish",
    avoids_guardian_thorns "avoids_guardian_thorns",
    /// Frost Walker boots make their wearer immune.
    burns_from_stepping "burn_from_stepping",
    burns_armor_stands "burns_armor_stands",
    bypasses_armor "bypasses_armor",
    bypasses_cooldown "bypasses_cooldown",
    bypasses_effects "bypasses_effects",
    bypasses_enchantments "bypasses_enchantments",
    bypasses_invulnerability "bypasses_invulnerability",
    bypasses_resistance "bypasses_resistance",
    bypasses_wolf_armor "bypasses_wolf_armor",
    can_break_armor_stand "can_break_armor_stand",
    cannot_hurt_perching_ender_dragon "cannot_hurt_perching_ender_dragon",
    damages_helmet "damages_helmet",
    ignites_armor_stands "ignites_armor_stands",
    is_drowning "is_drowning",
    is_explosion "is_explosion",
    is_fall "is_fall",
    is_fire "is_fire",
    is_freezing "is_freezing",
    is_projectile "is_projectile",
    no_anger "no_anger",
    no_hurt_sound "no_hurt_sound",
    no_impact "no_impact",
    no_knockback "no_knockback",
    no_wolf_retaliation "no_wolf_retaliation",
    /// Damage that makes passive mobs panic.
    panic_cause "panic_causes",
    panic_environmental "panic_environmental_causes",
    sulfur_cube_shrugs_off "sulfur_cube_with_block_immune_to",
    witch_resistant "witch_resistant_to",
    wither_immune "wither_immune_to",
}

/// The tags each type is in now, a bit for each of `TAGS`.
fn tag_bits() -> &'static [AtomicU64] {
    static BITS: OnceLock<Box<[AtomicU64]>> = OnceLock::new();
    BITS.get_or_init(|| read_tags().into_iter().map(AtomicU64::new).collect())
}

fn read_tags() -> Vec<u64> {
    let mut bits = vec![0; types().len()];
    for (i, tag) in TAGS.iter().enumerate() {
        for kind in super::predicate::tag_members("damage_type", tag).into_iter().flatten().filter_map(|id| DamageKind::by_name(&id)) {
            bits[kind.index()] |= 1 << i;
        }
    }
    bits
}

/// The data packs changed: read the tags again.
pub fn reload_tags() {
    for (old, new) in tag_bits().iter().zip(read_tags()) {
        old.store(new, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanillas_types_are_all_here() {
        let mut names: Vec<String> = crate::vanilla::datapack().names().filter_map(|n| n.strip_prefix("damage_type/")).map(str::to_string).collect();
        names.sort();
        let mut ours: Vec<String> = VANILLA.iter().map(|n| n.to_string()).collect();
        ours.sort();
        assert_eq!(ours, names);
        assert!(DamageKind::all().all(|k| !k.message_id().is_empty() && DamageKind::by_name(k.name()) == Some(k)));
    }

    #[test]
    fn the_tags_are_vanillas() {
        for tag in TAGS {
            assert!(super::super::predicate::tag_members("damage_type", tag).is_some(), "{tag}");
        }
        let all = |ask: fn(DamageKind) -> bool| DamageKind::all().filter(|k| ask(*k)).collect::<Vec<_>>();
        use kinds::*;
        assert_eq!(all(DamageKind::bypasses_invulnerability), [Void, Kill]);
        assert_eq!(all(DamageKind::is_fall), [Fall, EnderPearl, Stalagmite]);
        assert_eq!(all(DamageKind::is_explosion), [BadRespawnPoint, Explosion, Fireworks, PlayerExplosion]);
        assert_eq!(all(DamageKind::no_hurt_sound), []);
        assert!(Arrow.is_in(&["#minecraft:is_projectile".into()]) && Arrow.is_in(&["cactus".into(), "arrow".into()]));
        assert!(!Arrow.is_in(&["#is_fire".into(), "minecraft:cactus".into()]) && Arrow.is_in(&["#sulfur_cube_with_block_immune_to".into()]));
        assert_eq!((SonicBoom.scaling(), Arrow.scaling()), (Scaling::Always, Scaling::ByMobs));
        assert_eq!((Fall.exhaustion(), Arrow.exhaustion()), (0.0, 0.1));
        assert_eq!((EnderPearl.death_type(), BadRespawnPoint.death_type()), (DeathType::FallVariants, DeathType::Intentional));
    }
}
