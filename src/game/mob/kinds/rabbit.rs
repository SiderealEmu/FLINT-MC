//! `Rabbit`: hops instead of walking (its own move and jump controls), runs from players,
//! wolves and monsters, and eats grown carrots. The killer bunny (type 99) attacks instead.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, flag};
use super::super::goals::animal::{Breed, Tempt};
use super::super::goals::basic::{Float, LookAtPlayer, Panic, RandomStroll};
use super::super::goals::block::MoveToBlock;
use super::super::goals::combat::{AvoidEntity, MeleeAttack};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::nav::{MoveKind, Op, standard_move};
use super::super::scene::Ent;
use super::super::spawn::{Group, biome_in, finalize_base};
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, HitSound, Mob, OnHit, SpawnReason, combat, motion, types};
use super::animal::{BlockTag, ItemTag, animal_interact, baby_dims};
use super::enderman::ClimbOnTopOfPowderSnow;
use super::{Behavior, Interact, Kind};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::game::loot::This;
use crate::goal_any;
use crate::nbt::{Compound, Tag};
use std::sync::Arc;

static RABBIT_FOOD: ItemTag = ItemTag::new("rabbit_food");
static SUPPORTS_CROPS: BlockTag = BlockTag::new("supports_crops");

const FLEE_SPEED: f64 = 2.2;
/// `Variant.EVIL`: the killer bunny.
const EVIL: i32 = 99;
/// `Rabbit.Variant`: id and name.
const VARIANTS: [(i32, &str); 7] = [(0, "brown"), (1, "white"), (2, "black"), (3, "white_splotched"), (4, "gold"), (5, "salt"), (EVIL, "evil")];

pub struct Rabbit;
pub static RABBIT: Rabbit = Rabbit;

#[derive(Clone, Debug, Default)]
pub struct State {
    jump_ticks: i32,
    jump_duration: i32,
    was_on_ground: bool,
    /// Ticks to rest on the ground before the next hop.
    jump_delay: i32,
    /// "MoreCarrotTicks": full until this runs out.
    more_carrots: i32,
    /// `RabbitJumpControl.canJump`.
    can_jump: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Rabbit(_)) {
        m.kind = Kind::Rabbit(State::default());
    }
    match &mut m.kind {
        Kind::Rabbit(s) => s,
        _ => unreachable!(),
    }
}

pub fn variant(m: &Mob) -> i32 {
    m.data.int(meta::RABBIT_TYPE)
}

pub fn evil(m: &Mob) -> bool {
    variant(m) == EVIL
}

fn rabbit_food(item: u16) -> bool {
    RABBIT_FOOD.has(item)
}

fn player(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.player
}
fn wolf(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::WOLF
}
fn monster(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    !e.player && types::get(e.ty).is_a(base::MONSTER)
}

/// `setVariant`: the killer bunny gets armor, claws, goals to go with them and its name.
fn set_variant(m: &mut Mob, v: i32) {
    if v == EVIL {
        m.attrs.set_base(attr::ARMOR, 8.0);
        m.ai.goals.add(4, MeleeAttack::new(1.4, true));
        m.ai.targets.add(1, HurtByTarget::new().alert_others());
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
        m.ai.targets.add(2, NearestAttackableTarget::of(wolf, true).only(Kinds::One(ty::WOLF)));
        m.attrs.set_transient(attr::ATTACK_DAMAGE, "minecraft:evil", 5.0, 0);
        if m.custom_name.is_none() {
            let mut c = Compound::new();
            c.insert("translate", Tag::String("entity.minecraft.killer_bunny".into()));
            m.set_custom_name(Some(Arc::new(Tag::Compound(c))));
        }
    } else {
        m.attrs.remove_modifier(attr::ATTACK_DAMAGE, "minecraft:evil");
    }
    m.data.set_int(meta::RABBIT_TYPE, v);
}

