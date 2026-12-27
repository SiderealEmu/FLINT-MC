//! `Wolf`: tamed with bones, sits and follows its owner, fights for it, wears armor and
//! a dyed collar; wild wolves hunt sheep, rabbits, foxes and baby turtles, and turn on
//! whoever hits them.

use crate::game::mob::scene::Kinds;
use super::animal::{
    ItemRef, ItemTag, SoundSet, animal_interact, death_or_default, hurt_or_default, mixed_color, select_variant, sound_sets, use_item, variant_id, variant_name,
    variant_names,
};
use super::tame::{self, is_angry};
use super::{Behavior, Interact, Kind};
use crate::game::mob::goals::nav_of;
use crate::game::ItemStack;
use crate::game::mob::blocks::PathType;
use crate::game::mob::goals::animal::Breed;
use crate::game::mob::goals::basic::{Float, LookAtPlayer, LookTarget, Panic, PanicCause, RandomLookAround, RandomStroll};
use crate::game::mob::goals::combat::{AvoidEntity, LeapAtTarget, MeleeAttack};
use crate::game::mob::goals::tame::{Beg, FollowOwner, SitWhenOrderedTo};
use crate::game::mob::goals::target::{HurtByTarget, NearestAttackableTarget, OwnerTarget, ResetUniversalAnger};
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{Group, finalize_base};
use crate::game::mob::types_gen::{attr, base, id as ty, meta};
use crate::game::mob::{Action, Cx, Damage, Mob, SpawnReason, data::Value, motion, slot, types};
use crate::nbt::{Compound, Tag};

static BONE: ItemRef = ItemRef::new("bone");
static WOLF_ARMOR: ItemRef = ItemRef::new("wolf_armor");
static ARMADILLO_SCUTE: ItemRef = ItemRef::new("armadillo_scute");
static WOLF_FOOD: ItemTag = ItemTag::new("wolf_food");
static COLLAR_DYES: ItemTag = ItemTag::new("wolf_collar_dyes");
static CAT_DYES: ItemTag = ItemTag::new("cat_collar_dyes");

const VARIANTS: &str = "wolf_variant";
const SOUNDS: &str = "wolf_sound_variant";
/// `DyeColor.RED`.
const DEFAULT_COLLAR: i32 = 14;
const START_HEALTH: f64 = 8.0;
const TAME_HEALTH: f64 = 40.0;

pub struct Wolf;
pub static WOLF: Wolf = Wolf;

fn sounds(m: &Mob) -> SoundSet {
    let sets = sound_sets(SOUNDS);
    let i = m.data.int(meta::WOLF_SOUND_VARIANT) as usize;
    sets.get(i).map_or_else(SoundSet::default, |s| if m.is_baby() { s.1 } else { s.0 })
}

fn wolf_food(item: u16) -> bool {
    WOLF_FOOD.has(item)
}

/// What wolves beg for: bones and their food.
fn interesting(_m: &Mob, item: u16) -> bool {
    BONE.is(item) || wolf_food(item)
}

fn random_sound_variant(m: &mut Mob) {
    let n = variant_names(SOUNDS).len() as i32;
    if n > 0 {
        let v = m.rng.int(n);
        m.data.set_int(meta::WOLF_SOUND_VARIANT, v);
    }
}

fn type_is(e: &Ent, b: u64) -> bool {
    !e.player && types::get(e.ty).is_a(b)
}

/// `Wolf.PREY_SELECTOR` over animals: sheep, rabbits and foxes.
fn prey(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    type_is(e, base::ANIMAL) && matches!(e.ty, ty::SHEEP | ty::RABBIT | ty::FOX)
}

/// `Turtle.BABY_ON_LAND_SELECTOR`.
fn baby_turtle_on_land(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::TURTLE && e.has(Ent::BABY) && !e.has(Ent::IN_WATER)
}

fn skeleton(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    type_is(e, base::ABSTRACTSKELETON)
}

fn angry_at(m: &Mob, cx: &Cx, e: &Ent) -> bool {
    tame::is_angry_at(m, cx, e)
}

