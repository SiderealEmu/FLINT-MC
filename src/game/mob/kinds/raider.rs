//! What raiders share (vanilla `PatrollingMonster`, `Raider`, `AbstractIllager`): pillagers,
//! vindicators, evokers, illusioners, ravagers and witches.
//!
//! Patrols walk a long way behind a leader that carries the ominous banner: the leader
//! picks a spot up to 500 blocks off and leads the others there in ten-block steps, side
//! on to the line between them; a patrol member left alone stops patrolling. A patrol that
//! spots a target waits until it is within ten blocks (unless a player hit one of them)
//! and then calls every raider within eight blocks to the fight. Illagers leave baby
//! villagers alone and count the mobs in `#illager_friends` as friends. Raids come later.

use super::super::crossbow;
use super::super::goal::{Goal, flag};
use super::super::goals::{Targeting, nav, nav_of};
use super::super::scene::Ent;
use super::super::types_gen::{base, id as ty};
use super::super::view::HM_MOTION_BLOCKING_NO_LEAVES;
use super::super::{Action, Cx, Mob, SpawnReason, cos, sin, slot, types};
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

/// `hasActiveRaid` (raids are not in yet: never).
pub fn in_raid(m: &Mob) -> bool {
    get(m).is_some_and(|r| r.raid.is_some())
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

/// `canBeLeader`: ravagers never lead.
pub fn can_be_leader(ty: u16) -> bool {
    ty != ty::RAVAGER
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

/// The goals every patrolling monster gets first (`PatrollingMonster.registerGoals`).
pub fn patrol_goals(m: &mut Mob) {
    m.ai.goals.add(4, LongDistancePatrol::new(0.7, 0.595));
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
    r.raid = None;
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
