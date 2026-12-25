//! Drowned (vanilla `Drowned`): zombies of the water. They path through water as easily as
//! over land, swim after targets that are in the water (rising towards higher ones), throw
//! tridents when they hold one, keep to the water by day and come up onto beaches at night.
//! By day they only go for targets in the water. They spawn with tridents or fishing rods
//! (rarely) and sometimes a nautilus shell, and freeze back into zombies (see `zombie.rs`).

use crate::game::mob::scene::Kinds;
use super::super::blocks::PathType;
use super::super::goal::{Goal, flag};
use super::super::goals::basic::RandomStroll;
use super::super::goals::block::MoveToBlock;
use super::super::goals::combat::MeleeAttack;
use super::super::goals::monster::RangedAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::goals::{nav, nav_of, pos};
use super::super::nav::{MoveKind, Op};
use super::super::projectile as pj;
use super::super::scene::Ent;
use super::super::types_gen::{attr, id as ty, meta};
use super::super::{Action, Cx, Mob, Spawned, difficulty, motion, rotlerp, slot, combat};
use super::zombie::{Extra, baby_turtle_on_land, extra, iron_golem, villager};
use crate::goal_any;

/// What a drowned keeps besides the zombie state.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// `searchingForLand`: swimming up to the surface at night.
    pub searching_for_land: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(extra(m), Extra::Drowned(_)) {
        *extra(m) = Extra::Drowned(State::default());
    }
    match extra(m) {
        Extra::Drowned(s) => s,
        _ => unreachable!(),
    }
}

fn searching_for_land(m: &Mob) -> bool {
    matches!(&m.kind, super::Kind::Zombie { x: Extra::Drowned(s), .. } if s.searching_for_land)
}

/// The constructor: `DrownedMoveControl`, water costs nothing to path through.
pub fn create(m: &mut Mob) {
    st(m);
    m.ai.mover.kind = MoveKind::Custom;
    m.ai.set_malus(PathType::Water, 0.0);
}

fn holds_trident(m: &Mob) -> bool {
    !m.equipment[slot::MAINHAND].is_empty() && m.equipment[slot::MAINHAND].info().name == "trident"
}

/// `okTarget`: by day, only targets in the water.
pub fn ok_target(cx: &Cx, t: &Ent) -> bool {
    !cx.is_day() || t.has(Ent::IN_WATER)
}

fn ok_target_of(m: &Mob, cx: &Cx) -> bool {
    m.target.and_then(|id| cx.scene.get(id)).is_some_and(|t| ok_target(cx, t))
}

fn axolotl(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::AXOLOTL
}

/// `wantsToSwim`: while searching for land, or when the target is in the water.
pub fn wants_to_swim(m: &Mob, cx: &Cx) -> bool {
    searching_for_land(m) || m.target.and_then(|id| cx.scene.get(id)).is_some_and(|t| t.has(Ent::IN_WATER))
}

/// `addBehaviourGoals`.
pub fn goals(m: &mut Mob) {
    m.ai.goals.add(1, GoToWater::new(1.0));
    m.ai.goals.add(2, RangedAttack::new(1.0, 40, 40, 10.0).only_if(holds_trident).using_item());
    m.ai.goals.add(2, MeleeAttack::new(1.0, false).zombie_arms().only_if(ok_target_of));
    m.ai.goals.add(5, GoToBeach::new(1.0));
    m.ai.goals.add(6, SwimUp::new(1.0));
    m.ai.goals.add(7, RandomStroll::new(1.0));
    m.ai.targets.add(1, HurtByTarget::new().ignoring(|t| t == ty::DROWNED).alert_others_except(|t| t == ty::ZOMBIFIED_PIGLIN));
    m.ai.targets.add(2, NearestAttackableTarget::players(true).selector(|_, cx, e| ok_target(cx, e)));
    m.ai.targets.add(3, NearestAttackableTarget::of(villager, false).only(Kinds::Is(super::super::types_gen::base::ABSTRACTVILLAGER)));
    m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)));
    m.ai.targets.add(3, NearestAttackableTarget::of(axolotl, true).only(Kinds::One(ty::AXOLOTL)));
    m.ai.targets.add(5, NearestAttackableTarget::of(baby_turtle_on_land, true).only(Kinds::One(ty::TURTLE)).interval(10));
}

