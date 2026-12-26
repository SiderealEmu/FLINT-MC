//! Villagers (vanilla `Villager`): their `VillagerData` (the biome type, profession and
//! level that pick their looks), their brain (the villager-only behaviours and sensors are
//! in mob/brain/village.rs), what they carry, and the parts of their save nothing reads yet
//! (trades, gossip...) kept as they were loaded, so curing a zombie villager or reloading
//! a world loses nothing. Zombie villagers share the data helpers.

use super::super::brain::{self, Activity, Mem, Val, sense, village};
use super::super::data::Value;
use super::super::poi;
use super::super::scene::VillagerEnt;
use super::super::spawn::{self, Group};
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Damage, Difficulty, Mob, SpawnReason, convert};
use super::animal::ItemTag;
use super::{Behavior, Kind};
use crate::game::envattr::Attr;
use crate::game::item::ItemStack;
use crate::game::trade::{self, Offer};
use crate::nbt::{Compound, Tag};
use std::sync::OnceLock;

/// `VillagerType` registry order (the network ids).
pub const TYPES: [&str; 7] = ["desert", "jungle", "plains", "savanna", "snow", "swamp", "taiga"];
/// `VillagerProfession` registry order (the network ids).
pub const PROFESSIONS: [&str; 15] = [
    "none",
    "armorer",
    "butcher",
    "cartographer",
    "cleric",
    "farmer",
    "fisherman",
    "fletcher",
    "leatherworker",
    "librarian",
    "mason",
    "nitwit",
    "shepherd",
    "toolsmith",
    "weaponsmith",
];
pub const PLAINS: i32 = 2;
pub const NONE: i32 = 0;
pub const FARMER: i32 = 5;
pub const NITWIT: i32 = 11;

/// Vanilla `VillagerData`: type and profession as registry ids, level 1 to 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Data {
    pub ty: i32,
    pub profession: i32,
    pub level: i32,
}

impl Data {
    /// `Villager.createDefaultVillagerData`: plains, no profession, level 1.
    pub const DEFAULT: Data = Data { ty: PLAINS, profession: 0, level: 1 };
}

/// The data ids of the villager data and its "finalized" flag for this type.
fn keys(t: u16) -> (u8, u8) {
    if t == ty::ZOMBIE_VILLAGER {
        (meta::ZOMBIE_VILLAGER_VILLAGER_DATA, meta::ZOMBIE_VILLAGER_VILLAGER_DATA_FINALIZED)
    } else {
        (meta::VILLAGER_VILLAGER_DATA, meta::VILLAGER_VILLAGER_DATA_FINALIZED)
    }
}

/// Whether the type has villager data (villagers and zombie villagers; a wandering trader
/// trades like a villager but has none).
fn has_data(t: u16) -> bool {
    t == ty::VILLAGER || t == ty::ZOMBIE_VILLAGER
}

pub fn get(m: &Mob) -> Data {
    if !has_data(m.ty) {
        return Data::DEFAULT;
    }
    match m.data.get(keys(m.ty).0) {
        Value::Villager { ty, profession, level } => Data { ty: *ty, profession: *profession, level: *level },
        _ => Data::DEFAULT,
    }
}

pub fn set(m: &mut Mob, d: Data) {
    m.data.set(keys(m.ty).0, Value::Villager { ty: d.ty, profession: d.profession, level: d.level.max(1) });
}

pub fn finalized(m: &Mob) -> bool {
    has_data(m.ty) && m.data.bool(keys(m.ty).1)
}

pub fn set_finalized(m: &mut Mob, on: bool) {
    m.data.set_bool(keys(m.ty).1, on);
}

/// `VillagerType.byBiome`: desert, jungle, savanna, snow, swamp or taiga biomes, else plains.
pub fn type_by_biome(biome: &str) -> i32 {
    let t = match biome {
        "badlands" | "desert" | "eroded_badlands" | "wooded_badlands" => "desert",
        "bamboo_jungle" | "jungle" | "sparse_jungle" => "jungle",
        "savanna_plateau" | "savanna" | "windswept_savanna" => "savanna",
        "deep_frozen_ocean" | "frozen_ocean" | "frozen_river" | "ice_spikes" | "snowy_beach" | "snowy_taiga" | "snowy_plains" | "grove" | "snowy_slopes"
        | "frozen_peaks" | "jagged_peaks" | "ice_caves" => "snow",
        "swamp" | "mangrove_swamp" => "swamp",
        "old_growth_spruce_taiga" | "old_growth_pine_taiga" | "windswept_gravelly_hills" | "windswept_hills" | "taiga" | "windswept_forest" => "taiga",
        _ => "plains",
    };
    TYPES.iter().position(|&n| n == t).unwrap_or(PLAINS as usize) as i32
}

/// `VillagerDataHolder.finalizeVillagerType`: the first time, take the type of the biome here.
pub fn finalize_type(m: &mut Mob, cx: &Cx) {
    if finalized(m) {
        return;
    }
    let p = m.block_pos();
    let biome = cx.view.biome(p[0], p[1], p[2]);
    let name = crate::data::blocks::registry().biomes.get(biome as usize).map_or("plains", |b| b.0);
    let d = Data { ty: type_by_biome(name), ..get(m) };
    set(m, d);
    set_finalized(m, true);
}

/// `VillagerData.CODEC`.
pub fn to_nbt(d: Data) -> Tag {
    let mut c = Compound::new();
    let name = |list: &[&str], i: i32| format!("minecraft:{}", list.get(i as usize).copied().unwrap_or(list[0]));
    c.insert("level", Tag::Int(d.level));
    c.insert("profession", Tag::String(name(&PROFESSIONS, d.profession)));
    c.insert("type", Tag::String(name(&TYPES, d.ty)));
    Tag::Compound(c)
}

/// `VillagerData.CODEC` reading: missing (or unknown) parts take the defaults.
pub fn from_nbt(t: &Tag) -> Option<Data> {
    let c = t.as_compound()?;
    let find = |list: &[&str], k: &str| c.str(k).and_then(|s| list.iter().position(|&n| n == s.strip_prefix("minecraft:").unwrap_or(s))).map(|i| i as i32);
    Some(Data {
        ty: find(&TYPES, "type").unwrap_or(PLAINS),
        profession: find(&PROFESSIONS, "profession").unwrap_or(0),
        level: c.int("level").map_or(1, |l| (l as i32).max(1)),
    })
}

// ----- professions and their job blocks -----

