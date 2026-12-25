//! `Fox`: sleeps through the day in the shade, hunts chickens, rabbits, fish and baby
//! turtles (stalk, crouch, pounce, now and then head first into the snow), carries an item
//! in its mouth and eats it, picks berries, and defends the players it trusts.

use crate::game::mob::scene::Kinds;
use super::super::blocks::PathType;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::goals::animal::{Breed, FollowParent};
use super::super::goals::basic::{LookAtPlayer, Panic, RandomStroll};
use super::super::goals::block::MoveToBlock;
use super::super::goals::combat::{AvoidEntity, LeapAtTarget, MeleeAttack};
use super::super::goals::monster::FleeSun;
use super::super::goals::target::{NearestAttackableTarget, TargetBase, follow_distance};
use super::super::goals::{Targeting, nav, nav_of, pos};
use super::super::nav::{LookKind, MoveKind, can_see_sky, look_tick, standard_move};
use super::super::scene::{Ent, ItemEnt};
use super::super::spawn::{Group, biome_in, finalize_base};
use super::super::types_gen::{base, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, SpawnReason, combat, consume, data::Value, motion, pickup, save, slot, types, view};
use super::animal::{ItemTag, animal_interact, baby_dims};
use super::enderman::ClimbOnTopOfPowderSnow;
use super::{Behavior, Interact, Kind};
use crate::data::blocks::{flag as bflag, registry};
use crate::data::items::item_id;
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::game::loot::This;
use crate::goal_any;
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

static FOX_FOOD: ItemTag = ItemTag::new("fox_food");

const SITTING: u8 = 1;
const CROUCHING: u8 = 4;
const INTERESTED: u8 = 8;
const POUNCING: u8 = 16;
const SLEEPING: u8 = 32;
const FACEPLANTED: u8 = 64;
const DEFENDING: u8 = 128;

/// `Fox.Variant`.
const VARIANTS: [&str; 2] = ["red", "snow"];
/// `reducedTickDelay(140)`: how long at most a fox waits before it lies down again.
const WAIT_BEFORE_SLEEP: i32 = 70;
const FULL_CROUCH: f32 = 5.0;

pub struct Fox;
pub static FOX: Fox = Fox;

#[derive(Clone, Debug, Default)]
pub struct State {
    crouch: f32,
    since_eaten: i32,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Fox(_)) {
        m.kind = Kind::Fox(State::default());
    }
    match &mut m.kind {
        Kind::Fox(s) => s,
        _ => unreachable!(),
    }
}

fn has(m: &Mob, f: u8) -> bool {
    m.data.flag(meta::FOX_FLAGS, f)
}
/// `Fox.isCrouching`: about to pounce.
pub fn crouches(m: &Mob) -> bool {
    m.ty == crate::game::mob::types_gen::id::FOX && has(m, CROUCHING)
}
fn set(m: &mut Mob, f: u8, on: bool) {
    m.data.set_flag(meta::FOX_FLAGS, f, on);
}

/// `clearStates`.
fn clear_states(m: &mut Mob) {
    set(m, INTERESTED | CROUCHING | SITTING | SLEEPING | DEFENDING | FACEPLANTED, false);
}

fn can_move(m: &Mob) -> bool {
    !has(m, SLEEPING) && !has(m, SITTING) && !has(m, FACEPLANTED)
}

fn trusted(m: &Mob) -> impl Iterator<Item = Uuid> + use<> {
    let id = |i: u8| if let Value::Uuid(u) = m.data.get(i) { *u } else { None };
    [id(meta::FOX_TRUSTED_ID_0), id(meta::FOX_TRUSTED_ID_1)].into_iter().flatten()
}

fn trusts(m: &Mob, e: &Ent) -> bool {
    trusted(m).any(|u| u == e.uuid)
}

/// `addTrustedEntity`.
fn trust(m: &mut Mob, u: Uuid) {
    let first = matches!(m.data.get(meta::FOX_TRUSTED_ID_0), Value::Uuid(Some(_)));
    m.data.set(if first { meta::FOX_TRUSTED_ID_1 } else { meta::FOX_TRUSTED_ID_0 }, Value::Uuid(Some(u)));
}

/// `isConsumableFood`.
fn edible(s: &ItemStack) -> bool {
    s.food().is_some() && s.consume_ticks().is_some()
}

fn mouth(m: &Mob) -> &ItemStack {
    &m.equipment[slot::MAINHAND]
}

fn stalkable(e: &Ent) -> bool {
    matches!(e.ty, ty::CHICKEN | ty::RABBIT) && !e.player
}
fn land_prey(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    stalkable(e)
}
/// `Turtle.BABY_ON_LAND_SELECTOR`.
fn baby_turtle(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::TURTLE && e.has(Ent::BABY) && !e.has(Ent::IN_WATER)
}
/// `AbstractSchoolingFish`.
fn schooling_fish(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    matches!(e.ty, ty::COD | ty::SALMON | ty::TROPICAL_FISH)
}

