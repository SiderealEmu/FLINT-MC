//! Striders (vanilla `Strider`).
//!
//! A strider walks on lava as if it were ground: the top half of a lava source is solid to
//! it, and when it sinks in anyway it bobs back up. Out of lava and off warm blocks it is
//! cold ("suffocating": it shivers, turns purple and walks a third slower), so it looks for
//! lava within eight blocks. Water hurts it. It breeds on warped fungus and follows one
//! held on a stick. One in thirty comes with a zombified piglin in the saddle, one in ten
//! with a baby on its back.

use super::animal::{BlockTag, ItemRef, ItemTag, animal_interact, baby_dims};
use super::{Behavior, Interact};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::mob::blocks::{PathType, pathfindable_land};
use crate::game::mob::fluid::{self, Fluid};
use crate::game::mob::goal::{Goal, flag};
use crate::game::mob::goals::animal::{Breed, FollowParent, Tempt};
use crate::game::mob::goals::basic::{LookAtPlayer, LookTarget, Panic, RandomLookAround, RandomStroll};
use crate::game::mob::goals::block::MoveToBlock;
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{Group, finalize_base};
use crate::game::mob::steer::{self, Rider};
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::{Action, BlockView, Cx, DEG, Jockey, Mob, SpawnReason, combat, cos, interact, ride, sin, slot, view};
use crate::game::physics::Aabb;
use crate::goal_any;
use crate::nbt::Compound;

pub struct Strider;

pub static STRIDER: Strider = Strider;

const SUFFOCATING: &str = "minecraft:suffocating";
static WARM_BLOCKS: BlockTag = BlockTag::new("strider_warm_blocks");
static FOOD: ItemTag = ItemTag::new("strider_food");
static TEMPT_ITEMS: ItemTag = ItemTag::new("strider_tempt_items");
static FUNGUS_ON_A_STICK: ItemRef = ItemRef::new("warped_fungus_on_a_stick");
static SADDLE: ItemRef = ItemRef::new("saddle");

fn tempt_item(i: u16) -> bool {
    TEMPT_ITEMS.has(i)
}

/// `isSuffocating`: cold, away from lava and warm blocks.
pub fn is_suffocating(m: &Mob) -> bool {
    m.data.bool(meta::STRIDER_SUFFOCATING)
}

/// `setSuffocating`: the data flag and a third off its speed.
fn set_suffocating(m: &mut Mob, on: bool) {
    m.data.set_bool(meta::STRIDER_SUFFOCATING, on);
    let has = m.attrs.modifier(attr::MOVEMENT_SPEED, SUFFOCATING).is_some();
    if on && !has {
        m.attrs.set_transient(attr::MOVEMENT_SPEED, SUFFOCATING, -0.34_f32 as f64, 1);
    } else if !on && has {
        m.attrs.remove_modifier(attr::MOVEMENT_SPEED, SUFFOCATING);
    }
}

fn is_saddled(m: &Mob) -> bool {
    !m.equipment[slot::SADDLE].is_empty()
}

fn warm(state: u16) -> bool {
    WARM_BLOCKS.has(registry().block_index(state))
}

/// `StriderGoToLavaGoal.isValidTarget`: lava with room to stand above it.
fn lava_to_stand_in(_m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    registry().block_of(cx.view.block(p[0], p[1], p[2])).name == "lava" && pathfindable_land(cx.view.block(p[0], p[1] + 1, p[2]))
}

/// `StriderGoToLavaGoal`: out of lava, it walks to lava within eight blocks.
struct GoToLava {
    base: MoveToBlock,
}

impl Goal for GoToLava {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::JUMP
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.in_lava() {
            return false;
        }
        let next = if self.base.next_start > 0 { 0 } else { MoveToBlock::default_next(m) };
        self.base.can_use(m, cx, next, lava_to_stand_in)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !m.in_lava() && lava_to_stand_in(m, cx, self.base.pos)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.start(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.base.tick(m, cx);
    }
    goal_any!();
}

