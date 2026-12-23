//! `Bee`: flies from flower to flower, carries the nectar home to its hive and stings
//! whoever bothers it or its hive, once. What goes on inside a hive is in `sim/hives.rs`.

use super::super::blocks::PathType;
use super::super::data::Value;
use super::super::goal::{Goal, adjusted, flag};
use super::super::goals::animal::{Breed, FollowParent, Tempt};
use super::super::goals::basic::Float;
use super::super::goals::combat::MeleeAttack;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget, ResetUniversalAnger};
use super::super::goals::{line_of_sight, manhattan_find, nav, nav_of, pos};
use super::super::motion::view_vector;
use super::super::nav::{LookKind, MoveKind, NavKind, look_at, look_tick};
use super::super::path::Path;
use super::super::scene::Ent;
use super::super::types_gen::{attr, meta};
use super::super::{Action, Cx, Damage, Difficulty, Mob, OnHit, combat};
use super::animal::{BlockTag, ItemTag, animal_interact, use_item};
use super::tame::{is_angry, is_angry_at, stop_being_angry, update_anger};
use super::{Behavior, Interact, Kind, own_sound};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::effect::{self, Effect};
use crate::game::envattr::Attr;
use crate::game::{DamageKind, ItemStack};
use crate::goal_any;
use crate::nbt::{Compound, Tag};
use std::f32::consts::PI;

static BEE_FOOD: ItemTag = ItemTag::new("bee_food");
static BEE_ATTRACTIVE: BlockTag = BlockTag::new("bee_attractive");
static BEEHIVES: BlockTag = BlockTag::new("beehives");
pub static BEE_GROWABLES: BlockTag = BlockTag::new("bee_growables");

const FLAG_ROLL: u8 = 2;
pub const FLAG_STUNG: u8 = 4;
pub const FLAG_NECTAR: u8 = 8;
/// `TOO_FAR_DISTANCE`: hives and flowers farther away are forgotten.
const TOO_FAR: i32 = 48;
/// `MAX_CROPS_GROWABLE`: how many crops one load of nectar helps along.
const MAX_CROPS: i32 = 10;
/// `COOLDOWN_BEFORE_LOCATING_NEW_HIVE` and `..._NEW_FLOWER`.
const LOCATE_COOLDOWN: i32 = 200;

pub struct Bee;
pub static BEE: Bee = Bee;

#[derive(Clone, Debug, Default)]
pub struct State {
    pub hive: Option<[i32; 3]>,
    pub flower: Option<[i32; 3]>,
    since_sting: i32,
    /// `ticksWithoutNectarSinceExitingHive`.
    without_nectar: i32,
    /// `stayOutOfHiveCountdown`.
    pub stay_out: i32,
    crops_grown: i32,
    hive_cooldown: i32,
    flower_cooldown: i32,
    underwater: i32,
    pollinating: bool,
    /// Whether it was angry a tick ago.
    was_angry: bool,
    /// `BeeGoToHiveGoal.blacklistedTargets`: the last hives it could not get to.
    unreachable_hives: Vec<[i32; 3]>,
    /// How long it has been on the way to its hive or flower (only one of the goals runs).
    travelling: i32,
}

impl State {
    /// `DebugBeeInfo`, but for the hive and the flower.
    pub fn journey(&self) -> (i32, &[[i32; 3]]) {
        (self.travelling, &self.unreachable_hives)
    }
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Bee(_)) {
        m.kind = Kind::Bee(Box::default());
    }
    match &mut m.kind {
        Kind::Bee(s) => s,
        _ => unreachable!(),
    }
}

/// What a bee knows (None for other mobs).
pub fn state(m: &Mob) -> Option<&State> {
    if let Kind::Bee(s) = &m.kind { Some(s) } else { None }
}
fn hive(m: &Mob) -> Option<[i32; 3]> {
    state(m).and_then(|s| s.hive)
}
fn flower(m: &Mob) -> Option<[i32; 3]> {
    state(m).and_then(|s| s.flower)
}
fn pollinating(m: &Mob) -> bool {
    state(m).is_some_and(|s| s.pollinating)
}

pub fn has_nectar(m: &Mob) -> bool {
    m.data.flag(meta::BEE_FLAGS, FLAG_NECTAR)
}
pub fn has_stung(m: &Mob) -> bool {
    m.data.flag(meta::BEE_FLAGS, FLAG_STUNG)
}

