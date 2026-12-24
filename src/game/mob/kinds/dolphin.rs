//! Dolphins (vanilla `Dolphin`): they leap out of the water, swim along with players (who
//! gain Dolphin's Grace) and boats, toss dropped items around, come up for air, dry out on
//! land, and lead whoever feeds them a fish to a shipwreck or an ocean ruin.

use super::super::combat;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::goals::basic::{LookAtPlayer, RandomLookAround};
use super::super::goals::combat::{AvoidEntity, MeleeAttack};
use super::super::goals::target::HurtByTarget;
use super::super::goals::water::{BreathAir, FollowRiddenEntity, TryFindWater, facing, is_guardian, random_swimming};
use super::super::goals::{Targeting, nav, nav_of, pos};
use super::super::nav::{LookKind, MoveKind, NavKind};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{base, meta};
use super::super::{Action, Cx, DEG, Damage, HitSound, Mob, OnHit, blocks, cos, fluid, motion, pickup, sin, slot};
use super::animal::{BlockTag, ItemTag, age_up, ageable_interact, baby_dims, can_age_up, speed_up_seconds, use_item};
use super::{Behavior, Interact, Kind, water};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::effect::{self, Effect};
use crate::game::{DamageKind, ItemStack};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// `TOTAL_AIR_SUPPLY` and `TOTAL_MOISTNESS_LEVEL`.
const AIR: i32 = 4800;
const MOIST: i32 = 2400;

pub static FISHES: ItemTag = ItemTag::new("fishes");
static BLOCKS_JUMP: BlockTag = BlockTag::new("blocks_dolphin_jump");

/// What a dolphin keeps between ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// `treasurePos`: the wreck or ruin it leads to.
    pub treasure: Option<[i32; 3]>,
    /// The search for it came up empty.
    nothing_found: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Dolphin(_)) {
        m.kind = Kind::Dolphin(State::default());
    }
    match &mut m.kind {
        Kind::Dolphin(s) => s,
        _ => unreachable!(),
    }
}

/// What the search a dolphin asked for (`Action::FindTreasure`) found.
pub fn treasure_found(m: &mut Mob, at: Option<[i32; 3]>) {
    let s = st(m);
    match at {
        Some(p) => s.treasure = Some(p),
        None => s.nothing_found = true,
    }
}

fn got_fish(m: &Mob) -> bool {
    m.data.bool(meta::DOLPHIN_GOT_FISH)
}

fn is_water(cx: &Cx, p: [i32; 3]) -> bool {
    fluid::of(cx.view.block(p[0], p[1], p[2])).is_water()
}

fn cell(p: [f64; 3]) -> [i32; 3] {
    p.map(|a| a.floor() as i32)
}

/// `Dolphin.closeToNextPos`: nearly where it was last heading.
fn close_to_next(m: &mut Mob) -> bool {
    let at = m.pos;
    nav_of(m).target_pos().is_some_and(|t| centre_within(t, at, 12.0))
}

/// `Vec3i.closerToCenterThan`.
fn centre_within(p: [i32; 3], at: [f64; 3], r: f64) -> bool {
    (0..3).map(|i| (p[i] as f64 + 0.5 - at[i]).powi(2)).sum::<f64>() < r * r
}

/// `DolphinSwimToTreasureGoal`.
#[derive(Clone)]
struct LeadToTreasure {
    stuck: bool,
}

impl LeadToTreasure {
    /// Within four blocks of it, whatever the depth.
    fn there(m: &mut Mob) -> bool {
        let (at, y) = (m.pos, m.pos[1].floor() as i32);
        st(m).treasure.is_some_and(|t| centre_within([t[0], y, t[2]], at, 4.0))
    }
}

