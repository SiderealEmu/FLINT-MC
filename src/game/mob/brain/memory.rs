//! What a brain remembers (vanilla `MemoryModuleType`, `MemorySlot`, `ExpirableValue`,
//! `WalkTarget`, `PositionTracker`).
//!
//! Vanilla memories hold references to entities. Here they hold entity ids, looked up in
//! the tick's scene when they are read: an entity that is gone is simply not found.

use super::Activity;
use crate::game::mob::Cx;
use crate::game::mob::scene::Ent;
use crate::nbt::{Compound, Tag};
use std::sync::Arc;
use uuid::Uuid;

/// The memories brains use (vanilla `MemoryModuleType`); `name` gives the vanilla id of the
/// ones that are saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Mem {
    NearestLivingEntities,
    NearestVisibleLivingEntities,
    NearestPlayers,
    NearestVisiblePlayer,
    NearestVisibleAttackablePlayer,
    NearestVisibleAttackablePlayers,
    WalkTarget,
    LookTarget,
    AttackTarget,
    AttackCoolingDown,
    InteractionTarget,
    BreedTarget,
    RideTarget,
    Path,
    DoorsToClose,
    HurtBy,
    HurtByEntity,
    AvoidTarget,
    CantReachWalkTargetSince,
    NearestVisibleAdult,
    NearestVisibleWantedItem,
    NearestVisibleNemesis,
    TemptingPlayer,
    TemptationCooldownTicks,
    GazeCooldownTicks,
    ChargeCooldownTicks,
    AttackTargetCooldown,
    IsPanicking,
    ItemPickupCooldownTicks,
    AngryAt,
    UniversalAnger,
    AdmiringItem,
    TimeTryingToReachAdmireItem,
    DisableWalkToAdmireItem,
    AdmiringDisabled,
    HuntedRecently,
    CelebrateLocation,
    Dancing,
    NearestVisibleHuntableHoglin,
    NearestVisibleBabyHoglin,
    NearestTargetablePlayerNotWearingGold,
    NearbyAdultPiglins,
    NearestVisibleAdultPiglins,
    NearestVisibleAdultHoglins,
    NearestVisibleAdultPiglin,
    NearestVisibleZombified,
    VisibleAdultPiglinCount,
    VisibleAdultHoglinCount,
    NearestPlayerHoldingWantedItem,
    AteRecently,
    NearestRepellent,
    Pacified,
    Home,
    SpearFleeingTime,
    SpearFleeingPosition,
    SpearChargePosition,
    SpearEngageTime,
    SpearStatus,
    // Villagers.
    JobSite,
    PotentialJobSite,
    MeetingPoint,
    SecondaryJobSite,
    NearestBed,
    NearestHostile,
    VisibleVillagerBabies,
    LastSlept,
    LastWoken,
    LastWorkedAtPoi,
    GolemDetectedRecently,
    HeardBellTime,
    HidingPlace,
    // Axolotls, frogs and tadpoles.
    NearestAttackable,
    HasHuntingCooldown,
    PlayDeadTicks,
    LongJumpCooldownTicks,
    LongJumpMidJump,
    IsInWater,
    IsPregnant,
    UnreachableTongueTargets,
    // Breezes.
    BreezeJumpCooldown,
    BreezeShoot,
    BreezeShootCharging,
    BreezeShootRecovering,
    BreezeShootCooldown,
    BreezeJumpInhaling,
    BreezeJumpTarget,
    BreezeLeavingWater,
    // Wardens (and sniffers: SniffCooldown).
    RoarTarget,
    DisturbanceLocation,
    RecentProjectile,
    IsSniffing,
    IsEmerging,
    RoarSoundDelay,
    DigCooldown,
    RoarSoundCooldown,
    SniffCooldown,
    TouchCooldown,
    VibrationCooldown,
    SonicBoomCooldown,
    SonicBoomSoundCooldown,
    SonicBoomSoundDelay,
    // Allays.
    LikedPlayer,
    LikedNoteblock,
    LikedNoteblockCooldownTicks,
    // Sniffers.
    SnifferExploredPositions,
    SnifferSniffingTarget,
    SnifferDigging,
    SnifferHappy,
    // Armadillos.
    DangerDetectedRecently,
    // Goats.
    RamCooldownTicks,
    RamTarget,
    // Copper golems.
    TransportItemsCooldownTicks,
    VisitedBlockPositions,
    UnreachableTransportBlockPositions,
}

