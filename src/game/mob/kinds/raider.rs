//! What raiders share (vanilla `PatrollingMonster`, `Raider`, `AbstractIllager`): pillagers,
//! vindicators, evokers, illusioners, ravagers and witches.
//!
//! Patrols walk a long way behind a leader that carries the ominous banner: the leader
//! picks a spot up to 500 blocks off and leads the others there in ten-block steps, side
//! on to the line between them; a patrol member left alone stops patrolling. A patrol that
//! spots a target waits until it is within ten blocks (unless a player hit one of them)
//! and then calls every raider within eight blocks to the fight. Illagers leave baby
//! villagers alone and count the mobs in `#illager_friends` as friends.
//!
//! In a raid (the raids themselves are `sim/raids.rs`) raiders head for the village centre,
//! calling idle raiders within 16 blocks to join, then walk from house to house (beds); a
//! wave whose leader fell sends a raider to take up the ominous banner; a lost raid is
//! celebrated. A raider that may join raids joins one going on within 96 blocks.

use super::super::crossbow;
use super::super::goal::{Goal, flag};
use super::super::goal::reduced;
use super::super::goals::target::follow_distance;
use super::super::goals::{Targeting, nav, nav_of, pos};
use super::super::path::Path;
use super::super::poi::{Kind as PoiKind, Occupancy};
use super::super::raid::{MAX_NO_ACTION_TIME, RaidInfo, num_groups};
use super::super::scene::Ent;
use super::super::types_gen::{base, id as ty, meta};
use super::super::view::HM_MOTION_BLOCKING_NO_LEAVES;
use super::super::{Action, Cx, Damage, Difficulty, Mob, SpawnReason, combat, cos, sin, slot, types};
use crate::data::items::item_id;
use crate::game::ItemStack;
use crate::game::banner;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// A raider's patrol and raid state (`PatrollingMonster` and `Raider` fields).
#[derive(Clone, Debug, Default)]
pub struct Raider {
    /// `patrolTarget`: where the patrol is heading.
    pub patrol_target: Option<[i32; 3]>,
    /// `patrolLeader`.
    pub leader: bool,
    /// `patrolling`: part of a patrol (patrolling raiders do not despawn nearby).
    pub patrolling: bool,
    /// `wave`: the raid wave it came with.
    pub wave: i32,
    /// `canJoinRaid`.
    pub can_join_raid: bool,
    /// The raid it belongs to, by id.
    pub raid: Option<i32>,
    /// `ticksOutsideRaid`.
    pub ticks_outside_raid: i32,
}

fn get(m: &Mob) -> Option<&Raider> {
    m.raider.as_deref()
}

fn get_mut(m: &mut Mob) -> &mut Raider {
    m.raider.get_or_insert_with(Default::default)
}

/// `isPatrolling`.
pub fn is_patrolling(m: &Mob) -> bool {
    get(m).is_some_and(|r| r.patrolling)
}

/// `isPatrolLeader`.
pub fn is_leader(m: &Mob) -> bool {
    get(m).is_some_and(|r| r.leader)
}

pub fn patrol_target(m: &Mob) -> Option<[i32; 3]> {
    get(m).and_then(|r| r.patrol_target)
}

/// In a raid (`getCurrentRaid() != null`).
pub fn in_raid(m: &Mob) -> bool {
    get(m).is_some_and(|r| r.raid.is_some())
}

/// `getCurrentRaid`, as the tick's scene shows it.
pub fn raid<'a>(m: &Mob, cx: &Cx<'a>) -> Option<&'a RaidInfo> {
    let id = get(m)?.raid?;
    cx.scene.raid(id)
}

/// `hasActiveRaid`.
pub fn has_active_raid(m: &Mob, cx: &Cx) -> bool {
    raid(m, cx).is_some_and(|r| r.active)
}

/// `hasRaid`: in a raid, or where one is going on.
pub fn has_raid(m: &Mob, cx: &Cx) -> bool {
    in_raid(m) || cx.scene.raid_at(m.block_pos()).is_some()
}

/// `getWave`.
pub fn wave(m: &Mob) -> i32 {
    get(m).map_or(0, |r| r.wave)
}

/// `Raids.canJoinRaid`: alive, allowed to, and not idle too long.
pub fn may_join_raids(m: &Mob) -> bool {
    m.alive() && can_join_raid(m) && m.no_action_time <= MAX_NO_ACTION_TIME
}

/// `isCelebrating`.
pub fn is_celebrating(m: &Mob) -> bool {
    m.data.bool(meta::RAIDER_IS_CELEBRATING)
}