/// The job block a profession holds (`heldJobSite`): none and nitwits hold none.
pub fn job_kind(profession: i32) -> Option<poi::Kind> {
    use poi::Kind::*;
    const KINDS: [Option<poi::Kind>; 15] = [
        None,
        Some(Armorer),
        Some(Butcher),
        Some(Cartographer),
        Some(Cleric),
        Some(Farmer),
        Some(Fisherman),
        Some(Fletcher),
        Some(Leatherworker),
        Some(Librarian),
        Some(Mason),
        None,
        Some(Shepherd),
        Some(Toolsmith),
        Some(Weaponsmith),
    ];
    KINDS.get(profession as usize).copied().flatten()
}

/// `profession.heldJobSite().test(kind)`.
pub fn holds(kind: poi::Kind, profession: i32) -> bool {
    job_kind(profession) == Some(kind)
}

/// `profession.acquirableJobSite().test(kind)`: one without a profession takes any job
/// block; nitwits take none.
pub fn can_acquire(kind: poi::Kind, profession: i32) -> bool {
    if profession == NONE { kind.is_job_site() } else { holds(kind, profession) }
}

/// The first profession (in registry order) whose job block this is.
pub fn profession_for(kind: poi::Kind) -> Option<i32> {
    (0..PROFESSIONS.len() as i32).find(|&p| holds(kind, p))
}

/// `VillagerProfession.workSound`.
fn work_sound(profession: i32) -> Option<&'static str> {
    const SOUNDS: [&str; 15] = [
        "",
        "entity.villager.work_armorer",
        "entity.villager.work_butcher",
        "entity.villager.work_cartographer",
        "entity.villager.work_cleric",
        "entity.villager.work_farmer",
        "entity.villager.work_fisherman",
        "entity.villager.work_fletcher",
        "entity.villager.work_leatherworker",
        "entity.villager.work_librarian",
        "entity.villager.work_mason",
        "",
        "entity.villager.work_shepherd",
        "entity.villager.work_toolsmith",
        "entity.villager.work_weaponsmith",
    ];
    SOUNDS.get(profession as usize).copied().filter(|s| !s.is_empty())
}

/// `playWorkSound` (Bedrock villagers have no work sounds).
pub fn play_work_sound(m: &mut Mob, cx: &mut Cx) {
    if let Some(s) = work_sound(get(m).profession) {
        let b = m.b;
        let (volume, pitch) = (b.sound_volume(m), b.voice_pitch(m));
        super::super::combat::mob_sound(m, cx, s, "", volume, pitch);
    }
}

/// The kinds of place each claim memory holds (`Villager.POI_MEMORIES`), as a test of
/// (kind, profession).
pub fn poi_memory_test(mem: Mem) -> fn(poi::Kind, i32) -> bool {
    match mem {
        Mem::Home => |k, _| k == poi::Kind::Home,
        Mem::JobSite => holds,
        Mem::PotentialJobSite => |k, _| k.is_job_site(),
        Mem::MeetingPoint => |k, _| k == poi::Kind::Meeting,
        _ => |_, _| false,
    }
}

/// `Villager.releasePoi`: give back the claim the memory names, if the place there is
/// still the kind the memory is for.
pub fn release_poi(m: &Mob, cx: &mut Cx, mem: Mem) {
    if let Some(Val::Global(dim, pos)) = m.ai.mind.get(mem) {
        cx.push(Action::ReleasePoi { dim: dim.clone(), pos: *pos, test: poi_memory_test(mem), arg: get(m).profession });
    }
}

/// It has a job block and no job: a plugin would not have that. Somebody else may have the block.
pub fn release_job(m: &Mob, cx: &mut Cx) {
    if let Some(Val::Global(dim, pos)) = m.ai.mind.get(Mem::JobSite) {
        cx.push(Action::ReleasePoi { dim: dim.clone(), pos: *pos, test: |_, _| true, arg: 0 });
    }
}

/// `releaseAllPois`.
fn release_all_pois(m: &Mob, cx: &mut Cx) {
    for mem in [Mem::Home, Mem::JobSite, Mem::PotentialJobSite, Mem::MeetingPoint] {
        release_poi(m, cx, mem);
    }
}

/// `setVillagerData` with a new profession: the trades go with the old one.
pub fn set_profession(m: &mut Mob, profession: i32) {
    let d = get(m);
    if d.profession != profession {
        st(m).offers = None;
    }
    set(m, Data { profession, ..d });
}

/// It is given a profession that it keeps without a workplace (one that has traded does).
pub fn employ(m: &mut Mob, profession: i32) {
    set_profession(m, profession);
    let xp = &mut st(m).xp;
    *xp = (*xp).max(1);
}

// ----- state -----

/// The brain work left for the villager's next AI step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pending {
    #[default]
    None,
    /// `registerBrainGoals` after `makeBrain`: take the activity the schedule gives.
    Schedule,
    /// `refreshBrain`: a new brain (it grew up or changed profession).
    Rebuild,
}

/// What a villager keeps besides its synced data. A wandering trader keeps one too (its
/// offers and trading player, and the two fields of its own at the end).
#[derive(Debug)]
pub struct State {
    /// The save keys nothing reads yet (gossip).
    pub kept: Compound,
    /// "Offers": None until a player first looks at its trades (vanilla draws them then).
    pub offers: Option<Vec<Offer>>,
    /// "LastRestock", "RestocksToday", and the day `shouldRestock` last looked at.
    pub last_restock: i64,
    pub restocks_today: i32,
    last_restock_day: i64,
    /// Demand updates a restock owed offers it had not drawn yet (applied when drawn).
    pub owed_demand: i32,
    /// `tradingPlayer`, and `lastTradedPlayer` (dealt with on its next AI step).
    pub trading: Option<i32>,
    pub last_traded: Option<uuid::Uuid>,
    /// "LastGossipDecay", and `lastGossipTime` (not saved).
    pub last_gossip_decay: i64,
    pub last_gossip: i64,
    /// "Xp".
    pub xp: i32,
    /// "FoodLevel".
    pub food: i32,
    /// "Inventory": a `SimpleContainer` of 8 slots.
    pub inventory: [ItemStack; 8],
    /// `Brain.lastScheduleUpdate`.
    last_schedule: i64,
    pending: Pending,
    /// A wandering trader's "DespawnDelay": ticks until it leaves (0: it stays).
    pub despawn_delay: i32,
    /// A wandering trader's "wander_target": where it heads (the village it came for).
    pub wander_target: Option<[i32; 3]>,
    /// The players its gossip puts at -100 or less, kept as the gossip changes (iron golems
    /// read it every tick).
    pub hated: Vec<uuid::Uuid>,
}