/// A Rust name as Minecraft's registries spell theirs.
fn snake(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

impl Mem {
    /// Its registry name without the namespace, saved or not.
    pub fn path(self) -> String {
        match self {
            Mem::NearestLivingEntities => "mobs".to_string(),
            Mem::NearestVisibleLivingEntities => "visible_mobs".to_string(),
            Mem::NearestVisibleAttackablePlayer => "nearest_visible_targetable_player".to_string(),
            Mem::NearestVisibleAttackablePlayers => "nearest_visible_targetable_players".to_string(),
            Mem::LongJumpCooldownTicks => "long_jump_cooling_down".to_string(),
            Mem::BreezeShootRecovering => "breeze_shoot_recover".to_string(),
            _ => snake(&format!("{self:?}")),
        }
    }

    /// The registry name of a memory that has a codec (the ones vanilla saves).
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            Mem::AngryAt => "minecraft:angry_at",
            Mem::UniversalAnger => "minecraft:universal_anger",
            Mem::AdmiringItem => "minecraft:admiring_item",
            Mem::AdmiringDisabled => "minecraft:admiring_disabled",
            Mem::HuntedRecently => "minecraft:hunted_recently",
            Mem::TemptationCooldownTicks => "minecraft:temptation_cooldown_ticks",
            Mem::GazeCooldownTicks => "minecraft:gaze_cooldown_ticks",
            Mem::ChargeCooldownTicks => "minecraft:charge_cooldown_ticks",
            Mem::AttackTargetCooldown => "minecraft:attack_target_cooldown",
            Mem::IsPanicking => "minecraft:is_panicking",
            Mem::ItemPickupCooldownTicks => "minecraft:item_pickup_cooldown_ticks",
            Mem::Home => "minecraft:home",
            Mem::JobSite => "minecraft:job_site",
            Mem::PotentialJobSite => "minecraft:potential_job_site",
            Mem::MeetingPoint => "minecraft:meeting_point",
            Mem::LastSlept => "minecraft:last_slept",
            Mem::LastWoken => "minecraft:last_woken",
            Mem::LastWorkedAtPoi => "minecraft:last_worked_at_poi",
            Mem::GolemDetectedRecently => "minecraft:golem_detected_recently",
            Mem::HasHuntingCooldown => "minecraft:has_hunting_cooldown",
            Mem::PlayDeadTicks => "minecraft:play_dead_ticks",
            Mem::LongJumpCooldownTicks => "minecraft:long_jump_cooling_down",
            Mem::IsInWater => "minecraft:is_in_water",
            Mem::IsPregnant => "minecraft:is_pregnant",
            Mem::BreezeJumpCooldown => "minecraft:breeze_jump_cooldown",
            Mem::BreezeShoot => "minecraft:breeze_shoot",
            Mem::BreezeShootCharging => "minecraft:breeze_shoot_charging",
            Mem::BreezeShootRecovering => "minecraft:breeze_shoot_recover",
            Mem::BreezeShootCooldown => "minecraft:breeze_shoot_cooldown",
            Mem::BreezeJumpInhaling => "minecraft:breeze_jump_inhaling",
            Mem::BreezeJumpTarget => "minecraft:breeze_jump_target",
            Mem::BreezeLeavingWater => "minecraft:breeze_leaving_water",
            Mem::RecentProjectile => "minecraft:recent_projectile",
            Mem::IsSniffing => "minecraft:is_sniffing",
            Mem::IsEmerging => "minecraft:is_emerging",
            Mem::RoarSoundDelay => "minecraft:roar_sound_delay",
            Mem::DigCooldown => "minecraft:dig_cooldown",
            Mem::RoarSoundCooldown => "minecraft:roar_sound_cooldown",
            Mem::SniffCooldown => "minecraft:sniff_cooldown",
            Mem::TouchCooldown => "minecraft:touch_cooldown",
            Mem::VibrationCooldown => "minecraft:vibration_cooldown",
            Mem::SonicBoomCooldown => "minecraft:sonic_boom_cooldown",
            Mem::SonicBoomSoundCooldown => "minecraft:sonic_boom_sound_cooldown",
            Mem::SonicBoomSoundDelay => "minecraft:sonic_boom_sound_delay",
            Mem::LikedPlayer => "minecraft:liked_player",
            Mem::LikedNoteblock => "minecraft:liked_noteblock",
            Mem::LikedNoteblockCooldownTicks => "minecraft:liked_noteblock_cooldown_ticks",
            Mem::SnifferExploredPositions => "minecraft:sniffer_explored_positions",
            Mem::DangerDetectedRecently => "minecraft:danger_detected_recently",
            Mem::RamCooldownTicks => "minecraft:ram_cooldown_ticks",
            Mem::VisitedBlockPositions => "minecraft:visited_block_positions",
            Mem::UnreachableTransportBlockPositions => "minecraft:unreachable_transport_block_positions",
            _ => return None,
        })
    }
}