pub fn set_celebrating(m: &mut Mob, on: bool) {
    m.data.set_bool(meta::RAIDER_IS_CELEBRATING, on);
}

/// `canJoinRaid`.
pub fn can_join_raid(m: &Mob) -> bool {
    get(m).is_some_and(|r| r.can_join_raid)
}

/// `setPatrolTarget`: also makes it a patrol member.
pub fn set_patrol_target(m: &mut Mob, pos: [i32; 3]) {
    let r = get_mut(m);
    r.patrol_target = Some(pos);
    r.patrolling = true;
}

/// `setPatrolLeader`: also makes it a patrol member.
pub fn set_leader(m: &mut Mob, on: bool) {
    let r = get_mut(m);
    r.leader = on;
    r.patrolling = true;
}

/// `findPatrolTarget`: somewhere up to 500 blocks off along each axis.
pub fn find_patrol_target(m: &mut Mob) {
    let p = m.block_pos();
    let (dx, dz) = (-500 + m.rng.int(1000), -500 + m.rng.int(1000));
    set_patrol_target(m, [p[0] + dx, p[1], p[2] + dz]);
}

/// `canBeLeader`: ravagers and witches never lead.
pub fn can_be_leader(ty: u16) -> bool {
    !matches!(ty, ty::RAVAGER | ty::WITCH)
}

/// `Raid.getOminousBannerInstance`: the white banner with the illager pattern, named
/// "Ominous Banner".
pub fn ominous_banner() -> ItemStack {
    const LAYERS: [(&str, &str); 8] = [
        ("rhombus", "cyan"),
        ("stripe_bottom", "light_gray"),
        ("stripe_center", "gray"),
        ("border", "light_gray"),
        ("stripe_middle", "black"),
        ("half_horizontal", "light_gray"),
        ("circle", "light_gray"),
        ("border", "black"),
    ];
    let mut s = ItemStack::new(item_id("white_banner").unwrap_or(0), 1);
    let layers: Vec<(u16, u8)> = LAYERS.iter().filter_map(|&(p, d)| Some((banner::pattern_id(p)?, banner::dye_id(d)?))).collect();
    s.set_component("banner_patterns", banner::layers_tag(&layers));
    let mut tooltip = Compound::new();
    tooltip.insert("hidden_components", Tag::List(8, vec![Tag::String("minecraft:banner_patterns".into())]));
    s.set_component("tooltip_display", Tag::Compound(tooltip));
    let mut name = Compound::new();
    name.insert("translate", Tag::String("block.minecraft.ominous_banner".into()));
    s.set_component("item_name", Tag::Compound(name));
    s.set_component("rarity", Tag::String("uncommon".into()));
    s
}

/// `ItemStack.matches(stack, ominous banner)`.
pub fn is_ominous_banner(s: &ItemStack) -> bool {
    s.count == 1 && *s == ominous_banner()
}

/// `isCaptain`: a patrol leader wearing the banner.
pub fn is_captain(m: &Mob) -> bool {
    is_leader(m) && is_ominous_banner(&m.equipment[slot::HEAD])
}

/// `Raider.finalizeSpawn` and `PatrollingMonster.finalizeSpawn`, the part before
/// `Mob.finalizeSpawn`: a natural witch never joins raids; one raider in 17 that is not
/// part of a patrol, raid or structure leads, with the banner on its head (it always
/// drops); a patrol's members patrol.
pub fn finalize(m: &mut Mob, reason: SpawnReason) {
    get_mut(m).can_join_raid = m.ty != ty::WITCH || reason != SpawnReason::Natural;
    if !matches!(reason, SpawnReason::Patrol | SpawnReason::Event | SpawnReason::Structure) && m.rng.float() < 0.06 && can_be_leader(m.ty) {
        get_mut(m).leader = true;
    }
    if is_leader(m) {
        m.set_item(slot::HEAD, ominous_banner());
        m.drop_chances[slot::HEAD] = 2.0;
    }
    if reason == SpawnReason::Patrol {
        get_mut(m).patrolling = true;
    }
}

/// `Raider.removeWhenFarAway`, `PatrollingMonster.removeWhenFarAway`: a patrol member stays
/// until it is 128 blocks from every player; raiders in a raid stay.
pub fn remove_when_far_away(m: &Mob, dist_sqr: f64) -> bool {
    if get(m).is_some_and(|r| r.raid.is_some()) {
        return false;
    }
    !is_patrolling(m) || dist_sqr > 16384.0
}