/// `getRandomRabbitVariant`.
fn random_variant(m: &mut Mob, cx: &Cx) -> i32 {
    let p = m.block_pos();
    let biome = cx.view.biome(p[0], p[1], p[2]);
    let r = m.rng.int(100);
    if biome_in(biome, "spawns_white_rabbits") {
        if r < 80 { 1 } else { 3 }
    } else if biome_in(biome, "spawns_gold_rabbits") {
        4
    } else if r < 50 {
        0
    } else if r < 90 {
        5
    } else {
        2
    }
}

/// `setSpeedModifier`: for the path and for where the rabbit is headed right now.
fn set_speed(m: &mut Mob, speed: f64) {
    m.ai.nav.speed = speed;
    let to = m.ai.mover.wanted;
    // RabbitMoveControl.setWantedPosition
    let speed = if m.in_water() { 1.5 } else { speed };
    m.ai.mover.set_wanted(to, speed);
}

fn start_jumping(m: &mut Mob, cx: &mut Cx) {
    m.jumping = true;
    let pitch = ((m.rng.float() - m.rng.float()) * 0.2 + 1.0) * 0.8;
    combat::mob_sound(m, cx, "entity.rabbit.jump", "jump", 1.0, pitch);
    let s = st(m);
    s.jump_duration = 15;
    s.jump_ticks = 0;
}

fn face(m: &mut Mob, x: f64, z: f64) {
    m.yaw = super::super::angle_of(z - m.pos[2], x - m.pos[0]) - 90.0;
}

/// The next spot on the path, if it is following one (`Path.getNextEntityPos`).
fn next_spot(m: &Mob) -> Option<[f64; 3]> {
    let p = m.ai.nav.path.as_ref().filter(|p| !p.done())?;
    Some(p.entity_pos_at(m.width(), p.next))
}

/// `Rabbit.getJumpPower`: small hops when strolling, high ones to get up a step.
fn jump_power(m: &Mob, cx: &Cx) -> f32 {
    let mut power: f32 = if m.ai.mover.speed <= 0.6 { 0.2 } else { 0.3 };
    if next_spot(m).is_some_and(|p| p[1] > m.pos[1] + 0.5) || m.h_collision || (m.jumping && m.ai.mover.wanted[1] > m.pos[1] + 0.5) {
        power = 0.5;
    }
    motion::jump_power_of(m, cx, power / 0.42)
}