impl Mem {
    /// A saved value, as the codec of this memory reads it.
    fn read(self, t: &Tag) -> Option<Val> {
        use Mem::*;
        Some(match self {
            UniversalAnger | AdmiringItem | AdmiringDisabled | HuntedRecently | IsPanicking | GolemDetectedRecently | HasHuntingCooldown | DangerDetectedRecently => Val::Bool(t.as_f64()? != 0.0),
            TemptationCooldownTicks | GazeCooldownTicks | ChargeCooldownTicks | AttackTargetCooldown | ItemPickupCooldownTicks | PlayDeadTicks | LongJumpCooldownTicks | LikedNoteblockCooldownTicks
            | RamCooldownTicks => Val::Int(t.cut()?),
            LastSlept | LastWoken | LastWorkedAtPoi => Val::Long(long_of(t)?),
            AngryAt | LikedPlayer => Val::Uuid(crate::game::mob::save::uuid_of(t)?),
            BreezeJumpTarget => Val::Pos(t.ints()?),
            Home | JobSite | PotentialJobSite | MeetingPoint | LikedNoteblock => global_of(t).map(|(d, p)| Val::Global(d, p))?,
            SnifferExploredPositions => Val::Globals(t.as_list()?.iter().filter_map(global_of).collect()),
            // (Sets: each place is in them once.)
            VisitedBlockPositions | UnreachableTransportBlockPositions => {
                let mut places: Vec<GlobalPos> = Vec::new();
                for p in t.as_list()?.iter().filter_map(global_of) {
                    if !places.contains(&p) {
                        places.push(p);
                    }
                }
                Val::Globals(places)
            }
            // (The rest only are there or not.)
            _ => t.as_compound().map(|_| Val::Unit)?,
        })
    }
}

/// Vanilla `MemoryStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Present,
    Absent,
    Registered,
}

/// Something to look at or walk to (vanilla `PositionTracker`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tracker {
    /// `EntityTracker`: `eye` tracks the eyes (`trackEyeHeight`), `target_eye` walks to the
    /// block of the eyes. `at` is where the entity was when the tracker was made, used once
    /// it is gone (vanilla keeps the removed entity's last position).
    Entity { id: i32, eye: bool, target_eye: bool, at: [f64; 3] },
    /// `BlockPosTracker`.
    Block { pos: [i32; 3], center: [f64; 3] },
    /// An `EntityTracker` on a dropped item (`eye`: a little above its middle). `at` is
    /// where it lay when the tracker was made, used once it is gone.
    Item { id: i32, eye: bool, at: [f64; 3] },
}