fn set_nectar(m: &mut Mob, on: bool) {
    if on {
        st(m).without_nectar = 0;
    }
    m.data.set_flag(meta::BEE_FLAGS, FLAG_NECTAR, on);
}

/// `dropOffNectar`: the hive has it now.
pub fn drop_off_nectar(m: &mut Mob) {
    set_nectar(m, false);
    st(m).crops_grown = 0;
}

pub fn set_hive(m: &mut Mob, p: [i32; 3]) {
    st(m).hive = Some(p);
}

/// The hive gives a bee that knows no flower the one its bees went to.
pub fn set_flower(m: &mut Mob, p: [i32; 3]) {
    st(m).flower = Some(p);
}

/// `setStayOutOfHiveCountdown`.
pub fn stay_out(m: &mut Mob, ticks: i32) {
    st(m).stay_out = ticks;
}

/// The hive it wanted to enter is full.
pub fn leave_hive(m: &mut Mob) {
    st(m).hive = None;
}

/// A crop took some of its pollen (`incrementNumCropsGrownSincePollination`).
pub fn crop_grown(m: &mut Mob) {
    st(m).crops_grown += 1;
}

/// While it hovers over a flower its navigation stands still (`Bee.createNavigation`).
fn set_pollinating(m: &mut Mob, on: bool) {
    st(m).pollinating = on;
    m.ai.nav.paused = on;
}

fn drop_hive(m: &mut Mob) {
    let s = st(m);
    s.hive = None;
    s.hive_cooldown = LOCATE_COOLDOWN;
}

/// `Mth.nextInt(random, 20, 60)`.
fn flower_retry(m: &mut Mob) -> i32 {
    20 + m.rng.int(41)
}

fn drop_flower(m: &mut Mob) {
    let wait = flower_retry(m);
    let s = st(m);
    s.flower = None;
    s.flower_cooldown = wait;
}

/// `BlockPos.closerThan` from the block the bee is in.
fn closer_than(m: &Mob, p: [i32; 3], d: i32) -> bool {
    let b = m.block_pos();
    let e = [0, 1, 2].map(|i| (b[i] - p[i]) as i64);
    e[0] * e[0] + e[1] * e[1] + e[2] * e[2] < (d as i64) * (d as i64)
}

fn too_far(m: &Mob, p: [i32; 3]) -> bool {
    !closer_than(m, p, TOO_FAR)
}

fn is_hive(cx: &Cx, p: [i32; 3]) -> bool {
    BEEHIVES.has(registry().block_index(cx.view.block(p[0], p[1], p[2])))
}

/// `isHiveValid`: there is a hive where the bee thinks, and not too far off.
fn hive_valid(m: &Mob, cx: &Cx) -> bool {
    hive(m).is_some_and(|p| !too_far(m, p) && (!cx.view.loaded(p[0], p[2]) || is_hive(cx, p)))
}

/// `BeehiveBlockEntity.isFireNearby`: fire in the 26 blocks around it.
fn hive_near_fire(m: &Mob, cx: &Cx) -> bool {
    let Some(p) = hive(m).filter(|_| hive_valid(m, cx)) else { return false };
    let reg = registry();
    (-1..=1).any(|x| (-1..=1).any(|y| (-1..=1).any(|z| reg.block_of(cx.view.block(p[0] + x, p[1] + y, p[2] + z)).name == "fire")))
}

/// The `gameplay/bees_stay_in_hive` environment attribute: at night and in rain.
fn stay_in_hive(m: &Mob, cx: &Cx) -> bool {
    cx.env(Attr::BEES_STAY_IN_HIVE, m.pos).as_bool()
}

/// `attractsBees`: a flower that is not under water; of a sunflower only the head.
pub fn attracts_bees(state: u16) -> bool {
    if !BEE_ATTRACTIVE.has(registry().block_index(state)) {
        return false;
    }
    let reg = registry();
    reg.prop(state, "waterlogged") != Some("true") && (reg.block_of(state).name != "sunflower" || reg.prop(state, "half") == Some("upper"))
}

/// `wantsToEnterHive`.
fn wants_hive(m: &Mob, cx: &Cx) -> bool {
    let Some(s) = state(m) else { return false };
    if s.stay_out > 0 || s.pollinating || has_stung(m) || m.target.is_some() {
        return false;
    }
    (has_nectar(m) || s.without_nectar > 3600 || stay_in_hive(m, cx)) && !hive_near_fire(m, cx)
}