/// `Raider.requiresCustomPersistence`.
pub fn requires_persistence(m: &Mob) -> bool {
    m.leash.is_some() || get(m).is_some_and(|r| r.raid.is_some())
}

/// `AbstractIllager.canAttack`: never a baby villager.
pub fn illager_can_attack(t: &Ent) -> bool {
    !(t.has(Ent::BABY) && types::get(t.ty).is_a(base::ABSTRACTVILLAGER))
}

/// One side of an ally check, from a mob or a scene entry.
struct Side<'a> {
    ty: u16,
    uuid: uuid::Uuid,
    team: Option<&'a str>,
    player: bool,
    /// A vex's owner, and whether that is an illager on no team.
    owner: Option<uuid::Uuid>,
    illager_owned: bool,
}

/// `Evoker.considersEntityAsAlly(vex)`: its own vexes, and the vexes of illagers it is
/// allied to (any illager when neither is on a team).
fn evoker_vex(e: &Side, v: &Side) -> bool {
    e.ty == ty::EVOKER && v.ty == ty::VEX && (v.owner == Some(e.uuid) || (v.illager_owned && e.team.is_none()))
}

fn sides_allied(a: &Side, b: &Side) -> bool {
    if evoker_vex(a, b) || evoker_vex(b, a) {
        return true;
    }
    if a.team.is_some() || b.team.is_some() || a.player || b.player {
        return false;
    }
    let friend = |ty: u16| super::animal::entity_in(ty, "illager_friends");
    let illager = |ty: u16| types::get(ty).is_a(base::ABSTRACTILLAGER);
    (illager(a.ty) && friend(b.ty)) || (illager(b.ty) && friend(a.ty))
}

fn side_of_ent(e: &Ent) -> Side<'_> {
    Side { ty: e.ty, uuid: e.uuid, team: e.team.as_deref(), player: e.player, owner: e.owner, illager_owned: e.has(Ent::ILLAGER_OWNED) }
}

/// `AbstractIllager.considersEntityAsAlly` either way round (an illager and a mob of
/// `#illager_friends`, neither on a team), and evokers with vexes.
pub fn illager_allies(m: &Mob, t: &Ent) -> bool {
    let me = Side {
        ty: m.ty,
        uuid: m.uuid,
        team: m.team.as_deref(),
        player: false,
        owner: super::vex::owner_uuid(m),
        illager_owned: super::vex::owned_by_illager(m),
    };
    sides_allied(&me, &side_of_ent(t))
}

/// `Entity.isAlliedTo` between two scene entries, as far as teams, illagers and vexes go
/// (evoker fangs spare their owner's allies).
pub fn ents_allied(a: &Ent, b: &Ent) -> bool {
    if a.id == b.id {
        return true;
    }
    if let (Some(x), Some(y)) = (&a.team, &b.team) {
        if x == y {
            return true;
        }
    }
    sides_allied(&side_of_ent(a), &side_of_ent(b))
}

/// What Bedrock shows of an illager's attack, as Mojang's Bedrock server sends it (probe
/// `illager` in tools/bedrock_diff): its target, how far a crossbow's string is drawn
/// (rising 127/25 a tick, so 127 when loaded) and a ravager's bite. Called every tick.
pub fn sync_bedrock(m: &mut Mob) {
    let main = &m.equipment[slot::MAINHAND];
    let loaded = crossbow::is_crossbow(main) && !crossbow::charged(main).is_empty();
    let charge = match m.using {
        _ if loaded => 127,
        Some(u) if crossbow::is_crossbow(&m.equipment[u.slot]) => {
            let full = crossbow::charge_ticks(&m.equipment[u.slot]).max(1);
            (m.ticks_using_item() * 127 / full).clamp(0, 127) as u8
        }
        _ => 0,
    };
    // Also set by `equipment_changed`, which comes later in the tick: here the loaded pose
    // goes out in the same update as the end of drawing, as BDS sends it.
    m.data.set_charged(loaded);
    let bite = m.ty == ty::RAVAGER && super::ravager::state(m).attack > 0;
    let target = if m.alive() { m.target.unwrap_or(0) } else { 0 };
    m.data.set_attack_pose(charge, bite, target);
}

/// The goals every raider gets first (`PatrollingMonster.registerGoals`, then
/// `Raider.registerGoals`).
pub fn patrol_goals(m: &mut Mob) {
    m.ai.goals.add(4, LongDistancePatrol::new(0.7, 0.595));
    m.ai.goals.add(1, ObtainRaidLeaderBanner::default());
    m.ai.goals.add(3, PathfindToRaid { recruitment_tick: 0 });
    m.ai.goals.add(4, MoveThroughVillage::new(1.05, 1.0));
    m.ai.goals.add(5, Celebration);
}

