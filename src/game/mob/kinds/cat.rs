//! `Cat`: tamed with raw cod or salmon, sits on chests, lit furnaces and beds, lies on
//! beds and on its sleeping owner (bringing a morning gift), hunts rabbits and baby
//! turtles, and keeps away from players while wild. Variants follow the moon and
//! structures; sound variants are picked at random.

use crate::game::mob::scene::Kinds;
use crate::game::mob::drops::{self, About};
use super::animal::{
    ItemTag, SoundSet, animal_interact, death_or_default, hurt_or_default, mixed_color, select_variant, sound_sets, use_item, variant_id, variant_name,
    variant_names,
};
use super::tame;
use super::{Behavior, Interact};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::envattr::Attr;
use crate::game::mob::combat::voice_pitch;
use crate::game::mob::goal::{Goal, reduced};
use crate::game::mob::goals::animal::{Breed, Tempt};
use crate::game::mob::goals::basic::{Float, LookAtPlayer, LookTarget, Panic, PanicCause, RandomStroll};
use crate::game::mob::goals::block::{CatLieOnBlock, CatSitOnBlock, cats_can_lie_on};
use crate::game::mob::goals::combat::{AvoidEntity, LeapAtTarget, OcelotAttack};
use crate::game::mob::goals::{nav, nav_of};
use crate::game::mob::goals::tame::{FollowOwner, SitWhenOrderedTo};
use crate::game::mob::goals::target::NearestAttackableTarget;
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{Group, finalize_base};
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::{Action, Cx, Damage, Mob, SpawnReason, data::pose, teleport};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

static CAT_FOOD: ItemTag = ItemTag::new("cat_food");
static COLLAR_DYES: ItemTag = ItemTag::new("cat_collar_dyes");

const VARIANTS: &str = "cat_variant";
const SOUNDS: &str = "cat_sound_variant";
/// `DyeColor.RED`.
const DEFAULT_COLLAR: i32 = 14;
const TEMPT_SPEED: f64 = 0.6;
const SPRINT_SPEED: f64 = 1.33;

pub struct Cat;
pub static CAT: Cat = Cat;

fn sounds(m: &Mob) -> SoundSet {
    let sets = sound_sets(SOUNDS);
    let i = m.data.int(meta::CAT_SOUND_VARIANT) as usize;
    sets.get(i).map_or_else(SoundSet::default, |s| if m.is_baby() { s.1 } else { s.0 })
}

fn cat_food(item: u16) -> bool {
    CAT_FOOD.has(item)
}

fn random_sound_variant(m: &mut Mob) {
    let n = variant_names(SOUNDS).len() as i32;
    if n > 0 {
        let v = m.rng.int(n);
        m.data.set_int(meta::CAT_SOUND_VARIANT, v);
    }
}

fn set_collar(m: &mut Mob, c: i32) {
    m.data.set_int(meta::CAT_COLLAR_COLOR, c);
}

fn lying(m: &Mob) -> bool {
    m.data.bool(meta::CAT_IS_LYING)
}

fn relax_state_one(m: &Mob) -> bool {
    m.data.bool(meta::CAT_RELAX_STATE_ONE)
}

/// Cats' and ocelots' `customServerAiStep`: crouch while stalking (moving at 0.6), sprint
/// at 1.33, otherwise stand.
pub fn feline_pose(m: &mut Mob) {
    let speed = if m.ai.mover.has_wanted() { Some(m.ai.mover.speed) } else { None };
    let (p, sprint) = match speed {
        Some(s) if s == TEMPT_SPEED => (pose::CROUCHING, false),
        Some(s) if s == SPRINT_SPEED => (pose::STANDING, true),
        _ => (pose::STANDING, false),
    };
    m.set_pose(p);
    m.crouching = p == pose::CROUCHING;
    m.set_sprinting(sprint);
}

/// Wild cats hunt rabbits...
fn rabbit(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    !e.player && e.ty == ty::RABBIT
}

/// ...and baby turtles on land (`Turtle.BABY_ON_LAND_SELECTOR`).
fn baby_turtle_on_land(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    !e.player && e.ty == ty::TURTLE && e.has(Ent::BABY) && !e.has(Ent::IN_WATER)
}

fn player(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.player
}

/// `CatTemptGoal`: wild cats only, and a cat that has picked out one player stops being
/// scared off by that player's moves.
#[derive(Clone)]
pub struct CatTempt {
    inner: Tempt,
    selected: Option<i32>,
}

impl CatTempt {
    fn new() -> CatTempt {
        CatTempt { inner: Tempt::new(TEMPT_SPEED, cat_food, true), selected: None }
    }
}