/// `pathfindRandomlyTowards`: a hop of a few blocks in about the right direction.
fn path_randomly_towards(m: &mut Mob, cx: &mut Cx, to: [i32; 3]) {
    let b = m.block_pos();
    let dy = to[1] - b[1];
    let fly = match dy {
        3.. => 4,
        ..=-3 => -4,
        _ => 0,
    };
    let dist = (b[0] - to[0]).abs() + dy.abs() + (b[2] - to[2]).abs();
    let (xz, y) = if dist < 15 { (dist / 2, dist / 2) } else { (6, 8) };
    let at = [to[0] as f64 + 0.5, to[1] as f64, to[2] as f64 + 0.5];
    if let Some(p) = pos::air_towards(m, cx, xz, y, fly, at, (PI / 10.0) as f64) {
        nav(m, |n, m| {
            n.visited_multiplier = 0.5;
            n.move_to(m, cx, p, 1.0)
        });
    }
}

fn bee_food(item: u16) -> bool {
    BEE_FOOD.has(item)
}

fn angry_unstung(m: &Mob, cx: &Cx) -> bool {
    is_angry(m, cx) && !has_stung(m)
}

/// A landed sting: the bee loses its stinger and its anger.
fn stung(m: &mut Mob, cx: &mut Cx, _target: i32) {
    m.data.set_flag(meta::BEE_FLAGS, FLAG_STUNG, true);
    stop_being_angry(m);
    if !m.silent {
        let s = own_sound(m, "entity.bee.sting", "attack", 1.0, 1.0);
        cx.push(s);
    }
}

/// `FlowerBlock.getBeeInteractionEffect`.
pub fn flower_effect(item: &ItemStack) -> Option<Effect> {
    match item.info().name {
        "wither_rose" => Some(Effect::new(effect::WITHER, 40, 0)),
        "open_eyeblossom" | "closed_eyeblossom" => Some(Effect::new(effect::POISON, 25, 0)),
        _ => None,
    }
}