pub fn save(r: &Raider, c: &mut Compound) {
    if let Some(p) = r.patrol_target {
        c.insert("patrol_target", Tag::IntArray(p.to_vec()));
    }
    c.insert("PatrolLeader", Tag::Byte(r.leader as i8));
    c.insert("Patrolling", Tag::Byte(r.patrolling as i8));
    c.insert("Wave", Tag::Int(r.wave));
    c.insert("CanJoinRaid", Tag::Byte(r.can_join_raid as i8));
    if let Some(id) = r.raid {
        c.insert("RaidId", Tag::Int(id));
    }
}

/// `readAdditionalSaveData`. The raid is taken as saved: the simulation lets the raider
/// back into it when it enters the world, or forgets it if the raid is gone.
pub fn load(r: &mut Raider, c: &Compound) {
    let flag = |k: &str| c.int(k).is_some_and(|v| v != 0);
    r.patrol_target = match c.get("patrol_target") {
        Some(Tag::IntArray(v)) if v.len() == 3 => Some([v[0], v[1], v[2]]),
        _ => None,
    };
    r.leader = flag("PatrolLeader");
    r.patrolling = flag("Patrolling");
    r.wave = c.int("Wave").unwrap_or(0) as i32;
    r.can_join_raid = flag("CanJoinRaid");
    r.raid = c.int("RaidId").map(|v| v as i32);
}

/// `PatrollingMonster.LongDistancePatrolGoal`: while patrolling with no target, walk ten
/// blocks at a time towards the patrol's target, side on to it; the leader then sends the
/// others along and picks a new target once within ten blocks of it. Alone, a member stops
/// patrolling. A step that cannot be walked becomes a random step and a ten-second pause.
pub struct LongDistancePatrol {
    speed: f64,
    leader_speed: f64,
    cooldown_until: i64,
}

impl LongDistancePatrol {
    pub fn new(speed: f64, leader_speed: f64) -> LongDistancePatrol {
        LongDistancePatrol { speed, leader_speed, cooldown_until: -1 }
    }

    /// `findPatrolCompanions`: patrolling monsters within 16 blocks that may join.
    fn companions(m: &Mob, cx: &Cx) -> Vec<i32> {
        let area = m.bb().inflate(16.0, 16.0, 16.0);
        let mut ids: Vec<i32> = cx
            .scene
            .near(&area)
            .filter(|e| e.id != m.id && !e.player && e.bb.intersects(&area) && types::get(e.ty).is_a(base::PATROLLINGMONSTER) && !e.has(Ent::IN_RAID))
            .map(|e| e.id)
            .collect();
        ids.sort_unstable();
        ids
    }

    /// `moveRandomly`.
    fn move_randomly(&self, m: &mut Mob, cx: &Cx) -> bool {
        let p = m.block_pos();
        let (x, z) = (p[0] - 8 + m.rng.int(16), p[2] - 8 + m.rng.int(16));
        let y = cx.view.height(HM_MOTION_BLOCKING_NO_LEAVES, x, z);
        let speed = self.speed;
        nav(m, |n, m| n.move_to(m, cx, [x as f64, y as f64, z as f64], speed))
    }
}

