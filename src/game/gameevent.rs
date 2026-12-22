//! Vanilla 26.4.1 game events (`GameEvent`): what sculk sensors, shriekers, catalysts,
//! wardens and allays hear. The simulation posts them with `Sim::game_event` (see
//! `sim/gameevent.rs`); this file is the registry: names, notification radii, vibration
//! frequencies and the game event tags.

use crate::data::reloaded::Reloaded;

macro_rules! events {
    ($($v:ident = $name:literal),* $(,)?) => {
        /// A game event, in vanilla registry order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum GameEvent { $($v),* }

        /// Every game event, in registry order.
        pub const ALL: &[GameEvent] = &[$(GameEvent::$v),*];
        const NAMES: &[&str] = &[$($name),*];
    };
}

events! {
    BlockActivate = "block_activate",
    BlockAttach = "block_attach",
    BlockChange = "block_change",
    BlockClose = "block_close",
    BlockDeactivate = "block_deactivate",
    BlockDestroy = "block_destroy",
    BlockDetach = "block_detach",
    BlockOpen = "block_open",
    BlockPlace = "block_place",
    Bounce = "bounce",
    ContainerClose = "container_close",
    ContainerOpen = "container_open",
    Drink = "drink",
    Eat = "eat",
    ElytraGlide = "elytra_glide",
    EntityDamage = "entity_damage",
    EntityDie = "entity_die",
    EntityDismount = "entity_dismount",
    EntityInteract = "entity_interact",
    EntityMount = "entity_mount",
    EntityPlace = "entity_place",
    EntityAction = "entity_action",
    Equip = "equip",
    Explode = "explode",
    Flap = "flap",
    FluidPickup = "fluid_pickup",
    FluidPlace = "fluid_place",
    HitGround = "hit_ground",
    InstrumentPlay = "instrument_play",
    ItemInteractFinish = "item_interact_finish",
    ItemInteractStart = "item_interact_start",
    JukeboxPlay = "jukebox_play",
    JukeboxStopPlay = "jukebox_stop_play",
    LightningStrike = "lightning_strike",
    NoteBlockPlay = "note_block_play",
    PrimeFuse = "prime_fuse",
    ProjectileLand = "projectile_land",
    ProjectileShoot = "projectile_shoot",
    SculkSensorTendrilsClicking = "sculk_sensor_tendrils_clicking",
    Shear = "shear",
    Shriek = "shriek",
    Splash = "splash",
    Step = "step",
    Swim = "swim",
    Teleport = "teleport",
    Unequip = "unequip",
    Resonate1 = "resonate_1",
    Resonate2 = "resonate_2",
    Resonate3 = "resonate_3",
    Resonate4 = "resonate_4",
    Resonate5 = "resonate_5",
    Resonate6 = "resonate_6",
    Resonate7 = "resonate_7",
    Resonate8 = "resonate_8",
    Resonate9 = "resonate_9",
    Resonate10 = "resonate_10",
    Resonate11 = "resonate_11",
    Resonate12 = "resonate_12",
    Resonate13 = "resonate_13",
    Resonate14 = "resonate_14",
    Resonate15 = "resonate_15",
}

/// The game event tags vanilla's listeners use (`GameEventTags`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Vibrations,
    WardenCanListen,
    ShriekerCanListen,
    IgnoreVibrationsSneaking,
    AllayCanListen,
}

impl Tag {
    fn file(self) -> &'static str {
        match self {
            Tag::Vibrations => "vibrations",
            Tag::WardenCanListen => "warden_can_listen",
            Tag::ShriekerCanListen => "shrieker_can_listen",
            Tag::IgnoreVibrationsSneaking => "ignore_vibrations_sneaking",
            Tag::AllayCanListen => "allay_can_listen",
        }
    }
}

impl GameEvent {
    /// The registry name without its namespace ("step").
    #[inline]
    pub fn name(self) -> &'static str {
        NAMES[self as usize]
    }

    /// By name, with or without the `minecraft:` namespace.
    pub fn by_name(name: &str) -> Option<GameEvent> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        NAMES.iter().position(|n| *n == name).map(|i| ALL[i])
    }

    /// `notificationRadius`: how far listeners are looked for, in blocks.
    #[inline]
    pub fn radius(self) -> i32 {
        match self {
            GameEvent::JukeboxPlay | GameEvent::JukeboxStopPlay => 10,
            GameEvent::Shriek => 32,
            _ => 16,
        }
    }

    /// `VibrationSystem.getGameEventFrequency`: the comparator signal a sculk sensor gives
    /// for the event (0: not a vibration sensors take).
    pub fn frequency(self) -> u8 {
        use GameEvent::*;
        match self {
            Step | Swim | Flap => 1,
            ProjectileLand | HitGround | Splash | Bounce => 2,
            ItemInteractFinish | ProjectileShoot | InstrumentPlay => 3,
            EntityAction | ElytraGlide | Unequip => 4,
            EntityDismount | Equip => 5,
            EntityInteract | Shear | EntityMount => 6,
            EntityDamage => 7,
            Drink | Eat => 8,
            ContainerClose | BlockClose | BlockDeactivate | BlockDetach => 9,
            ContainerOpen | BlockOpen | BlockActivate | BlockAttach | PrimeFuse | NoteBlockPlay => 10,
            BlockChange => 11,
            BlockDestroy | FluidPickup => 12,
            BlockPlace | FluidPlace => 13,
            EntityPlace | LightningStrike | Teleport => 14,
            EntityDie | Explode => 15,
            e if e as u8 >= Resonate1 as u8 => e as u8 - Resonate1 as u8 + 1,
            _ => 0,
        }
    }

    /// `VibrationSystem.getResonanceEventByFrequency` (1..=15).
    pub fn resonate(frequency: u8) -> GameEvent {
        ALL[GameEvent::Resonate1 as usize + (frequency.clamp(1, 15) - 1) as usize]
    }

    /// Whether the event is in a game event tag (the vanilla data pack's `tags/game_event`).
    #[inline]
    pub fn is(self, tag: Tag) -> bool {
        tags()[tag as usize] & (1u64 << self as u8) != 0
    }
}