/// `setTargetGoals`: red foxes go for what lives on land first, snow foxes for fish.
fn set_target_goals(m: &mut Mob) {
    let red = m.data.int(meta::FOX_TYPE) == 0;
    let (land, fish) = if red { (4, 6) } else { (6, 4) };
    m.ai.targets.add(land, NearestAttackableTarget::of(land_prey, false).only(Kinds::Few(&[ty::CHICKEN, ty::RABBIT])));
    m.ai.targets.add(land, NearestAttackableTarget::of(baby_turtle, false).only(Kinds::One(ty::TURTLE)));
    m.ai.targets.add(fish, NearestAttackableTarget::of(schooling_fish, false).only(Kinds::Few(&[ty::COD, ty::SALMON, ty::TROPICAL_FISH])).interval(20));
}

/// `Fox.isPathClear`: three blocks of free air above the line to the target.
fn path_clear(m: &Mob, cx: &Cx, t: &Ent) -> bool {
    let (zd, xd) = (t.pos[2] - m.pos[2], t.pos[0] - m.pos[0]);
    let slope = zd / xd;
    let r = registry();
    for i in 0..6 {
        let part = (i as f32 / 6.0) as f64;
        let (x, z) = if slope == 0.0 { (xd * part, 0.0) } else { (zd * part / slope, zd * part) };
        for j in 1..4 {
            let s = cx.view.block((m.pos[0] + x).floor() as i32, (m.pos[1] + j as f64).floor() as i32, (m.pos[2] + z).floor() as i32);
            if !r.info(s).has(bflag::REPLACEABLE) && !r.info(s).has(bflag::AIR) {
                return false;
            }
        }
    }
    true
}

fn sound(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str) {
    combat::mob_sound(m, cx, java, bedrock, 1.0, 1.0);
}

/// Where the fox looks (`getLookAngle`).
fn look_angle(m: &Mob) -> [f64; 3] {
    motion::view_vector(m.pitch, m.yaw)
}

fn avoids_player(m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.player && !e.has(Ent::CROUCHING) && !trusts(m, e) && !has(m, DEFENDING)
}
fn avoids_wolf(m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::WOLF && !e.has(Ent::TAME) && !has(m, DEFENDING)
}
fn avoids_bear(m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::POLAR_BEAR && !has(m, DEFENDING)
}

/// `FoxMeleeAttackGoal.checkAndPerformAttack`.
fn bite(g: &mut MeleeAttack, m: &mut Mob, cx: &mut Cx, t: &Ent) {
    if g.can_perform(m, cx, t) {
        g.reset_cooldown();
        let b = m.b;
        b.do_hurt_target(m, cx, t.id);
        sound(m, cx, "entity.fox.bite", "");
    }
}

/// `FoxBreedGoal.start`: both parents drop what they were at.
fn start_breeding(m: &mut Mob, cx: &mut Cx, partner: i32) {
    clear_states(m);
    cx.push(Action::Tell { id: partner, about: m.id, f: |m, _, _| clear_states(m) });
}