/// `WolfAvoidEntityGoal`: untamed wolves keep away from llamas.
fn llama(m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    // Vanilla also needs llama.getStrength() >= random(5); llama strength is not in the
    // entity snapshot yet, so every llama counts as strong enough.
    !m.tame() && matches!(e.ty, ty::LLAMA | ty::TRADER_LLAMA)
}

/// Whether the owner's dye would give the collar of this wolf or cat another colour.
pub fn takes_dye(m: &Mob, item: &ItemStack) -> bool {
    let (dyes, collar) = match m.ty {
        ty::WOLF => (&COLLAR_DYES, m.data.int(meta::WOLF_COLLAR_COLOR)),
        ty::CAT => (&CAT_DYES, m.data.int(meta::CAT_COLLAR_COLOR)),
        _ => return false,
    };
    dyes.has(item.id) && crate::game::recipe::dye_color(item).is_some_and(|c| c as i32 != collar)
}

/// Whether the owner's wolf armour goes on.
pub fn takes_armor(m: &Mob, item: &ItemStack) -> bool {
    m.ty == ty::WOLF && !item.is_empty() && super::super::pickup::equippable_in_slot(m, item, slot::BODY) && !super::super::gear::wears(m, slot::BODY) && !m.is_baby()
}

/// Whether the owner's armadillo scute mends the armour of this (sitting) wolf.
pub fn mends_armor(m: &Mob, item: &ItemStack) -> bool {
    let armor = &m.equipment[slot::BODY];
    m.ty == ty::WOLF && m.in_sitting_pose() && WOLF_ARMOR.is(armor.id) && armor.damage() > 0 && ARMADILLO_SCUTE.is(item.id)
}

fn set_collar(m: &mut Mob, c: i32) {
    m.data.set_int(meta::WOLF_COLLAR_COLOR, c);
}

/// Sync the anger end time to clients (`DATA_ANGER_END_TIME`).
fn sync_anger(m: &mut Mob) {
    m.data.set(meta::WOLF_ANGER_END_TIME, Value::Long(m.anger_end));
}

fn wet_state(m: &Mob) -> (bool, bool, f32) {
    match m.kind {
        Kind::Wolf { wet, shaking, shake_anim, .. } => (wet, shaking, shake_anim),
        _ => (false, false, 0.0),
    }
}

fn set_wet_state(m: &mut Mob, wet: bool, shaking: bool, shake_anim: f32) {
    let angry = wolf_angry(m);
    m.kind = Kind::Wolf { wet, shaking, shake_anim, angry };
}

/// `isAngry` as of the last AI step (sounds have no game time at hand).
fn wolf_angry(m: &Mob) -> bool {
    matches!(m.kind, Kind::Wolf { angry: true, .. })
}

/// `Wolf.canArmorAbsorb`.
fn armor_absorbs(m: &Mob, d: &Damage) -> bool {
    WOLF_ARMOR.is(m.equipment[slot::BODY].id) && !d.kind.bypasses_wolf_armor()
}

/// `Crackiness.WOLF_ARMOR.byDamage`: 0 none .. 3 high.
fn crackiness(damage: u16, max: u16) -> u8 {
    if max == 0 {
        return 0;
    }
    let f = (max as f32 - damage as f32) / max as f32;
    if f < 0.32 {
        3
    } else if f < 0.69 {
        2
    } else if f < 0.95 {
        1
    } else {
        0
    }
}

