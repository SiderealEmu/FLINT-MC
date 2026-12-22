//! Vanilla damage types (the `damage_type` registry) and the tags that decide how each one
//! is applied.

use crate::nbt::Tag;

/// Why something took damage: a vanilla damage type (what the death message says and how
/// armor, effects and enchantments apply).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DamageKind {
    Generic,
    Fall,
    /// `out_of_world`.
    Void,
    Starve,
    PlayerAttack,
    /// `generic_kill` (/kill).
    Kill,
    /// Standing in a lit campfire.
    Campfire,
    /// Poison, instant damage.
    Magic,
    Wither,
    Arrow,
    BadRespawnPoint,
    Cactus,
    Cramming,
    DragonBreath,
    Drown,
    DryOut,
    EnderPearl,
    Explosion,
    FallingAnvil,
    FallingBlock,
    FallingStalactite,
    Fireball,
    Fireworks,
    FlyIntoWall,
    Freeze,
    HotFloor,
    InFire,
    InWall,
    IndirectMagic,
    Lava,
    LightningBolt,
    MaceSmash,
    MobAttack,
    MobAttackNoAggro,
    MobProjectile,
    OnFire,
    OutsideBorder,
    PlayerExplosion,
    SonicBoom,
    Spear,
    Spit,
    Stalagmite,
    Sting,
    SulfurCubeHot,
    SweetBerryBush,
    Thorns,
    Thrown,
    Trident,
    UnattributedFireball,
    WindCharge,
    WitherSkull,
}

impl DamageKind {
    pub const ALL: [DamageKind; 51] = [
        DamageKind::Generic,
        DamageKind::Fall,
        DamageKind::Void,
        DamageKind::Starve,
        DamageKind::PlayerAttack,
        DamageKind::Kill,
        DamageKind::Campfire,
        DamageKind::Magic,
        DamageKind::Wither,
        DamageKind::Arrow,
        DamageKind::BadRespawnPoint,
        DamageKind::Cactus,
        DamageKind::Cramming,
        DamageKind::DragonBreath,
        DamageKind::Drown,
        DamageKind::DryOut,
        DamageKind::EnderPearl,
        DamageKind::Explosion,
        DamageKind::FallingAnvil,
        DamageKind::FallingBlock,
        DamageKind::FallingStalactite,
        DamageKind::Fireball,
        DamageKind::Fireworks,
        DamageKind::FlyIntoWall,
        DamageKind::Freeze,
        DamageKind::HotFloor,
        DamageKind::InFire,
        DamageKind::InWall,
        DamageKind::IndirectMagic,
        DamageKind::Lava,
        DamageKind::LightningBolt,
        DamageKind::MaceSmash,
        DamageKind::MobAttack,
        DamageKind::MobAttackNoAggro,
        DamageKind::MobProjectile,
        DamageKind::OnFire,
        DamageKind::OutsideBorder,
        DamageKind::PlayerExplosion,
        DamageKind::SonicBoom,
        DamageKind::Spear,
        DamageKind::Spit,
        DamageKind::Stalagmite,
        DamageKind::Sting,
        DamageKind::SulfurCubeHot,
        DamageKind::SweetBerryBush,
        DamageKind::Thorns,
        DamageKind::Thrown,
        DamageKind::Trident,
        DamageKind::UnattributedFireball,
        DamageKind::WindCharge,
        DamageKind::WitherSkull,
    ];