impl Behavior for Fox {
    fn create(&self, m: &mut Mob) {
        st(m);
        m.ai.mover.kind = MoveKind::Custom;
        m.ai.look.kind = LookKind::Custom;
        m.ai.set_malus(PathType::DamagingInNeighbor, 0.0);
        m.ai.set_malus(PathType::Damaging, 0.0);
        m.can_pick_up_loot = true;
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.nav.required_len = 32.0;
        m.ai.nav.can_float = true;
        m.ai.goals.add(0, FoxFloat);
        m.ai.goals.add(0, ClimbOnTopOfPowderSnow);
        m.ai.goals.add(1, Faceplant { countdown: 0 });
        m.ai.goals.add(2, Panic::new(2.2).only_if(|m| !has(m, DEFENDING)));
        m.ai.goals.add(3, Breed::new(1.0).on_start(start_breeding));
        m.ai.goals.add(4, AvoidEntity::new(avoids_player, 16.0, 1.6, 1.4).only(Kinds::One(ty::PLAYER)));
        m.ai.goals.add(4, AvoidEntity::new(avoids_wolf, 8.0, 1.6, 1.4).only(Kinds::One(ty::WOLF)));
        m.ai.goals.add(4, AvoidEntity::new(avoids_bear, 8.0, 1.6, 1.4).only(Kinds::One(ty::POLAR_BEAR)));
        m.ai.goals.add(5, StalkPrey);
        m.ai.goals.add(6, Pounce);
        m.ai.goals.add(6, SeekShelter { interval: reduced(100), wanted: [0.0; 3] });
        m.ai.goals.add(
            7,
            MeleeAttack::new(1.2_f32 as f64, true)
                .start_if(|m| !has(m, SITTING) && !has(m, SLEEPING) && !has(m, CROUCHING) && !has(m, FACEPLANTED))
                .on_start(|m| set(m, INTERESTED, false))
                .perform(bite),
        );
        let countdown = m.rng.int(WAIT_BEFORE_SLEEP);
        m.ai.goals.add(7, Sleep { countdown });
        m.ai.goals.add(8, FoxFollowParent(FollowParent::new(1.25)));
        m.ai.goals.add(9, StrollThroughVillage { interval: reduced(200), wanted: None });
        let mut berries = MoveToBlock::new(1.2_f32 as f64, 12, 1);
        berries.accept = 2.0;
        berries.recalc_every = 100;
        m.ai.goals.add(10, EatBerries { base: berries, waited: 0 });
        m.ai.goals.add(10, LeapAtTarget::new(0.4));
        m.ai.goals.add(11, RandomStroll::avoiding_water(1.0));
        m.ai.goals.add(11, SearchForItems);
        m.ai.goals.add(12, LookAtPlayer::players(24.0).only_if(|m| !has(m, FACEPLANTED) && !has(m, INTERESTED)));
        m.ai.goals.add(13, PerchAndSearch { rel: [0.0; 2], look_time: 0, looks: 0 });
        m.ai.targets.add(3, DefendTrusted { base: TargetBase::new(false, false), trusted: None, hurt_by: None, timestamp: 0 });
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        let p = m.block_pos();
        let mut v = biome_in(cx.view.biome(p[0], p[1], p[2]), "spawns_snow_foxes") as i32;
        let mut baby = false;
        if group.started && group.flag {
            v = group.variant;
            baby = group.size >= 2;
        } else {
            *group = Group::ageable(false, 0.05);
            group.variant = v;
            group.flag = true;
        }
        m.data.set_int(meta::FOX_TYPE, v);
        if baby {
            m.set_baby_age(super::animal::BABY_START_AGE);
        }
        set_target_goals(m);
        // populateDefaultEquipmentSlots
        if m.rng.float() < 0.2 {
            let odds = m.rng.float();
            let name = if odds < 0.05 {
                "emerald"
            } else if odds < 0.2 {
                "egg"
            } else if odds < 0.4 {
                if m.rng.bool() { "rabbit_foot" } else { "rabbit_hide" }
            } else if odds < 0.6 {
                "wheat"
            } else if odds < 0.8 {
                "leather"
            } else {
                "feather"
            };
            if let Some(id) = item_id(name) {
                m.set_item(slot::MAINHAND, ItemStack::new(id, 1));
            }
        }
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.6 * 0.6, 0.7 * 0.6, 0.34375))
    }
    fn scene_flags(&self, m: &Mob) -> u64 {
        if has(m, SLEEPING) { Ent::SLEEPING } else { 0 }
    }

    // ----- moving and looking -----
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if can_move(m) {
            standard_move(m, cx);
        }
    }
    fn look_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if has(m, SLEEPING) {
            return;
        }
        let keep = has(m, POUNCING) || has(m, CROUCHING) || has(m, INTERESTED) || has(m, FACEPLANTED);
        m.ai.look.kind = if keep { LookKind::KeepPitch } else { LookKind::Standard };
        look_tick(m, cx);
        m.ai.look.kind = LookKind::Custom;
    }

    // ----- ticking -----
    /// The part of `Fox.aiStep` before `super.aiStep()`: eating what is in its mouth.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if m.alive() && !m.no_ai {
            st(m).since_eaten += 1;
            if edible(mouth(m)) && m.target.is_none() && m.on_ground && !has(m, SLEEPING) {
                let since = st(m).since_eaten;
                if since > 600 {
                    let food = mouth(m).clone();
                    let left = consume::finish(m, cx, food);
                    m.set_item(slot::MAINHAND, left);
                    st(m).since_eaten = 0;
                } else if since > 560 && m.rng.float() < 0.1 {
                    self.eating_sound(m, cx);
                    cx.push(Action::EntityEvent { id: m.id, event: 45 });
                    // (Bedrock's crumbs crunch by themselves.)
                    cx.push(Action::Fed { id: m.id, item: mouth(m).with_count(1), grows: false });
                }
            }
            if m.target.and_then(|id| cx.scene.get(id)).is_none_or(|t| !t.alive()) {
                set(m, CROUCHING | INTERESTED, false);
            }
        }
        if has(m, SLEEPING) || m.health <= 0.0 {
            m.jumping = false;
            m.xxa = 0.0;
            m.zza = 0.0;
        }
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if has(m, DEFENDING) {
            // setTarget(null) ends the defence.
            if m.target.is_none() {
                set(m, DEFENDING, false);
            } else if m.rng.float() < 0.05 {
                sound(m, cx, "entity.fox.aggro", "mad");
            }
        }
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.no_ai {
            let wet = m.in_water();
            if wet || m.target.is_some() || cx.thundering {
                set(m, SLEEPING, false);
            }
            if wet || has(m, SLEEPING) {
                set(m, SITTING, false);
            }
            if has(m, FACEPLANTED) && m.rng.float() < 0.2 {
                let p = m.block_pos();
                cx.push(Action::BreakEffect { pos: p, state: cx.view.block(p[0], p[1], p[2]) });
            }
        }
        let crouching = has(m, CROUCHING);
        let s = st(m);
        s.crouch = if crouching { (s.crouch + 0.2).min(FULL_CROUCH) } else { 0.0 };
    }

    // ----- items -----
    fn can_hold_item(&self, m: &Mob, item: &ItemStack) -> bool {
        let since = if let Kind::Fox(s) = &m.kind { s.since_eaten } else { 0 };
        let held = mouth(m);
        held.is_empty() || (since > 0 && edible(item) && !edible(held))
    }
    /// `Fox.pickUpItem`: one item into the mouth; the rest of the stack stays behind and
    /// what it carried before is spat out.
    fn pick_up_item(&self, m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
        if stack.is_empty() || !self.can_hold_item(m, stack) {
            return;
        }
        let one = stack.split(1);
        if !stack.is_empty() {
            let rest = std::mem::replace(stack, ItemStack::EMPTY);
            combat::drop_item(m, cx, rest);
        }
        let old = mouth(m).clone();
        if !old.is_empty() {
            let l = look_angle(m);
            let at = [m.pos[0] + l[0], m.pos[1] + 1.0, m.pos[2] + l[2]];
            let vel = [m.rng.double() * 0.2 - 0.1, 0.2, m.rng.double() * 0.2 - 0.1];
            sound(m, cx, "entity.fox.spit", "spit");
            cx.push(Action::TossItem { pos: at, stack: old, vel, delay: 40, by: m.uuid });
        }
        pickup::set_slot_and_drop_when_killed(m, cx, slot::MAINHAND, one);
        st(m).since_eaten = 0;
    }
    /// `dropAllDeathLoot`: what it carries always drops.
    fn on_death(&self, m: &mut Mob, cx: &mut Cx, _d: &Damage) {
        let held = mouth(m).clone();
        if !held.is_empty() {
            combat::drop_item(m, cx, held);
            m.set_item(slot::MAINHAND, ItemStack::EMPTY);
        }
    }

    // ----- sounds -----
    /// `playAmbientSound`: snores while asleep; at night, with nobody near, it screeches.
    fn play_ambient(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        let pick = |m: &mut Mob, cx: &Cx| {
            if has(m, SLEEPING) {
                return ("entity.fox.sleep", "sleep");
            }
            if !cx.is_bright_outside() && m.rng.float() < 0.1 {
                let area = m.bb().inflate(16.0, 16.0, 16.0);
                if !cx.scene.players().any(|p| !p.has(Ent::SPECTATOR) && p.bb.intersects(&area)) {
                    return ("entity.fox.screech", "screech");
                }
            }
            ("entity.fox.ambient", "ambient")
        };
        let first = pick(m, cx);
        if first.1 == "screech" {
            let pitch = combat::voice_pitch(m);
            combat::mob_sound(m, cx, first.0, first.1, 2.0, pitch);
        } else {
            // Vanilla asks for the sound a second time here.
            let (java, bedrock) = pick(m, cx);
            combat::make_sound(m, cx, java, bedrock);
        }
        true
    }
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        sound(m, cx, "entity.fox.eat", "");
    }

    // ----- players and cubs -----
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOX_FOOD.has(item.id)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        animal_interact(m, cx, player, item)
    }
    /// A cub trusts the players who fed its parents.
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        let mine = a.data.int(meta::FOX_TYPE);
        let v = if a.rng.bool() { mine } else { b.map_or(mine, |b| b.data.int(meta::FOX_TYPE)) };
        c.data.set_int(meta::FOX_TYPE, v);
        if let Some(b) = b {
            let online = |u: Option<Uuid>| u.filter(|&u| cx.scene.player_by_uuid(u).is_some());
            let (first, second) = (online(a.love_cause), online(b.love_cause));
            for u in [first, second.filter(|_| first != second)].into_iter().flatten() {
                trust(&mut c, u);
            }
        }
        Some(c)
    }
    fn egg_child(&self, _m: &Mob, child: &mut Mob, player: &Ent) {
        trust(child, player.uuid);
    }

    // ----- saving -----
    fn save(&self, m: &Mob, c: &mut Compound) {
        let list: Vec<Tag> = trusted(m).map(save::uuid_tag).collect();
        c.insert("Trusted", Tag::List(11, list));
        c.insert("Sleeping", Tag::Byte(has(m, SLEEPING) as i8));
        c.insert("Type", Tag::String(VARIANTS[(m.data.int(meta::FOX_TYPE) & 1) as usize].into()));
        c.insert("Sitting", Tag::Byte(has(m, SITTING) as i8));
        c.insert("Crouching", Tag::Byte(has(m, CROUCHING) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        m.data.set(meta::FOX_TRUSTED_ID_0, Value::Uuid(None));
        m.data.set(meta::FOX_TRUSTED_ID_1, Value::Uuid(None));
        for u in c.list("Trusted").into_iter().flatten().filter_map(save::uuid_of) {
            trust(m, u);
        }
        let on = |k: &str| c.flag(k);
        set(m, SLEEPING, on("Sleeping"));
        m.data.set_int(meta::FOX_TYPE, (c.str("Type") == Some("snow")) as i32);
        set(m, SITTING, on("Sitting"));
        set(m, CROUCHING, on("Crouching"));
        set_target_goals(m);
    }
    fn apply_component(&self, m: &mut Mob, name: &str, value: &Tag) {
        if name == "fox/variant" {
            if let Some(i) = value.as_str().and_then(|n| VARIANTS.iter().position(|v| *v == n)) {
                m.data.set_int(meta::FOX_TYPE, i as i32);
            }
        }
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        t.components.push(("fox/variant".to_string(), VARIANTS[(m.data.int(meta::FOX_TYPE) & 1) as usize].to_string()));
    }
}

// ----- goals -----

/// `FoxFloatGoal`: swims in anything deeper than a quarter block, wide awake.
#[derive(Clone)]
struct FoxFloat;

impl Goal for FoxFloat {
    fn flags(&self) -> u8 {
        flag::JUMP
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.water.height > 0.25 || m.in_lava()
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        clear_states(m);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if m.rng.float() < 0.8 {
            m.ai.jump.jump();
        }
    }
    goal_any!();
}

/// `FaceplantGoal`: stuck head first in the snow for two seconds.
#[derive(Clone)]
struct Faceplant {
    countdown: i32,
}

impl Goal for Faceplant {
    fn flags(&self) -> u8 {
        flag::LOOK | flag::JUMP | flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        has(m, FACEPLANTED)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        has(m, FACEPLANTED) && self.countdown > 0
    }
    fn start(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.countdown = adjusted(self, 40);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, FACEPLANTED, false);
    }
    fn tick(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.countdown -= 1;
    }
    goal_any!();
}

