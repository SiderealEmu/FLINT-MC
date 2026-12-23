//! Copper golems (vanilla `CopperGolem`, `CopperGolemAi`, `TransportItemsBetweenContainers`):
//! they carry items from copper chests to chests that hold the same, rust until they stand
//! still as statues, and are waxed and scraped like copper. What they do to chests and
//! blocks is in sim/copper_golem.rs.

use crate::game::mob::scene::Kinds;
use super::super::brain::memory::{GlobalPos, Tracker};
use super::super::brain::{self, Activity, Brain, Mem, Run, Status, Val, animal as animals, sense, tasks};
use super::super::data::Value;
use super::super::goals;
use super::super::scene::Ent;
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, combat, slot, view};
use super::animal::{BlockTag, ItemRef, ItemTag, is_shears};
use super::{Behavior, Interact, Kind, own_sound};
use crate::data::blocks::{flag, registry};
use crate::game::ItemStack;
use crate::game::collide::{self, Who};
use crate::game::gameevent::GameEvent;
use crate::game::mob::blocks::PathType;
use crate::game::physics::Aabb;
use crate::nbt::{Compound, Tag};

use Status::{Absent, Present, Registered};

pub struct CopperGolem;
pub static COPPER_GOLEM: CopperGolem = CopperGolem;

static COPPER_CHESTS: BlockTag = BlockTag::new("copper_chests");
static AXES: ItemTag = ItemTag::new("axes");
static SHEARABLE: ItemTag = ItemTag::new("shearable_from_copper_golem");
static HONEYCOMB: ItemRef = ItemRef::new("honeycomb");

/// `CopperGolemState`: what it does at a chest.
pub mod state {
    pub const IDLE: i32 = 0;
    pub const GETTING_ITEM: i32 = 1;
    pub const GETTING_NO_ITEM: i32 = 2;
    pub const DROPPING_ITEM: i32 = 3;
    pub const DROPPING_NO_ITEM: i32 = 4;
}

/// `WeatheringCopper.WeatherState`.
pub const WEATHER: [&str; 4] = ["unaffected", "exposed", "weathered", "oxidized"];
pub const OXIDIZED: i32 = 3;

/// `UNSET_WEATHERING_TICK`, `IGNORE_WEATHERING_TICK` (waxed).
const UNSET: i64 = -1;
const WAXED: i64 = -2;
/// `WEATHERING_TICK_FROM`, `WEATHERING_TICK_TO`: seven hours to a bit more.
const WEATHERING: (i32, i32) = (504_000, 552_000);
const STATUE_CHANCE: f32 = 0.0058;

/// `TARGET_INTERACTION_TIME`, and the steps of it that do something (`Action::GolemAtChest`).
pub const INTERACTION_TICKS: i32 = 60;
pub const OPEN_TICK: i32 = 1;
pub const SOUND_TICK: i32 = 9;
/// `IDLE_COOLDOWN`, `MAX_VISITED_POSITIONS`, `MAX_UNREACHABLE_POSITIONS`, and how long both
/// lists are kept.
const IDLE_COOLDOWN: i32 = 140;
const MAX_VISITED: usize = 10;
const MAX_UNREACHABLE: usize = 50;
const REMEMBERED: i64 = 6000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Travelling,
    Queuing,
    Interacting,
}

#[derive(Clone, Debug)]
pub struct State {
    /// `nextWeatheringTick`, in game time.
    next_weathering: i64,
    /// `openedChestPos`.
    pub opened: Option<[i32; 3]>,
    /// The chest it is on its way to or busy at (`TransportItemsBetweenContainers`).
    target: Option<[i32; 3]>,
    phase: Phase,
    ticks: i32,
    last_bolt: Option<i32>,
}

impl Default for State {
    fn default() -> State {
        State { next_weathering: UNSET, opened: None, target: None, phase: Phase::Travelling, ticks: 0, last_bolt: None }
    }
}

pub fn state(m: &Mob) -> Option<&State> {
    if let Kind::CopperGolem(s) = &m.kind { Some(s) } else { None }
}

pub fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::CopperGolem(_)) {
        m.kind = Kind::CopperGolem(Box::default());
    }
    let Kind::CopperGolem(s) = &mut m.kind else { unreachable!() };
    s
}