impl Goal for CatTempt {
    fn flags(&self) -> u8 {
        self.inner.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.inner.can_use(m, cx) && !m.tame()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.inner.can_scare = !(self.selected.is_some() && self.selected == self.inner.player);
        self.inner.can_continue(m, cx) && !m.tame()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.inner.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.inner.stop(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.inner.tick(m, cx);
        if self.selected.is_none() && m.rng.int(reduced(600)) == 0 {
            self.selected = self.inner.player;
        } else if m.rng.int(reduced(500)) == 0 {
            self.selected = None;
        }
    }
    goal_any!();
}

/// `CatRelaxOnOwnerGoal`: when its owner sleeps nearby, a tamed cat walks onto the bed,
/// curls up, and may leave a gift by morning.
#[derive(Clone)]
pub struct CatRelaxOnOwner {
    owner: Option<i32>,
    goal: Option<[i32; 3]>,
    on_bed_ticks: i32,
    /// Ticks the owner has been seen asleep since the goal began (stands in for the
    /// player's sleep timer, which the server does not keep yet).
    owner_slept: i32,
}

impl CatRelaxOnOwner {
    fn new() -> CatRelaxOnOwner {
        CatRelaxOnOwner { owner: None, goal: None, on_bed_ticks: 0, owner_slept: 0 }
    }

    fn space_occupied(&self, m: &Mob, cx: &Cx) -> bool {
        let Some(g) = self.goal else { return false };
        let area = crate::game::physics::Aabb {
            min: [g[0] as f64 - 2.0, g[1] as f64 - 2.0, g[2] as f64 - 2.0],
            max: [g[0] as f64 + 3.0, g[1] as f64 + 3.0, g[2] as f64 + 3.0],
        };
        cx.scene.near_of(&area, Kinds::One(ty::CAT)).any(|e| e.id != m.id && e.ty == ty::CAT && !e.player && e.bb.intersects(&area) && e.has(Ent::CAT_RELAXED))
    }