impl Tracker {
    pub fn entity(e: &Ent, eye: bool) -> Tracker {
        Tracker::Entity { id: e.id, eye, target_eye: false, at: e.pos }
    }
    /// `new BlockPosTracker(BlockPos)`.
    pub fn block(pos: [i32; 3]) -> Tracker {
        Tracker::Block { pos, center: [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5] }
    }
    /// `new BlockPosTracker(Vec3)`.
    pub fn point(p: [f64; 3]) -> Tracker {
        Tracker::Block { pos: block_of(p), center: p }
    }
    /// A tracker on a dropped item.
    pub fn item(it: &crate::game::mob::scene::ItemEnt, eye: bool) -> Tracker {
        Tracker::Item { id: it.id, eye, at: it.pos }
    }
    /// The living entity tracked, if it is one.
    pub fn entity_id(&self) -> Option<i32> {
        match *self {
            Tracker::Entity { id, .. } => Some(id),
            Tracker::Block { .. } | Tracker::Item { .. } => None,
        }
    }
    /// `currentPosition`.
    pub fn pos(&self, cx: &Cx) -> [f64; 3] {
        match *self {
            Tracker::Entity { id, eye, at, .. } => match cx.scene.get(id) {
                Some(e) if eye => [e.pos[0], e.pos[1] + e.eye_height, e.pos[2]],
                Some(e) => e.pos,
                None => at,
            },
            Tracker::Block { center, .. } => center,
            Tracker::Item { id, eye, at } => {
                let p = cx.scene.item(id).map_or(at, |i| i.pos);
                // An item's eyes: 85% up its quarter block.
                if eye { [p[0], p[1] + 0.2125, p[2]] } else { p }
            }
        }
    }
    /// `currentBlockPosition`.
    pub fn block_pos(&self, cx: &Cx) -> [i32; 3] {
        match *self {
            Tracker::Entity { id, target_eye, at, .. } => match cx.scene.get(id) {
                Some(e) if target_eye => block_of(e.eye()),
                Some(e) => block_of(e.pos),
                None => block_of(at),
            },
            Tracker::Block { pos, .. } => pos,
            Tracker::Item { id, at, .. } => block_of(cx.scene.item(id).map_or(at, |i| i.pos)),
        }
    }
}

pub fn block_of(p: [f64; 3]) -> [i32; 3] {
    [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32]
}

/// Vanilla `WalkTarget`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkTarget {
    pub target: Tracker,
    pub speed: f32,
    pub close_enough: i32,
}

impl WalkTarget {
    pub fn new(target: Tracker, speed: f32, close_enough: i32) -> WalkTarget {
        WalkTarget { target, speed, close_enough }
    }
    /// `new WalkTarget(Vec3, speed, closeEnough)`: the block containing the point.
    pub fn point(p: [f64; 3], speed: f32, close_enough: i32) -> WalkTarget {
        WalkTarget { target: Tracker::block(block_of(p)), speed, close_enough }
    }
}

/// `NearestVisibleLivingEntities`: the living entities near the mob, nearest first, and
/// which of them it found it can see (worked out when first asked, then kept until the
/// sensor looks again).
#[derive(Debug, Default, PartialEq)]
pub struct Visible {
    pub nearby: Vec<i32>,
    pub seen: Vec<(i32, bool)>,
}

crate::clone_fields!(Visible {
    nearby, seen,
});

/// `GlobalPos`: a dimension's name and a block.
pub type GlobalPos = (std::sync::Arc<str>, [i32; 3]);

/// A remembered value.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Unit,
    Bool(bool),
    Int(i32),
    Long(i64),
    Uuid(Uuid),
    Entity(i32),
    Entities(Vec<i32>),
    Pos([i32; 3]),
    Vec3([f64; 3]),
    /// `GlobalPos`: a dimension name and a block.
    Global(std::sync::Arc<str>, [i32; 3]),
    /// `List<GlobalPos>`.
    Globals(Vec<GlobalPos>),
    /// Blocks in the mob's own dimension (DOORS_TO_CLOSE), in the order they were added.
    Blocks(Vec<[i32; 3]>),
    Walk(WalkTarget),
    Look(Tracker),
    Visible(Visible),
}

impl Val {
    fn empty_collection(&self) -> bool {
        matches!(self, Val::Entities(v) if v.is_empty()) || matches!(self, Val::Globals(v) if v.is_empty())
    }
}

/// `MemorySlot`: a value and the ticks it has left (`NEVER`: for good).
#[derive(Clone, Debug)]
struct Slot {
    mem: Mem,
    val: Option<Val>,
    ttl: i64,
}

pub const NEVER: i64 = i64::MAX;

