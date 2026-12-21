//! What a player's death message is made from (vanilla `CombatTracker`): the damage taken
//! in the current fight, where each fall started and who was behind each hit. The Sim
//! records the entries (sim/commands/deaths.rs); this file turns them into the message.

use super::damage::DamageKind;
use crate::text::Text;

/// Damage is forgotten this many ticks after the last hit, or `COMBAT_RESET` ticks while
/// fighting something living (`RESET_DAMAGE_STATUS_TIME`, `RESET_COMBAT_STATUS_TIME`).
pub const DAMAGE_RESET: u32 = 100;
pub const COMBAT_RESET: u32 = 300;

/// The page the bad respawn point message links to (`CommonLinks.INTENTIONAL_GAME_DESIGN_BUG`).
const INTENTIONAL_GAME_DESIGN_BUG: &str = "https://bugs.mojang.com/browse/MCPE-28723";

/// An entity behind some damage, as the message names it.
#[derive(Clone, Debug)]
pub struct Who {
    pub id: i32,
    /// Its display name (team colours, hover).
    pub name: Text,
    /// The custom-named item in its main hand, as `ItemStack.getDisplayName` shows it.
    pub item: Option<Text>,
}

/// One hit (`CombatEntry`).
#[derive(Clone, Debug)]
pub struct Entry {
    pub kind: DamageKind,
    pub damage: f32,
    /// `FellFromLocation`: what the player was climbing, or water.
    pub fell_from: Option<&'static str>,
    pub fall_distance: f32,
    /// The entity behind the damage (`DamageSource.getEntity`).
    pub causing: Option<Who>,
    /// The entity that dealt it when nothing is behind it (an arrow from a dispenser, TNT
    /// nobody lit): only its name counts.
    pub direct: Option<Text>,
}

/// A player's combat tracker. Times are the player's ticks (`tickCount`).
#[derive(Clone, Debug, Default)]
pub struct CombatLog {
    pub entries: Vec<Entry>,
    pub last_damage: u32,
    pub combat_start: u32,
    pub combat_end: u32,
    pub in_combat: bool,
    pub taking_damage: bool,
    /// `lastClimbablePos`: set while in a climbable block, cleared on the ground.
    pub last_climbable: Option<[i32; 3]>,
}

impl CombatLog {
    /// `recheckStatus`: forget the fight once it is over. Returns the fight's length when
    /// the player leaves combat (`onLeaveCombat`).
    pub fn recheck(&mut self, now: u32, alive: bool) -> Option<u32> {
        let reset = if self.in_combat { COMBAT_RESET } else { DAMAGE_RESET };
        if !self.taking_damage || (alive && now.wrapping_sub(self.last_damage) <= reset) {
            return None;
        }
        let was = self.in_combat;
        self.taking_damage = false;
        self.in_combat = false;
        self.combat_end = now;
        self.entries.clear();
        was.then(|| self.duration(now))
    }

    /// `recordDamage`, after `recheck`. Returns true when the player enters combat (hurt by
    /// something living).
    pub fn record(&mut self, entry: Entry, now: u32, living_cause: bool) -> bool {
        self.entries.push(entry);
        self.last_damage = now;
        self.taking_damage = true;
        if !self.in_combat && living_cause {
            self.in_combat = true;
            self.combat_start = now;
            self.combat_end = now;
            return true;
        }
        false
    }

    /// `getCombatDuration`.
    pub fn duration(&self, now: u32) -> u32 {
        if self.in_combat { now.wrapping_sub(self.combat_start) } else { self.combat_end.wrapping_sub(self.combat_start) }
    }

    /// `getMostSignificantFall`: the hit that made the player fall (the one before the
    /// longest fall over 5 blocks), else the hardest hit taken while climbing or swimming
    /// (over 5 damage).
    fn most_significant_fall(&self) -> Option<&Entry> {
        let mut result = None;
        let mut alternative: Option<&Entry> = None;
        let mut alt_damage = 0.0f32;
        let mut best_fall = 0.0f32;
        for (i, e) in self.entries.iter().enumerate() {
            let fake = always_most_significant_fall(e.kind);
            let fall = if fake { f32::MAX } else { e.fall_distance };
            if (e.kind.is_fall() || fake) && fall > 0.0 && (result.is_none() || fall > best_fall) {
                result = Some(if i > 0 { &self.entries[i - 1] } else { e });
                best_fall = fall;
            }
            if e.fell_from.is_some() && (alternative.is_none() || e.damage > alt_damage) {
                alternative = Some(e);
                alt_damage = e.damage;
            }
        }
        if best_fall > 5.0 && result.is_some() {
            return result;
        }
        if alt_damage > 5.0 { alternative } else { None }
    }

