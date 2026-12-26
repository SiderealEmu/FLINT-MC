//! Goats (vanilla `Goat`, `GoatAi`): they ram whatever stands still too long, leap five
//! blocks up mountains, give milk, and lose a horn when they ram something hard. One in
//! fifty screams.

use super::super::brain::longjump::{self, Jumper};
use super::super::brain::ram::{self, Rammer};
use super::super::brain::{self, Activity, Brain, Mem, Status, Val, animal as animals, sense, tasks};
use super::super::data::pose;
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{attr, id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, SpawnReason, combat};
use super::animal::{ItemRef, ItemTag, animal_interact, baby_dims};
use super::{Behavior, Interact};
use crate::game::ItemStack;
use crate::game::enchant::JavaRandom;
use crate::game::mob::blocks::PathType;
use crate::nbt::{Compound, Tag};

use Status::{Absent, Present};

pub struct Goat;
pub static GOAT: Goat = Goat;

static FOOD: ItemTag = ItemTag::new("goat_food");
static BUCKET: ItemRef = ItemRef::new("bucket");
static MILK_BUCKET: ItemRef = ItemRef::new("milk_bucket");
static HORN: ItemRef = ItemRef::new("goat_horn");

/// `TIME_BETWEEN_LONG_JUMPS`, `TIME_BETWEEN_RAMS`, `TIME_BETWEEN_RAMS_SCREAMER`.
const JUMP_COOLDOWN: (i32, i32) = (600, 1200);
const RAM_COOLDOWN: (i32, i32) = (600, 6000);
const RAM_COOLDOWN_SCREAMER: (i32, i32) = (100, 300);
/// `GOAT_SCREAMING_CHANCE`, `UNIHORN_CHANCE`.
const SCREAMING_CHANCE: f64 = 0.02;
const ONE_HORN_CHANCE: f32 = 0.1;

pub fn screams(m: &Mob) -> bool {
    m.data.bool(meta::GOAT_IS_SCREAMING_GOAT)
}

/// The plain sound, or a screaming goat's.
fn voice(m: &Mob, plain: (&'static str, &'static str), screaming: (&'static str, &'static str)) -> (&'static str, &'static str) {
    if screams(m) { screaming } else { plain }
}

/// `createHorn`: which horn a goat drops is settled by its UUID.
pub fn horn(m: &Mob) -> ItemStack {
    let (hi, lo) = m.uuid.as_u64_pair();
    let bits = hi ^ lo;
    let hash = (bits >> 32) as i32 ^ bits as i32;
    let list = crate::game::loot::registry_set("instrument", if screams(m) { "#minecraft:screaming_goat_horns" } else { "#minecraft:regular_goat_horns" });
    let mut s = ItemStack::new(HORN.id(), 1);
    if let Some(name) = list.get(JavaRandom::new(hash as i64).next_int(list.len() as i32) as usize) {
        crate::game::loot::set_horn(&mut s, name);
    }
    s
}

/// `dropHorn`.
fn drop_horn(m: &mut Mob, cx: &mut Cx) -> bool {
    let (left, right) = (m.data.bool(meta::GOAT_HAS_LEFT_HORN), m.data.bool(meta::GOAT_HAS_RIGHT_HORN));
    if m.is_baby() || !(left || right) {
        return false;
    }
    let lose_left = if left && right { m.rng.bool() } else { left };
    m.data.set_bool(if lose_left { meta::GOAT_HAS_LEFT_HORN } else { meta::GOAT_HAS_RIGHT_HORN }, false);
    let stack = horn(m);
    let mut between = |min: f32, max: f32| (min + m.rng.float() * (max - min)) as f64;
    let vel = [between(-0.2, 0.2), between(0.3, 0.7), between(-0.2, 0.2)];
    cx.push(Action::DropItem { pos: m.pos, stack, vel: Some(vel) });
    true
}

/// `RAM_TARGET_CONDITIONS`.
fn rams(cx: &Cx, e: &Ent) -> bool {
    e.ty != ty::GOAT && (cx.mob_griefing || e.ty != ty::ARMOR_STAND) && cx.view.border().contains_box(&e.bb)
}