/// `populateDefaultEquipmentSlots`: one in ten holds something: a trident (10 in 16) or a
/// fishing rod.
pub fn populate_equipment(m: &mut Mob) {
    if m.rng.float() as f64 > 0.9 {
        let item = if m.rng.int(16) < 10 { "trident" } else { "fishing_rod" };
        difficulty::equip(m, slot::MAINHAND, item);
    }
}

/// The rest of `finalizeSpawn`: 3% carry a nautilus shell in the off hand, always dropped.
pub fn finalize_spawn(m: &mut Mob, cx: &mut Cx) {
    if m.equipment[slot::OFFHAND].is_empty() && m.rng.float() < 0.03 {
        difficulty::equip(m, slot::OFFHAND, "nautilus_shell");
        m.drop_chances[slot::OFFHAND] = 2.0;
    }
    super::nautilus::bring_mount(m, cx);
}

/// `updateSwimming`: swimming (the swim pose) while under water and wanting to swim.
pub fn update_swimming(m: &mut Mob, cx: &Cx) {
    let swim = !m.no_ai && m.under_water() && wants_to_swim(m, cx);
    if swim != m.swimming {
        m.swimming = swim;
        m.set_shared_flag(super::super::data::flag::SWIMMING, swim);
    }
}

/// `travelInWater`: swimming under water moves slowly and keeps 90% of the speed.
pub fn travel(m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
    if !(m.in_water() && m.under_water() && wants_to_swim(m, cx)) {
        return false;
    }
    motion::move_relative(m, 0.01, input);
    let v = m.vel;
    motion::do_move(m, cx, v);
    m.vel = [m.vel[0] * 0.9, m.vel[1] * 0.9, m.vel[2] * 0.9];
    true
}

/// `DrownedMoveControl.tick`: swimming straight at the next path point (rising after a target
/// above or while searching for land), else walking as usual and sinking a little faster.
pub fn move_tick(m: &mut Mob, cx: &mut Cx) {
    if wants_to_swim(m, cx) && m.in_water() {
        let above = m.target.and_then(|id| cx.scene.get(id)).is_some_and(|t| t.pos[1] > m.pos[1]);
        if above || searching_for_land(m) {
            m.vel[1] += 0.002;
        }
        if m.ai.mover.op != Op::MoveTo || nav_of(m).done() {
            m.set_speed(0.0);
            return;
        }
        let w = m.ai.mover.wanted;
        let (xd, mut yd, zd) = (w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]);
        let dd = (xd * xd + yd * yd + zd * zd).sqrt();
        yd /= dd;
        let yrot = super::super::angle_of(zd, xd) - 90.0;
        m.yaw = rotlerp(m.yaw, yrot, 90.0);
        m.body_yaw = m.yaw;
        let target_speed = (m.ai.mover.speed * m.attr(attr::MOVEMENT_SPEED)) as f32;
        let speed = m.speed + 0.125 * (target_speed - m.speed);
        m.set_speed(speed);
        let s = speed as f64;
        m.vel = [m.vel[0] + s * xd * 0.005, m.vel[1] + s * yd * 0.1, m.vel[2] + s * zd * 0.005];
    } else {
        if !m.on_ground {
            m.vel[1] -= 0.008;
        }
        super::super::nav::standard_move(m, cx);
    }
}

/// `closeToNextPos`: within 2 blocks of where the path ends.
fn close_to_next_pos(m: &Mob) -> bool {
    m.ai.nav.path.as_ref().is_some_and(|p| {
        let t = p.target;
        let d = [t[0] as f64 - m.pos[0], t[1] as f64 - m.pos[1], t[2] as f64 - m.pos[2]];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < 4.0
    })
}

/// `performRangedAttack`: a copy of its trident (or a new one) thrown at the target's chest.
pub fn perform_ranged_attack(m: &mut Mob, cx: &mut Cx, target: i32) {
    let Some(t) = cx.scene.get(target).cloned() else { return };
    let item = if holds_trident(m) { m.equipment[slot::MAINHAND].clone() } else { pj::default_item(ty::TRIDENT) };
    let mut trident = pj::from_shooter(ty::TRIDENT, &pj::Shooter::of_mob(m), item.clone(), None);
    if let Some(p) = pj::proj_mut(&mut trident) {
        p.weapon = Some(item.clone());
    }
    trident.data.set_byte(meta::THROWN_TRIDENT_ID_LOYALTY, item.enchantment("loyalty").min(127));
    trident.data.set_bool(meta::THROWN_TRIDENT_ID_FOIL, item.component("enchantments").is_some());
    let (xd, zd) = (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]);
    let yd = t.pos[1] + (t.bb.max[1] - t.bb.min[1]) / 3.0 - trident.pos[1];
    let dist = (xd * xd + zd * zd).sqrt();
    // getTrajectoryCorrectionFactor: the arrow gravity 0.05 times 4.
    let uncertainty = (14 - cx.difficulty as i32 * 4) as f32;
    pj::shoot(&mut trident, [xd, yd + dist * 0.2, zd], 1.6, uncertainty);
    cx.push(Action::Spawn(Spawned(Box::new(trident))));
    let pitch = 1.0 / (m.rng.float() * 0.4 + 0.8);
    combat::mob_sound(m, cx, "entity.drowned.shoot", "item.trident.throw", 1.0, pitch);
}