crate::clone_fields!(State {
    kept, offers, last_restock, restocks_today, last_restock_day, owed_demand, trading, last_traded, last_gossip_decay, last_gossip, xp, food,
    inventory, last_schedule, pending, despawn_delay, wander_target, hated,
});

impl Default for State {
    fn default() -> State {
        State {
            kept: Compound::new(),
            offers: None,
            last_restock: 0,
            restocks_today: 0,
            last_restock_day: 0,
            owed_demand: 0,
            trading: None,
            last_traded: None,
            last_gossip_decay: 0,
            last_gossip: 0,
            xp: 0,
            food: 0,
            inventory: Default::default(),
            last_schedule: -9999,
            pending: Pending::Schedule,
            despawn_delay: 0,
            wander_target: None,
            hated: Vec::new(),
        }
    }
}

/// The save keys villagers keep as saved (gossip, read and changed in place).
const KEPT: [&str; 1] = ["Gossips"];

pub fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Villager(_)) {
        m.kind = Kind::Villager(Box::default());
    }
    match &mut m.kind {
        Kind::Villager(s) => s,
        _ => unreachable!(),
    }
}

pub fn state(m: &Mob) -> Option<&State> {
    match &m.kind {
        Kind::Villager(s) => Some(s),
        _ => None,
    }
}

/// The kept part of a villager's save.
pub fn kept(m: &mut Mob) -> &mut Compound {
    &mut st(m).kept
}

pub fn xp(m: &Mob) -> i32 {
    state(m).map_or(0, |s| s.xp)
}

// ----- trading -----

/// `VillagerData.NEXT_LEVEL_XP_THRESHOLDS`.
const LEVEL_XP: [i32; 5] = [0, 10, 70, 150, 250];

/// `VillagerData.canLevelUp`.
pub fn can_level_up(level: i32) -> bool {
    (1..5).contains(&level)
}

/// `VillagerData.getMaxXpPerLevel`: the experience the next level takes.
pub fn max_xp(level: i32) -> i32 {
    if can_level_up(level) { LEVEL_XP[level as usize] } else { 0 }
}

/// Its offers so far (none before anyone looked).
pub fn offers(m: &Mob) -> &[Offer] {
    state(m).and_then(|s| s.offers.as_deref()).unwrap_or(&[])
}

/// Its offers in save form ("Offers"), if it has drawn any (a zombie villager keeps them).
pub fn offers_tag(m: &Mob) -> Option<Tag> {
    state(m)?.offers.as_ref().map(|o| Tag::Compound(trade::offers_to_nbt(o)))
}

/// `setOffers` from a save-form list (a cured zombie villager's).
pub fn set_offers_tag(s: &mut State, t: &Tag) {
    if let Tag::Compound(c) = t {
        s.offers = Some(trade::offers_from_nbt(c));
    }
}

/// Copy its trading experience and trading player into its synced data (Bedrock shows
/// both as actor data: the experience bar and who the villager looks at).
pub fn sync_trade(m: &mut Mob) {
    let (xp, target) = state(m).map_or((0, 0), |s| (s.xp, s.trading.unwrap_or(0)));
    m.data.set_trade(xp, target);
}

/// The player trading with it.
pub fn trading(m: &Mob) -> Option<i32> {
    state(m).and_then(|s| s.trading)
}

/// `GossipType`: (name, weight, the most one entity can have, lost each day, lost when
/// passed on to another villager).
const GOSSIP: [(&str, i32, i32, i32, i32); 5] =
    [("major_negative", -5, 100, 10, 10), ("minor_negative", -1, 200, 20, 20), ("minor_positive", 1, 25, 1, 5), ("major_positive", 5, 20, 0, 20), ("trading", 1, 25, 2, 20)];

fn gossip_type(kind: &str) -> Option<&'static (&'static str, i32, i32, i32, i32)> {
    let k = kind.strip_prefix("minecraft:").unwrap_or(kind);
    GOSSIP.iter().find(|g| g.0 == k)
}

