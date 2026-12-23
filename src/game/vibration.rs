//! Vanilla 26.4.1's vibration system (`VibrationSystem`, `VibrationSelector`,
//! `VibrationInfo`): the state a sculk sensor, shrieker, warden or allay keeps about the
//! vibration it picked and is waiting for, saved in vanilla's `listener` format.
//!
//! The simulation side (who hears what, the travelling particle, what happens on arrival)
//! is `sim/gameevent.rs`.

use super::gameevent::{GameEvent, Tag as EventTag};
use super::mob::save::{uuid_of, uuid_tag};
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

/// An entity a vibration came from: its id while it is in the world (0 when the vibration
/// was loaded from disk and nobody looked it up yet) and its UUID, which is what is saved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub id: i32,
    pub uuid: Uuid,
}

/// `VibrationInfo`: one vibration on its way to a listener.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub event: GameEvent,
    /// Distance from where it happened to the listener, in blocks.
    pub distance: f32,
    /// Where it happened.
    pub pos: [f64; 3],
    pub source: Option<Source>,
    /// The owner of the projectile that caused it, when a projectile did.
    pub projectile_owner: Option<Source>,
}

impl Info {
    fn save(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("game_event", Tag::String(format!("minecraft:{}", self.event.name())));
        c.insert("distance", Tag::Float(self.distance));
        c.insert("pos", Tag::List(6, self.pos.iter().map(|v| Tag::Double(*v)).collect()));
        if let Some(s) = self.source {
            c.insert("source", uuid_tag(s.uuid));
        }
        if let Some(s) = self.projectile_owner {
            c.insert("projectile_owner", uuid_tag(s.uuid));
        }
        c
    }

    fn load(c: &Compound) -> Option<Info> {
        let event = GameEvent::by_name(c.str("game_event")?)?;
        let distance = c.float("distance")? as f32;
        if !(distance >= 0.0) {
            return None;
        }
        let l = c.list("pos")?;
        if l.len() != 3 {
            return None;
        }
        let pos = [l[0].as_f64()?, l[1].as_f64()?, l[2].as_f64()?];
        let who = |k: &str| c.get(k).and_then(uuid_of).map(|uuid| Source { id: 0, uuid });
        Some(Info { event, distance, pos, source: who("source"), projectile_owner: who("projectile_owner") })
    }
}

/// `VibrationSelector`: the best vibration heard in one tick. A later tick's vibration
/// never replaces it; within the tick the nearer one wins, then the higher frequency.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selector {
    current: Option<(Info, i64)>,
}

impl Selector {
    /// `addCandidate`.
    pub fn add_candidate(&mut self, v: Info, tick: i64) {
        if self.should_replace(&v, tick) {
            self.current = Some((v, tick));
        }
    }

    fn should_replace(&self, new: &Info, tick: i64) -> bool {
        let Some((prev, prev_tick)) = &self.current else { return true };
        if tick != *prev_tick {
            return false;
        }
        if new.distance < prev.distance {
            true
        } else if new.distance > prev.distance {
            false
        } else {
            new.event.frequency() > prev.event.frequency()
        }
    }

    /// `chosenCandidate`: the pick, once the tick it was heard in is over.
    pub fn chosen(&self, time: i64) -> Option<&Info> {
        self.current.as_ref().filter(|(_, t)| *t < time).map(|(v, _)| v)
    }

    /// `startOver`.
    pub fn start_over(&mut self) {
        self.current = None;
    }

    pub fn is_empty(&self) -> bool {
        self.current.is_none()
    }
}

/// `VibrationSystem.Data`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    /// The vibration travelling to the listener.
    pub current: Option<Info>,
    /// Ticks until it arrives.
    pub travel_time: i32,
    pub selector: Selector,
    /// Loaded mid-travel: send the particle again for the rest of the way.
    pub reload_particle: bool,
}

impl Data {
    /// Nothing heard and nothing travelling: the listener has no work this tick.
    #[inline]
    pub fn idle(&self) -> bool {
        self.current.is_none() && self.selector.is_empty()
    }