impl Behavior for Rabbit {
    fn create(&self, m: &mut Mob) {
        st(m);
        m.ai.mover.kind = MoveKind::Custom;
        // The constructor's `setSpeedModifier(0)`: it is headed for (0, 0, 0) at first, so
        // a new rabbit hops once.
        m.ai.mover.set_wanted([0.0; 3], 0.0);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(1, ClimbOnTopOfPowderSnow);
        m.ai.goals.add(1, Panic::new(FLEE_SPEED).on_tick(|m| set_speed(m, FLEE_SPEED)));
        m.ai.goals.add(2, Breed::new(0.8));
        m.ai.goals.add(3, Tempt::new(1.0, rabbit_food, false));
        m.ai.goals.add(4, AvoidEntity::new(player, 8.0, FLEE_SPEED, FLEE_SPEED).only(Kinds::One(ty::PLAYER)).start_if(|m| !evil(m)));
        m.ai.goals.add(4, AvoidEntity::new(wolf, 10.0, FLEE_SPEED, FLEE_SPEED).only(Kinds::One(ty::WOLF)).start_if(|m| !evil(m)));
        m.ai.goals.add(4, AvoidEntity::new(monster, 4.0, FLEE_SPEED, FLEE_SPEED).only(Kinds::Is(base::MONSTER)).start_if(|m| !evil(m)));
        m.ai.goals.add(5, RaidGarden { base: MoveToBlock::new(0.7_f32 as f64, 16, 1), can_raid: false });
        m.ai.goals.add(6, RandomStroll::avoiding_water(0.6));
        m.ai.goals.add(11, LookAtPlayer::players(10.0));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        // RabbitGroupData: a litter shares its colour, and all but the first are babies.
        let mut v = random_variant(m, cx);
        if group.started && group.flag {
            v = group.variant;
        } else {
            *group = Group::ageable(true, 1.0);
            group.variant = v;
            group.flag = true;
        }
        set_variant(m, v);
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.24, 0.4, 0.39))
    }

    /// `RabbitMoveControl.tick`: it stands still between hops.
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.in_water() && m.ai.mover.op == Op::MoveTo {
            // setWantedPosition swims at 1.5 whatever was asked for.
            m.ai.mover.speed = 1.5;
            m.ai.mover.last_speed = 1.5;
        }
        if m.on_ground && !m.jumping && !m.ai.jump.jump {
            set_speed(m, 0.0);
        } else if matches!(m.ai.mover.op, Op::MoveTo | Op::Jumping) {
            let s = m.ai.mover.last_speed;
            set_speed(m, s);
        }
        standard_move(m, cx);
    }
    /// `RabbitJumpControl.tick`.
    fn jump_tick(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.ai.jump.jump {
            start_jumping(m, cx);
            m.ai.jump.jump = false;
        }
        true
    }
    fn jump_from_ground(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        let power = jump_power(m, cx);
        motion::jump_with(m, power);
        if m.ai.mover.speed > 0.0 && m.vel[0] * m.vel[0] + m.vel[2] * m.vel[2] < 0.01 {
            let up = if m.is_baby() { 0.5 } else { 1.5 };
            motion::move_relative(m, 0.1, [0.0, up, 1.0]);
        }
        cx.push(Action::EntityEvent { id: m.id, event: 1 });
        // What Bedrock's rabbits hop by (JumpDuration).
        m.data.set_attack_pose(18, false, 0);
        true
    }
    /// `customServerAiStep`: rest after landing, then hop on towards where it is going.
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        if st(m).jump_delay > 0 {
            st(m).jump_delay -= 1;
        }
        if st(m).more_carrots > 0 {
            let n = m.rng.int(3);
            let s = st(m);
            s.more_carrots = (s.more_carrots - n).max(0);
        }
        if m.on_ground {
            if !st(m).was_on_ground {
                m.jumping = false;
                let delay = if m.ai.mover.speed < FLEE_SPEED { 10 } else { 3 };
                let s = st(m);
                s.jump_delay = delay;
                s.can_jump = false;
            }
            if evil(m) && st(m).jump_delay == 0 {
                if let Some(t) = m.target.and_then(|id| cx.scene.get(id)).filter(|t| m.dist_sqr(t.pos) < 16.0) {
                    face(m, t.pos[0], t.pos[2]);
                    let s = if m.in_water() { 1.5 } else { m.ai.mover.speed };
                    m.ai.mover.set_wanted(t.pos, s);
                    start_jumping(m, cx);
                    st(m).was_on_ground = true;
                }
            }
            if !m.ai.jump.jump {
                if m.ai.mover.has_wanted() && st(m).jump_delay == 0 {
                    let to = next_spot(m).unwrap_or(m.ai.mover.wanted);
                    face(m, to[0], to[2]);
                    start_jumping(m, cx);
                }
            } else if !st(m).can_jump {
                st(m).can_jump = true;
            }
        }
        st(m).was_on_ground = m.on_ground;
    }
    fn ai_step(&self, m: &mut Mob, _cx: &mut Cx) {
        let s = st(m);
        if s.jump_ticks != s.jump_duration {
            s.jump_ticks += 1;
        } else if s.jump_duration != 0 {
            s.jump_ticks = 0;
            s.jump_duration = 0;
            m.jumping = false;
        }
    }

    fn sound_source(&self, m: &Mob) -> u8 {
        if evil(m) { 5 } else { 6 }
    }
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        // playAttackSound
        let sound = (evil(m) && !m.silent).then(|| HitSound {
            java: "entity.rabbit.attack",
            bedrock: "attack",
            pos: m.pos,
            volume: 1.0,
            pitch: (m.rng.float() - m.rng.float()) * 0.2 + 1.0,
            source: 5,
            mob: Some((m.ty, m.is_baby())),
        });
        combat::do_hurt_target_then(m, cx, target, OnHit { sound, ..Default::default() });
    }

    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        rabbit_food(item.id)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        let mut v = random_variant(a, cx);
        if a.rng.int(20) != 0 {
            let mine = variant(a);
            v = if a.rng.bool() { b.map_or(mine, variant) } else { mine };
        }
        set_variant(&mut c, v);
        Some(c)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        animal_interact(m, cx, player, item)
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("RabbitType", Tag::Int(variant(m)));
        let more = if let Kind::Rabbit(s) = &m.kind { s.more_carrots } else { 0 };
        c.insert("MoreCarrotTicks", Tag::Int(more));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let v = c.int("RabbitType").unwrap_or(0) as i32;
        set_variant(m, if VARIANTS.iter().any(|e| e.0 == v) { v } else { 0 });
        st(m).more_carrots = c.int("MoreCarrotTicks").unwrap_or(0) as i32;
    }
    fn apply_component(&self, m: &mut Mob, name: &str, value: &Tag) {
        if name == "rabbit/variant" {
            if let Some(v) = value.as_str().and_then(|n| VARIANTS.iter().find(|e| e.1 == n)) {
                set_variant(m, v.0);
            }
        }
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        if let Some(v) = VARIANTS.iter().find(|e| e.0 == variant(m)) {
            t.components.push(("rabbit/variant".to_string(), v.1.to_string()));
        }
    }
}