impl Behavior for Wolf {
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], state: u16) {
        let s = sounds(m).step;
        if !s.is_empty() {
            cx.push(super::steps::step(m, s, 0.15, 1.0, state));
        }
    }
    fn create(&self, m: &mut Mob) {
        if let Some(v) = variant_id(VARIANTS, "pale") {
            m.data.set_int(meta::WOLF_VARIANT, v);
        }
        if let Some(v) = variant_id(SOUNDS, "classic") {
            m.data.set_int(meta::WOLF_SOUND_VARIANT, v);
        }
        set_collar(m, DEFAULT_COLLAR);
        sync_anger(m);
        m.kind = Kind::Wolf { wet: false, shaking: false, shake_anim: 0.0, angry: false };
        m.ai.set_malus(PathType::PowderSnow, -1.0);
        m.ai.set_malus(PathType::OnTopOfPowderSnow, -1.0);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(1, Panic::tamable(1.5, PanicCause::Environmental));
        m.ai.goals.add(2, SitWhenOrderedTo);
        m.ai.goals.add(3, AvoidEntity::new(llama, 24.0, 1.5, 1.5).only(Kinds::Few(&[ty::LLAMA, ty::TRADER_LLAMA])).clearing_target());
        m.ai.goals.add(4, LeapAtTarget::new(0.4));
        m.ai.goals.add(5, MeleeAttack::new(1.0, true));
        m.ai.goals.add(6, FollowOwner::new(1.0, 10.0, 2.0));
        m.ai.goals.add(7, Breed::new(1.0));
        m.ai.goals.add(8, RandomStroll::avoiding_water(1.0));
        m.ai.goals.add(9, Beg::new(8.0, interesting, meta::WOLF_INTERESTED));
        m.ai.goals.add(10, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(10, RandomLookAround::new());
        m.ai.targets.add(1, OwnerTarget::hurt_by());
        m.ai.targets.add(2, OwnerTarget::hurt());
        m.ai.targets.add(3, HurtByTarget::new().alert_others());
        m.ai.targets.add(4, NearestAttackableTarget::players(true).selector(angry_at));
        m.ai.targets.add(5, NearestAttackableTarget::of(prey, false).only(Kinds::Few(&[ty::SHEEP, ty::RABBIT, ty::FOX])).non_tame());
        m.ai.targets.add(6, NearestAttackableTarget::of(baby_turtle_on_land, false).only(Kinds::One(ty::TURTLE)).non_tame());
        m.ai.targets.add(7, NearestAttackableTarget::of(skeleton, false).only(Kinds::Is(base::ABSTRACTSKELETON)));
        m.ai.targets.add(8, ResetUniversalAnger::new(true));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        // WolfPackData: every wolf of a pack has the first one's variant (and no babies).
        if group.started && group.flag {
            m.data.set_int(meta::WOLF_VARIANT, group.variant);
        } else if let Some(v) = select_variant(VARIANTS, m, cx) {
            m.data.set_int(meta::WOLF_VARIANT, v);
            *group = Group::ageable(false, 0.05);
            group.variant = v;
            group.flag = true;
        }
        random_sound_variant(m);
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        super::animal::baby_dims(m, (0.3, 0.425, 0.34375))
    }
    fn max_head_x_rot(&self, m: &Mob) -> i32 {
        if m.in_sitting_pose() { 20 } else { 40 }
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.4
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        let s = sounds(m);
        if wolf_angry(m) {
            (s.growl, "growl")
        } else if m.rng.int(3) == 0 {
            if m.tame() && m.health < 20.0 { (s.whine, "whine") } else { (s.pant, "pant") }
        } else {
            (s.ambient, "ambient")
        }
    }
    fn hurt_sound(&self, m: &Mob, d: &Damage) -> (&'static str, &'static str) {
        if armor_absorbs(m, d) {
            return ("item.wolf_armor.damage", "hurt.reduced");
        }
        (hurt_or_default(sounds(m).hurt), "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (death_or_default(sounds(m).death), "death")
    }
    fn on_hurt(&self, m: &mut Mob, _cx: &mut Cx, _d: &Damage, amount: f32) -> Option<f32> {
        // Wolf.hurtServer: a hit stands the wolf up.
        m.sitting = false;
        Some(amount)
    }
    fn absorb_hurt(&self, m: &mut Mob, cx: &mut Cx, d: &Damage, dmg: f32) -> bool {
        if !armor_absorbs(m, d) {
            return false;
        }
        let cracks = |m: &Mob| crackiness(m.equipment[slot::BODY].damage(), m.equipment[slot::BODY].max_damage());
        let before = cracks(m);
        super::super::combat::damage_item(m, cx, slot::BODY, dmg.ceil() as i32);
        // (Armour that broke has no cracks, which is another state than before too.)
        if cracks(m) != before {
            crate::game::mob::combat::mob_sound(m, cx, "item.wolf_armor.crack", "armor.crack_wolf", 1.0, 1.0);
            let at = [m.pos[0], m.pos[1] + 1.0, m.pos[2]];
            cx.push(Action::Particles { name: "item", item: "armadillo_scute", pos: at, spread: [0.2, 0.1, 0.2], speed: 0.1, count: 20 });
        }
        true
    }
    fn apply_taming_side_effects(&self, m: &mut Mob) {
        if m.tame() {
            let health = m.told_attr(attr::MAX_HEALTH, TAME_HEALTH).max(TAME_HEALTH);
            m.attrs.set_base(attr::MAX_HEALTH, health);
            m.set_health(health as f32);
        } else {
            m.attrs.set_base(attr::MAX_HEALTH, m.told_attr(attr::MAX_HEALTH, START_HEALTH));
        }
    }
    fn wants_to_attack(&self, _m: &Mob, t: &Ent, owner: &Ent) -> bool {
        if matches!(t.ty, ty::CREEPER | ty::GHAST | ty::ARMOR_STAND) && !t.player {
            return false;
        }
        if t.ty == ty::WOLF && !t.player {
            return !t.has(Ent::TAME) || t.owner != Some(owner.uuid);
        }
        // (What teams and `pvp` have to say about players is up to the goal.)
        // Tamed horses and other tamed animals are left alone.
        !t.has(Ent::TAME)
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        wolf_food(item.id)
    }
    fn eats(&self, m: &Mob, item: &ItemStack) -> bool {
        self.is_food(m, item) || !m.tame() && BONE.is(item.id)
    }
    fn can_mate(&self, m: &Mob, partner: &Ent) -> bool {
        partner.id != m.id && m.tame() && partner.ty == ty::WOLF && partner.has(Ent::TAME) && !partner.has(Ent::SITTING) && m.in_love > 0 && partner.has(Ent::IN_LOVE)
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        if let Some(b) = b {
            let v = if a.rng.bool() { a.data.int(meta::WOLF_VARIANT) } else { b.data.int(meta::WOLF_VARIANT) };
            c.data.set_int(meta::WOLF_VARIANT, v);
            if a.tame() {
                c.set_owner(a.owner);
                Behavior::apply_taming_side_effects(self, &mut c);
                let mix = mixed_color(a.data.int(meta::WOLF_COLLAR_COLOR) as u8, b.data.int(meta::WOLF_COLLAR_COLOR) as u8, &mut a.rng);
                set_collar(&mut c, mix as i32);
            }
        }
        random_sound_variant(&mut c);
        Some(c)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if m.tame() {
            let owned = m.owner == Some(player.uuid);
            if self.is_food(m, item) && tame::can_heal_naturally(m) {
                return tame::feed(m, cx, player, item, 2.0, 2.0);
            }
            if COLLAR_DYES.has(item.id) && owned {
                if let Some(c) = crate::game::recipe::dye_color(item) {
                    if takes_dye(m, item) {
                        cx.push(Action::SoundFrom { id: m.id, java: "item.dye.use", bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 7, mob: None, except: Some(player.id) });
                        super::animal::dye_heard(m, cx);
                        set_collar(m, c as i32);
                        return Interact::Consume(use_item(item, player));
                    }
                }
            } else {
                if owned && takes_armor(m, item) {
                    let left = super::super::gear::put_on(m, cx, slot::BODY, item);
                    m.persistent = true;
                    return Interact::Consume(left);
                }
                if owned && mends_armor(m, item) {
                    let mut a = m.equipment[slot::BODY].clone();
                    let unit = (a.max_damage() as f32 * 0.125) as u16;
                    a.set_damage(a.damage().saturating_sub(unit));
                    m.set_item(slot::BODY, a);
                    crate::game::mob::combat::mob_sound(m, cx, "item.wolf_armor.repair", "armor.repair_wolf", 1.0, 1.0);
                    return Interact::Consume(use_item(item, player));
                }
            }
            let r = animal_interact(m, cx, player, item);
            if matches!(r, Interact::Pass) && owned {
                m.sitting = !m.sitting;
                m.jumping = false;
                nav_of(m).stop();
                m.set_target(None);
                return Interact::Success;
            }
            return r;
        }
        if BONE.is(item.id) && !is_angry(m, cx) {
            let left = use_item(item, player);
            if m.rng.int(3) == 0 {
                tame::tame(m, player.uuid);
                nav_of(m).stop();
                m.set_target(None);
                m.sitting = true;
                tame::taming_event(m, cx, true);
            } else {
                tame::taming_event(m, cx, false);
            }
            return Interact::Consume(left);
        }
        animal_interact(m, cx, player, item)
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        let (wet, shaking, _) = wet_state(m);
        if wet && !shaking && nav_of(m).done() && m.on_ground {
            set_wet_state(m, wet, true, 0.0);
            cx.push(Action::EntityEvent { id: m.id, event: 8 });
        }
        tame::update_anger(m, cx, true);
        sync_anger(m);
        let angry = is_angry(m, cx);
        if let Kind::Wolf { angry: a, .. } = &mut m.kind {
            *a = angry;
        }
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.alive() {
            return;
        }
        let (mut wet, mut shaking, mut anim) = wet_state(m);
        if motion::in_water_or_rain(m, cx) {
            wet = true;
            if shaking {
                cx.push(Action::EntityEvent { id: m.id, event: 56 });
                shaking = false;
                anim = 0.0;
            }
        } else if shaking {
            if anim == 0.0 {
                let pitch = (m.rng.float() - m.rng.float()) * 0.2 + 1.0;
                crate::game::mob::combat::mob_sound(m, cx, "entity.wolf.shake", "shake", 0.4, pitch);
                cx.push(Action::GameEvent { event: crate::game::gameevent::GameEvent::EntityAction, pos: m.pos, by: Some(m.id), state: None });
            }
            let old = anim;
            anim += 0.05;
            if old >= 2.0 {
                wet = false;
                shaking = false;
                anim = 0.0;
            }
        }
        set_wet_state(m, wet, shaking, anim);
    }
    fn on_death(&self, m: &mut Mob, _cx: &mut Cx, _d: &Damage) {
        set_wet_state(m, false, false, 0.0);
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("CollarColor", Tag::Byte(m.data.int(meta::WOLF_COLLAR_COLOR) as i8));
        if let Some(n) = variant_name(VARIANTS, m.data.int(meta::WOLF_VARIANT)) {
            c.insert("variant", Tag::String(crate::data::start_files::full(n)));
        }
        if let Some(n) = variant_name(SOUNDS, m.data.int(meta::WOLF_SOUND_VARIANT)) {
            c.insert("sound_variant", Tag::String(crate::data::start_files::full(n)));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if let Some(v) = c.str("variant").and_then(|n| variant_id(VARIANTS, n)) {
            m.data.set_int(meta::WOLF_VARIANT, v);
        }
        // (`DyeColor.byId`: a colour there is not is white.)
        set_collar(m, c.byte("CollarColor").map_or(DEFAULT_COLLAR, |v| if (0..16).contains(&v) { v as i32 } else { 0 }));
        if let Some(v) = c.str("sound_variant").and_then(|n| variant_id(SOUNDS, n)) {
            m.data.set_int(meta::WOLF_SOUND_VARIANT, v);
        }
        // `setTame(false, true)`: a wild wolf's health is its own again, whatever was saved.
        if m.owner.is_none() {
            m.attrs.set_base(attr::MAX_HEALTH, m.told_attr(attr::MAX_HEALTH, START_HEALTH));
        }
        sync_anger(m);
    }
}