/// The jockey part of `finalizeSpawn` for an adult: a zombified piglin with a warped fungus
/// on a stick (and a saddle that always drops), or a baby strider.
fn spawn_jockey(m: &mut Mob, cx: &mut Cx, group: &mut Group) {
    if m.rng.int(30) == 0 && cx.spawn_monsters {
        let mut rider = Mob::new(ty::ZOMBIFIED_PIGLIN, 0, m.pos, SpawnReason::Jockey);
        (rider.yaw, rider.head_yaw, rider.body_yaw) = (m.yaw, m.yaw, m.yaw);
        // `ZombieGroupData(getSpawnAsBabyOdds(random), false)`: rolled with the level's random.
        let mut riders = Group { started: true, baby: m.rng.float() < 0.05, flag: false, ..Group::default() };
        let b = rider.b;
        b.finalize_spawn(&mut rider, cx, &mut riders);
        rider.set_item(slot::MAINHAND, ItemStack::new(FUNGUS_ON_A_STICK.id(), 1));
        m.jockey = Some(Jockey::Carry(Box::new(rider)));
        m.set_item(slot::SADDLE, ItemStack::new(SADDLE.id(), 1));
        m.drop_chances[slot::SADDLE] = 2.0;
        *group = Group::ageable(true, 0.0);
    } else if m.rng.int(10) == 0 {
        let mut rider = Mob::new(ty::STRIDER, 0, m.pos, SpawnReason::Jockey);
        (rider.yaw, rider.head_yaw, rider.body_yaw) = (m.yaw, m.yaw, m.yaw);
        rider.set_baby_age(-24000);
        let b = rider.b;
        b.finalize_spawn(&mut rider, cx, &mut Group::default());
        m.jockey = Some(Jockey::Carry(Box::new(rider)));
        *group = Group::ageable(true, 0.0);
    } else {
        *group = Group::ageable(true, 0.5);
    }
}