impl Goal for LongDistancePatrol {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let cooling = (cx.tick as i64) < self.cooldown_until;
        is_patrolling(m) && m.target.is_none() && m.controller.is_none() && patrol_target(m).is_some() && !cooling
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !nav_of(m).done() {
            return;
        }
        let leader = is_leader(m);
        let companions = Self::companions(m, cx);
        let Some(goal) = patrol_target(m) else { return };
        let center = [goal[0] as f64 + 0.5, goal[1] as f64 + 0.5, goal[2] as f64 + 0.5];
        let d2 = (0..3).map(|i| (center[i] - m.pos[i]).powi(2)).sum::<f64>();
        if is_patrolling(m) && companions.is_empty() {
            get_mut(m).patrolling = false;
        } else if leader && d2 < 100.0 {
            find_patrol_target(m);
        } else {
            // Side on to the target: the offset from it turned by 90 (radians, as vanilla's
            // `Vec3.yRot` takes them) and cut to 0.4.
            let to = [goal[0] as f64 + 0.5, goal[1] as f64, goal[2] as f64 + 0.5];
            let d = [m.pos[0] - to[0], m.pos[1] - to[1], m.pos[2] - to[2]];
            let (c, s) = (cos(90.0) as f64, sin(90.0) as f64);
            let turned = [d[0] * c + d[2] * s, d[1], d[2] * c - d[0] * s];
            let aim = [turned[0] * 0.4 + to[0], turned[1] * 0.4 + to[1], turned[2] * 0.4 + to[2]];
            let v = [aim[0] - m.pos[0], aim[1] - m.pos[1], aim[2] - m.pos[2]];
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let n = if len < 1.0E-5_f32 as f64 { [0.0; 3] } else { [v[0] / len, v[1] / len, v[2] / len] };
            let step = [n[0] * 10.0 + m.pos[0], n[1] * 10.0 + m.pos[1], n[2] * 10.0 + m.pos[2]];
            let (x, z) = (step[0].floor() as i32, step[2].floor() as i32);
            let y = cx.view.height(HM_MOTION_BLOCKING_NO_LEAVES, x, z);
            let speed = if leader { self.leader_speed } else { self.speed };
            if !nav(m, |n, m| n.move_to(m, cx, [x as f64, y as f64, z as f64], speed)) {
                self.move_randomly(m, cx);
                self.cooldown_until = cx.tick as i64 + 200;
            } else if leader {
                for id in companions {
                    cx.push(Action::PatrolTarget { id, pos: [x, y, z] });
                }
            }
        }
    }
    goal_any!();
}

/// `Raider.HoldGroundAttackGoal`: a patrol member with a target stands and watches it
/// (now and then calling out) until it comes within `radius`; then it attacks, and every
/// raider within eight blocks takes the same target and attacks too. Not when a player
/// hit it: then it fights at once.
pub struct HoldGroundAttack {
    radius_sqr: f32,
}

impl HoldGroundAttack {
    pub fn new(radius: f32) -> HoldGroundAttack {
        HoldGroundAttack { radius_sqr: radius * radius }
    }

    /// The raiders within eight blocks (`getNearbyEntities` with `shoutTargeting`).
    fn shout_to(m: &mut Mob, cx: &Cx) -> Vec<i32> {
        let area = m.bb().inflate(8.0, 8.0, 8.0);
        let cond = Targeting::non_combat().range(8.0).ignore_line_of_sight().ignore_invisibility();
        let near: Vec<Ent> = cx.scene.near(&area).filter(|e| !e.player && e.bb.intersects(&area) && types::get(e.ty).is_a(base::RAIDER)).cloned().collect();
        let mut ids: Vec<i32> = near.iter().filter(|e| cond.test(m, cx, e)).map(|e| e.id).collect();
        ids.sort_unstable();
        ids
    }
}

impl Goal for HoldGroundAttack {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let by_player = m.last_hurt_by_mob.and_then(|id| cx.scene.get(id)).is_some_and(|e| e.player);
        !in_raid(m) && is_patrolling(m) && m.target.is_some() && !m.aggressive() && !by_player
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        nav_of(m).stop();
        let target = m.target;
        for id in Self::shout_to(m, cx) {
            cx.push(Action::SetTarget { id, target });
        }
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(t) = m.target {
            for id in Self::shout_to(m, cx) {
                cx.push(Action::SetTarget { id, target: Some(t) });
                cx.push(Action::Aggressive { id });
            }
            m.set_aggressive(true);
        }
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
        if m.dist_sqr(t.pos) > self.radius_sqr as f64 {
            m.ai.look.set_with(t.eye(), 30.0, 30.0);
            if m.rng.int(50) == 0 {
                super::super::tick::play_ambient_sound(m, cx);
            }
        } else {
            m.set_aggressive(true);
        }
    }
    goal_any!();
}

// ----- raids -----

/// `Raider.aiStep`, the part before the living mob's: one that may join raids and is in
/// none looks for one within reach once a second; one in a raid with a player or an iron
/// golem as its target is never idle.
pub fn pre_ai_step(m: &mut Mob, cx: &mut Cx) {
    if !m.alive() || !can_join_raid(m) {
        return;
    }
    if in_raid(m) {
        if m.target.and_then(|t| cx.scene.get(t)).is_some_and(|t| t.player || t.ty == ty::IRON_GOLEM) {
            m.no_action_time = 0;
        }
    } else if cx.tick % 20 == 0 {
        if let Some(r) = cx.scene.raid_at(m.block_pos()).map(|r| r.id) {
            if may_join_raids(m) {
                cx.push(Action::JoinRaid { id: m.id, raid: r });
            }
        }
    }
}