impl Behavior for Bee {
    fn create(&self, m: &mut Mob) {
        let wait = flower_retry(m);
        st(m).flower_cooldown = wait;
        m.ai.mover.kind = MoveKind::Flying { max_turn: 20, hovers: true };
        m.ai.look.kind = LookKind::Custom;
        m.ai.set_malus(PathType::Fire, -1.0);
        m.ai.set_malus(PathType::Water, -1.0);
        m.ai.set_malus(PathType::WaterBorder, 16.0);
        m.ai.set_malus(PathType::AvoidInAir, -1.0);
        m.ai.set_malus(PathType::Fence, -1.0);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.nav.required_len = 48.0;
        m.ai.nav.over_any_block = true;
        m.ai.goals.add(0, MeleeAttack::new(1.4_f32 as f64, true).only_if(angry_unstung));
        m.ai.goals.add(1, EnterHive);
        m.ai.goals.add(2, Breed::new(1.0));
        m.ai.goals.add(3, Tempt::new(1.25, bee_food, false));
        let (a, b) = (20 + m.rng.int(21), 20 + m.rng.int(21));
        m.ai.goals.add(3, Validate { hive: true, every: a as i64, last: -1 });
        m.ai.goals.add(3, Validate { hive: false, every: b as i64, last: -1 });
        m.ai.goals.add(4, Pollinate::default());
        m.ai.goals.add(5, FollowParent::new(1.25));
        m.ai.goals.add(5, LocateHive);
        m.ai.goals.add(5, GoToHive::default());
        m.ai.goals.add(6, GoToFlower);
        m.ai.goals.add(7, GrowCrop);
        m.ai.goals.add(8, Wander);
        let float = Float::new(m);
        m.ai.goals.add(9, float);
        m.ai.targets.add(1, BeeHurtBy(HurtByTarget::new().alert_others()));
        m.ai.targets.add(2, BecomeAngry(NearestAttackableTarget::players(true).selector(|m, cx, e| is_angry_at(m, cx, e))));
        m.ai.targets.add(3, ResetUniversalAnger::new(true));
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Fly
    }
    fn walk_target_value(&self, _m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        if registry().info(cx.view.block(p[0], p[1], p[2])).has(bflag::AIR) { 10.0 } else { 0.0 }
    }
    fn omnidirectional_air_mover(&self, _m: &Mob) -> bool {
        true
    }
    fn check_fall_damage(&self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn jump_in_liquid(&self, m: &mut Mob, _lava: bool) {
        m.vel[1] += 0.01;
    }
    fn is_flapping(&self, m: &Mob) -> bool {
        !m.on_ground && m.age % 2 == 0
    }
    fn step_sound(&self, _m: &mut Mob, _cx: &mut Cx, _pos: [i32; 3], _state: u16) {}
    fn play_ambient(&self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn hurt_sound(&self, _m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        ("entity.bee.hurt", "hurt")
    }
    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.bee.death", "death")
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.4
    }
    fn look_tick(&self, m: &mut Mob, cx: &mut Cx) {
        // `BeeLookControl`: an angry bee keeps its head where it is; over a flower it keeps
        // looking down.
        if !is_angry(m, cx) {
            m.ai.look.kind = if pollinating(m) { LookKind::KeepPitch } else { LookKind::Standard };
            look_tick(m, cx);
            m.ai.look.kind = LookKind::Custom;
        }
    }
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> Option<bool> {
        if !combat::invulnerable_to_source(m, cx, &d) {
            set_pollinating(m, false);
        }
        None
    }
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        let poison = match cx.difficulty {
            Difficulty::Normal => 10,
            Difficulty::Hard => 18,
            _ => 0,
        };
        cx.push(Action::Hurt {
            target,
            amount: (m.attr(attr::ATTACK_DAMAGE) as i32) as f32,
            damage: Damage { kind: DamageKind::Sting, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
            knockback: None,
            event_only: false,
            on_hit: OnHit {
                effect: (poison > 0).then(|| Effect::new(effect::POISON, poison * 20, 0)),
                stinger: true,
                attacker: Some(stung),
                ..OnHit::default()
            },
        });
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        let (wet, nectar) = (m.in_water(), has_nectar(m));
        let s = st(m);
        s.underwater = if wet { s.underwater + 1 } else { 0 };
        if s.underwater > 20 {
            combat::hurt(m, cx, Damage::of(DamageKind::Drown), 1.0);
        }
        if has_stung(m) {
            // Without its stinger it dies within a minute, the likelier the longer it lives.
            let s = st(m);
            s.since_sting += 1;
            let t = s.since_sting;
            if t % 5 == 0 && m.rng.int((1200 - t).clamp(1, 1200)) == 0 {
                let all = m.health;
                combat::hurt(m, cx, Damage::of(DamageKind::Generic), all);
            }
        }
        if !nectar {
            st(m).without_nectar += 1;
        }
        update_anger(m, cx, false);
        // (Java clients hear an angry bee by themselves; Mojang's Bedrock server says it.)
        let angry = is_angry(m, cx);
        if angry && !st(m).was_angry && !m.silent {
            let s = own_sound(m, "", "mob.warning", 1.0, 1.0);
            cx.push(s);
        }
        st(m).was_angry = angry;
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        let s = st(m);
        s.stay_out = (s.stay_out - 1).max(0);
        s.hive_cooldown = (s.hive_cooldown - 1).max(0);
        s.flower_cooldown = (s.flower_cooldown - 1).max(0);
        let near = m.target.and_then(|t| cx.scene.get(t)).is_some_and(|t| m.dist_sqr(t.pos) < 4.0);
        let roll = near && angry_unstung(m, cx);
        m.data.set_flag(meta::BEE_FLAGS, FLAG_ROLL, roll);
        m.data.set(meta::BEE_ANGER_END_TIME, Value::Long(m.anger_end));
        if m.age % 20 == 0 && !hive_valid(m, cx) {
            st(m).hive = None;
        }
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if BEE_FOOD.has(item.id)
            && let Some(e) = flower_effect(item)
        {
            let left = use_item(item, player);
            combat::add_effect(m, e);
            return Interact::Consume(left);
        }
        animal_interact(m, cx, player, item)
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        BEE_FOOD.has(item.id)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(s) = state(m) else { return };
        if let Some(p) = s.hive {
            c.insert("hive_pos", Tag::IntArray(p.to_vec()));
        }
        if let Some(p) = s.flower {
            c.insert("flower_pos", Tag::IntArray(p.to_vec()));
        }
        c.insert("HasNectar", Tag::Byte(has_nectar(m) as i8));
        c.insert("HasStung", Tag::Byte(has_stung(m) as i8));
        c.insert("TicksSincePollination", Tag::Int(s.without_nectar));
        c.insert("CannotEnterHiveTicks", Tag::Int(s.stay_out));
        c.insert("CropsGrownSincePollination", Tag::Int(s.crops_grown));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let at = |k: &str| match c.get(k) {
            Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
            _ => None,
        };
        let on = |k: &str| c.get(k).and_then(|t| t.as_i64()).unwrap_or(0);
        set_nectar(m, on("HasNectar") != 0);
        m.data.set_flag(meta::BEE_FLAGS, FLAG_STUNG, on("HasStung") != 0);
        let s = st(m);
        s.without_nectar = on("TicksSincePollination") as i32;
        s.stay_out = on("CannotEnterHiveTicks") as i32;
        s.crops_grown = on("CropsGrownSincePollination") as i32;
        s.hive = at("hive_pos");
        s.flower = at("flower_pos");
    }
}

/// `BeeEnterHiveGoal`: next to its hive, and in it goes.
#[derive(Clone)]
struct EnterHive;

impl Goal for EnterHive {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if is_angry(m, cx) || !wants_hive(m, cx) || !hive_valid(m, cx) {
            return false;
        }
        let Some(p) = hive(m) else { return false };
        if m.dist_sqr([p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]) >= 4.0 {
            return false;
        }
        if (cx.hive_full)(p) {
            st(m).hive = None;
            return false;
        }
        true
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(pos) = hive(m) {
            cx.push(Action::EnterHive { bee: m.id, pos });
        }
    }
    goal_any!();
}