/// `StalkPreyGoal`: walk up to a chicken or rabbit, and crouch six blocks away from it.
#[derive(Clone)]
struct StalkPrey;

impl Goal for StalkPrey {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if has(m, SLEEPING) {
            return false;
        }
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)) else { return false };
        t.alive() && stalkable(t) && m.dist_sqr(t.pos) > 36.0 && !has(m, CROUCHING) && !has(m, INTERESTED) && !m.jumping
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, SITTING | FACEPLANTED, false);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        match m.target.and_then(|id| cx.scene.get(id)).filter(|t| path_clear(m, cx, t)) {
            Some(t) => {
                set(m, INTERESTED | CROUCHING, true);
                nav_of(m).stop();
                watch(m, t);
            }
            None => set(m, INTERESTED | CROUCHING, false),
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)) else { return };
        watch(m, t);
        if m.dist_sqr(t.pos) <= 36.0 {
            set(m, INTERESTED | CROUCHING, true);
            nav_of(m).stop();
        } else {
            nav(m, |n, m| n.move_to_entity(m, cx, t.pos, 1.5));
        }
    }
    goal_any!();
}

/// `setLookAt(target, getMaxHeadYRot(), getMaxHeadXRot())`.
fn watch(m: &mut Mob, t: &Ent) {
    let (y, x) = (m.b.max_head_y_rot(m) as f32, m.b.max_head_x_rot(m) as f32);
    m.ai.look.set_with(t.eye(), y, x);
}

