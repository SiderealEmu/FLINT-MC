//! `Turtle`: roams the sea and comes home to the beach it hatched on to lay its eggs.

use super::super::blocks::PathType;
use super::super::goal::{Goal, flag, reduced};
use super::super::goals::animal::{Breed, Tempt};
use super::super::goals::basic::{LookAtPlayer, Panic, RandomStroll};
use super::super::goals::block::MoveToBlock;
use super::super::goals::{nav, nav_of, pos};
use super::super::nav::{MoveKind, NavKind, Op};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{attr, meta};
use super::super::{Action, Cx, Damage, Mob, combat, rotlerp};
use super::animal::{BlockTag, ItemTag, PARENT_AGE_AFTER_BREEDING, animal_interact, drop_gift};
use super::{Behavior, Interact, Kind, water};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::gameevent::GameEvent;
use crate::game::{DamageKind, ItemStack};
use crate::goal_any;
use crate::nbt::{Compound, Tag};
use std::f32::consts::PI;

static TURTLE_FOOD: ItemTag = ItemTag::new("turtle_food");
static SAND: BlockTag = BlockTag::new("sand");

pub struct Turtle;
pub static TURTLE: Turtle = Turtle;

#[derive(Clone, Debug, Default)]
pub struct State {
    /// `homePos`: where it hatched or came into the world.
    pub home: [i32; 3],
    /// `travelPos`: where in the sea it is headed.
    travel: Option<[i32; 3]>,
    going_home: bool,
    lay_counter: i32,
    /// It grew up since the last tick (`ageBoundaryReached`) and owes a scute.
    grew_up: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Turtle(_)) {
        m.kind = Kind::Turtle(State::default());
    }
    match &mut m.kind {
        Kind::Turtle(s) => s,
        _ => unreachable!(),
    }
}
fn state(m: &Mob) -> &State {
    static NONE: State = State { home: [0; 3], travel: None, going_home: false, lay_counter: 0, grew_up: false };
    if let Kind::Turtle(s) = &m.kind { s } else { &NONE }
}

/// `setHomePos`.
pub fn set_home(m: &mut Mob, p: [i32; 3]) {
    st(m).home = p;
}

pub fn has_egg(m: &Mob) -> bool {
    m.data.bool(meta::TURTLE_HAS_EGG)
}

fn set_laying(m: &mut Mob, on: bool) {
    st(m).lay_counter = on as i32;
    m.data.set_bool(meta::TURTLE_LAYING_EGG, on);
}

/// `homePos.closerToCenterThan(position(), d)`.
fn near_home(m: &Mob, d: f64) -> bool {
    let h = state(m).home;
    m.dist_sqr([h[0] as f64 + 0.5, h[1] as f64 + 0.5, h[2] as f64 + 0.5]) < d * d
}

fn is_sand(cx: &Cx, p: [i32; 3]) -> bool {
    SAND.has(registry().block_index(cx.view.block(p[0], p[1], p[2])))
}
/// `TurtleEggBlock.onSand`.
fn on_sand(cx: &Cx, p: [i32; 3]) -> bool {
    is_sand(cx, [p[0], p[1] - 1, p[2]])
}
fn water_block(cx: &Cx, p: [i32; 3]) -> bool {
    registry().block_of(cx.view.block(p[0], p[1], p[2])).name == "water"
}

fn turtle_food(item: u16) -> bool {
    TURTLE_FOOD.has(item)
}

/// Swim or walk on towards `to`: a spot 16 blocks nearer, or 8 when there is none
/// (`TurtleGoHomeGoal`, `TurtleTravelGoal`).
fn spot_towards(m: &mut Mob, cx: &Cx, to: [i32; 3]) -> Option<[f64; 3]> {
    let to = [to[0] as f64 + 0.5, to[1] as f64, to[2] as f64 + 0.5];
    pos::default_towards(m, cx, 16, 3, to, (PI / 10.0) as f64).or_else(|| pos::default_towards(m, cx, 8, 7, to, (PI / 2.0) as f64))
}