/// One activity's rules (vanilla `Brain.activityRequirements`,
/// `activityMemoriesToEraseWhenStopped`).
#[derive(Debug)]
pub(super) struct ActivityRules {
    pub activity: Activity,
    pub requires: Vec<(Mem, Status)>,
    pub erase: Vec<Mem>,
}

crate::clone_fields!(ActivityRules {
    activity, requires, erase,
});

fn global_tag(dim: &str, p: [i32; 3]) -> Tag {
    let mut c = Compound::new();
    c.insert("dimension", Tag::String(dim.to_string()));
    c.insert("pos", Tag::IntArray(p.to_vec()));
    Tag::Compound(c)
}

fn global_of(t: &Tag) -> Option<GlobalPos> {
    let g = t.as_compound()?;
    let dim = crate::command::reader::valid_id(g.str("dimension")?)?;
    Some((dim.into(), g.ints("pos")?))
}

/// `Codec.LONG`: a fraction is cut off.
fn long_of(t: &Tag) -> Option<i64> {
    match *t {
        Tag::Float(v) => Some(v as i64),
        Tag::Double(v) => Some(v as i64),
        _ => t.as_i64(),
    }
}

/// The memories and active activities of a brain (the state half of vanilla `Brain`; the
/// behaviours and sensors are in `super::Brain`).
#[derive(Default)]
pub struct Mind {
    /// Registered memories, sorted by `mem`.
    slots: Vec<Slot>,
    /// The active activities: the core one first, then the one in use.
    active: Vec<Activity>,
    /// (The same for the mob's whole life.)
    pub(super) rules: Arc<[ActivityRules]>,
    /// `defaultActivity`: `Idle` unless a task changed it (villagers in a raid). Not saved;
    /// a new brain starts at `Idle`.
    default: Activity,
}

crate::clone_fields!(Mind {
    slots, active, rules, default,
});

impl Mind {
    fn slot(&self, k: Mem) -> Option<&Slot> {
        self.slots.binary_search_by_key(&k, |s| s.mem).ok().map(|i| &self.slots[i])
    }
    fn slot_mut(&mut self, k: Mem) -> Option<&mut Slot> {
        self.slots.binary_search_by_key(&k, |s| s.mem).ok().map(|i| &mut self.slots[i])
    }

    /// The active activities by name (`DebugBrainDump`).
    pub fn activities(&self) -> Vec<String> {
        self.active.iter().map(|a| snake(&format!("{a:?}"))).collect()
    }

    /// Every registered memory, what is in it and how long it stays, sorted by name
    /// (`DebugBrainDump.getMemoryDescriptions`).
    pub fn describe(&self) -> Vec<String> {
        let mut all: Vec<String> = self
            .slots
            .iter()
            .map(|s| match &s.val {
                None => format!("{}: -", s.mem.path()),
                Some(v) if s.ttl == NEVER => format!("{}: {v:?}", s.mem.path()),
                Some(v) => format!("{}: {v:?} (ttl: {})", s.mem.path(), s.ttl),
            })
            .map(|text| if text.chars().count() > 255 { text.chars().take(252).chain("...".chars()).collect() } else { text })
            .collect();
        all.sort();
        all
    }

    /// Whether the mob has a brain at all.
    pub fn any(&self) -> bool {
        !self.slots.is_empty()
    }

    /// `registerMemory`.
    pub fn register(&mut self, k: Mem) {
        if let Err(i) = self.slots.binary_search_by_key(&k, |s| s.mem) {
            self.slots.insert(i, Slot { mem: k, val: None, ttl: NEVER });
        }
    }
    pub fn registered(&self, k: Mem) -> bool {
        self.slot(k).is_some()
    }

    /// `hasMemoryValue`.
    pub fn has(&self, k: Mem) -> bool {
        self.slot(k).is_some_and(|s| s.val.is_some())
    }

    /// `checkMemory`: false for a memory the brain does not have.
    pub fn check(&self, k: Mem, status: Status) -> bool {
        match self.slot(k) {
            None => false,
            Some(s) => match status {
                Status::Registered => true,
                Status::Present => s.val.is_some(),
                Status::Absent => s.val.is_none(),
            },
        }
    }

    /// `getMemory`.
    pub fn get(&self, k: Mem) -> Option<&Val> {
        self.slot(k).and_then(|s| s.val.as_ref())
    }