    /// `getDeathMessage`. `victim` is the player's display name, `credit` whoever gets the
    /// kill (`getKillCredit`).
    pub fn death_message(&self, victim: Text, credit: Option<Text>) -> Text {
        let Some(last) = self.entries.last() else {
            return Text::tr("death.attack.generic", vec![victim]);
        };
        let knock = self.most_significant_fall();
        match (death_type(last.kind), knock) {
            (DeathType::FallVariants, Some(k)) => fall_message(k, last.causing.as_ref(), victim),
            (DeathType::Intentional, _) => {
                let key = format!("death.attack.{}", msg_id(last.kind));
                let link = Text::tr("chat.square_brackets", vec![Text::key(&format!("{key}.link"))]).open_url(INTENTIONAL_GAME_DESIGN_BUG).hover(Text::plain("MCPE-28723"));
                Text::tr(&format!("{key}.message"), vec![victim, link])
            }
            _ => localized(last, victim, credit),
        }
    }
}

/// `getFallMessage`.
fn fall_message(knock: &Entry, killer: Option<&Who>, victim: Text) -> Text {
    if knock.kind.is_fall() || always_most_significant_fall(knock.kind) {
        let from = knock.fell_from.unwrap_or("generic");
        return Text::tr(&format!("death.fell.accident.{from}"), vec![victim]);
    }
    let assisted = |who: &Who, with_item: &str, without: &str, victim: Text| match &who.item {
        Some(item) => Text::tr(with_item, vec![victim, who.name.clone(), item.clone()]),
        None => Text::tr(without, vec![victim, who.name.clone()]),
    };
    match (&knock.causing, killer) {
        // Comparing display names compares the entities (the hover holds the UUID).
        (Some(a), k) if k.is_none_or(|k| k.id != a.id) => assisted(a, "death.fell.assist.item", "death.fell.assist", victim),
        (_, Some(k)) => assisted(k, "death.fell.finish.item", "death.fell.finish", victim),
        _ => Text::tr("death.fell.killer", vec![victim]),
    }
}

/// `DamageSource.getLocalizedDeathMessage`.
fn localized(e: &Entry, victim: Text, credit: Option<Text>) -> Text {
    let key = format!("death.attack.{}", msg_id(e.kind));
    if let Some(who) = &e.causing {
        return match &who.item {
            Some(item) => Text::tr(&format!("{key}.item"), vec![victim, who.name.clone(), item.clone()]),
            None => Text::tr(&key, vec![victim, who.name.clone()]),
        };
    }
    if let Some(direct) = &e.direct {
        return Text::tr(&key, vec![victim, direct.clone()]);
    }
    match credit {
        Some(c) => Text::tr(&format!("{key}.player"), vec![victim, c]),
        None => Text::tr(&key, vec![victim]),
    }
}

/// `DeathMessageType`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeathType {
    Default,
    FallVariants,
    Intentional,
}

pub fn death_type(k: DamageKind) -> DeathType {
    match k {
        DamageKind::Fall | DamageKind::EnderPearl => DeathType::FallVariants,
        DamageKind::BadRespawnPoint => DeathType::Intentional,
        _ => DeathType::Default,
    }
}

/// The `always_most_significant_fall` damage type tag.
pub fn always_most_significant_fall(k: DamageKind) -> bool {
    k == DamageKind::Void
}

/// The damage type's `message_id`.
pub fn msg_id(k: DamageKind) -> &'static str {
    use DamageKind::*;
    match k {
        Generic => "generic",
        Fall | EnderPearl => "fall",
        Void => "outOfWorld",
        Starve => "starve",
        PlayerAttack => "player",
        Kill => "genericKill",
        Campfire | InFire => "inFire",
        Magic => "magic",
        Wither => "wither",
        Arrow => "arrow",
        BadRespawnPoint => "badRespawnPoint",
        Cactus => "cactus",
        Cramming => "cramming",
        DragonBreath => "dragonBreath",
        Drown => "drown",
        DryOut => "dryout",
        Explosion => "explosion",
        FallingAnvil => "anvil",
        FallingBlock => "fallingBlock",
        FallingStalactite => "fallingStalactite",
        Fireball => "fireball",
        Fireworks => "fireworks",
        FlyIntoWall => "flyIntoWall",
        Freeze => "freeze",
        HotFloor => "hotFloor",
        InWall => "inWall",
        IndirectMagic => "indirectMagic",
        Lava => "lava",
        LightningBolt => "lightningBolt",
        MaceSmash => "mace_smash",
        MobAttack | MobAttackNoAggro | MobProjectile | Spit | WindCharge => "mob",
        OnFire | UnattributedFireball => "onFire",
        OutsideBorder => "outsideBorder",
        PlayerExplosion => "explosion.player",
        SonicBoom => "sonic_boom",
        Spear => "spear",
        Stalagmite => "stalagmite",
        Sting => "sting",
        SulfurCubeHot => "sulfurCubeHot",
        SweetBerryBush => "sweetBerryBush",
        Thorns => "thorns",
        Thrown => "thrown",
        Trident => "trident",
        WitherSkull => "witherSkull",
    }
}