/// `ValidateHiveGoal` and `ValidateFlowerGoal`: every second or two, see whether the hive
/// or the flower it remembers is still there.
#[derive(Clone)]
struct Validate {
    hive: bool,
    every: i64,
    last: i64,
}

impl Goal for Validate {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        cx.tick as i64 > self.last + self.every && !is_angry(m, cx)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if self.hive {
            if hive(m).is_some_and(|p| cx.view.loaded(p[0], p[2])) && !hive_valid(m, cx) {
                drop_hive(m);
            }
        } else if flower(m).is_some_and(|p| cx.view.loaded(p[0], p[2]) && !attracts_bees(cx.view.block(p[0], p[1], p[2]))) {
            drop_flower(m);
        }
        self.last = cx.tick as i64;
    }
    goal_any!();
}

/// `BeePollinateGoal`: hover over a flower for twenty seconds and leave with nectar.
#[derive(Clone, Default)]
struct Pollinate {
    successful: i32,
    last_sound: i32,
    ticks: i32,
    hover: Option<[f64; 3]>,
    /// Flowers it found no way to, and until when it does not try again.
    unreachable: Vec<([i32; 3], u64)>,
}

impl Pollinate {
    fn long_enough(&self) -> bool {
        self.successful > 400
    }

    /// `findNearbyFlower`: the first it can reach, by Manhattan distance.
    fn find_flower(&mut self, m: &mut Mob, cx: &mut Cx) -> Option<[i32; 3]> {
        let old = std::mem::take(&mut self.unreachable);
        let mut now = Vec::new();
        let found = manhattan_find(m.block_pos(), 5, 5, 5, 15, |p| {
            if !attracts_bees(cx.view.block(p[0], p[1], p[2])) {
                return false;
            }
            if let Some(&e) = old.iter().find(|e| e.0 == p && cx.tick < e.1) {
                now.push(e);
                return false;
            }
            let ok = nav(m, |n, m| n.create_path(m, cx, p, 1)).is_some_and(|p| p.reached);
            if !ok {
                now.push((p, cx.tick + 600));
            }
            ok
        });
        self.unreachable = now;
        found
    }
}

fn offset(m: &mut Mob) -> f64 {
    ((m.rng.float() * 2.0 - 1.0) * 0.333_333_34) as f64
}