    /// `giveMorningGift`: hop somewhere close and drop something from the gift table.
    fn morning_gift(&self, m: &mut Mob, cx: &mut Cx) {
        let base = m.block_pos();
        let (dx, dy, dz) = (m.rng.int(11) - 5, m.rng.int(5) - 2, m.rng.int(11) - 5);
        let to = [(base[0] + dx) as f64, (base[1] + dy) as f64, (base[2] + dz) as f64];
        static NO_TELEPORT: super::animal::BlockTag = super::animal::BlockTag::new("cat_does_not_teleport_to");
        teleport::random_teleport(m, cx, to[0], to[1], to[2], false, |s| NO_TELEPORT.has(registry().block_index(s)));
        let p = m.block_pos();
        let yaw = m.body_yaw.to_radians();
        let at = [p[0] as f64 - yaw.sin() as f64, p[1] as f64, p[2] as f64 + yaw.cos() as f64];
        drops::roll(m, cx, "gameplay/cat_morning_gift", About::Gift, move |_, cx, got| {
            for stack in got {
                cx.push(Action::DropItem { pos: at, stack, vel: None });
            }
        });
    }
}

impl Goal for CatRelaxOnOwner {
    fn flags(&self) -> u8 {
        0
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !m.tame() || m.sitting {
            return false;
        }
        let Some(o) = tame::owner(m, cx) else { return false };
        if !o.player {
            return false;
        }
        self.owner = Some(o.id);
        if !o.has(Ent::SLEEPING) || m.dist_sqr(o.pos) > 100.0 {
            return false;
        }
        let op = [o.pos[0].floor() as i32, o.pos[1].floor() as i32, o.pos[2].floor() as i32];
        let state = cx.view.block(op[0], op[1], op[2]);
        if !cats_can_lie_on(state) {
            return false;
        }
        // The other half of the bed, behind its facing.
        let g = match registry().prop(state, "facing") {
            Some("north") => [op[0], op[1], op[2] + 1],
            Some("south") => [op[0], op[1], op[2] - 1],
            Some("west") => [op[0] + 1, op[1], op[2]],
            Some("east") => [op[0] - 1, op[1], op[2]],
            _ => op,
        };
        self.goal = Some(g);
        !self.space_occupied(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let asleep = self.owner.and_then(|id| cx.scene.get(id)).is_some_and(|o| o.has(Ent::SLEEPING));
        m.tame() && !m.sitting && asleep && self.goal.is_some() && !self.space_occupied(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(g) = self.goal {
            m.set_in_sitting_pose(false);
            nav(m, |n, m| n.move_to(m, cx, [g[0] as f64, g[1] as f64, g[2] as f64], 1.1));
        }
        self.owner_slept = 0;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.data.set_bool(meta::CAT_IS_LYING, false);
        let chance = cx.env(Attr::CAT_WAKING_UP_GIFT_CHANCE, m.pos).as_f32();
        if self.owner_slept >= 100 && m.rng.float() < chance {
            self.morning_gift(m, cx);
        }
        self.on_bed_ticks = 0;
        m.data.set_bool(meta::CAT_RELAX_STATE_ONE, false);
        nav_of(m).stop();
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (Some(o), Some(g)) = (self.owner.and_then(|id| cx.scene.get(id)).cloned(), self.goal) else { return };
        if o.has(Ent::SLEEPING) {
            self.owner_slept += if self.every_tick() { 1 } else { 2 };
        }
        m.set_in_sitting_pose(false);
        nav(m, |n, m| n.move_to(m, cx, [g[0] as f64, g[1] as f64, g[2] as f64], 1.1));
        if m.dist_sqr(o.pos) < 2.5 {
            self.on_bed_ticks += 1;
            if self.on_bed_ticks > reduced(16) {
                m.data.set_bool(meta::CAT_IS_LYING, true);
                m.data.set_bool(meta::CAT_RELAX_STATE_ONE, false);
            } else {
                m.ai.look.set_with(o.eye(), 45.0, 45.0);
                m.data.set_bool(meta::CAT_RELAX_STATE_ONE, true);
            }
        } else {
            m.data.set_bool(meta::CAT_IS_LYING, false);
        }
    }
    goal_any!();
}

impl Behavior for Cat {
    fn create(&self, m: &mut Mob) {
        if let Some(v) = variant_id(VARIANTS, "black") {
            m.data.set_int(meta::CAT_VARIANT, v);
        }
        if let Some(v) = variant_id(SOUNDS, "classic") {
            m.data.set_int(meta::CAT_SOUND_VARIANT, v);
        }
        set_collar(m, DEFAULT_COLLAR);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(1, Panic::tamable(1.5, PanicCause::Environmental));
        m.ai.goals.add(2, SitWhenOrderedTo);
        m.ai.goals.add(3, CatRelaxOnOwner::new());
        m.ai.goals.add(4, CatTempt::new());
        m.ai.goals.add(5, CatLieOnBlock::new(1.1, 8, meta::CAT_IS_LYING));
        m.ai.goals.add(6, FollowOwner::new(1.0, 10.0, 5.0));
        m.ai.goals.add(7, CatSitOnBlock::new(0.8));
        m.ai.goals.add(8, LeapAtTarget::new(0.3));
        m.ai.goals.add(9, OcelotAttack::new());
        m.ai.goals.add(10, Breed::new(0.8));
        m.ai.goals.add(11, RandomStroll::avoiding_water_with(0.8, 1.0000001E-5));
        m.ai.goals.add(12, LookAtPlayer::new(LookTarget::Player, 10.0));
        // reassessTameGoals: wild cats keep away from players (added after the others).
        m.ai.goals.add(4, AvoidEntity::new(player, 16.0, 0.8, SPRINT_SPEED).only(Kinds::One(ty::PLAYER)).untamed_only());
        m.ai.targets.add(1, NearestAttackableTarget::of(rabbit, false).only(Kinds::One(ty::RABBIT)).non_tame());
        m.ai.targets.add(1, NearestAttackableTarget::of(baby_turtle_on_land, false).only(Kinds::One(ty::TURTLE)).non_tame());
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        finalize_base(m, cx, group);
        if let Some(v) = select_variant(VARIANTS, m, cx) {
            m.data.set_int(meta::CAT_VARIANT, v);
        }
        random_sound_variant(m);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        super::animal::baby_dims(m, (0.3, 0.35, 0.34375))
    }
    fn custom_ai(&self, m: &mut Mob, _cx: &mut Cx) {
        feline_pose(m);
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        let s = sounds(m);
        if m.tame() {
            if m.in_love > 0 {
                (s.purr, "purr")
            } else if m.rng.int(4) == 0 {
                (s.purreow, "purreow")
            } else {
                (s.ambient, "ambient.tame")
            }
        } else {
            (s.stray_ambient, "ambient")
        }
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (hurt_or_default(sounds(m).hurt), "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (death_or_default(sounds(m).death), "death")
    }
    fn eating_sound(&self, m: &mut Mob, cx: &mut Cx) {
        let s = sounds(m);
        if !s.eat.is_empty() {
            let (v, p) = (m.b.sound_volume(m), voice_pitch(m));
            crate::game::mob::combat::mob_sound(m, cx, s.eat, "eat", v, p);
        }
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.ai.goals.running::<CatTempt>() && !m.tame() && m.age % 100 == 0 {
            let s = sounds(m);
            if !s.beg.is_empty() {
                let (v, p) = (m.b.sound_volume(m), voice_pitch(m));
                crate::game::mob::combat::mob_sound(m, cx, s.beg, "", v, p);
            }
        }
        // handleLieDown: purr while curled up.
        if (lying(m) || relax_state_one(m)) && m.age % 5 == 0 {
            let s = sounds(m);
            if !s.purr.is_empty() {
                let v = 0.6 + 0.4 * (m.rng.float() - m.rng.float());
                crate::game::mob::combat::mob_sound(m, cx, s.purr, "purr", v, 1.0);
            }
        }
    }
    fn remove_when_far_away(&self, m: &Mob, _dist_sqr: f64) -> bool {
        !m.tame() && m.age > 2400
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        cat_food(item.id)
    }
    fn can_mate(&self, m: &Mob, partner: &Ent) -> bool {
        m.tame() && partner.id != m.id && partner.ty == ty::CAT && !partner.player && partner.has(Ent::TAME) && m.in_love > 0 && partner.has(Ent::IN_LOVE)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        if let Some(b) = b {
            let v = if a.rng.bool() { a.data.int(meta::CAT_VARIANT) } else { b.data.int(meta::CAT_VARIANT) };
            c.data.set_int(meta::CAT_VARIANT, v);
            if a.tame() {
                c.set_owner(a.owner);
                let mix = mixed_color(a.data.int(meta::CAT_COLLAR_COLOR) as u8, b.data.int(meta::CAT_COLLAR_COLOR) as u8, &mut a.rng);
                set_collar(&mut c, mix as i32);
            }
        }
        Some(c)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if m.tame() {
            if m.owner == Some(player.uuid) {
                if COLLAR_DYES.has(item.id) {
                    if let Some(c) = crate::game::recipe::dye_color(item) {
                        if super::wolf::takes_dye(m, item) {
                            cx.push(Action::SoundFrom { id: m.id, java: "item.dye.use", bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 7, mob: None, except: None });
                            super::animal::dye_heard(m, cx);
                            set_collar(m, c as i32);
                            m.persistent = true;
                            return Interact::Consume(use_item(item, player));
                        }
                    }
                } else if cat_food(item.id) && tame::can_heal_naturally(m) {
                    return tame::feed(m, cx, player, item, 1.0, 1.0);
                }
                let r = animal_interact(m, cx, player, item);
                if matches!(r, Interact::Pass) {
                    m.sitting = !m.sitting;
                    return Interact::Success;
                }
                return r;
            }
        } else if cat_food(item.id) {
            let left = use_item(item, player);
            if m.rng.int(3) == 0 {
                tame::tame(m, player.uuid);
                m.sitting = true;
                tame::taming_event(m, cx, true);
            } else {
                tame::taming_event(m, cx, false);
            }
            m.persistent = true;
            let b = m.b;
            b.eating_sound(m, cx);
            return Interact::Consume(left);
        }
        let r = animal_interact(m, cx, player, item);
        if !matches!(r, Interact::Pass) {
            m.persistent = true;
        }
        r
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(n) = variant_name(VARIANTS, m.data.int(meta::CAT_VARIANT)) {
            c.insert("variant", Tag::String(crate::data::start_files::full(n)));
        }
        if let Some(n) = variant_name(SOUNDS, m.data.int(meta::CAT_SOUND_VARIANT)) {
            c.insert("sound_variant", Tag::String(crate::data::start_files::full(n)));
        }
        c.insert("CollarColor", Tag::Byte(m.data.int(meta::CAT_COLLAR_COLOR) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if let Some(v) = c.str("variant").and_then(|n| variant_id(VARIANTS, n)) {
            m.data.set_int(meta::CAT_VARIANT, v);
        }
        if let Some(v) = c.str("sound_variant").and_then(|n| variant_id(SOUNDS, n)) {
            m.data.set_int(meta::CAT_SOUND_VARIANT, v);
        }
        // (`DyeColor.byId`: a colour there is not is white.)
        set_collar(m, c.byte("CollarColor").map_or(DEFAULT_COLLAR, |v| if (0..16).contains(&v) { v as i32 } else { 0 }));
    }
}