/// `Raider.die`, the raid's part (before the drops, so a captain killed in a raid drops no
/// ominous bottle): it leaves the raid, and a player who killed it is a hero (the sim
/// checks that the killer is a player).
pub fn die(m: &mut Mob, cx: &mut Cx, d: &Damage) {
    let Some(r) = m.raider.as_deref_mut() else { return };
    let Some(raid) = r.raid.take() else { return };
    cx.push(Action::RaiderDied { id: m.id, raid, wave: r.wave, leader: r.leader, killer: d.attacker });
}

/// `Raider.hurtServer`: the raid's boss bar is brought up to date before the hit lands
/// (the sim does it only for an active raid).
pub fn hurt(m: &Mob, cx: &mut Cx) {
    if let Some(raid) = get(m).and_then(|r| r.raid) {
        cx.push(Action::RaiderHurt { id: m.id, raid, health: m.health });
    }
}

/// The raid it is in, by id (`getCurrentRaid`), whether or not the raid still exists.
pub fn raid_id(m: &Mob) -> Option<i32> {
    get(m).and_then(|r| r.raid)
}

/// `Raid.joinRaid` on the raider's side: in the raid with a wave, allowed to join raids,
/// and not out of it at all yet.
pub fn join(m: &mut Mob, raid: i32, wave: i32) {
    let r = get_mut(m);
    r.raid = Some(raid);
    r.wave = wave;
    r.can_join_raid = true;
    r.ticks_outside_raid = 0;
}

/// `setCurrentRaid(null)`: out of its raid (`Raid.removeFromRaid`).
pub fn leave(m: &mut Mob) {
    if let Some(r) = m.raider.as_deref_mut() {
        r.raid = None;
    }
}

/// `getTicksOutsideRaid` / `setTicksOutsideRaid`: seconds spent idle outside a village.
pub fn ticks_outside_raid(m: &Mob) -> i32 {
    get(m).map_or(0, |r| r.ticks_outside_raid)
}

pub fn set_ticks_outside_raid(m: &mut Mob, ticks: i32) {
    get_mut(m).ticks_outside_raid = ticks;
}

/// `Raid.setLeader`, on the raider: the ominous banner on its head, sure to drop.
pub fn wear_leader_banner(m: &mut Mob) {
    m.set_item(slot::HEAD, ominous_banner());
    m.drop_chances[slot::HEAD] = 2.0;
}

/// `Raider.pickUpItem` for the banner its wave lacks: whatever it wore on its head may
/// drop, it puts the banner on and leads (the sim makes it its wave's leader).
pub fn take_banner(m: &mut Mob, cx: &mut Cx, banner: ItemStack) {
    let current = m.equipment[slot::HEAD].clone();
    if !current.is_empty() && (m.rng.float() - 0.1).max(0.0) < m.drop_chances[slot::HEAD] {
        combat::drop_item(m, cx, current);
    }
    m.set_item(slot::HEAD, banner);
    wear_leader_banner(m);
    set_leader(m, true);
}

/// What the `type_specific/raider` loot predicate reads: (`hasRaid`, `isCaptain`).
pub fn loot_view(m: &Mob, cx: &Cx) -> (bool, bool) {
    (has_raid(m, cx), is_captain(m))
}

fn enchanted(name: &str, enchantment: &str, level: i32) -> ItemStack {
    let mut s = ItemStack::new(item_id(name).unwrap_or(0), 1);
    if let Some(e) = crate::game::enchant::by_key(&format!("minecraft:{enchantment}")) {
        let comp = crate::game::enchant::component_of(&s);
        let mut list = crate::game::enchant::read(&s, comp);
        crate::game::enchant::upgrade(&mut list, e.id, level);
        crate::game::enchant::write(&mut s, comp, &list);
    }
    s
}

/// `applyRaidBuffs` for a raider coming with wave `wave` of a raid whose weapons come
/// enchanted with the chance `odds`: a vindicator gets an iron axe (Sharpness I, or II after
/// the fifth wave); a pillager may get a crossbow with Quick Charge (I after the third
/// wave, II after the fifth). The other raiders get nothing.
pub fn apply_raid_buffs(m: &mut Mob, wave: i32, odds: f32) {
    match m.ty {
        ty::VINDICATOR => {
            let axe = if m.rng.float() <= odds {
                enchanted("iron_axe", "sharpness", if wave > num_groups(Difficulty::Normal) { 2 } else { 1 })
            } else {
                ItemStack::new(item_id("iron_axe").unwrap_or(0), 1)
            };
            m.set_item(slot::MAINHAND, axe);
        }
        ty::PILLAGER => {
            if m.rng.float() <= odds {
                let level = if wave > num_groups(Difficulty::Normal) {
                    2
                } else if wave > num_groups(Difficulty::Easy) {
                    1
                } else {
                    0
                };
                if level > 0 {
                    m.set_item(slot::MAINHAND, enchanted("crossbow", "quick_charge", level));
                }
            }
        }
        _ => {}
    }
}