/// One bit set per tag, as the data packs have them now.
fn tags() -> &'static [u64; 5] {
    static T: Reloaded<[u64; 5]> = Reloaded::new();
    T.get_or_init(|| {
        let mut out = [0u64; 5];
        for t in [Tag::Vibrations, Tag::WardenCanListen, Tag::ShriekerCanListen, Tag::IgnoreVibrationsSneaking, Tag::AllayCanListen] {
            out[t as usize] = load_tag(t.file(), 0);
        }
        out
    })
}

fn load_tag(file: &str, depth: u8) -> u64 {
    let mut bits = 0u64;
    let Some(j) = crate::data::items::datapack_json(&format!("tags/game_event/{file}")) else { return bits };
    for v in j.get("values").and_then(|v| v.as_array()).into_iter().flatten() {
        // Entries are names, or {"id": name, "required": bool}.
        let Some(s) = v.as_str().or_else(|| v.get("id").and_then(|i| i.as_str())) else { continue };
        if let Some(inner) = s.strip_prefix('#') {
            if depth < 8 {
                bits |= load_tag(inner.strip_prefix("minecraft:").unwrap_or(inner), depth + 1);
            }
        } else if let Some(e) = GameEvent::by_name(s) {
            bits |= 1u64 << e as u8;
        }
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_matches_vanilla() {
        assert_eq!(ALL.len(), 61);
        assert_eq!(GameEvent::by_name("minecraft:step"), Some(GameEvent::Step));
        assert_eq!(GameEvent::Resonate15.name(), "resonate_15");
        assert_eq!(GameEvent::Shriek.radius(), 32);
        assert_eq!(GameEvent::JukeboxPlay.radius(), 10);
        assert_eq!(GameEvent::Step.radius(), 16);
        for (i, e) in ALL.iter().enumerate() {
            assert_eq!(*e as usize, i);
        }
    }

    #[test]
    fn frequencies() {
        assert_eq!(GameEvent::Step.frequency(), 1);
        assert_eq!(GameEvent::EntityDie.frequency(), 15);
        assert_eq!(GameEvent::BlockPlace.frequency(), 13);
        assert_eq!(GameEvent::Shriek.frequency(), 0);
        assert_eq!(GameEvent::SculkSensorTendrilsClicking.frequency(), 0);
        assert_eq!(GameEvent::JukeboxPlay.frequency(), 0);
        assert_eq!(GameEvent::ItemInteractStart.frequency(), 0);
        for f in 1..=15u8 {
            assert_eq!(GameEvent::resonate(f).frequency(), f);
            assert_eq!(GameEvent::resonate(f).name(), format!("resonate_{f}"));
        }
    }

    #[test]
    fn tags_from_the_data_pack() {
        assert!(GameEvent::Step.is(Tag::Vibrations));
        assert!(GameEvent::Flap.is(Tag::Vibrations));
        assert!(!GameEvent::Shriek.is(Tag::Vibrations));
        assert!(!GameEvent::SculkSensorTendrilsClicking.is(Tag::Vibrations));
        assert!(GameEvent::SculkSensorTendrilsClicking.is(Tag::ShriekerCanListen));
        // warden_can_listen includes #shrieker_can_listen and shriek.
        assert!(GameEvent::Shriek.is(Tag::WardenCanListen));
        assert!(GameEvent::SculkSensorTendrilsClicking.is(Tag::WardenCanListen));
        assert!(GameEvent::Step.is(Tag::IgnoreVibrationsSneaking));
        assert!(!GameEvent::BlockPlace.is(Tag::IgnoreVibrationsSneaking));
        assert!(GameEvent::NoteBlockPlay.is(Tag::AllayCanListen));
        // Every event with a frequency is a vibration, and the other way round.
        for e in ALL {
            assert_eq!(e.frequency() != 0, e.is(Tag::Vibrations), "{}", e.name());
        }
    }
}