/// One piece of gossip: about whom, which kind, how much.
pub type Gossip = (uuid::Uuid, &'static str, i32);

/// Its gossip ("Gossips", in saved order; vanilla's comes in hash order).
pub fn gossips(m: &Mob) -> Vec<Gossip> {
    state(m).and_then(|s| s.kept.get("Gossips")).and_then(read_gossips).unwrap_or_default()
}

/// `GossipContainer.CODEC`: what is no gossip in the list is passed over, and what is told twice
/// of somebody counts as it was told last.
pub fn read_gossips(t: &Tag) -> Option<Vec<Gossip>> {
    let l = crate::game::codec::elements(t)?;
    let mut out: Vec<Gossip> = Vec::with_capacity(l.len());
    for g in l.iter().filter_map(Tag::as_compound) {
        let read = |g: &Compound| {
            let who = g.get("Target").and_then(super::super::save::uuid_of)?;
            Some((who, gossip_type(g.str("Type")?)?.0, g.whole("Value").filter(|v| *v > 0)? as i32))
        };
        let Some(g) = read(g) else { continue };
        match out.iter_mut().find(|o| (o.0, o.1) == (g.0, g.1)) {
            Some(o) => o.2 = g.2,
            None => out.push(g),
        }
    }
    Some(out)
}

fn set_gossips(m: &mut Mob, list: Vec<Gossip>) {
    write_gossips(m, list);
    refresh_hated(m);
}

fn write_gossips(m: &mut Mob, list: Vec<Gossip>) {
    let kept = kept(m);
    if list.is_empty() {
        kept.remove("Gossips");
        return;
    }
    kept.insert("Gossips", gossips_tag(list));
}

pub fn gossips_tag(list: Vec<Gossip>) -> Tag {
    let one = |(who, kind, value): Gossip| {
        let mut g = Compound::new();
        g.insert("Target", super::super::save::uuid_tag(who));
        g.insert("Type", Tag::String(kind.into()));
        g.insert("Value", Tag::Int(value));
        Tag::Compound(g)
    };
    Tag::List(10, list.into_iter().map(one).collect())
}

/// `getPlayerReputation`: what its gossip says about someone, each kind weighed.
pub fn reputation(m: &Mob, who: uuid::Uuid) -> i32 {
    reputation_in(&gossips(m), who)
}

fn reputation_in(list: &[Gossip], who: uuid::Uuid) -> i32 {
    list.iter().filter(|g| g.0 == who).fold(0i32, |sum, &(_, kind, v)| sum.saturating_add(v.saturating_mul(gossip_type(kind).map_or(0, |t| t.1))))
}

/// `GossipContainer.add`: more gossip of a kind about someone, up to the kind's most (an
/// addition past it keeps the higher of the most and the old value); under 2 it is gone.
pub fn add_gossip(m: &mut Mob, who: uuid::Uuid, kind: &str, amount: i32) {
    let Some(&(kind, _, max, _, _)) = gossip_type(kind) else { return };
    let mut list = gossips(m);
    let at = list.iter().position(|g| g.0 == who && g.1 == kind);
    let value = match at {
        None => amount,
        Some(i) => {
            let old = list[i].2;
            let sum = old + amount;
            if sum > max { max.max(old) } else { sum }
        }
    }
    .min(max);
    match (at, value >= 2) {
        (Some(i), true) => list[i].2 = value,
        (Some(i), false) => {
            list.remove(i);
        }
        (None, true) => list.push((who, kind, value)),
        (None, false) => {}
    }
    set_gossips(m, list);
}

/// `maybeDecayGossip`: once a day (on the level's game time) every piece of gossip fades
/// by its kind's daily loss; what falls under 2 is forgotten.
fn maybe_decay_gossip(m: &mut Mob, now: i64) {
    let s = st(m);
    if s.last_gossip_decay == 0 {
        s.last_gossip_decay = now;
    } else if now >= s.last_gossip_decay + 24000 {
        s.last_gossip_decay = now;
        let list = gossips(m).into_iter().filter_map(|(who, kind, v)| Some((who, kind, v - gossip_type(kind)?.3)).filter(|g| g.2 >= 2)).collect();
        set_gossips(m, list);
    }
}

/// `GossipContainer.selectGossipsForTransfer` and `transferFrom`: up to `max` pieces of
/// `from`'s gossip, picked at random by weighed value, reach `to` less the kind's loss in
/// the telling (kept when 2 or more, the higher value winning). Returns how many pieces
/// were picked.
pub fn transfer_gossip(to: &mut Vec<Gossip>, from: &[Gossip], rng: &mut super::super::Rng, max: usize) -> usize {
    if from.is_empty() {
        return 0;
    }
    let weight = |g: &Gossip| (g.2 * gossip_type(g.1).map_or(0, |t| t.1)).abs();
    let mut ends = Vec::with_capacity(from.len());
    let mut end = 0i32;
    for g in from {
        end += weight(g);
        ends.push(end - 1);
    }
    if end <= 0 {
        return 0;
    }
    let mut picked: Vec<usize> = Vec::new();
    for _ in 0..max {
        let choice = rng.int(end);
        let i = ends.partition_point(|&e| e < choice);
        if !picked.contains(&i) {
            picked.push(i);
        }
    }
    for &i in &picked {
        let (who, kind, value) = from[i];
        let left = value - gossip_type(kind).map_or(0, |t| t.4);
        if left >= 2 {
            match to.iter_mut().find(|g| g.0 == who && g.1 == kind) {
                Some(g) => g.2 = g.2.max(left),
                None => to.push((who, kind, left)),
            }
        }
    }
    picked.len()
}

/// `Villager.gossip`: two villagers that met tell each other's gossip to `body` (each at
/// most once a minute). The trading player sees new prices when anything was told.
pub fn gossip(body: &mut Mob, target: &mut Mob, cx: &mut Cx) -> bool {
    let now = cx.tick as i64;
    let ready = |last: i64| now < last || now >= last + 1200;
    if !ready(st(body).last_gossip) || !ready(st(target).last_gossip) {
        return false;
    }
    let mut mine = gossips(body);
    let told = transfer_gossip(&mut mine, &gossips(target), &mut body.rng, 10);
    set_gossips(body, mine);
    st(body).last_gossip = now;
    st(target).last_gossip = now;
    if told > 0 {
        prices_changed(body, cx);
    }
    // The caller ends with `spawnGolemIfNeeded(5)` (sim/villagers.rs).
    true
}

/// `onReputationEventFrom`'s end: the trading player sees new prices when the gossip was
/// about them.
fn reputation_changed(m: &Mob, cx: &mut Cx, who: uuid::Uuid) {
    if trading(m).and_then(|p| cx.scene.get(p)).is_some_and(|e| e.uuid == who) {
        cx.push(Action::TradesChanged { id: m.id });
    }
}

/// `onReputationEventFrom(VILLAGER_KILLED)`: a villager it saw die was killed by `about`.
pub fn witnessed_murder(m: &mut Mob, cx: &mut Cx, about: i32) {
    if m.ty != super::super::types_gen::id::VILLAGER {
        return;
    }
    if let Some(who) = cx.scene.get(about).map(|e| e.uuid) {
        add_gossip(m, who, "major_negative", 25);
        reputation_changed(m, cx, who);
    }
}

/// `notifyTrade` and `rewardTradeXp`: offer `index` sold once more to `who`. It earns the
/// offer's experience, and levels up when that reaches the next level (with Regeneration
/// for ten seconds). Returns whether it levelled up (the sim then adds the new level's
/// offers) and the experience orb's value, if the offer drops one.
pub fn notify_trade(m: &mut Mob, cx: &mut Cx, index: usize, who: uuid::Uuid) -> (bool, Option<i32>) {
    let interval = m.b.ambient_sound_interval(m);
    let Some(o) = st(m).offers.as_mut().and_then(|o| o.get_mut(index)) else { return (false, None) };
    o.uses += 1;
    let (offer_xp, reward) = (o.xp, o.reward_exp);
    m.ambient_sound_time = -interval;
    let mut pop = 3 + m.rng.int(4);
    let s = st(m);
    s.xp += offer_xp;
    s.last_traded = Some(who);
    let d = get(m);
    let level_up = can_level_up(d.level) && xp(m) >= max_xp(d.level) && (!trade::has_own(m) || trade::own_set(m, d.level + 1).is_some());
    if level_up {
        set(m, Data { level: d.level + 1, ..d });
        super::super::combat::add_effect(m, crate::game::effect::Effect::new(crate::game::effect::REGENERATION, 200, 0));
        pop += 5;
    }
    sync_trade(m);
    // BDS: Bedrock players hear the villager agree after each trade (Java clients play
    // `entity.villager.yes` themselves, `MerchantMenu.playTradeSound`).
    super::super::combat::mob_sound(m, cx, "", "haggle.yes", 1.0, 1.0);
    (level_up, reward.then_some(pop))
}

/// Offers just drawn take the demand updates a restock owed them.
pub fn pay_owed_demand(m: &mut Mob) {
    let s = st(m);
    for _ in 0..std::mem::take(&mut s.owed_demand) {
        update_demand(s);
    }
}

/// `setUnhappy`: it shakes its head for two seconds and says no.
pub fn set_unhappy(m: &mut Mob, cx: &mut Cx) {
    m.data.set(meta::ABSTRACT_VILLAGER_UNHAPPY_COUNTER, Value::Int(40));
    let pitch = super::super::combat::voice_pitch(m);
    super::super::combat::mob_sound(m, cx, "entity.villager.no", "haggle.no", 1.0, pitch);
}

/// `notifyTradeUpdated`: what the payment makes changed; it says yes or no, at most once a
/// second or so (it shares the timer of its ambient sounds). Wandering traders too, in
/// their own voice (`getTradeUpdatedSound`).
pub fn trade_updated(m: &mut Mob, cx: &mut Cx, valid: bool) {
    let interval = m.b.ambient_sound_interval(m);
    if m.ambient_sound_time > -interval + 20 {
        m.ambient_sound_time = -interval;
        let pitch = super::super::combat::voice_pitch(m);
        let trader = m.ty == ty::WANDERING_TRADER;
        let (java, bedrock) = match (valid, trader) {
            (true, false) => ("entity.villager.yes", "haggle.yes"),
            (false, false) => ("entity.villager.no", "haggle.no"),
            (true, true) => ("entity.wandering_trader.yes", "haggle.yes"),
            (false, true) => ("entity.wandering_trader.no", "haggle.no"),
        };
        super::super::combat::mob_sound(m, cx, java, bedrock, 1.0, pitch);
    }
}

/// `updateDemand` for every offer.
fn update_demand(s: &mut State) {
    for o in s.offers.iter_mut().flatten() {
        o.update_demand();
    }
}

/// The trading player sees new prices (`updateSpecialPrices`, which the game loop does).
fn prices_changed(m: &Mob, cx: &mut Cx) {
    if trading(m).is_some() {
        cx.push(Action::TradesChanged { id: m.id });
    }
}

/// `restock`: every offer can be traded again, priced by how it sold.
pub fn restock(m: &mut Mob, cx: &mut Cx) {
    let s = st(m);
    update_demand(s);
    for o in s.offers.iter_mut().flatten() {
        o.uses = 0;
    }
    s.last_restock = cx.tick as i64;
    s.restocks_today += 1;
    prices_changed(m, cx);
}

/// `shouldRestock`: twice a day at most, a while apart, when something sold. A new day
/// (half a day since the last restock, or a new day on the overworld's clock) first catches
/// up on the restocks it missed (`resetNumberOfRestocks`, `catchUpDemand`).
pub fn should_restock(m: &mut Mob, cx: &mut Cx) -> bool {
    let (id, now) = (m.id, cx.tick as i64);
    let day = cx.day_time.div_euclid(24000);
    let s = st(m);
    let mut new_day = now > s.last_restock + 12000;
    new_day |= s.last_restock_day > 0 && day > s.last_restock_day;
    s.last_restock_day = day;
    if new_day {
        s.last_restock = now;
        let missed = 2 - s.restocks_today;
        // `catchUpDemand` reads `getOffers()`, which draws them the first time: the sim
        // draws them and then owes them these demand updates.
        if s.offers.is_none() {
            s.owed_demand += missed.max(0);
            cx.push(Action::DrawOffers { id });
        }
        if missed > 0 {
            for o in s.offers.iter_mut().flatten() {
                o.uses = 0;
            }
        }
        for _ in 0..missed {
            update_demand(s);
        }
        s.restocks_today = 0;
        prices_changed(m, cx);
    }
    let s = st(m);
    let allowed = s.restocks_today == 0 || (s.restocks_today < 2 && now > s.last_restock + 2400);
    allowed && s.offers.iter().flatten().any(Offer::needs_restock)
}

/// A merchant of a plugin's own, with goods of its own, has no workplace: every few seconds it looks
/// whether it is time for new ones.
pub fn resupply_own(m: &mut Mob, cx: &mut Cx) {
    if m.own.is_some() && (cx.tick as i64 + m.id as i64) % 100 == 0 && trade::own_restocks(m) && should_restock(m, cx) {
        restock(m, cx);
    }
}

/// What the others see of a villager this tick (`now`: the game time).
pub fn scene_ent(m: &Mob, now: i64) -> VillagerEnt {
    let job_site = match m.ai.mind.get(Mem::JobSite) {
        Some(Val::Global(d, p)) => Some((d.clone(), *p)),
        _ => None,
    };
    VillagerEnt {
        id: m.id,
        profession: get(m).profession,
        xp: xp(m),
        job_site,
        potential_job_site: m.ai.mind.has(Mem::PotentialJobSite),
        interaction_target: m.ai.mind.entity(Mem::InteractionTarget),
        food_points: food_points(m),
        can_breed: can_breed(m),
        villager_type: get(m).ty,
        hated: state(m).map_or_else(Vec::new, |s| s.hated.clone()),
        wants_golem: wants_golem(m, now),
    }
}

/// `wantsToSpawnGolem` (`golemSpawnConditionsMet`): slept less than a day ago, and no
/// iron golem seen in the last 30 seconds (`GolemSensor`).
pub fn wants_golem(m: &Mob, now: i64) -> bool {
    let slept = matches!(m.ai.mind.get(Mem::LastSlept), Some(Val::Long(t)) if now - *t < 24000);
    slept && !m.ai.mind.has(Mem::GolemDetectedRecently)
}

/// Note who its gossip now puts at -100 or less (`getPlayerReputation(player) <= -100`).
fn refresh_hated(m: &mut Mob) {
    let list = gossips(m);
    let mut hated: Vec<uuid::Uuid> = Vec::new();
    for g in &list {
        if !hated.contains(&g.0) && reputation_in(&list, g.0) <= -100 {
            hated.push(g.0);
        }
    }
    st(m).hated = hated;
}

/// `canBreed`: fed enough (what it ate and what it carries come to 12), awake, and
/// neither a baby nor resting after the last baby.
pub fn can_breed(m: &Mob) -> bool {
    state(m).map_or(0, |s| s.food) + food_points(m) >= 12 && !super::super::sleep::sleeping(m) && m.baby_age == 0
}

/// `eatAndDigestFood`: a hungry villager eats what it carries, one at a time, until it
/// has 12 food, then a baby costs 12.
pub fn eat_and_digest_food(m: &mut Mob) {
    let s = st(m);
    // `eatUntilFull`.
    if s.food < 12 {
        'eat: for slot in s.inventory.iter_mut() {
            let Some(value) = food_value(slot) else { continue };
            while slot.count > 0 {
                s.food += value;
                slot.shrink(1);
                if s.food >= 12 {
                    break 'eat;
                }
            }
        }
    }
    // `digestFood(12)`.
    s.food -= 12;
}