    /// The `listener` compound.
    pub fn save(&self) -> Compound {
        let mut c = Compound::new();
        if let Some(v) = &self.current {
            c.insert("event", Tag::Compound(v.save()));
        }
        let mut sel = Compound::new();
        match &self.selector.current {
            Some((v, tick)) => {
                sel.insert("event", Tag::Compound(v.save()));
                sel.insert("tick", Tag::Long(*tick));
            }
            None => sel.insert("tick", Tag::Long(-1)),
        }
        c.insert("selector", Tag::Compound(sel));
        c.insert("event_delay", Tag::Int(self.travel_time));
        c
    }

    /// From a `listener` compound (vanilla falls back to fresh data when it does not parse:
    /// the selector is required).
    pub fn load(c: Option<&Tag>) -> Data {
        let Some(Tag::Compound(c)) = c.and_then(|c| super::codec::read(&super::be_data::LISTENER, c).val) else { return Data::default() };
        let Some(sel) = c.compound("selector") else { return Data::default() };
        let Some(tick) = sel.long("tick") else { return Data::default() };
        let picked = sel.compound("event").and_then(Info::load).map(|v| (v, tick));
        let travel_time = c.int("event_delay").unwrap_or(0).max(0) as i32;
        Data { current: c.compound("event").and_then(Info::load), travel_time, selector: Selector { current: picked }, reload_particle: true }
    }
}

/// What kind of listener a `VibrationSystem.User` is; the simulation matches on it for
/// `canReceiveVibration` and `onReceiveVibration`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum User {
    SculkSensor,
    CalibratedSculkSensor,
    SculkShrieker,
    Warden,
    Allay,
}

impl User {
    /// `getListenerRadius`.
    #[inline]
    pub fn radius(self) -> i32 {
        match self {
            User::SculkSensor | User::SculkShrieker => 8,
            User::CalibratedSculkSensor | User::Warden | User::Allay => 16,
        }
    }

    /// `getListenableEvents`.
    #[inline]
    pub fn listens(self) -> EventTag {
        match self {
            User::SculkSensor | User::CalibratedSculkSensor => EventTag::Vibrations,
            User::SculkShrieker => EventTag::ShriekerCanListen,
            User::Warden => EventTag::WardenCanListen,
            User::Allay => EventTag::AllayCanListen,
        }
    }

    /// `canTriggerAvoidVibration`: sneaking past it counts for the Sneak 100 advancement.
    #[inline]
    pub fn triggers_avoid_vibration(self) -> bool {
        matches!(self, User::SculkSensor | User::CalibratedSculkSensor | User::Warden)
    }

    /// `requiresAdjacentChunksToBeTicking`: block listeners wait for their neighbours.
    #[inline]
    pub fn needs_adjacent_chunks(self) -> bool {
        matches!(self, User::SculkSensor | User::CalibratedSculkSensor | User::SculkShrieker)
    }

    /// `calculateTravelTimeInTicks`: a tick per block, for every listener.
    #[inline]
    pub fn travel_time(self, distance: f32) -> i32 {
        distance.floor() as i32
    }
}

/// What a listening mob is asked about an event (`User.canReceiveVibration`).
pub struct Heard<'a> {
    pub event: GameEvent,
    /// The block the event happened in.
    pub pos: [i32; 3],
    /// The entity behind it, when it is a player or a mob (`context.sourceEntity()` as a
    /// `LivingEntity` or another mob-list entity).
    pub source: Option<&'a super::mob::scene::Ent>,
    /// `getWorldBorder().isWithinBounds(pos)`.
    pub in_border: bool,
}

/// `VibrationSystem.getRedstoneStrengthForDistance`.
pub fn redstone_strength(distance: f32, radius: i32) -> i32 {
    let scale = 15.0 / radius as f64;
    (15 - (scale * distance as f64).floor() as i32).max(1)
}