/// `FoxPounceGoal`: from a full crouch, leap at the prey and come down on it.
#[derive(Clone)]
struct Pounce;

impl Goal for Pounce {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if st(m).crouch != FULL_CROUCH {
            return false;
        }
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).filter(|t| t.alive()) else { return false };
        let clear = path_clear(m, cx, t);
        if !clear {
            set(m, CROUCHING | INTERESTED, false);
        }
        clear
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.target.and_then(|id| cx.scene.get(id)).is_none_or(|t| !t.alive()) {
            return false;
        }
        let yd = m.vel[1];
        (yd * yd >= 0.05_f32 as f64 || m.pitch.abs() >= 15.0 || !m.on_ground) && !has(m, FACEPLANTED)
    }
    fn interruptible(&self) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.jumping = true;
        set(m, POUNCING, true);
        set(m, INTERESTED, false);
        if let Some(t) = m.target.and_then(|id| cx.scene.get(id)) {
            m.ai.look.set_with(t.eye(), 60.0, 30.0);
            let d = [t.pos[0] - m.pos[0], t.pos[1] - m.pos[1], t.pos[2] - m.pos[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let n = if l < 1.0e-5 { 0.0 } else { 1.0 / l };
            m.vel[0] += d[0] * n * 0.8;
            m.vel[1] += 0.9;
            m.vel[2] += d[2] * n * 0.8;
        }
        nav_of(m).stop();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, CROUCHING | INTERESTED | POUNCING, false);
        st(m).crouch = 0.0;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let t = m.target.and_then(|id| cx.scene.get(id));
        if let Some(t) = t {
            m.ai.look.set_with(t.eye(), 60.0, 30.0);
        }
        if !has(m, FACEPLANTED) {
            let v = m.vel;
            if v[1] * v[1] < 0.03_f32 as f64 && m.pitch != 0.0 {
                m.pitch -= 0.2 * m.pitch;
            } else {
                let along = (v[0] * v[0] + v[2] * v[2]).sqrt();
                let up = v[1] * if m.jumping && v[1] > 0.0 { 6.5 } else { 1.0 };
                let len = (along * along + up * up).sqrt();
                if len > 1.0e-5_f32 as f64 {
                    m.pitch = ((-up).signum() * (along / len).acos() * (180.0 / std::f32::consts::PI) as f64) as f32;
                }
            }
        }
        if let Some(t) = t.filter(|t| m.dist_sqr(t.pos) <= 4.0) {
            let b = m.b;
            b.do_hurt_target(m, cx, t.id);
        } else if m.pitch > 0.0 && m.on_ground && m.vel[1] as f32 != 0.0 {
            let p = m.block_pos();
            if registry().block_of(cx.view.block(p[0], p[1], p[2])).name == "snow" {
                m.pitch = 60.0;
                m.set_target(None);
                set(m, FACEPLANTED, true);
            }
        }
    }
    goal_any!();
}