    /// `setMemory`: ignored for a memory the brain does not have; an empty list clears it.
    pub fn set(&mut self, k: Mem, v: Val) {
        self.set_for(k, v, NEVER);
    }

    /// `setMemoryWithExpiry`.
    pub fn set_for(&mut self, k: Mem, v: Val, ttl: i64) {
        if let Some(s) = self.slot_mut(k) {
            if v.empty_collection() {
                s.val = None;
                s.ttl = NEVER;
            } else {
                s.val = Some(v);
                s.ttl = ttl;
            }
        }
    }

    /// `setMemory(type, Optional)`.
    pub fn set_opt(&mut self, k: Mem, v: Option<Val>) {
        match v {
            Some(v) => self.set(k, v),
            None => self.erase(k),
        }
    }

    /// `eraseMemory`.
    pub fn erase(&mut self, k: Mem) {
        if let Some(s) = self.slot_mut(k) {
            s.val = None;
            s.ttl = NEVER;
        }
    }

    /// Take a value out to work with it and the mob at once; put it back with `put`.
    pub fn take(&mut self, k: Mem) -> Option<(Val, i64)> {
        let s = self.slot_mut(k)?;
        let v = s.val.take()?;
        Some((v, s.ttl))
    }
    pub fn put(&mut self, k: Mem, v: (Val, i64)) {
        if let Some(s) = self.slot_mut(k) {
            s.val = Some(v.0);
            s.ttl = v.1;
        }
    }

    /// `getTimeUntilExpiry`.
    pub fn ttl(&self, k: Mem) -> i64 {
        self.slot(k).map_or(NEVER, |s| s.ttl)
    }

    /// `isMemoryValue`.
    pub fn is(&self, k: Mem, v: &Val) -> bool {
        self.get(k) == Some(v)
    }

    pub fn entity(&self, k: Mem) -> Option<i32> {
        match self.get(k) {
            Some(Val::Entity(id)) => Some(*id),
            _ => None,
        }
    }
    pub fn entities(&self, k: Mem) -> &[i32] {
        match self.get(k) {
            Some(Val::Entities(v)) => v,
            _ => &[],
        }
    }
    pub fn bool(&self, k: Mem) -> Option<bool> {
        match self.get(k) {
            Some(Val::Bool(b)) => Some(*b),
            _ => None,
        }
    }
    pub fn int(&self, k: Mem) -> Option<i32> {
        match self.get(k) {
            Some(Val::Int(n)) => Some(*n),
            _ => None,
        }
    }
    pub fn long(&self, k: Mem) -> Option<i64> {
        match self.get(k) {
            Some(Val::Long(n)) => Some(*n),
            _ => None,
        }
    }
    pub fn uuid(&self, k: Mem) -> Option<Uuid> {
        match self.get(k) {
            Some(Val::Uuid(u)) => Some(*u),
            _ => None,
        }
    }
    pub fn pos(&self, k: Mem) -> Option<[i32; 3]> {
        match self.get(k) {
            Some(Val::Pos(p)) => Some(*p),
            _ => None,
        }
    }
    /// A `GlobalPos` memory: the dimension's name and the block.
    pub fn vec3(&self, k: Mem) -> Option<[f64; 3]> {
        match self.get(k) {
            Some(Val::Vec3(p)) => Some(*p),
            _ => None,
        }
    }
    pub fn global(&self, k: Mem) -> Option<(&str, [i32; 3])> {
        match self.get(k) {
            Some(Val::Global(dim, p)) => Some((dim, *p)),
            _ => None,
        }
    }
    pub fn globals(&self, k: Mem) -> &[GlobalPos] {
        match self.get(k) {
            Some(Val::Globals(v)) => v,
            _ => &[],
        }
    }
    pub fn walk_target(&self) -> Option<WalkTarget> {
        match self.get(Mem::WalkTarget) {
            Some(Val::Walk(w)) => Some(*w),
            _ => None,
        }
    }
    pub fn look_target(&self) -> Option<Tracker> {
        match self.get(Mem::LookTarget) {
            Some(Val::Look(t)) => Some(*t),
            _ => None,
        }
    }