/// `getBreedOffspring`'s type: half the time the biome's, else either parent's.
pub fn offspring_type(m: &mut Mob, cx: &Cx, partner_type: i32) -> i32 {
    let roll = m.rng.double();
    if roll < 0.5 {
        let p = m.block_pos();
        let biome = cx.view.biome(p[0], p[1], p[2]);
        type_by_biome(crate::data::blocks::registry().biomes.get(biome as usize).map_or("plains", |b| b.0))
    } else if roll < 0.75 {
        get(m).ty
    } else {
        partner_type
    }
}

/// `getBreedOffspring`'s baby: no profession, its type already settled.
pub fn baby(ty: i32, pos: [f64; 3]) -> Mob {
    let mut child = Mob::new(ty::VILLAGER, 0, pos, SpawnReason::Breeding);
    let d = Data { ty, profession: NONE, ..get(&child) };
    set(&mut child, d);
    set_finalized(&mut child, true);
    child
}

/// `countFoodPointsInInventory`: what the food it carries is worth.
pub fn food_points(m: &Mob) -> i32 {
    state(m).map_or(0, |s| s.inventory.iter().filter_map(|i| food_value(i).map(|v| v * i.count as i32)).sum())
}

/// `hasExcessFood`.
pub fn has_excess_food(m: &Mob) -> bool {
    food_points(m) >= 24
}