/// `Vec3i.closerToCenterThan`.
fn closer_to_center(b: [i32; 3], p: [f64; 3], d: f64) -> bool {
    (0..3).map(|i| (b[i] as f64 + 0.5 - p[i]).powi(2)).sum::<f64>() < d * d
}

/// `Raider.ObtainRaidLeaderBannerGoal`: in a raid whose wave has lost its leader, a raider
/// that can lead goes for an ominous banner lying within its follow range (eight blocks up
/// or down) and takes it up. A banner it cannot reach is left alone for 30 seconds.
#[derive(Default)]
pub struct ObtainRaidLeaderBanner {
    /// Banners found out of reach, and until when.
    unreachable: Vec<(i32, i64)>,
    path: Option<Path>,
    banner: Option<i32>,
}

impl ObtainRaidLeaderBanner {
    /// `cannotPickUpBanner`.
    fn cannot(m: &Mob, cx: &Cx) -> bool {
        let Some(r) = raid(m, cx).filter(|r| r.active) else { return true };
        if r.is_over() || !can_be_leader(m.ty) || is_ominous_banner(&m.equipment[slot::HEAD]) {
            return true;
        }
        r.leader(wave(m)).and_then(|id| cx.scene.get(id)).is_some_and(|e| e.alive())
    }
}

impl Goal for ObtainRaidLeaderBanner {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if Self::cannot(m, cx) {
            return false;
        }
        let now = cx.tick as i64;
        let d = follow_distance(m);
        let area = m.bb().inflate(d, 8.0, d);
        let banners: Vec<(i32, [f64; 3])> = cx
            .scene
            .items_near(&area)
            .filter(|i| {
                let bb = crate::game::physics::Aabb {
                    min: [i.pos[0] - 0.125, i.pos[1], i.pos[2] - 0.125],
                    max: [i.pos[0] + 0.125, i.pos[1] + 0.25, i.pos[2] + 0.125],
                };
                !i.delayed && bb.intersects(&area) && is_ominous_banner(&i.stack)
            })
            .map(|i| (i.id, i.pos))
            .collect();
        let mut kept = Vec::new();
        for (id, at) in banners {
            let until = self.unreachable.iter().find(|u| u.0 == id).map_or(i64::MIN, |u| u.1);
            if now < until {
                kept.push((id, until));
                continue;
            }
            let path = nav(m, |n, m| n.create_path_to_entity(m, cx, at, 1));
            if let Some(p) = path.filter(|p| p.reached) {
                self.path = Some(p);
                self.banner = Some(id);
                return true;
            }
            kept.push((id, now + 600));
        }
        self.unreachable = kept;
        false
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(id) = self.banner else { return false };
        self.path.is_some() && cx.scene.items.iter().any(|i| i.id == id) && !nav_of(m).done() && !Self::cannot(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let p = self.path.clone();
        nav(m, |n, m| n.move_along(m, cx, p, 1.15));
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.path = None;
        self.banner = None;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(id) = self.banner else { return };
        if cx.scene.items.iter().find(|i| i.id == id).is_some_and(|i| m.dist_sqr(i.pos) < 1.414 * 1.414) {
            cx.push(Action::TakeRaidBanner { id: m.id, item: id });
        }
    }
    goal_any!();
}

/// `PathfindToRaidGoal`: a raider of a raid going on that is not in the village yet heads
/// for the raid's centre (15 blocks at a time), and once a second calls the raiders within
/// 16 blocks that are in no raid and may join to come along.
pub struct PathfindToRaid {
    recruitment_tick: u32,
}

impl PathfindToRaid {
    fn going(m: &Mob, cx: &Cx) -> bool {
        raid(m, cx).is_some_and(|r| r.active && !r.is_over()) && !cx.poi.is_village(m.block_pos())
    }
}