impl Behavior for Turtle {
    fn create(&self, m: &mut Mob) {
        st(m);
        m.ai.set_malus(PathType::Water, 0.0);
        m.ai.set_malus(PathType::DoorIronClosed, -1.0);
        m.ai.set_malus(PathType::DoorWoodClosed, -1.0);
        m.ai.set_malus(PathType::DoorOpen, -1.0);
        m.ai.mover.kind = MoveKind::Custom;
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(0, Panic::new(1.2).to_water(7));
        m.ai.goals.add(1, Breed::new(1.0).only_if(|m, _| !has_egg(m)));
        m.ai.goals.add(1, LayEgg(MoveToBlock::new(1.0, 16, 1)));
        m.ai.goals.add(2, Tempt::new(1.1, turtle_food, false));
        let mut sea = MoveToBlock::new(1.0, 24, 1);
        sea.vstart = -1;
        sea.recalc_every = 160;
        m.ai.goals.add(3, GoToWater(sea));
        m.ai.goals.add(4, GoHome { stuck: false, close_ticks: 0 });
        m.ai.goals.add(7, Travel { stuck: false });
        m.ai.goals.add(8, LookAtPlayer::players(8.0));
        m.ai.goals.add(9, RandomStroll::new(1.0).interval(100).only_if(|m, _| !m.in_water() && !state(m).going_home && !has_egg(m)));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        let p = m.block_pos();
        set_home(m, p);
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, m: &Mob) -> f64 {
        if m.is_baby() { 0.3_f32 as f64 } else { 1.0 }
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Amphibious
    }
    fn pushed_by_fluid(&self, _m: &Mob) -> bool {
        false
    }
    fn walk_target_value(&self, m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        if (!state(m).going_home && pos::is_water(cx, p)) || on_sand(cx, p) { 10.0 } else { cx.light_cost(p) }
    }