/// `DrownedGoToWaterGoal`: by day, a drowned on land heads for water nearby.
#[derive(Clone)]
struct GoToWater {
    speed: f64,
    wanted: [f64; 3],
}

impl GoToWater {
    fn new(speed: f64) -> GoToWater {
        GoToWater { speed, wanted: [0.0; 3] }
    }
}

impl Goal for GoToWater {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !cx.is_day() || m.in_water() {
            return false;
        }
        // getWaterPos: ten tries within 10 blocks across and 2 up to 5 down.
        let b = m.block_pos();
        for _ in 0..10 {
            let p = [b[0] + m.rng.int(20) - 10, b[1] + 2 - m.rng.int(8), b[2] + m.rng.int(20) - 10];
            if crate::data::blocks::registry().block_of(cx.view.block(p[0], p[1], p[2])).name == "water" {
                self.wanted = [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5];
                return true;
            }
        }
        false
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !nav_of(m).done()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (p, s) = (self.wanted, self.speed);
        nav(m, |n, m| n.move_to(m, cx, p, s));
    }
    goal_any!();
}

/// `DrownedGoToBeachGoal`: at night, a drowned near the surface heads for a block it can stand
/// on with two free blocks above it.
#[derive(Clone)]
struct GoToBeach {
    base: MoveToBlock,
}

impl GoToBeach {
    fn new(speed: f64) -> GoToBeach {
        GoToBeach { base: MoveToBlock::new(speed, 8, 2) }
    }
}

/// `isValidTarget`: air above (two blocks) and a full top face to stand on.
fn beach_target(_m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    let reg = crate::data::blocks::registry();
    let air = |y: i32| reg.info(cx.view.block(p[0], y, p[2])).has(crate::data::blocks::flag::AIR);
    if !(air(p[1] + 1) && air(p[1] + 2)) {
        return false;
    }
    // entityCanStandOn: the collision shape's top face is full.
    let state = cx.view.block(p[0], p[1], p[2]);
    reg.shapes[reg.info(state).shape as usize].iter().any(|b| b[4] >= 1.0 && b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0)
}

impl Goal for GoToBeach {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let next = if self.base.next_start > 0 { 0 } else { MoveToBlock::default_next(m) };
        self.base.can_use(m, cx, next, beach_target) && !cx.is_day() && m.in_water() && m.pos[1] >= (cx.sea_level - 3) as f64
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx, beach_target)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        st(m).searching_for_land = false;
        self.base.start(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.tick(m, cx);
    }
    goal_any!();
}

/// `DrownedSwimUpGoal`: at night, a drowned deep in the water swims up towards the surface.
#[derive(Clone)]
struct SwimUp {
    speed: f64,
    stuck: bool,
}

impl SwimUp {
    fn new(speed: f64) -> SwimUp {
        SwimUp { speed, stuck: false }
    }
}

impl Goal for SwimUp {
    fn flags(&self) -> u8 {
        0
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !cx.is_day() && m.in_water() && m.pos[1] < (cx.sea_level - 2) as f64
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_use(m, cx) && !self.stuck
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).searching_for_land = true;
        self.stuck = false;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).searching_for_land = false;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let sea = cx.sea_level;
        if m.pos[1] < (sea - 1) as f64 && (nav_of(m).done() || close_to_next_pos(m)) {
            let to = [m.pos[0], (sea - 1) as f64, m.pos[2]];
            let Some(next) = pos::default_towards(m, cx, 4, 8, to, std::f64::consts::FRAC_PI_2) else {
                self.stuck = true;
                return;
            };
            let s = self.speed;
            nav(m, |n, m| n.move_to(m, cx, next, s));
        }
    }
    goal_any!();
}