pub fn set_state(m: &mut Mob, to: i32) {
    m.data.set(meta::COPPER_GOLEM_COPPER_GOLEM_STATE, Value::Int(to));
}

/// What it does at a chest just now (`state`).
pub fn doing(m: &Mob) -> i32 {
    m.data.int(meta::COPPER_GOLEM_COPPER_GOLEM_STATE)
}

pub fn weather(m: &Mob) -> i32 {
    m.data.int(meta::COPPER_GOLEM_WEATHER_STATE)
}

pub fn set_weather(m: &mut Mob, to: i32) {
    m.data.set(meta::COPPER_GOLEM_WEATHER_STATE, Value::Int(to));
}

pub fn waxed(m: &Mob) -> bool {
    state(m).is_some_and(|s| s.next_weathering == WAXED)
}

/// The item it carries.
pub fn carried(m: &Mob) -> &ItemStack {
    &m.equipment[slot::MAINHAND]
}

/// `readyForShearing`: a poppy on its antenna.
pub fn has_flower(m: &Mob) -> bool {
    let s = &m.equipment[slot::SADDLE];
    !s.is_empty() && SHEARABLE.has(s.id)
}

/// An iron golem's gift goes on a bare antenna, to be dropped for sure.
pub fn take_flower(m: &mut Mob) {
    if m.equipment[slot::SADDLE].is_empty()
        && let Some(id) = crate::data::items::item_id("poppy")
    {
        m.set_item(slot::SADDLE, ItemStack::new(id, 1));
        m.drop_chances[slot::SADDLE] = 2.0;
    }
}

pub fn is_axe(item: &ItemStack) -> bool {
    !item.is_empty() && AXES.has(item.acts_as())
}

pub fn is_honeycomb(item: &ItemStack) -> bool {
    !item.is_empty() && HONEYCOMB.is(item.id)
}