impl Goal for Pollinate {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if st(m).flower_cooldown > 0 || has_nectar(m) || cx.raining {
            return false;
        }
        if let Some(p) = self.find_flower(m, cx) {
            st(m).flower = Some(p);
            let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
            nav(m, |n, m| n.move_to(m, cx, at, 1.2_f32 as f64));
            return !is_angry(m, cx);
        }
        let wait = flower_retry(m);
        st(m).flower_cooldown = wait;
        false
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !pollinating(m) || flower(m).is_none() || cx.raining {
            return false;
        }
        (!self.long_enough() || m.rng.float() < 0.2) && !is_angry(m, cx)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        (self.successful, self.ticks, self.last_sound) = (0, 0, 0);
        set_pollinating(m, true);
        st(m).without_nectar = 0;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if self.long_enough() {
            set_nectar(m, true);
        }
        set_pollinating(m, false);
        nav_of(m).stop();
        st(m).flower_cooldown = LOCATE_COOLDOWN;
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(f) = flower(m) else { return };
        self.ticks += 1;
        if self.ticks > 600 {
            drop_flower(m);
            set_pollinating(m, false);
            st(m).flower_cooldown = LOCATE_COOLDOWN;
            return;
        }
        let over = [f[0] as f64 + 0.5, f[1] as f64 + 0.6_f32 as f64, f[2] as f64 + 0.5];
        if m.dist_sqr(over) > 1.0 {
            self.hover = Some(over);
            m.ai.mover.set_wanted(over, 0.35_f32 as f64);
            return;
        }
        let mut hover = self.hover.unwrap_or(over);
        let arrived = m.dist_sqr(hover) <= 0.1 * 0.1;
        let mut go = true;
        if arrived {
            if m.rng.int(25) == 0 {
                let (dx, dz) = (offset(m), offset(m));
                hover = [over[0] + dx, over[1], over[2] + dz];
                nav_of(m).stop();
            } else {
                go = false;
            }
            look_at(m, over);
        }
        self.hover = Some(hover);
        if go {
            m.ai.mover.set_wanted(hover, 0.35_f32 as f64);
        }
        self.successful += 1;
        if m.rng.float() < 0.05 && self.successful > self.last_sound + 60 {
            self.last_sound = self.successful;
            if !m.silent {
                let s = own_sound(m, "entity.bee.pollinate", "ambient.pollinate", 1.0, 1.0);
                cx.push(s);
            }
        }
    }
    goal_any!();
}

/// `BeeLocateHiveGoal`: look for a hive with room within 20 blocks.
#[derive(Clone)]
struct LocateHive;

impl Goal for LocateHive {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        state(m).is_some_and(|s| s.hive_cooldown == 0 && s.hive.is_none()) && wants_hive(m, cx) && !is_angry(m, cx)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        use super::super::poi::{Kind as Poi, Occupancy};
        let room = |p: [i32; 3]| !(cx.hive_full)(p) && is_hive(cx, p);
        let hives = cx.poi.find_all_closest_first(Poi::is_bee_home, room, m.block_pos(), 20, Occupancy::Any);
        let s = st(m);
        s.hive_cooldown = LOCATE_COOLDOWN;
        if let Some((_, p)) = hives.iter().find(|(_, p)| !s.unreachable_hives.contains(p)) {
            s.hive = Some(*p);
        } else if let Some((_, p)) = hives.first() {
            s.unreachable_hives.clear();
            s.hive = Some(*p);
        }
    }
    goal_any!();
}

/// `BeeGoToHiveGoal`.
#[derive(Clone, Default)]
struct GoToHive {
    stuck: i32,
    last: Option<Path>,
}

fn give_up_hive(m: &mut Mob) {
    let s = st(m);
    if let Some(p) = s.hive {
        s.unreachable_hives.push(p);
        if s.unreachable_hives.len() > 3 {
            s.unreachable_hives.remove(0);
        }
    }
    drop_hive(m);
}

impl Goal for GoToHive {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(p) = hive(m) else { return false };
        if is_angry(m, cx) || too_far(m, p) || m.home.is_some() || !wants_hive(m, cx) || !is_hive(cx, p) {
            return false;
        }
        // `hasReachedTarget`.
        !closer_than(m, p, 2) && !nav_of(m).path.as_ref().is_some_and(|path| path.target == p && path.reached && path.done())
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_use(m, cx)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        (st(m).travelling, self.stuck) = (0, 0);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        (st(m).travelling, self.stuck) = (0, 0);
        nav_of(m).stop();
        nav_of(m).visited_multiplier = 1.0;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = hive(m) else { return };
        st(m).travelling += 1;
        if st(m).travelling > adjusted(self, 2400) {
            return give_up_hive(m);
        }
        if nav_of(m).in_progress() {
            return;
        }
        if !closer_than(m, p, 16) {
            if too_far(m, p) {
                drop_hive(m);
            } else {
                path_randomly_towards(m, cx, p);
            }
            return;
        }
        // `pathfindDirectlyTowards`.
        let near = if closer_than(m, p, 3) { 1 } else { 2 };
        nav(m, |n, m| {
            n.visited_multiplier = 10.0;
            n.move_to_pos(m, cx, p.map(|v| v as f64), near, 1.0)
        });
        let path = nav_of(m).path.clone();
        match path {
            Some(path) if path.reached => {
                if self.last.as_ref().is_some_and(|l| path.same_as(l)) {
                    self.stuck += 1;
                    if self.stuck > 60 {
                        drop_hive(m);
                        self.stuck = 0;
                    }
                } else {
                    self.last = Some(path);
                }
            }
            _ => give_up_hive(m),
        }
    }
    goal_any!();
}