/// An item in use as the game events know it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseSeen {
    /// The inventory slot it is used from.
    pub slot: usize,
    pub item: u16,
    /// The tick the use began.
    pub start: u64,
    /// Whether its use is heard at all (`ItemStack::vibrates`).
    pub loud: bool,
}

/// What a player's game events need remembered between move packets and ticks: vanilla
/// keeps these on the entity (`moveDist`, `nextStep`,
/// the item in use and the armour last seen by `onEquipItem`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emit {
    pub move_dist: f32,
    pub next_step: f32,
    /// How long the player has been walking on amethyst (sim/player_motion.rs).
    pub chime: super::sim::Chime,
    /// The item being used last tick.
    pub using: Option<UseSeen>,
    /// It was moved elsewhere or replaced as a whole, not used up (`Player::put_away`).
    pub put_away: bool,
    /// Armour item ids last tick (feet, legs, chest, head); `None` until first looked at.
    pub armor: Option<[u16; 5]>,
}

impl Default for Emit {
    fn default() -> Emit {
        Emit { move_dist: 0.0, next_step: 1.0, chime: Default::default(), using: None, put_away: false, armor: None }
    }
}

/// `WardenSpawnTracker`: how often shriekers have warned a player. A fourth warning
/// brings a warden; a level is forgiven every ten minutes without one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WardenTracker {
    pub ticks_since_last_warning: i32,
    pub warning_level: i32,
    pub cooldown_ticks: i32,
}

impl WardenTracker {
    pub const MAX_WARNING_LEVEL: i32 = 4;

    /// `tick`.
    #[inline]
    pub fn tick(&mut self) {
        if self.ticks_since_last_warning >= 12000 {
            self.warning_level = (self.warning_level - 1).clamp(0, Self::MAX_WARNING_LEVEL);
            self.ticks_since_last_warning = 0;
        } else {
            self.ticks_since_last_warning += 1;
        }
        if self.cooldown_ticks > 0 {
            self.cooldown_ticks -= 1;
        }
    }

    /// `increaseWarningLevel`: one more warning, and ten seconds before the next counts.
    pub fn increase(&mut self) {
        if self.cooldown_ticks <= 0 {
            self.ticks_since_last_warning = 0;
            self.cooldown_ticks = 200;
            self.warning_level = (self.warning_level + 1).clamp(0, Self::MAX_WARNING_LEVEL);
        }
    }

    /// The player's `warden_spawn_tracker`.
    pub fn load(c: Option<&Compound>) -> WardenTracker {
        let Some(c) = c else { return WardenTracker::default() };
        let int = |k: &str| c.int(k).unwrap_or(0).clamp(0, i32::MAX as i64) as i32;
        WardenTracker { ticks_since_last_warning: int("ticks_since_last_warning"), warning_level: int("warning_level"), cooldown_ticks: int("cooldown_ticks") }
    }