impl Goal for LeadToTreasure {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn interruptible(&self) -> bool {
        false
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        got_fish(m) && m.air >= 100
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        self.stuck |= st(m).nothing_found;
        st(m).treasure.is_some() && !LeadToTreasure::there(m) && !self.stuck && m.air >= 100
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.stuck = false;
        st(m).nothing_found = false;
        nav_of(m).stop();
        cx.push(Action::FindTreasure { id: m.id });
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if st(m).treasure.is_none() || LeadToTreasure::there(m) || self.stuck {
            m.data.set_bool(meta::DOLPHIN_GOT_FISH, false);
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = st(m).treasure else { return };
        if !close_to_next(m) && !nav_of(m).done() {
            return;
        }
        let to = [t[0] as f64 + 0.5, t[1] as f64 + 0.5, t[2] as f64 + 0.5];
        let (narrow, wide) = ((std::f32::consts::PI / 8.0) as f64, (std::f32::consts::PI / 2.0) as f64);
        let mut next = pos::default_towards(m, cx, 16, 1, to, narrow).or_else(|| pos::default_towards(m, cx, 8, 4, to, wide));
        if let Some(p) = next.map(cell) {
            if !is_water(cx, p) || !blocks::pathfindable_water(cx.view.block(p[0], p[1], p[2])) {
                next = pos::default_towards(m, cx, 8, 5, to, wide);
            }
        }
        let Some(next) = next else {
            self.stuck = true;
            return;
        };
        m.ai.look.set_with(next, 21.0, 1.0);
        nav(m, |n, m| n.move_to(m, cx, next, 1.3));
        if m.rng.int(adjusted(self, 80)) == 0 {
            cx.push(Action::EntityEvent { id: m.id, event: 38 });
        }
    }
    goal_any!();
}

/// `DolphinSwimWithPlayerGoal`.
#[derive(Clone)]
struct SwimWithPlayer {
    player: Option<i32>,
}

impl SwimWithPlayer {
    fn grace(m: &Mob, cx: &mut Cx, player: i32) {
        cx.push(Action::AddEffect { target: player, effect: Effect::new(effect::DOLPHINS_GRACE, 100, 0), source: Some(m.id) });
    }
    fn get(&self, cx: &Cx) -> Option<Ent> {
        self.player.and_then(|id| cx.scene.get(id)).cloned()
    }
}

impl Goal for SwimWithPlayer {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let near = Targeting::non_combat().range(10.0).ignore_line_of_sight();
        let scene = cx.scene;
        let at = m.pos;
        let p = scene.nearest_player(at, -1.0, |p| near.test(m, cx, p));
        self.player = p.map(|p| p.id);
        p.is_some_and(|p| p.has(Ent::SWIMMING) && m.target != Some(p.id))
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.get(cx).is_some_and(|p| p.has(Ent::SWIMMING) && m.dist_sqr(p.pos) < 256.0)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(p) = self.player {
            SwimWithPlayer::grace(m, cx, p);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.player = None;
        nav_of(m).stop();
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = self.get(cx) else { return };
        m.ai.look.set_with(p.eye(), 21.0, 1.0);
        if m.dist_sqr(p.pos) < 6.25 {
            nav_of(m).stop();
        } else {
            nav(m, |n, m| n.move_to_entity(m, cx, p.pos, 4.0));
        }
        if p.has(Ent::SWIMMING) && m.rng.int(6) == 0 {
            SwimWithPlayer::grace(m, cx, p.id);
        }
    }
    goal_any!();
}

/// `DolphinJumpGoal`: a leap where the water ahead is open to the sky.
#[derive(Clone)]
struct Leap {
    breached: bool,
}

impl Goal for Leap {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn interruptible(&self) -> bool {
        false
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.rng.int(reduced(10)) != 0 {
            return false;
        }
        let (d, p) = (facing(m.yaw), m.block_pos());
        [0, 1, 4, 5, 6, 7].iter().all(|i| {
            let at = |y: i32| cx.view.block(p[0] + d[0] * i, p[1] + y, p[2] + d[1] * i);
            let air = |s: u16| registry().info(s).has(bflag::AIR);
            fluid::of(at(0)).is_water() && !BLOCKS_JUMP.has(registry().block_index(at(0))) && air(at(1)) && air(at(2))
        })
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        let yd = m.vel[1];
        (yd * yd >= 0.03_f32 as f64 || m.pitch == 0.0 || m.pitch.abs() >= 10.0 || !m.in_water()) && !m.on_ground
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        let d = facing(m.yaw);
        m.vel = [m.vel[0] + d[0] as f64 * 0.6, m.vel[1] + 0.7, m.vel[2] + d[1] as f64 * 0.6];
        nav_of(m).stop();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.pitch = 0.0;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        // `breached` is never put back in vanilla either: only its first leap is heard.
        if !self.breached && is_water(cx, m.block_pos()) {
            self.breached = true;
            combat::mob_sound(m, cx, "entity.dolphin.jump", "jump", 1.0, 1.0);
        }
        let v = m.vel;
        if v[1] * v[1] < 0.03_f32 as f64 && m.pitch != 0.0 {
            m.pitch += 0.2 * super::super::wrap_degrees(-m.pitch);
        } else if (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() > 1.0e-5_f32 as f64 {
            let along = (v[0] * v[0] + v[2] * v[2]).sqrt();
            m.pitch = ((-v[1]).atan2(along) * (180.0 / std::f32::consts::PI) as f64) as f32;
        }
    }
    goal_any!();
}

/// The first dropped item in the water within eight blocks (`ALLOWED_ITEMS`).
fn toy(m: &Mob, cx: &Cx) -> Option<[f64; 3]> {
    cx.scene.items_near(&m.bb().inflate(8.0, 8.0, 8.0)).find(|i| !i.delayed && is_water(cx, cell(i.pos))).map(|i| i.pos)
}

/// `ItemGoal.dropItem`: toss what it holds in its mouth ahead.
fn toss(m: &mut Mob, cx: &mut Cx) -> bool {
    if m.equipment[slot::MAINHAND].is_empty() {
        return false;
    }
    let stack = m.equipment[slot::MAINHAND].clone();
    let dir = m.rng.float() * std::f32::consts::TAU;
    let spread = 0.02 * m.rng.float();
    let (yaw, pitch) = (m.yaw * DEG, m.pitch * DEG);
    let vel =
        [(0.3 * -sin(yaw) * cos(pitch) + cos(dir) * spread) as f64, (0.3 * sin(pitch) * 1.5) as f64, (0.3 * cos(yaw) * cos(pitch) + sin(dir) * spread) as f64];
    let y = m.eye()[1] - 0.3_f32 as f64;
    cx.push(Action::TossItem { pos: [m.pos[0], y, m.pos[2]], stack, vel, delay: 40, by: m.uuid });
    pickup::set_slot(m, cx, slot::MAINHAND, ItemStack::EMPTY);
    true
}

/// `MoveToItemGoal`.
#[derive(Clone)]
struct ChaseItem {
    cooldown: i32,
}

impl Goal for ChaseItem {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.cooldown <= m.age as i32 && toy(m, cx).is_some()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(p) = toy(m, cx) {
            nav(m, |n, m| n.move_to_entity(m, cx, p, 1.2_f32 as f64));
            combat::mob_sound(m, cx, "entity.dolphin.play", "play", 1.0, 1.0);
        }
        self.cooldown = 0;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if toss(m, cx) {
            self.cooldown = m.age as i32 + m.rng.int(100);
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(p) = toy(m, cx) {
            nav(m, |n, m| n.move_to_entity(m, cx, p, 1.2_f32 as f64));
        }
    }
    goal_any!();
}

/// `PlayWithItemsGoal`.
#[derive(Clone)]
struct TossItem;

impl Goal for TossItem {
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.equipment[slot::MAINHAND].is_empty()
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        toss(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        toss(m, cx);
    }
    goal_any!();
}

pub struct Dolphin;
pub static DOLPHIN: Dolphin = Dolphin;

impl Behavior for Dolphin {
    fn create(&self, m: &mut Mob) {
        water::at_home_in_water(m);
        m.ai.mover.kind = MoveKind::SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water: 0.02, outside: 0.1, gravity: true };
        m.ai.look.kind = LookKind::SmoothSwimming(10);
        m.can_pick_up_loot = true;
        m.data.set_int(meta::DOLPHIN_MOISTNESS_LEVEL, MOIST);
        motion::set_air(m, AIR);
        st(m);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        motion::set_air(m, AIR);
        m.pitch = 0.0;
        if !group.started {
            *group = Group::ageable(true, 0.1);
        }
        finalize_base(m, cx, group);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(0, BreathAir);
        m.ai.goals.add(0, TryFindWater);
        m.ai.goals.add(1, LeadToTreasure { stuck: false });
        m.ai.goals.add(2, SwimWithPlayer { player: None });
        m.ai.goals.add(4, random_swimming(1.0, 10));
        m.ai.goals.add(4, RandomLookAround::new());
        m.ai.goals.add(5, LookAtPlayer::players(6.0));
        m.ai.goals.add(5, Leap { breached: false });
        m.ai.goals.add(6, MeleeAttack::new(1.2_f32 as f64, true));
        m.ai.goals.add(7, ChaseItem { cooldown: 0 });
        m.ai.goals.add(8, TossItem);
        m.ai.goals.add(8, FollowRiddenEntity::new(base::ABSTRACTBOAT));
        m.ai.goals.add(8, FollowRiddenEntity::new(base::ABSTRACTNAUTILUS));
        m.ai.goals.add(9, AvoidEntity::new(|_, _, e| is_guardian(e.ty), 8.0, 1.0, 1.0));
        m.ai.targets.add(1, HurtByTarget::new().ignoring(is_guardian).alert_others());
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Water
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (m.t.width * 0.65, m.t.height * 0.65, 0.09375))
    }
    fn max_head_x_rot(&self, _m: &Mob) -> i32 {
        1
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        1
    }
    fn max_air(&self, _m: &Mob) -> i32 {
        AIR
    }
    fn increase_air(&self, _m: &Mob, _air: i32) -> i32 {
        AIR
    }
    /// It breathes air: the usual drowning does the rest.
    fn handle_air_supply(&self, _m: &mut Mob, _cx: &mut Cx, _before: i32) {}
    fn can_attack(&self, m: &Mob, _target: &Ent) -> bool {
        !m.is_baby()
    }
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        let sound = (!m.silent).then(|| HitSound {
            java: "entity.dolphin.attack",
            bedrock: "attack",
            pos: m.pos,
            volume: 1.0,
            pitch: 1.0,
            source: m.b.sound_source(m),
            mob: Some((m.ty, m.is_baby())),
        });
        combat::do_hurt_target_then(m, cx, target, OnHit { sound, ..OnHit::default() });
    }
    fn pick_up_item(&self, m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
        if m.equipment[slot::MAINHAND].is_empty() {
            let taken = std::mem::replace(stack, ItemStack::EMPTY);
            pickup::set_slot_and_drop_when_killed(m, cx, slot::MAINHAND, taken);
        }
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let (speed, sink) = (m.speed, m.target.is_none());
        water::swim(m, cx, input, speed, sink)
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.no_ai {
            motion::set_air(m, AIR);
            return;
        }
        if motion::in_water_or_rain(m, cx) {
            m.data.set_int(meta::DOLPHIN_MOISTNESS_LEVEL, MOIST);
            return;
        }
        let left = m.data.int(meta::DOLPHIN_MOISTNESS_LEVEL) - 1;
        m.data.set_int(meta::DOLPHIN_MOISTNESS_LEVEL, left);
        if left <= 0 {
            combat::hurt(m, cx, Damage::of(DamageKind::DryOut), 1.0);
        }
        if m.on_ground {
            water::flop(m, 0.2, 0.5);
            m.yaw = m.rng.float() * 360.0;
        }
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if item.is_empty() || !FISHES.has(item.id) {
            return ageable_interact(m, cx, player, item);
        }
        combat::mob_sound(m, cx, "entity.dolphin.eat", "eat", 1.0, 1.0);
        if can_age_up(m) {
            let seconds = speed_up_seconds(-m.baby_age);
            age_up(m, seconds, true);
        } else {
            m.data.set_bool(meta::DOLPHIN_GOT_FISH, true);
        }
        Interact::Consume(use_item(item, player))
    }
    fn eats(&self, _m: &Mob, item: &ItemStack) -> bool {
        FISHES.has(item.id)
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if m.in_water() { ("entity.dolphin.ambient_water", "ambient.in.water") } else { ("entity.dolphin.ambient", "ambient") }
    }
    fn splash_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.dolphin.splash", "splash")
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("GotFish", Tag::Byte(got_fish(m) as i8));
        c.insert("Moistness", Tag::Int(m.data.int(meta::DOLPHIN_MOISTNESS_LEVEL)));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        m.data.set_bool(meta::DOLPHIN_GOT_FISH, c.flag("GotFish"));
        m.data.set_int(meta::DOLPHIN_MOISTNESS_LEVEL, c.int("Moistness").unwrap_or(MOIST as i64) as i32);
    }
}