/// `CopperGolemOxidationLevels`: its voice changes once weathered and again once oxidized.
fn voice(m: &Mob, sounds: [&'static str; 3]) -> &'static str {
    sounds[(weather(m) - 1).clamp(0, 2) as usize]
}

// ----- carrying items about -----

/// A block it takes items from (a copper chest) while its hand is empty, or brings what it
/// carries to (`isWantedBlock`).
pub fn wants(m: &Mob, block: u16) -> bool {
    if carried(m).is_empty() { COPPER_CHESTS.has(registry().block_index(block)) } else { matches!(registry().block_of(block).name, "chest" | "trapped_chest") }
}

/// The other half of a double chest (`getConnectedTargets`).
pub fn other_half(p: [i32; 3], block: u16) -> Option<[i32; 3]> {
    let (dx, dy, dz) = crate::game::place::facing_step(crate::game::place::DIR_NAMES[crate::game::place::chest_other_half(block)? as usize]);
    Some([p[0] + dx, p[1] + dy, p[2] + dz])
}

/// `ChestBlock.isChestBlockedAt`: a solid block or a sitting cat on its lid.
fn blocked(cx: &Cx, [x, y, z]: [i32; 3]) -> bool {
    let above = Aabb { min: [x as f64, y as f64 + 1.0, z as f64], max: [x as f64 + 1.0, y as f64 + 2.0, z as f64 + 1.0] };
    registry().info(cx.view.block(x, y + 1, z)).has(flag::CONDUCTOR)
        || cx.scene.near_of(&above, Kinds::One(ty::CAT)).any(|e| e.ty == ty::CAT && e.has(Ent::SITTING) && e.bb.intersects(&above))
}

/// `isAnotherMobInteractingWithTarget`: someone has the lid of either half open.
fn in_use(cx: &Cx, p: [i32; 3]) -> bool {
    let open = cx.scene.open();
    open.contains(&p) || other_half(p, cx.view.block(p[0], p[1], p[2])).is_some_and(|q| open.contains(&q))
}

/// The middle of its box if it stood at `at` (`setMiddleYPosition`).
fn middle(m: &Mob, at: [f64; 3]) -> [f64; 3] {
    [at[0], at[1] + m.height() / 2.0, at[2]]
}

/// `isWithinTargetDistance`: its box around `from` touches the chest's, grown by
/// `distance` to the sides and half a block up and down.
fn within(m: &Mob, cx: &Cx, p: [i32; 3], distance: f64, from: [f64; 3]) -> bool {
    let shape = collide::boxes(cx.view.block(p[0], p[1], p[2]), p, &Who::NONE);
    if shape.is_empty() {
        return false;
    }
    let grow = [distance, 0.5, distance];
    let size = [m.width() / 2.0, m.height() / 2.0, m.width() / 2.0];
    (0..3).all(|i| {
        let lo = shape.iter().map(|b| b[i]).fold(f32::MAX, f32::min) as f64 + p[i] as f64 - grow[i];
        let hi = shape.iter().map(|b| b[i + 3]).fold(f32::MIN, f32::max) as f64 + p[i] as f64 + grow[i];
        lo < from[i] + size[i] && hi > from[i] - size[i]
    })
}

/// `getInteractionRange`.
fn reach(m: &Mob) -> f64 {
    if m.ai.nav.path.as_ref().is_some_and(|p| p.done()) { 1.0 } else { 0.5 }
}

/// `canSeeAnyTargetSide`.
fn sees_a_side(cx: &Cx, p: [i32; 3], from: [f64; 3]) -> bool {
    let center = p.map(|v| v as f64 + 0.5);
    (0..6).any(|i| {
        let mut side = center;
        side[i / 2] += if i % 2 == 0 { -0.5 } else { 0.5 };
        view::clip(cx.view, from, side, false).is_some_and(|(_, hit)| hit == p)
    })
}

/// `hasValidTravellingPath`: from the end of its way it could reach and see the chest.
fn can_get_there(m: &mut Mob, cx: &Cx, p: [i32; 3]) -> bool {
    let path = match m.ai.nav.path.clone() {
        Some(path) => Some(path),
        None => goals::nav(m, |n, m| n.create_path(m, cx, p, 0)),
    };
    let end = path.as_ref().and_then(|p| p.end()).map(|n| [n.x as f64 + 0.5, n.y as f64, n.z as f64 + 0.5]);
    let from = middle(m, end.unwrap_or(m.pos));
    let reaches = within(m, cx, p, reach(m), from);
    (path.is_none() && !reaches) || (reaches && sees_a_side(cx, p, from))
}

/// `stopTargetingCurrentTarget`.
fn drop_target(m: &mut Mob) {
    let s = st(m);
    (s.ticks, s.target) = (0, None);
    m.ai.nav.stop();
    m.ai.mind.erase(Mem::WalkTarget);
}

/// `onStartTravelling`: it lets go of the chest.
fn set_off(m: &mut Mob) {
    let s = st(m);
    (s.opened, s.phase, s.ticks) = (None, Phase::Travelling, 0);
    set_state(m, state::IDLE);
}

fn walk_on(m: &mut Mob, p: [i32; 3]) {
    tasks::set_walk_and_look(m, Tracker::block(p), 1.0, 0);
}

fn stand_still(m: &mut Mob) {
    m.ai.nav.stop();
    (m.xxa, m.yya, m.speed) = (0.0, 0.0, 0.0);
    (m.vel[0], m.vel[2]) = (0.0, 0.0);
}

/// `enterCooldownAfterNoMatchingTargetFound`.
fn rest(m: &mut Mob) {
    drop_target(m);
    set_off(m);
    m.ai.mind.set(Mem::TransportItemsCooldownTicks, Val::Int(IDLE_COOLDOWN));
    m.ai.mind.erase(Mem::VisitedBlockPositions);
    m.ai.mind.erase(Mem::UnreachableTransportBlockPositions);
}

/// `clearMemoriesAfterMatchingTargetFound`: it took or put something down, and may go
/// anywhere again.
pub fn succeeded(m: &mut Mob) {
    m.ai.mind.erase(Mem::VisitedBlockPositions);
    m.ai.mind.erase(Mem::UnreachableTransportBlockPositions);
}

/// Whether it has been at a chest lately or could not get there (`isPositionAlreadyVisited`).
pub fn been_to(m: &Mob, dim: &str, p: [i32; 3]) -> bool {
    let holds = |mem| m.ai.mind.globals(mem).iter().any(|(d, at)| *at == p && **d == *dim);
    holds(Mem::VisitedBlockPositions) || holds(Mem::UnreachableTransportBlockPositions)
}

/// The end of the search for a chest (`updateInvalidTarget`, `setVisitedBlockPos`): the one
/// found, or none.
pub fn found_chest(m: &mut Mob, dim: &str, found: Option<[i32; 3]>) {
    let Some(p) = found else { return rest(m) };
    st(m).target = Some(p);
    set_off(m);
    let mut list = m.ai.mind.globals(Mem::VisitedBlockPositions).to_vec();
    if !list.iter().any(|(d, at)| *at == p && **d == *dim) {
        list.push((dim.into(), p));
    }
    if list.len() > MAX_VISITED {
        return rest(m);
    }
    m.ai.mind.set_for(Mem::VisitedBlockPositions, Val::Globals(list), REMEMBERED);
}

/// `markVisitedBlockPosAsUnreachable`.
fn cannot_reach(m: &mut Mob, cx: &Cx, p: [i32; 3]) {
    let mut visited: Vec<GlobalPos> = m.ai.mind.globals(Mem::VisitedBlockPositions).to_vec();
    visited.retain(|(d, at)| *at != p || **d != *cx.dim.name);
    let mut list: Vec<GlobalPos> = m.ai.mind.globals(Mem::UnreachableTransportBlockPositions).to_vec();
    if !list.iter().any(|(d, at)| *at == p && **d == *cx.dim.name) {
        list.push((cx.dim.name.into(), p));
    }
    if list.len() > MAX_UNREACHABLE {
        return rest(m);
    }
    m.ai.mind.set_for(Mem::VisitedBlockPositions, Val::Globals(visited), REMEMBERED);
    m.ai.mind.set_for(Mem::UnreachableTransportBlockPositions, Val::Globals(list), REMEMBERED);
}

/// `TransportItemsBetweenContainers`.
#[derive(Clone)]
struct Transport;

impl Transport {
    /// `hasValidTarget`.
    fn valid(&self, m: &mut Mob, cx: &Cx) -> bool {
        let s = st(m);
        let (Some(p), phase) = (s.target, s.phase) else { return false };
        if !wants(m, cx.view.block(p[0], p[1], p[2])) || blocked(cx, p) {
            return false;
        }
        if phase != Phase::Travelling || can_get_there(m, cx, p) {
            return true;
        }
        cannot_reach(m, cx, p);
        false
    }

    /// `onTravelToTarget`.
    fn travel(&self, m: &mut Mob, cx: &mut Cx, p: [i32; 3]) {
        let here = middle(m, m.pos);
        if within(m, cx, p, 3.0, here) && in_use(cx, p) {
            stand_still(m);
            st(m).phase = Phase::Queuing;
        } else if within(m, cx, p, reach(m), here) {
            st(m).phase = Phase::Interacting;
        } else {
            walk_on(m, p);
        }
    }

    /// `onReachedTarget`: a second to open the chest, look and close it again.
    fn at_chest(&self, m: &mut Mob, cx: &mut Cx, p: [i32; 3]) {
        if !within(m, cx, p, 2.0, middle(m, m.pos)) {
            return set_off(m);
        }
        st(m).ticks += 1;
        let tick = st(m).ticks;
        m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::block(p)));
        stand_still(m);
        if matches!(tick, OPEN_TICK | SOUND_TICK) || tick >= INTERACTION_TICKS {
            cx.push(Action::GolemAtChest { id: m.id, pos: p, tick });
        }
        if tick >= INTERACTION_TICKS {
            drop_target(m);
            set_off(m);
        }
    }
}