impl Behavior for Strider {
    fn can_use_slot(&self, m: &Mob, s: usize) -> bool {
        s != slot::SADDLE || (m.alive() && !m.is_baby())
    }
    fn create(&self, m: &mut Mob) {
        m.ai.set_malus(PathType::Water, -1.0);
        m.ai.set_malus(PathType::Lava, 0.0);
        m.ai.set_malus(PathType::FireInNeighbor, 0.0);
        m.ai.set_malus(PathType::Fire, 0.0);
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(1, Panic::new(1.65));
        m.ai.goals.add(2, Breed::new(1.0));
        m.ai.goals.add(3, Tempt::new(1.4, tempt_item, false));
        let mut lava = MoveToBlock::new(1.0, 8, 2);
        lava.stand_above = false;
        lava.recalc_every = 20;
        m.ai.goals.add(4, GoToLava { base: lava });
        m.ai.goals.add(5, FollowParent::new(1.0));
        m.ai.goals.add(7, RandomStroll::new(1.0).interval(60));
        m.ai.goals.add(8, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(8, RandomLookAround::new());
        m.ai.goals.add(9, LookAtPlayer::new(LookTarget::Mob(ty::STRIDER), 8.0));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if !m.is_baby() {
            spawn_jockey(m, cx, group);
        }
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.45, 0.85, 0.4375))
    }
    fn stands_on_lava(&self, _m: &Mob) -> bool {
        true
    }
    fn stands_on_fluid(&self, _m: &Mob, f: Fluid) -> bool {
        f.is_lava()
    }
    fn sensitive_to_water(&self, _m: &Mob) -> bool {
        true
    }
    /// `checkFallDamage`: lava breaks its fall.
    fn causes_fall_damage(&self, m: &Mob) -> bool {
        !m.in_lava()
    }
    /// `getWalkTargetValue`: lava is where it wants to be, and once in it, nowhere else.
    fn walk_target_value(&self, m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        if fluid::of(cx.view.block(p[0], p[1], p[2])).is_lava() {
            10.0
        } else if m.in_lava() {
            f32::NEG_INFINITY
        } else {
            0.0
        }
    }
    /// The part of `tick` before `super.tick()`: its noises, and whether it is cold.
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.ai.goals.running::<Tempt>() && m.rng.int(140) == 0 {
            let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
            combat::mob_sound(m, cx, "entity.strider.happy", "tempt", v, p);
        } else if m.ai.goals.running::<Panic>() && m.rng.int(60) == 0 {
            let (v, p) = (self.sound_volume(m), combat::voice_pitch(m));
            combat::mob_sound(m, cx, "entity.strider.retreat", "panic", v, p);
        }
        if !m.no_ai {
            let b = m.block_pos();
            let inside = cx.view.block(b[0], b[1], b[2]);
            // `getBlockStateOnLegacy`: the block a fifth of a block below its feet.
            let on = cx.view.block(b[0], (m.pos[1] - 0.2_f32 as f64).floor() as i32, b[2]);
            let in_warm = warm(inside) || warm(on) || m.lava.height > 0.0;
            let on_warm_strider = m.vehicle.and_then(|v| cx.scene.get(v)).is_some_and(|v| v.ty == ty::STRIDER && !v.has(Ent::COLD));
            set_suffocating(m, !in_warm && !on_warm_strider);
        }
    }
    /// `floatStrider`, after the tick: standing on the lava's surface it is on the ground;
    /// deeper in, it rises.
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.in_lava() {
            return;
        }
        let b = m.block_pos();
        // Above the solid half of its block, with no lava over it.
        let above_surface = m.pos[1] > b[1] as f64 + 0.5 - 1.0e-5_f32 as f64;
        if above_surface && !fluid::of(cx.view.block(b[0], b[1] + 1, b[2])).is_lava() {
            m.on_ground = true;
        } else {
            m.vel = [m.vel[0] * 0.5, m.vel[1] * 0.5 + 0.05, m.vel[2] * 0.5];
        }
    }
    /// No ambient sound while it runs away or follows a fungus.
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if m.ai.goals.running::<Panic>() || m.ai.goals.running::<Tempt>() { ("", "") } else { ("entity.strider.ambient", "ambient") }
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    /// `SoundEvents.STRIDER_EAT`, pitched like other mob voices.
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.2;
        combat::mob_sound(m, cx, "entity.strider.eat", "eat", 1.0, pitch);
    }
    /// `getControllingPassenger`: saddled, it goes where a player with a warped fungus on a stick
    /// looks.
    fn player_controlled(&self, m: &Mob, hands: [u16; 2]) -> bool {
        !m.equipment[slot::SADDLE].is_empty() && hands.contains(&FUNGUS_ON_A_STICK.id())
    }
    fn ridden_input(&self, _m: &Mob, _r: &Rider) -> [f64; 3] {
        [0.0, 0.0, 1.0]
    }
    fn tick_ridden(&self, m: &mut Mob, _cx: &mut Cx, _r: &Rider, _input: [f64; 3]) {
        steer::tick_boost(m);
    }
    fn ridden_speed(&self, m: &mut Mob, _r: &Rider) -> f32 {
        let pace = if is_suffocating(m) { 0.35_f32 } else { 0.55 };
        (m.attr(attr::MOVEMENT_SPEED) * pace as f64 * steer::boost_factor(m) as f64) as f32
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        steer::save_boost(m, c);
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        steer::load_boost(m, c);
    }
    /// `mobInteract`: a saddled strider takes a rider (unless fed, sneaked at or taken);
    /// otherwise it is an animal.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        let food = !item.is_empty() && self.is_food(m, item);
        if !food && is_saddled(m) && m.passengers.is_empty() && !player.has(Ent::CROUCHING) {
            cx.push(Action::Mount { passenger: player.id, vehicle: m.id, force: false });
            return Interact::Success;
        }
        match animal_interact(m, cx, player, item) {
            Interact::Pass => interact::saddle(m, cx, item, "entity.strider.saddle"),
            r => r,
        }
    }
    /// `canAddPassenger`: one rider, and none while its eyes are under lava.
    fn can_add_passenger(&self, m: &Mob) -> bool {
        m.passengers.is_empty() && !m.lava.eyes
    }
    fn passengers_inherit_malus(&self, _m: &Mob) -> bool {
        true
    }
    /// `getDismountLocationForPassenger`: ahead of where the passenger looks (then a little
    /// to either side), on the first block from the strider's top down to half a block under
    /// its feet that is not lava and has a floor it fits on; else on top of the strider.
    fn dismount_to(&self, m: &Mob, v: &dyn BlockView, yaw: f32, width: f64, poses: &[(f64, f64, i32)]) -> Option<([f64; 3], Option<i32>)> {
        let bb = m.bb();
        let (top, bottom) = (bb.max[1], bb.min[1] - 0.5);
        let dist = (m.width() + width + 1.0e-5_f32 as f64) / 2.0;
        let mut cells: Vec<[i32; 3]> = Vec::new();
        for turn in [0.0, -22.5, 22.5, -45.0, 45.0_f32] {
            // getCollisionHorizontalEscapeVector
            let (dx, dz) = (-sin((yaw + turn) * DEG), cos((yaw + turn) * DEG));
            let scale = dx.abs().max(dz.abs());
            let (x, z) = ((m.pos[0] + dx as f64 * dist / scale as f64).floor() as i32, (m.pos[2] + dz as f64 * dist / scale as f64).floor() as i32);
            let (mut by, mut y) = (top.floor() as i32, top);
            while y > bottom {
                if !cells.contains(&[x, by, z]) {
                    cells.push([x, by, z]);
                }
                by -= 1;
                y -= 1.0;
            }
        }
        for [x, y, z] in cells {
            if fluid::of(v.block(x, y, z)).is_lava() {
                continue;
            }
            let h = ride::block_floor_height(v, x, y, z);
            if !ride::floor_valid(h) {
                continue;
            }
            let at = [x as f64 + 0.5, y as f64 + h, z as f64 + 0.5];
            for &(w, ph, pose) in poses {
                if !view::has_collision(v, &Aabb::at(at, w, ph).inflate(-1.0e-7, -1.0e-7, -1.0e-7)) {
                    return Some((at, Some(pose)));
                }
            }
        }
        Some(([m.pos[0], top, m.pos[2]], None))
    }
}