/// `wantsMoreFood`, from what another sees of it.
pub fn wants_more_food(v: &VillagerEnt) -> bool {
    v.food_points < 12
}

// ----- inventory -----

static PICKS_UP: ItemTag = ItemTag::new("villager_picks_up");

/// The `villager_food` component: the item's own, else the default bread, carrots,
/// potatoes and beetroots have.
pub fn food_value(item: &ItemStack) -> Option<i32> {
    if item.is_empty() {
        return None;
    }
    if let Some(c) = &item.components {
        if c.get("!minecraft:villager_food").is_some() {
            return None;
        }
    }
    if let Some(t) = item.component("villager_food") {
        return t.as_compound().and_then(|c| c.int("nutrition")).map(|n| n as i32);
    }
    match item.info().name {
        "bread" => Some(4),
        "carrot" | "potato" | "beetroot" => Some(1),
        _ => None,
    }
}

/// `VillagerProfession.requestedItems` (only farmers ask for anything).
pub fn requested(profession: i32, item: &ItemStack) -> bool {
    profession == FARMER && matches!(item.info().name, "wheat" | "wheat_seeds" | "beetroot_seeds" | "bone_meal")
}

/// `SimpleContainer.canAddItem`.
pub fn can_add(inv: &[ItemStack], item: &ItemStack) -> bool {
    inv.iter().any(|t| t.is_empty() || (t.stacks_with(item) && t.count < t.max_stack()))
}

/// `SimpleContainer.addItem`: onto stacks of the same thing first, then into the first
/// empty slot. Returns what did not fit.
pub fn add(inv: &mut [ItemStack], mut item: ItemStack) -> ItemStack {
    if item.is_empty() {
        return ItemStack::EMPTY;
    }
    for t in inv.iter_mut() {
        if !t.is_empty() && t.stacks_with(&item) {
            let moved = item.count.min(t.max_stack().saturating_sub(t.count));
            t.count += moved;
            item.shrink(moved);
            if item.is_empty() {
                return ItemStack::EMPTY;
            }
        }
    }
    for t in inv.iter_mut() {
        if t.is_empty() {
            *t = std::mem::take(&mut item);
            return ItemStack::EMPTY;
        }
    }
    item
}

/// `SimpleContainer.fromItemList`: emptied, then each stack added (so stacks merge).
pub fn fill(inv: &mut [ItemStack], list: &[Tag]) {
    inv.fill(ItemStack::EMPTY);
    for t in list {
        if let Tag::Compound(i) = t {
            add(inv, ItemStack::from_nbt(i));
        }
    }
}

// ----- schedule -----

/// `Brain.updateActivityFromSchedule`: at most once a second, take the activity of the
/// time of day unless it is already active.
pub fn update_activity_from_schedule(m: &mut Mob, cx: &Cx) {
    let now = cx.tick as i64;
    let s = st(m);
    if now - s.last_schedule > 20 {
        s.last_schedule = now;
        activity_from_schedule(m, cx);
    }
}

/// `Brain.updateActivityFromSchedule` (the brain's own, without the task's once a second):
/// the activity of the time of day, unless it is already active.
pub fn activity_from_schedule(m: &mut Mob, cx: &Cx) {
    let schedule = if m.is_baby() { Attr::BABY_VILLAGER_ACTIVITY } else { Attr::VILLAGER_ACTIVITY };
    let a = Activity::by_name(cx.env(schedule, m.pos).word());
    if !m.ai.mind.is_active(a) {
        m.ai.mind.set_activity_if_possible(a);
    }
}

/// `refreshBrain` is due (a new profession).
pub fn refresh_brain_later(m: &mut Mob) {
    st(m).pending = Pending::Rebuild;
}

/// `refreshBrain`: stop everything, build the brain anew for the villager as it is now,
/// keep the memories that are saved, then follow the schedule.
fn refresh_brain(m: &mut Mob, cx: &mut Cx) {
    brain::stop_all(m, cx);
    let saved = m.ai.mind.save();
    make_brain(m);
    m.ai.mind.load(&saved);
    st(m).last_schedule = -9999;
    update_activity_from_schedule(m, cx);
}