    /// `TurtleMoveControl.tick`: slower the further it is from home, a good deal slower still
    /// as a baby, and slow on land.
    fn move_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        if m.in_water() {
            m.vel[1] += 0.005;
            if !near_home(m, 16.0) {
                m.set_speed((m.speed / 2.0).max(0.08));
            }
            if m.is_baby() {
                m.set_speed((m.speed / 3.0).max(0.06));
            }
        } else if m.on_ground {
            m.set_speed((m.speed / 2.0).max(0.06));
        }
        if m.ai.mover.op != Op::MoveTo || m.ai.nav.done() {
            m.set_speed(0.0);
            return;
        }
        let w = m.ai.mover.wanted;
        let d = [w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]];
        let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if dist < 1.0e-5_f32 as f64 {
            m.set_speed(0.0);
            return;
        }
        let yaw = super::super::angle_of(d[2], d[0]) - 90.0;
        m.yaw = rotlerp(m.yaw, yaw, 90.0);
        m.body_yaw = m.yaw;
        let wanted = (m.ai.mover.speed * m.attr(attr::MOVEMENT_SPEED)) as f32;
        let speed = m.speed + 0.125 * (wanted - m.speed);
        m.set_speed(speed);
        m.vel[1] += speed as f64 * (d[1] / dist) * 0.1;
    }
    /// `travelInWater`: it sinks slowly, except on the last stretch home.
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let sink = m.target.is_none() && (!state(m).going_home || !near_home(m, 20.0));
        water::swim(m, cx, input, 0.1, sink)
    }

    fn ambient_sound_interval(&self, _m: &Mob) -> i32 {
        200
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if !m.in_water() && m.on_ground && !m.is_baby() { ("entity.turtle.ambient_land", "ambient") } else { ("", "") }
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        if m.is_baby() { ("entity.turtle.hurt_baby", "hurt.baby") } else { ("entity.turtle.hurt", "hurt") }
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        if m.is_baby() { ("entity.turtle.death_baby", "death.baby") } else { ("entity.turtle.death", "death") }
    }

    /// While it digs, sand flies every quarter of a second. A grown-up turtle sheds its scute.
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        let n = st(m).lay_counter;
        if m.alive() && m.data.bool(meta::TURTLE_LAYING_EGG) && n >= 1 && n % 5 == 0 {
            let p = m.block_pos();
            if on_sand(cx, p) {
                cx.push(Action::BreakEffect { pos: p, state: cx.view.block(p[0], p[1] - 1, p[2]) });
                cx.push(Action::GameEvent { event: GameEvent::EntityAction, pos: m.pos, by: Some(m.id), state: None });
            }
        }
        if std::mem::take(&mut st(m).grew_up) && !m.is_baby() && cx.mob_drops {
            drop_gift(m, cx, "gameplay/turtle_grow");
        }
    }
    fn age_boundary_reached(&self, m: &mut Mob) {
        if !m.is_baby() {
            st(m).grew_up = true;
        }
    }
    fn thunder_hit(&self, m: &mut Mob, cx: &mut Cx, _bolt: i32) -> bool {
        combat::hurt(m, cx, Damage::of(DamageKind::LightningBolt), f32::MAX);
        true
    }

    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        turtle_food(item.id)
    }
    fn can_fall_in_love(&self, m: &Mob) -> bool {
        m.in_love <= 0 && !has_egg(m)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        animal_interact(m, cx, player, item)
    }
    /// `TurtleBreedGoal.breed`: no baby yet; `a` carries an egg home.
    fn breed(&self, a: &mut Mob, b: &mut Mob, cx: &mut Cx) -> bool {
        a.data.set_bool(meta::TURTLE_HAS_EGG, true);
        a.set_baby_age(PARENT_AGE_AFTER_BREEDING);
        b.set_baby_age(PARENT_AGE_AFTER_BREEDING);
        a.in_love = 0;
        b.in_love = 0;
        if cx.mob_drops {
            let xp = a.rng.int(7) + 1;
            cx.push(Action::Xp { pos: a.pos, amount: xp });
        }
        true
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("home_pos", Tag::IntArray(state(m).home.to_vec()));
        c.insert("has_egg", Tag::Byte(has_egg(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let home = match c.get("home_pos") {
            Some(Tag::IntArray(a)) if a.len() == 3 => [a[0], a[1], a[2]],
            _ => m.block_pos(),
        };
        set_home(m, home);
        m.data.set_bool(meta::TURTLE_HAS_EGG, c.get("has_egg").and_then(|t| t.as_i64()).unwrap_or(0) != 0);
    }
}

/// `TurtleLayEggGoal`: find sand near home, dig for ten seconds and leave one to four eggs.
#[derive(Clone)]
struct LayEgg(MoveToBlock);

fn nest(_m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    registry().info(cx.view.block(p[0], p[1] + 1, p[2])).has(bflag::AIR) && is_sand(cx, p)
}

impl Goal for LayEgg {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        has_egg(m) && near_home(m, 9.0) && {
            let next = MoveToBlock::default_next(m);
            self.0.can_use(m, cx, next, nest)
        }
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx, nest) && has_egg(m) && near_home(m, 9.0)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
        if m.in_water() || !self.0.reached() {
            return;
        }
        if st(m).lay_counter < 1 {
            set_laying(m, true);
        } else if st(m).lay_counter > 200 {
            if !m.silent {
                let p = m.block_pos().map(|a| a as f64 + 0.5);
                let pitch = 0.9 + m.rng.float() * 0.2;
                cx.push(Action::Sound {
                    java: "entity.turtle.lay_egg",
                    bedrock: "lay_egg",
                    pos: p,
                    volume: 0.3,
                    pitch,
                    source: 4,
                    mob: Some((m.ty, false)),
                    block: 0,
                });
            }
            let at = [self.0.pos[0], self.0.pos[1] + 1, self.0.pos[2]];
            let eggs = m.rng.int(4) + 1;
            let r = registry();
            let egg = r.with_prop(r.block("turtle_egg").map_or(0, |b| b.default), "eggs", &eggs.to_string());
            cx.push(Action::SetBlock { pos: at, state: egg });
            cx.push(Action::GameEvent { event: GameEvent::BlockPlace, pos: at.map(|a| a as f64 + 0.5), by: Some(m.id), state: Some(egg) });
            m.data.set_bool(meta::TURTLE_HAS_EGG, false);
            set_laying(m, false);
            m.in_love = 600;
        }
        if m.data.bool(meta::TURTLE_LAYING_EGG) {
            st(m).lay_counter += 1;
        }
    }
    goal_any!();
}