impl Goal for PathfindToRaid {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.target.is_none() && m.controller.is_none() && Self::going(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::going(m, cx)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(r) = raid(m, cx).filter(|r| r.active) else { return };
        let (raid, center) = (r.id, r.center);
        if m.age > self.recruitment_tick {
            self.recruitment_tick = m.age + 20;
            let area = m.bb().inflate(16.0, 16.0, 16.0);
            let ids: Vec<i32> = cx
                .scene
                .near(&area)
                .filter(|e| !e.player && e.bb.intersects(&area) && types::get(e.ty).is_a(base::RAIDER) && e.has(Ent::RAID_RECRUIT))
                .map(|e| e.id)
                .collect();
            for id in ids {
                cx.push(Action::JoinRaid { id, raid });
            }
        }
        if nav_of(m).done() {
            let to = [center[0] as f64 + 0.5, center[1] as f64, center[2] as f64 + 0.5];
            if let Some(p) = pos::default_towards(m, cx, 15, 4, to, std::f64::consts::FRAC_PI_2) {
                nav(m, |n, m| n.move_to(m, cx, p, 1.0));
            }
        }
    }
    goal_any!();
}

/// `Raider.RaiderMoveThroughVillageGoal`: with no target, a raider of a raid going on walks
/// to a random bed within 48 blocks it has not just been to (it remembers the last few),
/// 16 blocks at a time when it cannot go straight there.
pub struct MoveThroughVillage {
    speed: f64,
    distance: f64,
    poi: [i32; 3],
    visited: Vec<[i32; 3]>,
    stuck: bool,
}

impl MoveThroughVillage {
    pub fn new(speed: f64, distance: f64) -> MoveThroughVillage {
        MoveThroughVillage { speed, distance, poi: [0; 3], visited: Vec::new(), stuck: false }
    }
}

impl Goal for MoveThroughVillage {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.visited.len() > 2 {
            self.visited.remove(0);
        }
        if !raid(m, cx).is_some_and(|r| r.active && !r.is_over()) {
            return false;
        }
        let visited = &self.visited;
        let Some(p) = cx.poi.random(|k| k == PoiKind::Home, |p| !visited.contains(&p), Occupancy::Any, m.block_pos(), 48, &mut m.rng) else {
            return false;
        };
        self.poi = p;
        m.target.is_none()
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !nav_of(m).done() && m.target.is_none() && !closer_to_center(self.poi, m.pos, m.width() + self.distance) && !self.stuck
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.no_action_time = 0;
        let (p, speed) = (self.poi.map(|v| v as f64), self.speed);
        nav(m, |n, m| n.move_to(m, cx, p, speed));
        self.stuck = false;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if closer_to_center(self.poi, m.pos, self.distance) {
            self.visited.push(self.poi);
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !nav_of(m).done() {
            return;
        }
        let to = [self.poi[0] as f64 + 0.5, self.poi[1] as f64, self.poi[2] as f64 + 0.5];
        let next = pos::default_towards(m, cx, 16, 7, to, std::f64::consts::PI / 10.0)
            .or_else(|| pos::default_towards(m, cx, 8, 7, to, std::f64::consts::FRAC_PI_2));
        let Some(next) = next else {
            self.stuck = true;
            return;
        };
        let speed = self.speed;
        nav(m, |n, m| n.move_to(m, cx, next, speed));
    }
    goal_any!();
}

/// `Raider.getCelebrateSound`, with Bedrock's sound.
fn celebrate_sound(t: u16) -> (&'static str, &'static str) {
    match t {
        ty::PILLAGER => ("entity.pillager.celebrate", "celebrate"),
        ty::VINDICATOR => ("entity.vindicator.celebrate", "celebrate"),
        ty::EVOKER => ("entity.evoker.celebrate", "celebrate"),
        ty::ILLUSIONER => ("entity.illusioner.ambient", "ambient"),
        ty::RAVAGER => ("entity.ravager.celebrate", "celebrate"),
        _ => ("entity.witch.celebrate", "celebrate"),
    }
}

/// `Raider.RaiderCelebration`: with no target after the raid is lost, cheer now and then and
/// jump about (not while riding).
pub struct Celebration;

impl Goal for Celebration {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.alive() && m.target.is_none() && raid(m, cx).is_some_and(|r| r.is_loss())
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set_celebrating(m, true);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set_celebrating(m, false);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !m.silent && m.rng.int(reduced(100)) == 0 {
            let (java, bedrock) = celebrate_sound(m.ty);
            let volume = m.b.sound_volume(m);
            let pitch = combat::voice_pitch(m);
            combat::mob_sound(m, cx, java, bedrock, volume, pitch);
        }
        if m.vehicle.is_none() && m.rng.int(reduced(50)) == 0 {
            m.ai.jump.jump();
        }
    }
    goal_any!();
}