    /// `forgetOutdatedMemories` (`MemorySlot.tick`).
    pub fn forget_outdated(&mut self) {
        for s in &mut self.slots {
            if s.val.is_some() && s.ttl != NEVER {
                if s.ttl <= 0 {
                    s.val = None;
                    s.ttl = NEVER;
                } else {
                    s.ttl -= 1;
                }
            }
        }
    }

    // ----- activities -----

    pub fn is_active(&self, a: Activity) -> bool {
        self.active.contains(&a)
    }

    /// `getActiveNonCoreActivity`.
    pub fn activity(&self) -> Option<Activity> {
        self.active.iter().copied().find(|&a| a != Activity::Core)
    }

    /// `setActiveActivity`.
    pub(super) fn set_active(&mut self, a: Activity) {
        if self.is_active(a) {
            return;
        }
        for i in 0..self.active.len() {
            let old = self.active[i];
            if old == a {
                continue;
            }
            let erase: Vec<Mem> = self.rules.iter().find(|r| r.activity == old).map(|r| r.erase.clone()).unwrap_or_default();
            for k in erase {
                self.erase(k);
            }
        }
        self.active.clear();
        self.active.push(Activity::Core);
        self.active.push(a);
    }

    fn requirements_met(&self, a: Activity) -> bool {
        self.rules.iter().find(|r| r.activity == a).is_some_and(|r| r.requires.iter().all(|&(k, s)| self.check(k, s)))
    }

    /// `useDefaultActivity`.
    pub fn use_default_activity(&mut self) {
        self.set_active(self.default);
    }

    /// `setDefaultActivity`.
    pub fn set_default_activity(&mut self, a: Activity) {
        self.default = a;
    }

    /// `setActiveActivityIfPossible`.
    pub fn set_activity_if_possible(&mut self, a: Activity) {
        if self.requirements_met(a) { self.set_active(a) } else { self.use_default_activity() }
    }

    /// `setActiveActivityToFirstValid`.
    pub fn set_activity_to_first_valid(&mut self, list: &[Activity]) {
        for &a in list {
            if self.requirements_met(a) {
                self.set_active(a);
                break;
            }
        }
    }

    // ----- saving -----

    /// `Brain.pack`: the memories vanilla saves, as its `Brain` compound.
    pub fn save(&self) -> Compound {
        let mut memories = Compound::new();
        for s in &self.slots {
            let (Some(name), Some(v)) = (s.mem.name(), &s.val) else { continue };
            let value = match v {
                Val::Unit => Tag::Compound(Compound::new()),
                Val::Bool(b) => Tag::Byte(*b as i8),
                Val::Int(n) => Tag::Int(*n),
                Val::Long(n) => Tag::Long(*n),
                Val::Uuid(u) => crate::game::mob::save::uuid_tag(*u),
                Val::Pos(p) => Tag::IntArray(p.to_vec()),
                Val::Global(dim, p) => global_tag(dim, *p),
                Val::Globals(list) => Tag::List(10, list.iter().map(|(dim, p)| global_tag(dim, *p)).collect()),
                _ => continue,
            };
            let mut c = Compound::new();
            c.insert("value", value);
            if s.ttl != NEVER {
                c.insert("ttl", Tag::Long(s.ttl));
            }
            memories.insert(name, Tag::Compound(c));
        }
        let mut brain = Compound::new();
        brain.insert("memories", Tag::Compound(memories));
        brain
    }

    /// Read saved memories back (only the ones this brain has).
    pub fn load(&mut self, brain: &Compound) {
        let Some(Tag::Compound(memories)) = brain.get("memories") else { return };
        let keys: Vec<Mem> = self.slots.iter().map(|s| s.mem).collect();
        for k in keys {
            let Some(name) = k.name() else { continue };
            // (Typed data may leave the namespace out.)
            let Some(Tag::Compound(c)) = memories.get(name).or_else(|| memories.get(name.strip_prefix("minecraft:")?)) else { continue };
            let Some(v) = c.get("value").and_then(|t| k.read(t)) else { continue };
            self.set_for(k, v, c.get("ttl").and_then(long_of).unwrap_or(NEVER));
        }
    }
}