impl Run for Transport {
    fn conds(&self) -> &[(Mem, Status)] {
        &[
            (Mem::VisitedBlockPositions, Registered),
            (Mem::UnreachableTransportBlockPositions, Registered),
            (Mem::TransportItemsCooldownTicks, Absent),
            (Mem::IsPanicking, Absent),
        ]
    }
    fn times_out(&self) -> bool {
        false
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.leash.is_none()
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.ai.mind.has(Mem::TransportItemsCooldownTicks) && !m.ai.mind.has(Mem::IsPanicking) && m.leash.is_none()
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.nav.below_surface = true;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set_off(m);
        m.ai.nav.below_surface = false;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !self.valid(m, cx) {
            // `updateInvalidTarget`: the simulation looks for another (`found_chest`).
            drop_target(m);
            cx.push(Action::GolemSeeksChest { id: m.id });
            return;
        }
        let Some(p) = st(m).target else { return };
        if st(m).phase == Phase::Queuing && !in_use(cx, p) {
            st(m).phase = Phase::Travelling;
            walk_on(m, p);
        }
        if st(m).phase == Phase::Travelling {
            self.travel(m, cx, p);
        }
        if st(m).phase == Phase::Interacting {
            self.at_chest(m, cx, p);
        }
    }
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::HurtBy);
    b.activity(
        Activity::Core,
        0,
        vec![
            animals::AnimalPanic::new(1.5).task(),
            tasks::look_at_target_sink(45, 90),
            tasks::move_to_target_sink(),
            tasks::interact_with_door(),
            animals::count_down(Mem::GazeCooldownTicks),
            animals::count_down(Mem::TransportItemsCooldownTicks),
        ],
    );
    b.activity_with(
        Activity::Idle,
        vec![
            (0, brain::timed(Transport)),
            (1, tasks::look_at_entity_sometimes_if(6.0, (40, 80), |e| e.player)),
            (
                2,
                brain::run_one_if(
                    &[(Mem::WalkTarget, Absent), (Mem::TransportItemsCooldownTicks, Present)],
                    vec![(tasks::random_stroll_within(1.0, 2, 2), 1), (brain::do_nothing(30, 60), 1)],
                ),
            ),
        ],
        &[],
        &[],
    );
    b.install(m);
    let wait = 60 + m.rng.int(40);
    m.ai.mind.set(Mem::TransportItemsCooldownTicks, Val::Int(wait));
}