/// `SeekShelterGoal`: out of the sun by day (away from villages), out of a storm at once.
#[derive(Clone)]
struct SeekShelter {
    interval: i32,
    wanted: [f64; 3],
}

impl Goal for SeekShelter {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if has(m, SLEEPING) || m.target.is_some() {
            return false;
        }
        let p = m.block_pos();
        if !(cx.thundering && can_see_sky(cx.view, p)) {
            if self.interval > 0 {
                self.interval -= 1;
                return false;
            }
            self.interval = 100;
            if !cx.is_bright_outside() || !can_see_sky(cx.view, p) || cx.poi.is_village(p) {
                return false;
            }
        }
        match FleeSun::hide_pos(m, cx) {
            Some(p) => {
                self.wanted = p;
                true
            }
            None => false,
        }
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !nav_of(m).done()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        clear_states(m);
        let to = self.wanted;
        nav(m, |n, m| n.move_to(m, cx, to, 1.25));
    }
    goal_any!();
}

/// `FoxAlertableEntitiesSelector`.
fn alarming(m: &Mob, e: &Ent) -> bool {
    if e.player && (e.has(Ent::SPECTATOR) || e.has(Ent::CREATIVE)) {
        return false;
    }
    if !e.player {
        let t = types::get(e.ty);
        if e.ty == ty::FOX {
            return false;
        }
        if stalkable(e) || t.is_a(base::MONSTER) {
            return true;
        }
        if t.is_a(base::TAMABLEANIMAL) {
            return !e.has(Ent::TAME);
        }
    }
    !trusts(m, e) && !e.has(Ent::SLEEPING) && !e.has(Ent::CROUCHING)
}

/// `FoxBehaviorGoal.alertable`: something within 12 blocks keeps the fox on its toes.
fn alertable(m: &mut Mob, cx: &Cx) -> bool {
    let cond = Targeting::combat().range(12.0).ignore_line_of_sight();
    let area = m.bb().inflate(12.0, 6.0, 12.0);
    let near: Vec<&Ent> = cx.scene.touching(&area).filter(|e| e.living() && e.id != m.id && alarming(m, e)).collect();
    near.into_iter().any(|e| cond.test(m, cx, e))
}

/// `FoxBehaviorGoal.hasShelter`.
fn sheltered(m: &Mob, cx: &Cx) -> bool {
    let p = [m.pos[0].floor() as i32, m.bb().max[1].floor() as i32, m.pos[2].floor() as i32];
    !can_see_sky(cx.view, p) && m.b.walk_target_value(m, cx, p) >= 0.0
}

/// `SleepGoal`: curl up in the shade while it is day and nothing is about.
#[derive(Clone)]
struct Sleep {
    countdown: i32,
}

impl Sleep {
    fn can_sleep(&mut self, m: &mut Mob, cx: &Cx) -> bool {
        if self.countdown > 0 {
            self.countdown -= 1;
            return false;
        }
        cx.is_bright_outside() && sheltered(m, cx) && !alertable(m, cx) && !m.in_powder_snow
    }
}