/// The villager brain (`Villager.BRAIN_PROVIDER` and `VillagerGoalPackages`).
fn make_brain(m: &mut Mob) {
    // (There are three, and each villager has one of them: they share what they do not use.)
    static BRAINS: [OnceLock<brain::Brain>; 3] = [const { OnceLock::new() }; 3];
    let (baby, farmer) = (m.is_baby(), get(m).profession == FARMER);
    let which = if baby { 2 } else { farmer as usize };
    BRAINS[which].get_or_init(|| brain_of(baby, farmer)).clone().install(m);
}

fn brain_of(baby: bool, farmer: bool) -> brain::Brain {
    const SPEED: f32 = 0.5;
    let mut b = brain::Brain::new();
    b.sensor(sense::NearestLiving)
        .sensor(sense::Players)
        .sensor(sense::NearestItems)
        .sensor(village::NearestBed::default())
        .sensor(sense::HurtBy)
        .sensor(village::Hostiles)
        .sensor(village::Babies)
        .sensor(village::SecondaryPois)
        .sensor(village::GolemDetected);
    if baby {
        b.activity_with(Activity::Play, village::play_package(SPEED), &[], &[]);
    } else {
        b.activity_with(Activity::Work, village::work_package(farmer, SPEED), &[(Mem::JobSite, brain::Status::Present)], &[]);
    }
    b.activity_with(Activity::Core, village::core_package(SPEED), &[], &[]);
    b.activity_with(Activity::Meet, village::meet_package(SPEED), &[(Mem::MeetingPoint, brain::Status::Present)], &[]);
    b.activity_with(Activity::Rest, village::rest_package(SPEED), &[], &[]);
    b.activity_with(Activity::Idle, village::idle_package(SPEED), &[], &[]);
    b.activity_with(Activity::Panic, village::panic_package(SPEED), &[], &[]);
    b.activity_with(Activity::PreRaid, village::pre_raid_package(SPEED), &[], &[]);
    b.activity_with(Activity::Raid, village::raid_package(SPEED), &[], &[]);
    b.activity_with(Activity::Hide, village::hide_package(SPEED), &[], &[]);
    b
}

/// Vanilla `Villager`.
pub struct Villager;
pub static VILLAGER: Villager = Villager;