/// `TurtleGoToWaterGoal`: off the beach and into the sea (babies first of all).
#[derive(Clone)]
struct GoToWater(MoveToBlock);

fn sea(_m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    water_block(cx, p)
}

impl Goal for GoToWater {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.in_water() || (!m.is_baby() && (state(m).going_home || has_egg(m))) {
            return false;
        }
        let next = MoveToBlock::default_next(m);
        self.0.can_use(m, cx, next, sea)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !m.in_water() && self.0.try_ticks <= 1200 && sea(m, cx, self.0.pos)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    goal_any!();
}

/// `TurtleGoHomeGoal`: back to its beach with an egg, or now and then from far away.
#[derive(Clone)]
struct GoHome {
    stuck: bool,
    close_ticks: i32,
}

impl Goal for GoHome {
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.is_baby() && (has_egg(m) || (m.rng.int(reduced(700)) == 0 && !near_home(m, 64.0)))
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !near_home(m, 7.0) && !self.stuck && self.close_ticks <= reduced(600)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).going_home = true;
        self.stuck = false;
        self.close_ticks = 0;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).going_home = false;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let close = near_home(m, 16.0);
        if close {
            self.close_ticks += 1;
        }
        if !nav_of(m).done() {
            return;
        }
        let home = st(m).home;
        let mut to = spot_towards(m, cx, home);
        if let Some(p) = to {
            if !close && !water_block(cx, p.map(|a| a.floor() as i32)) {
                to = pos::default_towards(m, cx, 16, 5, [home[0] as f64 + 0.5, home[1] as f64, home[2] as f64 + 0.5], (PI / 2.0) as f64);
            }
        }
        match to {
            Some(p) => {
                nav(m, |n, m| n.move_to(m, cx, p, 1.0));
            }
            None => self.stuck = true,
        }
    }
    goal_any!();
}

/// `TurtleTravelGoal`: swim to somewhere far off in the sea.
#[derive(Clone)]
struct Travel {
    stuck: bool,
}

impl Goal for Travel {
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !state(m).going_home && !has_egg(m) && m.in_water()
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !nav_of(m).done() && !self.stuck && !state(m).going_home && m.in_love <= 0 && !has_egg(m)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let x = m.rng.int(1025) - 512;
        let mut y = m.rng.int(9) - 4;
        let z = m.rng.int(1025) - 512;
        if y as f64 + m.pos[1] > (cx.sea_level - 1) as f64 {
            y = 0;
        }
        let to = [x as f64 + m.pos[0], y as f64 + m.pos[1], z as f64 + m.pos[2]].map(|a| a.floor() as i32);
        st(m).travel = Some(to);
        m.ai.nav.only_water = true;
        self.stuck = false;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).travel = None;
        m.ai.nav.only_water = false;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(to) = st(m).travel else {
            self.stuck = true;
            return;
        };
        if !nav_of(m).done() {
            return;
        }
        // Not where the chunks around are missing (34 blocks each way).
        let there = |cx: &Cx, p: [f64; 3]| {
            let (x, z) = (p[0].floor() as i32, p[2].floor() as i32);
            (x - 34 >> 4..=x + 34 >> 4).all(|cx_| (z - 34 >> 4..=z + 34 >> 4).all(|cz| cx.view.loaded(cx_ << 4, cz << 4)))
        };
        match spot_towards(m, cx, to).filter(|&p| there(cx, p)) {
            Some(p) => {
                nav(m, |n, m| n.move_to(m, cx, p, 1.0));
            }
            None => self.stuck = true,
        }
    }
    goal_any!();
}