// ----- rust and wax -----

/// `updateWeathering`.
fn rust(m: &mut Mob, cx: &mut Cx) {
    let now = cx.tick as i64;
    let next = st(m).next_weathering;
    if next == WAXED {
        return;
    }
    if next == UNSET {
        st(m).next_weathering = now + m.rng.range(WEATHERING.0, WEATHERING.1) as i64;
        return;
    }
    let before = weather(m);
    if now >= next && before != OXIDIZED {
        set_weather(m, before + 1);
        st(m).next_weathering = if before + 1 == OXIDIZED { 0 } else { next + m.rng.range(WEATHERING.0, WEATHERING.1) as i64 };
    }
    // `canTurnToStatue`
    if before == OXIDIZED {
        let p = m.block_pos();
        if registry().info(cx.view.block(p[0], p[1], p[2])).has(flag::AIR) && m.rng.float() <= STATUE_CHANCE {
            cx.push(Action::GolemBecomesStatue { id: m.id });
        }
    }
}

/// One layer of rust comes off.
fn scraped(m: &mut Mob) {
    st(m).next_weathering = UNSET;
    let now = weather(m);
    set_weather(m, now - 1);
}

impl Behavior for CopperGolem {
    fn create(&self, m: &mut Mob) {
        m.ai.nav.can_open_doors = true;
        m.persistent = true;
        m.ai.set_malus(PathType::FireInNeighbor, 16.0);
        m.ai.set_malus(PathType::DamagingInNeighbor, 16.0);
        m.ai.set_malus(PathType::Fire, -1.0);
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.nav.required_len = 48.0;
        make_brain(m);
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Idle]);
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        rust(m, cx);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut super::super::spawn::Group) {
        cx.push(own_sound(m, "entity.copper_golem.spawn", "spawn", 1.0, 1.0));
        super::super::spawn::finalize_base(m, cx, group);
    }
    fn took_damage(&self, m: &mut Mob, _cx: &mut Cx, _d: &Damage) {
        set_state(m, state::IDLE);
    }
    fn thunder_hit(&self, m: &mut Mob, _cx: &mut Cx, bolt: i32) -> bool {
        if st(m).last_bolt != Some(bolt) {
            st(m).last_bolt = Some(bolt);
            if weather(m) > 0 && !waxed(m) {
                scraped(m);
            }
        }
        false
    }
    fn shear(&self, m: &mut Mob, cx: &mut Cx, source: u8, _tool: &ItemStack) -> bool {
        if !has_flower(m) {
            return false;
        }
        cx.push(Action::SoundFrom {
            id: m.id,
            java: "entity.copper_golem.shear",
            bedrock: "shear",
            pos: m.pos,
            volume: 1.0,
            pitch: 1.0,
            source,
            mob: Some((m.ty, false)),
            except: None,
        });
        let stack = std::mem::take(&mut m.equipment[slot::SADDLE]);
        m.set_item(slot::SADDLE, ItemStack::EMPTY);
        cx.push(Action::DropItem { pos: [m.pos[0], m.pos[1] + 1.5, m.pos[2]], stack, vel: None });
        true
    }
    /// An empty hand takes what it carries, shears its flower; honeycomb waxes it, and an
    /// axe takes off the wax, then the rust.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if item.is_empty() && !carried(m).is_empty() {
            let stack = carried(m).clone();
            tasks::throw_item(m, cx, stack, player.pos);
            m.set_item(slot::MAINHAND, ItemStack::EMPTY);
            return Interact::Success;
        }
        if !item.is_empty() && is_shears(item.id) && self.shear(m, cx, 7, item) {
            cx.push(Action::GameEvent { event: GameEvent::Shear, pos: m.pos, by: Some(player.id), state: None });
            return Interact::Damage(1);
        }
        let pos = m.block_pos();
        let at = pos.map(|v| v as f64 + 0.5);
        if is_honeycomb(item) && !waxed(m) {
            cx.push(Action::LevelEvent { pos, java: 3003, bedrock: 2030, data: 0 });
            cx.push(Action::Sound {
                java: "item.honeycomb.wax_on",
                bedrock: "copper.wax.on",
                pos: at,
                volume: 1.0,
                pitch: 1.0,
                source: 4,
                mob: None,
                block: 0,
            });
            st(m).next_weathering = WAXED;
            let mut left = item.clone();
            left.shrink(1);
            return Interact::Consume(left);
        }
        if is_axe(item) && (waxed(m) || weather(m) > 0) {
            cx.push(own_sound(m, "item.axe.scrape", if waxed(m) { "copper.wax.off" } else { "scrape" }, 1.0, 1.0));
            if waxed(m) {
                cx.push(Action::LevelEvent { pos, java: 3004, bedrock: 2031, data: 0 });
                st(m).next_weathering = UNSET;
            } else {
                cx.push(Action::LevelEvent { pos, java: 3005, bedrock: 2032, data: 0 });
                scraped(m);
            }
            return Interact::Damage(1);
        }
        Interact::Pass
    }
    fn ambient_sound(&self, _m: &mut Mob) -> (&'static str, &'static str) {
        ("", "")
    }
    /// `AbstractGolem.removeWhenFarAway`.
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (voice(m, ["entity.copper_golem.hurt", "entity.copper_golem_weathered.hurt", "entity.copper_golem_oxidized.hurt"]), "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (voice(m, ["entity.copper_golem.death", "entity.copper_golem_weathered.death", "entity.copper_golem_oxidized.death"]), "death")
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], _state: u16) {
        let java = voice(m, ["entity.copper_golem.step", "entity.copper_golem_weathered.step", "entity.copper_golem_oxidized.step"]);
        combat::mob_sound(m, cx, java, "step", 1.0, 1.0);
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("next_weather_age", Tag::Long(state(m).map_or(UNSET, |s| s.next_weathering)));
        c.insert("weather_state", Tag::String(WEATHER[weather(m).clamp(0, 3) as usize].into()));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        st(m).next_weathering = c.get("next_weather_age").and_then(Tag::as_i64).unwrap_or(UNSET);
        let saved = c.str("weather_state").and_then(|s| WEATHER.iter().position(|n| *n == s)).unwrap_or(0);
        set_weather(m, saved as i32);
    }
}