const RAMMER: Rammer = Rammer {
    cooldown: |m| if screams(m) { RAM_COOLDOWN_SCREAMER } else { RAM_COOLDOWN },
    target: rams,
    min_distance: 4,
    max_distance: 7,
    walk_speed: 1.25,
    ram_speed: 3.0,
    prepare: 20,
    knockback: |m| if m.is_baby() { 1.0 } else { 2.5 },
    prepare_sound: |m| voice(m, ("entity.goat.prepare_ram", "pre_ram"), ("entity.goat.screaming.prepare_ram", "pre_ram.screamer")),
    impact_sound: |m| voice(m, ("entity.goat.ram_impact", "ram_impact"), ("entity.goat.screaming.ram_impact", "ram_impact.screamer")),
    horn_break_sound: ("entity.goat.horn_break", "horn_break"),
    drop_horn,
};

const JUMPER: Jumper = Jumper {
    cooldown: JUMP_COOLDOWN,
    max_height: 5,
    max_width: 5,
    max_velocity: 3.5714288,
    sound: |m| voice(m, ("entity.goat.long_jump", "jump_to_block"), ("entity.goat.screaming.long_jump", "jump_to_block")),
    lands_on: longjump::default_landing_spot,
    // `LONG_JUMPING_DIMENSION_SCALE_FACTOR`.
    size: |m| (m.width() * 0.7_f32 as f64, m.height() * 0.7_f32 as f64),
    prefers: None,
};

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::Players).sensor(sense::Adult).sensor(sense::HurtBy).sensor(animals::food_temptations());
    b.activity(
        Activity::Core,
        0,
        vec![
            animals::swim(0.8),
            animals::AnimalPanic::new(2.0).task(),
            tasks::look_at_target_sink(45, 90),
            tasks::move_to_target_sink(),
            animals::count_down(Mem::TemptationCooldownTicks),
            animals::count_down(Mem::LongJumpCooldownTicks),
            animals::count_down(Mem::RamCooldownTicks),
        ],
    );
    b.activity_with(
        Activity::Idle,
        vec![
            (0, tasks::look_at_entity_sometimes_if(6.0, (30, 60), |e| e.player)),
            (0, tasks::animal_make_love(ty::GOAT, 1.0, 2)),
            (1, animals::follow_temptation(|_| 1.25)),
            (2, tasks::baby_follow_adult((5, 16), 1.25)),
            (3, brain::run_one(vec![(tasks::random_stroll(1.0), 2), (tasks::walk_to_look_target_if(|_| true, |_| 1.0, 3), 2), (brain::do_nothing(30, 60), 1)])),
        ],
        &[(Mem::RamCooldownTicks, Present), (Mem::LongJumpCooldownTicks, Present)],
        &[],
    );
    b.activity_with(
        Activity::LongJump,
        vec![(0, longjump::long_jump_mid_jump(JUMP_COOLDOWN, ("entity.goat.step", "step"))), (1, longjump::long_jump(JUMPER))],
        &[(Mem::TemptingPlayer, Absent), (Mem::BreedTarget, Absent), (Mem::WalkTarget, Absent), (Mem::LongJumpCooldownTicks, Absent)],
        &[],
    );
    b.activity_with(
        Activity::Ram,
        vec![(0, ram::ram_target(RAMMER)), (1, ram::prepare_ram(RAMMER))],
        &[(Mem::TemptingPlayer, Absent), (Mem::BreedTarget, Absent), (Mem::RamCooldownTicks, Absent)],
        &[],
    );
    b.install(m);
}

/// `GoatAi.initMemories`.
fn init_memories(m: &mut Mob) {
    let jump = m.rng.range(JUMP_COOLDOWN.0, JUMP_COOLDOWN.1);
    m.ai.mind.set(Mem::LongJumpCooldownTicks, Val::Int(jump));
    let ram = m.rng.range(RAM_COOLDOWN.0, RAM_COOLDOWN.1);
    m.ai.mind.set(Mem::RamCooldownTicks, Val::Int(ram));
}