    pub fn save(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("ticks_since_last_warning", Tag::Int(self.ticks_since_last_warning));
        c.insert("warning_level", Tag::Int(self.warning_level));
        c.insert("cooldown_ticks", Tag::Int(self.cooldown_ticks));
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(event: GameEvent, distance: f32) -> Info {
        Info { event, distance, pos: [1.5, 2.0, -3.25], source: None, projectile_owner: None }
    }

    #[test]
    fn selector_prefers_near_then_frequency_within_a_tick() {
        let mut s = Selector::default();
        s.add_candidate(info(GameEvent::Step, 5.0), 10);
        // Farther: no.
        s.add_candidate(info(GameEvent::Explode, 6.0), 10);
        assert_eq!(s.chosen(11).unwrap().event, GameEvent::Step);
        // Same distance, higher frequency: yes.
        s.add_candidate(info(GameEvent::Eat, 5.0), 10);
        assert_eq!(s.chosen(11).unwrap().event, GameEvent::Eat);
        // Same distance, lower frequency: no.
        s.add_candidate(info(GameEvent::Swim, 5.0), 10);
        assert_eq!(s.chosen(11).unwrap().event, GameEvent::Eat);
        // Nearer: yes.
        s.add_candidate(info(GameEvent::Step, 2.0), 10);
        assert_eq!(s.chosen(11).unwrap().event, GameEvent::Step);
        // A later tick never replaces the pick.
        s.add_candidate(info(GameEvent::Explode, 0.5), 11);
        assert_eq!(s.chosen(12).unwrap().distance, 2.0);
        // Not chosen until its tick is over.
        assert!(s.chosen(10).is_none());
        s.start_over();
        assert!(s.chosen(100).is_none());
    }

    #[test]
    fn data_round_trips_in_vanilla_form() {
        let uuid = Uuid::from_u128(0x0123456789abcdef_fedcba9876543210);
        let mut d = Data::default();
        d.current = Some(Info { source: Some(Source { id: 7, uuid }), ..info(GameEvent::BlockPlace, 3.5) });
        d.travel_time = 3;
        d.selector.add_candidate(info(GameEvent::Step, 1.0), 42);
        let c = d.save();
        assert_eq!(c.int("event_delay"), Some(3));
        let ev = c.compound("event").unwrap();
        assert_eq!(ev.str("game_event"), Some("minecraft:block_place"));
        assert_eq!(ev.float("distance"), Some(3.5));
        assert!(matches!(ev.get("source"), Some(Tag::IntArray(a)) if a.len() == 4));
        assert_eq!(c.compound("selector").unwrap().long("tick"), Some(42));
        let back = Data::load(Some(&Tag::Compound(c)));
        assert_eq!(back.travel_time, 3);
        assert!(back.reload_particle);
        let cur = back.current.unwrap();
        assert_eq!(cur.event, GameEvent::BlockPlace);
        assert_eq!(cur.source, Some(Source { id: 0, uuid }));
        assert_eq!(back.selector.chosen(43).unwrap().event, GameEvent::Step);
        // Empty data saves the selector with tick -1, as vanilla does.
        let e = Data::default().save();
        assert_eq!(e.compound("selector").unwrap().long("tick"), Some(-1));
        assert!(e.get("event").is_none());
        assert!(Data::load(Some(&Tag::Compound(e))).idle());
        assert!(Data::load(None).idle());
    }

    #[test]
    fn redstone_strength_matches_vanilla() {
        assert_eq!(redstone_strength(0.0, 8), 15);
        assert_eq!(redstone_strength(1.0, 8), 14);
        assert_eq!(redstone_strength(8.0, 8), 1);
        assert_eq!(redstone_strength(7.9, 8), 1);
        assert_eq!(redstone_strength(4.0, 8), 8);
        assert_eq!(redstone_strength(16.0, 16), 1);
        assert_eq!(redstone_strength(8.0, 16), 8);
    }

    #[test]
    fn warden_tracker_counts_like_vanilla() {
        let mut t = WardenTracker::default();
        t.increase();
        assert_eq!((t.warning_level, t.cooldown_ticks, t.ticks_since_last_warning), (1, 200, 0));
        // On cooldown: no second warning.
        t.increase();
        assert_eq!(t.warning_level, 1);
        for _ in 0..200 {
            t.tick();
        }
        assert_eq!((t.cooldown_ticks, t.ticks_since_last_warning), (0, 200));
        for _ in 0..4 {
            t.cooldown_ticks = 0;
            t.increase();
        }
        assert_eq!(t.warning_level, 4);
        // Ten minutes without a warning forgive one level (the 12001st tick does it).
        t.cooldown_ticks = 0;
        for _ in 0..12000 {
            t.tick();
        }
        assert_eq!(t.warning_level, 4);
        t.tick();
        assert_eq!((t.warning_level, t.ticks_since_last_warning), (3, 0));
        let back = WardenTracker::load(Some(&t.save()));
        assert_eq!(back, t);
        assert_eq!(WardenTracker::load(None), WardenTracker::default());
    }
}