impl Goal for Sleep {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK | flag::JUMP
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.xxa == 0.0 && m.yya == 0.0 && m.zza == 0.0 && (self.can_sleep(m, cx) || has(m, SLEEPING))
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_sleep(m, cx)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, SITTING | CROUCHING | INTERESTED, false);
        m.jumping = false;
        set(m, SLEEPING, true);
        nav_of(m).stop();
        let p = m.pos;
        m.ai.mover.set_wanted(p, 0.0);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.countdown = m.rng.int(WAIT_BEFORE_SLEEP);
        clear_states(m);
    }
    goal_any!();
}

/// `FoxFollowParentGoal`.
#[derive(Clone)]
struct FoxFollowParent(FollowParent);

impl Goal for FoxFollowParent {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !has(m, DEFENDING) && self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !has(m, DEFENDING) && self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        clear_states(m);
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    goal_any!();
}

/// `FoxStrollThroughVillageGoal`: at night, wander through a village close by.
#[derive(Clone)]
struct StrollThroughVillage {
    interval: i32,
    wanted: Option<[i32; 3]>,
}

fn free_to_roam(m: &Mob) -> bool {
    !has(m, SLEEPING) && !has(m, SITTING) && !has(m, DEFENDING) && m.target.is_none()
}

/// `moveTo` the ground of a column.
fn walk_to_column(m: &mut Mob, cx: &mut Cx, x: i32, z: i32) -> bool {
    let y = cx.view.height(view::HM_MOTION_BLOCKING_NO_LEAVES, x, z);
    nav(m, |n, m| n.move_to(m, cx, [x as f64, y as f64, z as f64], 1.0))
}

impl Goal for StrollThroughVillage {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.has_controlling_passenger() || cx.is_bright_outside() || m.rng.int(self.interval) != 0 || !cx.poi.is_close_to_village(m.block_pos(), 6) {
            return false;
        }
        let to = pos::land_pos_weighted(m, cx, 15, 7, |_, cx, p| -cx.poi.sections_to_village([p[0] >> 4, p[1] >> 4, p[2] >> 4]) as f64);
        self.wanted = to.map(|p| [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32]);
        self.wanted.is_some() && free_to_roam(m)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        self.wanted.is_some() && !nav_of(m).done() && nav_of(m).target_pos() == self.wanted && free_to_roam(m)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        clear_states(m);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(w) = self.wanted else { return };
        let center = [w[0] as f64 + 0.5, w[1] as f64 + 0.5, w[2] as f64 + 0.5];
        if !nav_of(m).done() || m.dist_sqr(center) < 100.0 {
            return;
        }
        // Two fifths of the way back from the goal, then ten blocks that way from here.
        let to = [w[0] as f64 + 0.5, w[1] as f64, w[2] as f64 + 0.5];
        let d = [0, 1, 2].map(|i| (m.pos[i] - to[i]) * 0.4 + to[i] - m.pos[i]);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let n = if l < 1.0e-5 { 0.0 } else { 10.0 / l };
        let (x, z) = ((m.pos[0] + d[0] * n).floor() as i32, (m.pos[2] + d[2] * n).floor() as i32);
        if !walk_to_column(m, cx, x, z) {
            let p = m.block_pos();
            let (dx, dz) = (m.rng.int(16) - 8, m.rng.int(16) - 8);
            walk_to_column(m, cx, p[0] + dx, p[2] + dz);
        }
    }
    goal_any!();
}

/// `FoxEatBerriesGoal`: two seconds beside ripe sweet berries or glow berries, then it
/// picks them.
#[derive(Clone)]
struct EatBerries {
    base: MoveToBlock,
    waited: i32,
}

fn berries(_m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    let r = registry();
    let s = cx.view.block(p[0], p[1], p[2]);
    match r.block_of(s).name {
        "sweet_berry_bush" => matches!(r.prop(s, "age"), Some("2" | "3")),
        "cave_vines" | "cave_vines_plant" => r.prop(s, "berries") == Some("true"),
        _ => false,
    }
}

impl EatBerries {
    fn pick(&self, m: &mut Mob, cx: &mut Cx) {
        let p = self.base.pos;
        let r = registry();
        let s = cx.view.block(p[0], p[1], p[2]);
        // (A sweet berry bush is not asked whether it is ripe: a fox often picks one twice, on the
        // tick between two looks at whether it goes on.)
        let bush = r.block_of(s).name == "sweet_berry_bush";
        if !cx.mob_griefing || !bush && !berries(m, cx, p) {
            return;
        }
        if !bush {
            cx.push(Action::PickBerries { pos: p, by: m.id });
            return;
        }
        let Some(id) = item_id("sweet_berries") else { return };
        let mut n = 1 + m.rng.int(2) + (r.prop(s, "age") == Some("3")) as i32;
        if mouth(m).is_empty() {
            pickup::set_slot(m, cx, slot::MAINHAND, ItemStack::new(id, 1));
            n -= 1;
        }
        if n > 0 {
            cx.push(Action::PopResource { pos: p, stack: ItemStack::new(id, n as u8) });
        }
        sound(m, cx, "block.sweet_berry_bush.pick_berries", "block.sweet_berry_bush.pick");
        cx.push(Action::SetBlockClients { pos: p, state: r.with_prop(s, "age", "1") });
        let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        cx.push(Action::GameEvent { event: GameEvent::BlockChange, pos: at, by: Some(m.id), state: None });
    }
}