    /// The damage type's registry name (without `minecraft:`).
    pub fn name(self) -> &'static str {
        use DamageKind::*;
        match self {
            Generic => "generic",
            Fall => "fall",
            Void => "out_of_world",
            Starve => "starve",
            PlayerAttack => "player_attack",
            Kill => "generic_kill",
            Campfire => "campfire",
            Magic => "magic",
            Wither => "wither",
            Arrow => "arrow",
            BadRespawnPoint => "bad_respawn_point",
            Cactus => "cactus",
            Cramming => "cramming",
            DragonBreath => "dragon_breath",
            Drown => "drown",
            DryOut => "dry_out",
            EnderPearl => "ender_pearl",
            Explosion => "explosion",
            FallingAnvil => "falling_anvil",
            FallingBlock => "falling_block",
            FallingStalactite => "falling_stalactite",
            Fireball => "fireball",
            Fireworks => "fireworks",
            FlyIntoWall => "fly_into_wall",
            Freeze => "freeze",
            HotFloor => "hot_floor",
            InFire => "in_fire",
            InWall => "in_wall",
            IndirectMagic => "indirect_magic",
            Lava => "lava",
            LightningBolt => "lightning_bolt",
            MaceSmash => "mace_smash",
            MobAttack => "mob_attack",
            MobAttackNoAggro => "mob_attack_no_aggro",
            MobProjectile => "mob_projectile",
            OnFire => "on_fire",
            OutsideBorder => "outside_border",
            PlayerExplosion => "player_explosion",
            SonicBoom => "sonic_boom",
            Spear => "spear",
            Spit => "spit",
            Stalagmite => "stalagmite",
            Sting => "sting",
            SulfurCubeHot => "sulfur_cube_hot",
            SweetBerryBush => "sweet_berry_bush",
            Thorns => "thorns",
            Thrown => "thrown",
            Trident => "trident",
            UnattributedFireball => "unattributed_fireball",
            WindCharge => "wind_charge",
            WitherSkull => "wither_skull",
        }
    }

    /// By name, with or without `minecraft:`.
    pub fn by_name(name: &str) -> Option<DamageKind> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        DamageKind::ALL.iter().copied().find(|k| k.name() == name)
    }

    /// The `burn_from_stepping` tag: frost walker boots make players immune.
    pub fn burns_from_stepping(self) -> bool {
        matches!(self, DamageKind::Campfire | DamageKind::HotFloor | DamageKind::SulfurCubeHot)
    }

    pub fn bypasses_armor(self) -> bool {
        use DamageKind::*;
        matches!(
            self,
            OnFire
                | InWall
                | Cramming
                | Drown
                | FlyIntoWall
                | Generic
                | Wither
                | DragonBreath
                | Starve
                | Fall
                | EnderPearl
                | Freeze
                | Stalagmite
                | Magic
                | IndirectMagic
                | Void
                | Kill
                | SonicBoom
                | OutsideBorder
        )
    }
    pub fn is_fire(self) -> bool {
        use DamageKind::*;
        matches!(self, InFire | Campfire | OnFire | Lava | HotFloor | SulfurCubeHot | UnattributedFireball | Fireball)
    }
    pub fn is_explosion(self) -> bool {
        use DamageKind::*;
        matches!(self, Fireworks | Explosion | PlayerExplosion | BadRespawnPoint)
    }
    pub fn is_projectile(self) -> bool {
        use DamageKind::*;
        matches!(self, Arrow | Trident | MobProjectile | UnattributedFireball | Fireball | WitherSkull | Thrown | WindCharge)
    }
    pub fn is_fall(self) -> bool {
        matches!(self, DamageKind::Fall | DamageKind::EnderPearl | DamageKind::Stalagmite)
    }
    pub fn bypasses_effects(self) -> bool {
        self == DamageKind::Starve
    }
    pub fn bypasses_invulnerability(self) -> bool {
        matches!(self, DamageKind::Void | DamageKind::Kill)
    }
    pub fn bypasses_resistance(self) -> bool {
        matches!(self, DamageKind::Void | DamageKind::Kill)
    }
    pub fn bypasses_enchantments(self) -> bool {
        self == DamageKind::SonicBoom
    }
    pub fn bypasses_cooldown(self) -> bool {
        self == DamageKind::Kill
    }
    pub fn bypasses_shield(self) -> bool {
        use DamageKind::*;
        self.bypasses_armor()
            || matches!(
                self,
                Cactus | Campfire | DryOut | FallingAnvil | FallingStalactite | HotFloor | SulfurCubeHot | InFire | Lava | LightningBolt | SweetBerryBush
            )
    }
    /// `DamageScaling`: `always` harder on players the harder the world (the rest only when
    /// a mob is behind it).
    pub fn always_scales(self) -> bool {
        matches!(self, DamageKind::BadRespawnPoint | DamageKind::Explosion | DamageKind::PlayerExplosion | DamageKind::SonicBoom)
    }
    pub fn no_knockback(self) -> bool {
        use DamageKind::*;
        matches!(
            self,
            Explosion
                | PlayerExplosion
                | BadRespawnPoint
                | InFire
                | LightningBolt
                | OnFire
                | Lava
                | HotFloor
                | SulfurCubeHot
                | InWall
                | Cramming
                | Drown
                | Starve
                | Cactus
                | Fall
                | EnderPearl
                | FlyIntoWall
                | Void
                | Generic
                | Magic
                | Wither
                | DragonBreath
                | DryOut
                | SweetBerryBush
                | Freeze
                | Stalagmite
                | OutsideBorder
                | Kill
                | Campfire
                | Spear
        )
    }
    pub fn no_impact(self) -> bool {
        self == DamageKind::Drown
    }
    pub fn is_freezing(self) -> bool {
        self == DamageKind::Freeze
    }
    pub fn is_drowning(self) -> bool {
        self == DamageKind::Drown
    }
    /// A holder set of damage types as saved: `#tag`, one id, or a list of ids.
    pub fn holder_set(t: &Tag) -> Vec<String> {
        match t {
            Tag::String(s) => vec![s.clone()],
            Tag::List(_, l) => l.iter().filter_map(|x| if let Tag::String(s) = x { Some(s.clone()) } else { None }).collect(),
            _ => Vec::new(),
        }
    }
    /// Whether it is in a holder set (the damage type tags Flint knows by kind).
    pub fn in_set(self, set: &[String]) -> bool {
        set.iter().any(|e| {
            let e = e.trim_start_matches('#');
            let name = e.strip_prefix("minecraft:").unwrap_or(e);
            match name {
                "bypasses_shield" => self.bypasses_shield(),
                "bypasses_armor" => self.bypasses_armor(),
                "is_projectile" => self.is_projectile(),
                "is_explosion" => self.is_explosion(),
                "is_lightning" => self.is_lightning(),
                "is_fire" => self.is_fire(),
                "is_fall" => self.is_fall(),
                n => n == self.name(),
            }
        })
    }
    pub fn is_lightning(self) -> bool {
        self == DamageKind::LightningBolt
    }
    pub fn damages_helmet(self) -> bool {
        matches!(self, DamageKind::FallingAnvil | DamageKind::FallingBlock | DamageKind::FallingStalactite)
    }
    pub fn witch_resistant(self) -> bool {
        matches!(self, DamageKind::Magic | DamageKind::IndirectMagic | DamageKind::SonicBoom | DamageKind::Thorns)
    }
    pub fn is_player_attack(self) -> bool {
        matches!(self, DamageKind::PlayerAttack | DamageKind::Spear | DamageKind::MaceSmash)
    }
    /// Damage that makes passive mobs panic (`panic_causes`).
    pub fn panic_cause(self) -> bool {
        use DamageKind::*;
        self.panic_environmental()
            || self.is_player_attack()
            || matches!(
                self,
                Arrow
                    | DragonBreath
                    | Explosion
                    | Fireball
                    | Fireworks
                    | IndirectMagic
                    | Magic
                    | MobAttack
                    | MobProjectile
                    | PlayerExplosion
                    | SonicBoom
                    | Sting
                    | Thrown
                    | Trident
                    | UnattributedFireball
                    | WindCharge
                    | Wither
                    | WitherSkull
            )
    }
    pub fn panic_environmental(self) -> bool {
        use DamageKind::*;
        matches!(self, Cactus | Freeze | HotFloor | SulfurCubeHot | InFire | Lava | LightningBolt | OnFire)
    }
    /// `no_wolf_retaliation`.
    pub fn no_wolf_retaliation(self) -> bool {
        self == DamageKind::SulfurCubeHot
    }
    /// `bypasses_wolf_armor`.
    pub fn bypasses_wolf_armor(self) -> bool {
        use DamageKind::*;
        self.bypasses_invulnerability()
            || matches!(self, Cramming | Drown | DryOut | Freeze | InWall | IndirectMagic | Magic | OutsideBorder | Starve | Thorns | Wither)
    }
    pub fn no_anger(self) -> bool {
        self == DamageKind::MobAttackNoAggro
    }
    /// Hunger the victim gets (`exhaustion`).
    pub fn exhaustion(self) -> f32 {
        use DamageKind::*;
        match self {
            Cramming | DragonBreath | Drown | EnderPearl | Fall | FlyIntoWall | Freeze | Generic | Kill | InWall | IndirectMagic | Magic | OnFire | Void
            | OutsideBorder | SonicBoom | Stalagmite | Starve | Wither => 0.0,
            _ => 0.1,
        }
    }
    /// Whether difficulty scales this damage to players only when a mob causes it
    /// (`when_caused_by_living_non_player`); the rest always scale.
    pub fn scales_always(self) -> bool {
        matches!(self, DamageKind::Explosion | DamageKind::PlayerExplosion | DamageKind::SonicBoom | DamageKind::BadRespawnPoint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_listed_once() {
        for (i, k) in DamageKind::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i, "{k:?}");
        }
        let names: std::collections::HashSet<_> = DamageKind::ALL.iter().map(|k| k.name()).collect();
        assert_eq!(names.len(), DamageKind::ALL.len());
    }
}