impl Behavior for Goat {
    fn create(&self, m: &mut Mob) {
        m.data.set_bool(meta::GOAT_HAS_LEFT_HORN, true);
        m.data.set_bool(meta::GOAT_HAS_RIGHT_HORN, true);
        m.ai.nav.can_float = true;
        m.ai.set_malus(PathType::PowderSnow, -1.0);
        m.ai.set_malus(PathType::OnTopOfPowderSnow, -1.0);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Ram, Activity::LongJump, Activity::Idle]);
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        init_memories(m);
        let screaming = m.rng.double() < SCREAMING_CHANCE;
        m.data.set_bool(meta::GOAT_IS_SCREAMING_GOAT, screaming);
        self.age_boundary_reached(m);
        if !m.is_baby() && m.rng.float() < ONE_HORN_CHANCE {
            let gone = if m.rng.bool() { meta::GOAT_HAS_LEFT_HORN } else { meta::GOAT_HAS_RIGHT_HORN };
            m.data.set_bool(gone, false);
        }
        finalize_base(m, cx, group);
    }
    fn age_boundary_reached(&self, m: &mut Mob) {
        m.attrs.set_base(attr::ATTACK_DAMAGE, if m.is_baby() { 1.0 } else { m.told_attr(attr::ATTACK_DAMAGE, 2.0) });
    }
    // A baby has its own size (`BABY_DIMENSIONS`), and a leaping goat pulls its legs in.
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        let (w, h, e) = baby_dims(m, (0.45, 0.65, 0.59375));
        if m.pose() == pose::LONG_JUMPING { (w * 0.7, h * 0.7, e * 0.7) } else { (w, h, e) }
    }
    fn max_head_y_rot(&self, _m: &Mob) -> i32 {
        15
    }
    fn stiff_neck(&self, _m: &Mob) -> bool {
        true
    }
    fn discard_friction(&self, m: &Mob) -> bool {
        longjump::mid_jump(m)
    }
    fn fall_damage_relief(&self, _m: &Mob) -> i32 {
        10
    }
    fn aggro_attack(&self, _m: &Mob) -> bool {
        false
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    /// Milk into a bucket. Fed, it eats twice as loud, as `Animal.mobInteract` and its own
    /// override both play the sound.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if BUCKET.is(item.id) && !m.is_baby() {
            let (java, bedrock) = voice(m, ("entity.goat.milk", "milk_suspiciously"), ("entity.goat.screaming.milk", "milk.screamer"));
            cx.push(Action::SoundExcept { except: player.id, java, bedrock: "", pos: player.pos, volume: 1.0, pitch: 1.0, source: 7 });
            super::animal::milk_heard(m, cx, bedrock);
            return Interact::Fill(ItemStack::new(MILK_BUCKET.id(), 1));
        }
        let done = animal_interact(m, cx, player, item);
        if !matches!(done, Interact::Pass) && self.is_food(m, item) {
            self.eating_sound(m, cx);
        }
        done
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(ty::GOAT, 0, a.pos, SpawnReason::Breeding);
        init_memories(&mut c);
        let parent = if a.rng.bool() { screams(a) } else { b.map_or(screams(a), screams) };
        let screaming = parent || a.rng.double() < SCREAMING_CHANCE;
        c.data.set_bool(meta::GOAT_IS_SCREAMING_GOAT, screaming);
        Some(c)
    }
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        let pitch = m.rng.float() * 0.4 + 0.8;
        let java = if screams(m) { "entity.goat.screaming.eat" } else { "entity.goat.eat" };
        combat::sound_along(m, cx, java, "", 1.0, pitch);
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], _state: u16) {
        combat::mob_sound(m, cx, "entity.goat.step", "step", 0.15, 1.0);
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        voice(m, ("entity.goat.ambient", "ambient"), ("entity.goat.screaming.ambient", "ambient.screamer"))
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        voice(m, ("entity.goat.hurt", "hurt"), ("entity.goat.screaming.hurt", "hurt.screamer"))
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        voice(m, ("entity.goat.death", "death"), ("entity.goat.screaming.death", "death.screamer"))
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("IsScreamingGoat", Tag::Byte(screams(m) as i8));
        c.insert("HasLeftHorn", Tag::Byte(m.data.bool(meta::GOAT_HAS_LEFT_HORN) as i8));
        c.insert("HasRightHorn", Tag::Byte(m.data.bool(meta::GOAT_HAS_RIGHT_HORN) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let flag = |name: &str, or: bool| c.bool(name).unwrap_or(or);
        m.data.set_bool(meta::GOAT_IS_SCREAMING_GOAT, flag("IsScreamingGoat", false));
        m.data.set_bool(meta::GOAT_HAS_LEFT_HORN, flag("HasLeftHorn", true));
        m.data.set_bool(meta::GOAT_HAS_RIGHT_HORN, flag("HasRightHorn", true));
    }
}