impl Goal for EatBerries {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if has(m, SLEEPING) {
            return false;
        }
        let next = if self.base.next_start > 0 { 0 } else { MoveToBlock::default_next(m) };
        self.base.can_use(m, cx, next, berries)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx, berries)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.waited = 0;
        set(m, SITTING, false);
        self.base.start(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if self.base.reached() {
            if self.waited >= 40 {
                self.pick(m, cx);
            } else {
                self.waited += 1;
            }
        } else if m.rng.float() < 0.05 {
            sound(m, cx, "entity.fox.sniff", "");
        }
        self.base.tick(m, cx);
    }
    goal_any!();
}

/// `FoxSearchForItemsGoal`: go and fetch something lying around.
#[derive(Clone)]
struct SearchForItems;

fn first_item<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a ItemEnt> {
    let area = m.bb().inflate(8.0, 8.0, 8.0);
    cx.scene.items_near(&area).find(|i| !i.delayed)
}

impl SearchForItems {
    fn go(m: &mut Mob, cx: &mut Cx) {
        if let Some(p) = first_item(m, cx).map(|i| i.pos) {
            nav(m, |n, m| n.move_to_entity(m, cx, p, 1.2_f32 as f64));
        }
    }
}

impl Goal for SearchForItems {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !mouth(m).is_empty() || m.target.is_some() || m.last_hurt_by_mob.is_some() || !can_move(m) || m.rng.int(reduced(10)) != 0 {
            return false;
        }
        first_item(m, cx).is_some()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        Self::go(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if mouth(m).is_empty() {
            Self::go(m, cx);
        }
    }
    goal_any!();
}

/// `PerchAndSearchGoal`: sit down and look around two to four times.
#[derive(Clone)]
struct PerchAndSearch {
    rel: [f64; 2],
    look_time: i32,
    looks: i32,
}

impl PerchAndSearch {
    fn reset_look(&mut self, m: &mut Mob) {
        let r = std::f64::consts::TAU * m.rng.double();
        self.rel = [r.cos(), r.sin()];
        self.look_time = adjusted(self, 80 + m.rng.int(20));
    }
}

impl Goal for PerchAndSearch {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.last_hurt_by_mob.is_none()
            && m.rng.float() < 0.02
            && !has(m, SLEEPING)
            && m.target.is_none()
            && nav_of(m).done()
            && !alertable(m, cx)
            && !has(m, POUNCING)
            && !has(m, CROUCHING)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        self.looks > 0
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.reset_look(m);
        self.looks = 2 + m.rng.int(3);
        set(m, SITTING, true);
        nav_of(m).stop();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, SITTING, false);
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.look_time -= 1;
        if self.look_time <= 0 {
            self.looks -= 1;
            self.reset_look(m);
        }
        let (y, x) = (m.b.max_head_y_rot(m) as f32, m.b.max_head_x_rot(m) as f32);
        let at = [m.pos[0] + self.rel[0], m.eye()[1], m.pos[2] + self.rel[1]];
        m.ai.look.set_with(at, y, x);
    }
    goal_any!();
}

/// `DefendTrustedTargetGoal`: go for whatever hurt a player the fox trusts.
#[derive(Clone)]
struct DefendTrusted {
    base: TargetBase,
    trusted: Option<i32>,
    hurt_by: Option<i32>,
    timestamp: u64,
}

impl Goal for DefendTrusted {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.rng.int(reduced(10)) != 0 {
            return false;
        }
        // Only the first of the two that is around counts.
        let Some(friend) = trusted(m).find_map(|u| cx.scene.by_uuid(u)) else { return false };
        self.trusted = Some(friend.id);
        self.hurt_by = friend.hurt_by.map(|h| h.0);
        let Some((by, at)) = friend.hurt_by else { return false };
        if at == self.timestamp {
            return false;
        }
        let Some(t) = cx.scene.get(by) else { return false };
        // TRUSTED_TARGET_SELECTOR: something that has hurt somebody.
        if !t.living() || t.hurt_mob.is_none() || trusts(m, t) {
            return false;
        }
        let cond = Targeting::combat().range(follow_distance(m));
        self.base.can_attack(m, cx, t, cond)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.set_target(self.hurt_by);
        if let Some(f) = self.trusted.and_then(|id| cx.scene.get(id)) {
            self.timestamp = f.hurt_by.map_or(0, |h| h.1);
        }
        sound(m, cx, "entity.fox.aggro", "mad");
        set(m, DEFENDING, true);
        set(m, SLEEPING, false);
        self.base.start();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.base.stop(m);
        set(m, DEFENDING, false);
    }
    goal_any!();
}