/// `RaidGardenGoal`: a hungry rabbit nibbles a grown carrot down by one stage. Vanilla's
/// `isValidTarget` is false once a crop is picked, so the goal runs for one tick at a time:
/// the rabbit walks there, and eats when a later search finds the crop at its feet.
#[derive(Clone)]
struct RaidGarden {
    base: MoveToBlock,
    can_raid: bool,
}

/// Something crops grow on, with fully grown carrots above.
fn grown_carrots(_m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    let r = registry();
    if !SUPPORTS_CROPS.has(r.block_index(cx.view.block(p[0], p[1], p[2]))) {
        return false;
    }
    let above = cx.view.block(p[0], p[1] + 1, p[2]);
    r.block_of(above).name == "carrots" && r.prop(above, "age") == Some("7")
}

impl Goal for RaidGarden {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.base.next_start > 0 {
            self.base.next_start -= 1;
            return false;
        }
        if !cx.mob_griefing {
            return false;
        }
        self.base.next_start = MoveToBlock::default_next(m);
        self.can_raid = st(m).more_carrots <= 0 && self.base.find_nearest(m, cx, grown_carrots);
        self.can_raid
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.start(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.tick(m, cx);
        let p = self.base.pos;
        let x_max = m.b.max_head_x_rot(m) as f32;
        m.ai.look.set_with([p[0] as f64 + 0.5, p[1] as f64 + 1.0, p[2] as f64 + 0.5], 10.0, x_max);
        if !self.base.reached() {
            return;
        }
        let crop = [p[0], p[1] + 1, p[2]];
        let r = registry();
        let state = cx.view.block(crop[0], crop[1], crop[2]);
        if self.can_raid && r.block_of(state).name == "carrots" {
            let age: i32 = r.prop(state, "age").and_then(|a| a.parse().ok()).unwrap_or(0);
            if age == 0 {
                cx.push(Action::SetBlockClients { pos: crop, state: 0 });
            } else {
                cx.push(Action::SetBlockClients { pos: crop, state: r.with_prop(state, "age", &(age - 1).to_string()) });
                let at = [crop[0] as f64 + 0.5, crop[1] as f64 + 0.5, crop[2] as f64 + 0.5];
                cx.push(Action::GameEvent { event: GameEvent::BlockChange, pos: at, by: Some(m.id), state: None });
                cx.push(Action::BreakEffect { pos: crop, state });
            }
            st(m).more_carrots = 40;
        }
        self.can_raid = false;
        self.base.next_start = 10;
    }
    goal_any!();
}