impl Behavior for Villager {
    fn create(&self, m: &mut Mob) {
        set(m, Data::DEFAULT);
        st(m);
        m.can_pick_up_loot = true;
    }
    /// `getBreedOffspring` (a spawn egg used on a villager is its own partner).
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, cx: &mut Cx) -> Option<Mob> {
        let partner = b.map_or(get(a).ty, |b| get(b).ty);
        let ty = offspring_type(a, cx, partner);
        Some(baby(ty, a.pos))
    }
    fn goals(&self, m: &mut Mob) {
        // `AbstractVillager`: fire is out of the question, and its neighbours avoided.
        m.ai.set_malus(super::super::blocks::PathType::FireInNeighbor, 16.0);
        m.ai.set_malus(super::super::blocks::PathType::Fire, -1.0);
        m.ai.nav.can_open_doors = true;
        m.ai.nav.can_float = true;
        m.ai.nav.required_len = 48.0;
        make_brain(m);
    }
    // A sleeper makes no sound; a trading one haggles.
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if super::super::sleep::sleeping(m) {
            ("", "")
        } else if trading(m).is_some() {
            ("entity.villager.trade", "haggle")
        } else {
            ("entity.villager.ambient", "ambient")
        }
    }
    /// `Villager.tick` after `super.tick()`: the head shaking runs down.
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        let n = m.data.int(meta::ABSTRACT_VILLAGER_UNHAPPY_COUNTER);
        if n > 0 {
            m.data.set(meta::ABSTRACT_VILLAGER_UNHAPPY_COUNTER, Value::Int(n - 1));
        }
        sync_trade(m);
        maybe_decay_gossip(m, cx.tick as i64);
        resupply_own(m, cx);
    }
    /// `mobInteract`: trade, or shake its head (babies, or nothing to sell).
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &super::super::scene::Ent, hand: u8, _item: &ItemStack) -> super::Interact {
        if !m.alive() || trading(m).is_some() || super::super::sleep::sleeping(m) {
            return super::Interact::Pass;
        }
        if m.is_baby() {
            set_unhappy(m, cx);
            return super::Interact::Success;
        }
        cx.push(Action::StartTrading { villager: m.id, player: player.id, main_hand: hand == 0 });
        super::Interact::Success
    }
    /// `Villager.finalizeSpawn`, then `AbstractVillager.finalizeSpawn`: a group of
    /// villagers has no babies in it.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.spawn_reason == SpawnReason::Breeding {
            let d = Data { profession: 0, ..get(m) };
            set(m, d);
        }
        finalize_type(m, cx);
        if !group.started {
            *group = Group::ageable(false, 0.05);
        }
        spawn::finalize_base(m, cx, group);
    }
    /// Villagers never despawn.
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    // A baby has its own size (`BABY_DIMENSIONS`) instead of half the adult's.
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        if m.is_baby() { (0.49, 0.98, 0.63) } else { (m.t.width, m.t.height, m.t.eye) }
    }
    /// `ageBoundaryReached`: a new brain (babies play instead of working).
    fn age_boundary_reached(&self, m: &mut Mob) {
        st(m).pending = Pending::Rebuild;
    }
    /// `customServerAiStep`: the brain.
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        match std::mem::take(&mut st(m).pending) {
            Pending::None => {}
            Pending::Schedule => update_activity_from_schedule(m, cx),
            Pending::Rebuild => refresh_brain(m, cx),
        }
        brain::tick(m, cx);
        // A task changed the profession: vanilla builds the new brain at once, but the
        // rest of this tick still runs on the old one, whose changes are lost.
        if st(m).pending == Pending::Rebuild {
            st(m).pending = Pending::None;
            refresh_brain(m, cx);
        }
        // Someone traded (`onReputationEvent(TRADE)`): it gossips about them and shows
        // happy particles.
        if let Some(who) = st(m).last_traded.take() {
            add_gossip(m, who, "trading", 2);
            reputation_changed(m, cx, who);
            cx.push(Action::EntityEvent { id: m.id, event: 14 });
        }
        // Now and then a villager in a raid sweats (`VILLAGER_SWEAT`, Java's splashes).
        if m.rng.int(100) == 0 && cx.scene.raid_at(m.block_pos()).is_some_and(|r| r.active && !r.is_over()) {
            cx.push(Action::EntityEvent { id: m.id, event: 42 });
        }
        if st(m).trading.is_some() && offers(m).is_empty() {
            cx.push(Action::StopTrading { villager: m.id });
        }
    }
    /// `die`: the villagers it sees hear who killed it (`tellWitnessesThatIWasMurdered`),
    /// and its claims on job blocks, beds and bells go back.
    fn on_death(&self, m: &mut Mob, cx: &mut Cx, d: &Damage) {
        if let Some(murderer) = d.attacker {
            let scene = cx.scene;
            let witnesses = brain::sense::find_all(m, cx, |_, e| scene.villager(e.id).is_some());
            for w in witnesses {
                cx.push(Action::Tell { id: w, about: murderer, f: witnessed_murder });
            }
        }
        release_all_pois(m, cx);
    }
    /// `thunderHit`: lightning makes a witch of it, that stays; its bed and workplace are free.
    fn thunder_hit(&self, m: &mut Mob, cx: &mut Cx, _bolt: i32) -> bool {
        if cx.difficulty == Difficulty::Peaceful {
            return false;
        }
        let mut w = convert::single(m, ty::WITCH, convert::Params { keep_equipment: false, preserve_loot: false });
        let b = w.b;
        b.finalize_spawn(&mut w, cx, &mut Group::default());
        w.persistent = true;
        release_all_pois(m, cx);
        convert::finish(m, cx, w);
        true
    }
    /// `setLastHurtByMob`: it gossips about whoever hurt it, and a player sees it angry.
    fn hurt_by(&self, m: &mut Mob, cx: &mut Cx, _attacker: i32, uuid: uuid::Uuid, player: bool) {
        add_gossip(m, uuid, "minor_negative", 25);
        if m.alive() && player {
            cx.push(Action::EntityEvent { id: m.id, event: 13 });
        }
        reputation_changed(m, cx, uuid);
    }
    /// `wantsToPickUp`: what villagers pick up (seeds, crops and the like), food, and what
    /// its profession asks for, while it has room.
    fn wants_to_pick_up(&self, m: &Mob, _cx: &Cx, item: &ItemStack) -> bool {
        let inv = state(m).map_or(&[][..], |s| &s.inventory[..]);
        (PICKS_UP.has(item.id) || food_value(item).is_some() || requested(get(m).profession, item)) && (inv.is_empty() || can_add(inv, item))
    }
    /// `InventoryCarrier.pickUpItem`: into its inventory.
    fn pick_up_item(&self, m: &mut Mob, _cx: &mut Cx, stack: &mut ItemStack) {
        let s = st(m);
        if !can_add(&s.inventory, stack) {
            return;
        }
        let left = add(&mut s.inventory, stack.clone());
        *stack = left;
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("VillagerData", to_nbt(get(m)));
        c.insert("VillagerDataFinalized", Tag::Byte(finalized(m) as i8));
        let Some(s) = state(m) else { return };
        for k in KEPT {
            c.insert(k, s.kept.get(k).cloned().unwrap_or(Tag::List(10, Vec::new())));
        }
        if let Some(o) = &s.offers {
            c.insert("Offers", Tag::Compound(trade::offers_to_nbt(o)));
        }
        c.insert("LastGossipDecay", Tag::Long(s.last_gossip_decay));
        c.insert("LastRestock", Tag::Long(s.last_restock));
        c.insert("RestocksToday", Tag::Int(s.restocks_today));
        c.insert("Xp", Tag::Int(s.xp));
        c.insert("FoodLevel", Tag::Byte(s.food as i8));
        c.insert("Inventory", Tag::List(10, s.inventory.iter().filter(|i| !i.is_empty()).map(|i| Tag::Compound(i.to_nbt())).collect()));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let d = c.get("VillagerData").and_then(from_nbt);
        if c.flag("VillagerDataFinalized") || d.is_some() {
            set_finalized(m, true);
            set(m, d.unwrap_or(Data::DEFAULT));
        }
        let s = st(m);
        for k in KEPT {
            if let Some(v) = c.get(k).and_then(read_gossips) {
                s.kept.insert(k, gossips_tag(v));
            }
        }
        if let Some(o) = c.get("Offers") {
            set_offers_tag(s, o);
        }
        s.last_gossip_decay = c.long("LastGossipDecay").unwrap_or(0);
        s.last_restock = c.long("LastRestock").unwrap_or(0);
        s.restocks_today = c.int("RestocksToday").unwrap_or(0) as i32;
        s.xp = c.int("Xp").unwrap_or(0) as i32;
        s.food = c.byte("FoodLevel").unwrap_or(0) as i32;
        if let Some(list) = c.list("Inventory") {
            fill(&mut s.inventory, list);
        }
        refresh_hated(m);
        // `readAdditionalSaveData` ends with `refreshBrain`: the brain fits the profession
        // it loaded (a farmer's work differs). Its memories are loaded after this.
        make_brain(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::envattr::Now;

    #[test]
    fn the_day_follows_the_villager_schedule() {
        use Activity::*;
        use crate::world::dim::Dim;
        let now = |a, t| Activity::by_name(Now::on_day(Dim::Nether, t).at(a, || 0).word());
        let at = |t| now(Attr::VILLAGER_ACTIVITY, t);
        assert_eq!(
            [at(0), at(9), at(10), at(1999), at(2000), at(8999), at(9000), at(11000), at(12000), at(23999)],
            [Rest, Rest, Idle, Idle, Work, Work, Meet, Idle, Rest, Rest]
        );
        assert_eq!(at(24000 + 2500), Work, "every day the same");
        let baby = |t| now(Attr::BABY_VILLAGER_ACTIVITY, t);
        assert_eq!([baby(5), baby(10), baby(3000), baby(6000), baby(10000), baby(12000)], [Rest, Idle, Play, Idle, Play, Rest]);
    }

    #[test]
    fn professions_hold_their_own_job_blocks() {
        assert_eq!(profession_for(poi::Kind::Librarian), Some(9));
        assert_eq!(profession_for(poi::Kind::Home), None);
        assert!(can_acquire(poi::Kind::Fletcher, NONE), "the jobless take any job");
        assert!(!can_acquire(poi::Kind::Home, NONE));
        assert!(!can_acquire(poi::Kind::Fletcher, NITWIT));
        assert!(can_acquire(poi::Kind::Fletcher, 7) && !can_acquire(poi::Kind::Mason, 7));
    }
}