/// The entity type that deals a kind of damage directly, for when the Sim doesn't say
/// which one did (it had already left: TNT, a flying projectile).
pub fn usual_direct(k: DamageKind) -> Option<&'static str> {
    use DamageKind::*;
    Some(match k {
        Arrow => "arrow",
        Trident => "trident",
        Thrown => "snowball",
        Fireworks => "firework_rocket",
        Fireball => "fireball",
        UnattributedFireball => "small_fireball",
        WitherSkull => "wither_skull",
        WindCharge => "wind_charge",
        MobProjectile => "shulker_bullet",
        Spit => "llama_spit",
        Explosion => "tnt",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: DamageKind, damage: f32, fall: f32, causing: Option<Who>) -> Entry {
        Entry { kind, damage, fell_from: None, fall_distance: fall, causing, direct: None }
    }

    fn who(id: i32, name: &str) -> Who {
        Who { id, name: Text::plain(name), item: None }
    }

    fn says(log: &CombatLog, credit: Option<&str>) -> String {
        log.death_message(Text::plain("Alex"), credit.map(Text::plain)).to_plain()
    }

    #[test]
    fn falls_name_what_started_them() {
        let mut log = CombatLog::default();
        assert_eq!(says(&log, None), "Alex died");
        log.record(hit(DamageKind::Fall, 3.0, 4.0, None), 1, false);
        assert_eq!(says(&log, None), "Alex hit the ground too hard");
        assert_eq!(says(&log, Some("Zombie")), "Alex hit the ground too hard while trying to escape Zombie");
        // A fall over 5 blocks with nothing before it: "fell from a high place".
        let mut log = CombatLog::default();
        log.record(hit(DamageKind::Fall, 9.0, 12.0, None), 1, false);
        assert_eq!(says(&log, None), "Alex fell from a high place");
        // Off a ladder.
        let mut log = CombatLog::default();
        log.record(Entry { fell_from: Some("ladder"), ..hit(DamageKind::Fall, 9.0, 12.0, None) }, 1, false);
        assert_eq!(says(&log, None), "Alex fell off a ladder");
        // Knocked off by a zombie, then the fall.
        let mut log = CombatLog::default();
        assert!(log.record(hit(DamageKind::MobAttack, 2.0, 0.0, Some(who(7, "Zombie"))), 1, true));
        log.record(hit(DamageKind::Fall, 9.0, 12.0, None), 30, false);
        assert_eq!(says(&log, None), "Alex was doomed to fall by Zombie");
        // A named sword.
        let mut log = CombatLog::default();
        log.record(hit(DamageKind::PlayerAttack, 2.0, 0.0, Some(Who { item: Some(Text::plain("[Edge]")), ..who(8, "Steve") })), 1, true);
        log.record(hit(DamageKind::Fall, 9.0, 12.0, None), 30, false);
        assert_eq!(says(&log, None), "Alex was doomed to fall by Steve using [Edge]");
        // The void always counts as the biggest fall.
        let mut log = CombatLog::default();
        log.record(hit(DamageKind::Void, 4.0, 0.0, None), 1, false);
        log.record(hit(DamageKind::Fall, 4.0, 0.0, None), 2, false);
        assert_eq!(says(&log, None), "Alex fell from a high place");
    }

    #[test]
    fn hits_name_the_attacker_or_the_projectile() {
        let mut log = CombatLog::default();
        log.record(hit(DamageKind::MobAttack, 20.0, 0.0, Some(who(7, "Zombie"))), 1, true);
        assert_eq!(says(&log, None), "Alex was slain by Zombie");
        let mut log = CombatLog::default();
        log.record(Entry { direct: Some(Text::key("entity.minecraft.arrow")), ..hit(DamageKind::Arrow, 20.0, 0.0, None) }, 1, false);
        assert_eq!(says(&log, Some("Zombie")), "Alex was shot by Arrow");
        let mut log = CombatLog::default();
        log.record(hit(DamageKind::Lava, 4.0, 0.0, None), 1, false);
        assert_eq!(says(&log, Some("Steve")), "Alex tried to swim in lava to escape Steve");
        let mut log = CombatLog::default();
        log.record(hit(DamageKind::BadRespawnPoint, 40.0, 0.0, None), 1, false);
        assert_eq!(says(&log, None), "Alex was killed by [Intentional Game Design]");
    }

    #[test]
    fn fights_end_after_quiet_ticks() {
        let mut log = CombatLog::default();
        log.record(hit(DamageKind::Lava, 4.0, 0.0, None), 10, false);
        assert_eq!(log.recheck(110, true), None);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.recheck(111, true), None);
        assert!(log.entries.is_empty());
        // Fighting something living keeps the fight for 300 ticks and reports its length.
        assert!(log.record(hit(DamageKind::MobAttack, 1.0, 0.0, Some(who(7, "Zombie"))), 200, true));
        assert_eq!(log.recheck(500, true), None);
        assert_eq!(log.recheck(501, true), Some(301));
        // Death ends it at once.
        log.record(hit(DamageKind::MobAttack, 1.0, 0.0, Some(who(7, "Zombie"))), 600, true);
        assert_eq!(log.recheck(600, false), Some(0));
    }
}