/// `BeeGoToKnownFlowerGoal`: after half a minute without nectar, back to the flower it
/// remembers.
#[derive(Clone)]
struct GoToFlower;

impl Goal for GoToFlower {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(p) = flower(m) else { return false };
        m.home.is_none() && state(m).is_some_and(|s| s.without_nectar > 600) && !closer_than(m, p, 2) && !is_angry(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_use(m, cx)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).travelling = 0;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).travelling = 0;
        nav_of(m).stop();
        nav_of(m).visited_multiplier = 1.0;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = flower(m) else { return };
        st(m).travelling += 1;
        if st(m).travelling > adjusted(self, 2400) {
            drop_flower(m);
        } else if !nav_of(m).in_progress() {
            if too_far(m, p) {
                drop_flower(m);
            } else {
                path_randomly_towards(m, cx, p);
            }
        }
    }
    goal_any!();
}

/// `BeeGrowCropGoal`: pollen falls on the crops it flies over.
#[derive(Clone)]
struct GrowCrop;

impl Goal for GrowCrop {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        state(m).is_some_and(|s| s.crops_grown < MAX_CROPS) && m.rng.float() >= 0.3 && has_nectar(m) && hive_valid(m, cx) && !is_angry(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_use(m, cx)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.rng.int(adjusted(self, 30)) == 0 {
            let p = m.block_pos();
            for i in 1..=2 {
                // (Most ticks there is nothing to grow, so look before asking.)
                let pos = [p[0], p[1] - i, p[2]];
                if BEE_GROWABLES.has(registry().block_index(cx.view.block(pos[0], pos[1], pos[2]))) {
                    cx.push(Action::BeeGrow { bee: m.id, pos });
                }
            }
        }
    }
    goal_any!();
}

/// `BeeWanderGoal`.
#[derive(Clone)]
struct Wander;

impl Goal for Wander {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        nav_of(m).done() && m.rng.int(10) == 0
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        nav_of(m).in_progress()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let threshold = TOO_FAR - if hive(m).is_none() && flower(m).is_none() { 16 } else { 24 };
        let dir = match hive(m) {
            Some(p) if hive_valid(m, cx) && !closer_than(m, p, threshold) => {
                let d = [0, 1, 2].map(|i| p[i] as f64 + 0.5 - m.pos[i]);
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                d.map(|v| if len < 1.0e-5 { 0.0 } else { v / len })
            }
            _ => view_vector(m.pitch, m.yaw),
        };
        let to = match pos::hover(m, cx, 8, 7, dir[0], dir[2], PI / 2.0, 3, 1) {
            Some(p) => Some(p),
            None => pos::air_and_water(m, cx, 8, 4, -2, dir[0], dir[2], (PI / 2.0) as f64),
        };
        if let Some(p) = to {
            nav(m, |n, m| n.move_to_pos(m, cx, p, 1, 1.0));
        }
    }
    goal_any!();
}

/// `BeeHurtByOtherGoal`: only while angry, and calling the bees around it when it sees who
/// it was.
#[derive(Clone)]
struct BeeHurtBy(HurtByTarget);

impl Goal for BeeHurtBy {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        is_angry(m, cx) && self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let by = m.last_hurt_by_mob.and_then(|id| cx.scene.get(id)).cloned();
        self.0.alert_others = by.is_some_and(|t| line_of_sight(m, cx, &t));
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// `BeeBecomeAngryTargetGoal`.
#[derive(Clone)]
struct BecomeAngry(NearestAttackableTarget);

impl Goal for BecomeAngry {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        angry_unstung(m, cx) && self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        angry_unstung(m, cx) && m.target.is_some() && self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// Whether hives let it out again (`EntityTypeTags.BEEHIVE_INHABITORS`).
pub fn lives_in_hives(t: u16) -> bool {
    super::super::types::is(t, "beehive_inhabitors")
}
