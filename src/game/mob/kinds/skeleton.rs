//! Skeletons (vanilla `AbstractSkeleton`, `Skeleton`, `Stray`, `Bogged`, `Parched`,
//! `WitherSkeleton`): they hunt players, iron golems and baby turtles with a bow (or a sword
//! when they have no bow), strafe around their target, hide from the sun and run from wolves.
//! Strays shoot slowness arrows, bogged poison (and can be sheared), parched weakness;
//! wither skeletons fight with stone swords that wither, and set their arrows on fire.
//! Skeletons in powder snow turn into strays.

use crate::game::mob::scene::Kinds;
use crate::game::mob::drops::{self, About};
use super::super::difficulty::{self, Local};
use super::super::goals::basic::{LookAtPlayer, LookTarget, RandomLookAround, RandomStroll};
use super::super::goals::combat::{AvoidEntity, MeleeAttack};
use super::super::goals::monster::{FleeSun, RangedBowAttack, RestrictSun, bow_hand, holding_bow};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::projectile as pj;
use super::super::scene::Ent;
use super::super::spawn::{self, Group};
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, Difficulty, Mob, OnHit, Spawned, combat, convert, own, slot};
use super::zombie::{Affliction, halloween, wears_freeze_immune};
use super::animal::ItemTag;
use super::{Behavior, Interact, Kind};
use crate::game::ItemStack;
use crate::game::effect::{self, Effect};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sk {
    Skeleton,
    Stray,
    Bogged,
    Parched,
    Wither,
}

pub struct Skeleton {
    kind: Sk,
}

pub static SKELETON: Skeleton = Skeleton { kind: Sk::Skeleton };
pub static STRAY: Skeleton = Skeleton { kind: Sk::Stray };
pub static BOGGED: Skeleton = Skeleton { kind: Sk::Bogged };
pub static PARCHED: Skeleton = Skeleton { kind: Sk::Parched };
pub static WITHER_SKELETON: Skeleton = Skeleton { kind: Sk::Wither };

fn state(m: &mut Mob) -> (&mut Affliction, &mut Option<bool>) {
    if !matches!(m.kind, Kind::Skeleton { .. }) {
        m.kind = Kind::Skeleton { freeze: Affliction::default(), bow: None };
    }
    match &mut m.kind {
        Kind::Skeleton { freeze, bow } => (freeze, bow),
        _ => unreachable!(),
    }
}

fn wolf(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::WOLF
}
fn iron_golem(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}
fn baby_turtle_on_land(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::TURTLE && e.has(Ent::BABY) && !e.has(Ent::IN_WATER)
}
fn piglin(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    super::super::types::get(e.ty).is_a(base::ABSTRACTPIGLIN)
}

/// `#arrows`: what a bow fires from a hand (`BowItem.getSupportedHeldProjectiles`).
fn is_arrow(s: &ItemStack) -> bool {
    !s.is_empty() && crate::data::items::tags().item("arrows").is_some_and(|t| t.contains(s.id))
}

impl Skeleton {
    /// `getHardAttackInterval` / `getAttackInterval`.
    fn intervals(&self) -> (i32, i32) {
        match self.kind {
            Sk::Bogged | Sk::Parched => (50, 70),
            _ => (20, 40),
        }
    }

    /// `reassessWeaponGoal`: a bow goal (faster on hard) when holding a bow, else melee.
    fn reassess_weapon(&self, m: &mut Mob, cx: &mut Cx) {
        let mut goals = std::mem::take(&mut m.ai.goals);
        goals.remove::<MeleeAttack>(m, cx);
        goals.remove::<RangedBowAttack>(m, cx);
        let bow = holding_bow(m);
        if bow {
            let (hard, normal) = self.intervals();
            let interval = if cx.difficulty == Difficulty::Hard { hard } else { normal };
            goals.add(4, RangedBowAttack::new(1.0, interval, 15.0));
        } else {
            goals.add(4, MeleeAttack::new(1.2, false));
        }
        m.ai.goals = goals;
        *state(m).1 = Some(bow);
        m.data.set_ranged(bow);
    }

    /// `Skeleton.freezingTracker`: 140 ticks in powder snow without freeze-immune armour,
    /// then 300 more shaking, and the skeleton is a stray.
    fn tick_freezing(&self, m: &mut Mob, cx: &mut Cx) {
        if self.kind != Sk::Skeleton || !m.alive() || m.no_ai || !own::turns(m) {
            return;
        }
        let afflicted = m.in_powder_snow && !wears_freeze_immune(m);
        let converting = m.data.bool(meta::SKELETON_STRAY_CONVERSION);
        let a = state(m).0;
        let (mut start, mut done) = (false, false);
        if afflicted {
            if converting {
                a.conversion -= 1;
                done = a.conversion < 0;
            } else {
                a.time += 1;
                if a.time >= 140 {
                    a.conversion = 300;
                    start = true;
                }
            }
        } else {
            a.time = -1;
            if converting {
                m.data.set_bool(meta::SKELETON_STRAY_CONVERSION, false);
            }
        }
        if start {
            m.data.set_bool(meta::SKELETON_STRAY_CONVERSION, true);
        }
        if done && convert::may(m, cx) {
            becomes_stray(m, cx);
        }
    }
}

/// `doFreezeConversion`: a stray takes its place.
pub fn becomes_stray(m: &mut Mob, cx: &mut Cx) {
    let new = convert::single(m, ty::STRAY, convert::Params { keep_equipment: true, preserve_loot: true });
    if !new.silent {
        cx.push(Action::LevelEvent { pos: new.block_pos(), java: 1048, bedrock: 0, data: 0 });
        cx.push(Action::Sound {
            java: "",
            bedrock: "convert_to_stray",
            pos: new.pos,
            volume: 1.0,
            pitch: 1.0,
            source: 5,
            mob: Some((ty::SKELETON, false)), // (whom Bedrock keeps the sound with)
            block: 0,
        });
    }
    convert::finish(m, cx, new);
}

/// `AbstractSkeleton.populateDefaultEquipmentSlots`: armour by local difficulty and a bow
/// (wither skeletons: a stone sword and nothing else).
fn populate_equipment(m: &mut Mob, cx: &Cx, local: &Local, wither: bool) {
    if wither {
        difficulty::equip(m, slot::MAINHAND, "stone_sword");
        return;
    }
    difficulty::populate_armor(m, cx, local);
    difficulty::equip(m, slot::MAINHAND, "bow");
}

static SPEARS: ItemTag = ItemTag::new("spears");
static SKELETON_WEAPONS: ItemTag = ItemTag::new("skeleton_preferred_weapons");
static WITHER_DISLIKED: ItemTag = ItemTag::new("wither_skeleton_disliked_weapons");

impl Behavior for Skeleton {
    fn preferred_weapon_type(&self, _m: &Mob) -> Option<&'static ItemTag> {
        (self.kind != Sk::Wither).then_some(&SKELETON_WEAPONS)
    }
    fn can_hold_item(&self, _m: &Mob, item: &ItemStack) -> bool {
        self.kind != Sk::Wither || !WITHER_DISLIKED.has(item.id)
    }
    fn wants_to_pick_up(&self, m: &Mob, _cx: &Cx, item: &ItemStack) -> bool {
        !SPEARS.has(item.id) && self.can_hold_item(m, item)
    }
    fn create(&self, m: &mut Mob) {
        state(m);
        if self.kind == Sk::Wither {
            m.ai.set_malus(super::super::blocks::PathType::Lava, 8.0);
        }
    }
    fn goals(&self, m: &mut Mob) {
        if self.kind == Sk::Wither {
            m.ai.targets.add(3, NearestAttackableTarget::of(piglin, true).only(Kinds::Is(base::ABSTRACTPIGLIN)));
        }
        m.ai.goals.add(2, RestrictSun);
        m.ai.goals.add(3, FleeSun::new(1.0));
        m.ai.goals.add(3, AvoidEntity::new(wolf, 6.0, 1.0, 1.2).only(Kinds::One(ty::WOLF)));
        m.ai.goals.add(5, RandomStroll::avoiding_water(1.0));
        m.ai.goals.add(6, LookAtPlayer::new(LookTarget::Player, 8.0));
        m.ai.goals.add(6, RandomLookAround::new());
        m.ai.targets.add(1, HurtByTarget::new());
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
        m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, true).only(Kinds::One(ty::IRON_GOLEM)));
        m.ai.targets.add(3, NearestAttackableTarget::of(baby_turtle_on_land, true).only(Kinds::One(ty::TURTLE)).interval(10));
        // The constructor's reassessWeaponGoal: empty hands fight in melee.
        m.ai.goals.add(4, MeleeAttack::new(1.2, false));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        spawn::finalize_base(m, cx, group);
        let local = difficulty::at(cx, m.block_pos());
        let wither = self.kind == Sk::Wither;
        populate_equipment(m, cx, &local, wither);
        if !wither {
            difficulty::populate_enchantments(m, &local);
        }
        self.reassess_weapon(m, cx);
        m.can_pick_up_loot = m.rng.float() < 0.55 * local.special();
        if m.equipment[slot::HEAD].is_empty() && halloween() && m.rng.float() < 0.25 {
            let head = if m.rng.float() < 0.1 { "jack_o_lantern" } else { "carved_pumpkin" };
            difficulty::equip(m, slot::HEAD, head);
            m.drop_chances[slot::HEAD] = 0.0;
        }
        if wither {
            m.attrs.set_base(attr::ATTACK_DAMAGE, 4.0);
            self.reassess_weapon(m, cx);
        }
    }
    fn equipment_changed(&self, m: &mut Mob, cx: &mut Cx) {
        self.reassess_weapon(m, cx);
    }
    fn perform_ranged_attack(&self, m: &mut Mob, cx: &mut Cx, target: i32, power: f32) {
        let Some(t) = cx.scene.get(target).cloned() else { return };
        let bow = m.equipment[bow_hand(m)].clone();
        // Monster.getProjectile: arrows held in the off hand, then the main hand, else one.
        let ammo = [slot::OFFHAND, slot::MAINHAND].into_iter().map(|s| &m.equipment[s]).find(|s| is_arrow(s)).cloned();
        let ammo = ammo.unwrap_or_else(|| pj::default_item(ty::ARROW));
        let mut arrow = pj::mob_arrow(&pj::Shooter::of_mob(m), &ammo, power, Some(&bow), cx.difficulty);
        // getArrow overrides.
        let extra = match self.kind {
            Sk::Stray => Some(Effect::new(effect::SLOWNESS, 600, 0)),
            Sk::Bogged => Some(Effect::new(effect::POISON, 100, 0)),
            Sk::Parched => Some(Effect::new(effect::WEAKNESS, 600, 0)),
            _ => None,
        };
        if let Some(e) = extra.filter(|_| arrow.ty == ty::ARROW) {
            add_arrow_effect(&mut arrow, e);
        }
        // Wither skeletons light theirs for 100 seconds; Flame does on any bow
        // (projectile_spawned: ignite for 100 seconds).
        if self.kind == Sk::Wither || bow.enchantment("flame") > 0 {
            arrow.fire_ticks = arrow.fire_ticks.max(2000);
            arrow.data.set_flag(meta::ENTITY_SHARED_FLAGS, super::super::data::flag::ON_FIRE, true);
        }
        let (xd, zd) = (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]);
        let yd = t.pos[1] + (t.bb.max[1] - t.bb.min[1]) / 3.0 - arrow.pos[1];
        let dist = (xd * xd + zd * zd).sqrt();
        // getTrajectoryCorrectionFactor: gravity 0.05 times 4.
        let uncertainty = (14 - cx.difficulty as i32 * 4) as f32;
        pj::shoot(&mut arrow, [xd, yd + dist * 0.2, zd], 1.6, uncertainty);
        cx.push(Action::Spawn(Spawned(Box::new(arrow))));
        let pitch = 1.0 / (m.rng.float() * 0.4 + 0.8);
        combat::mob_sound(m, cx, "entity.skeleton.shoot", "bow", 1.0, pitch);
    }
    fn freezes(&self, _m: &Mob) -> bool {
        // Skeleton.canFreeze: they turn into strays instead.
        self.kind != Sk::Skeleton
    }
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        let mut on_hit = OnHit::default();
        if self.kind == Sk::Wither && cx.scene.get(target).is_some_and(|e| e.living()) {
            on_hit.effect = Some(Effect::new(effect::WITHER, 200, 0));
        }
        combat::do_hurt_target_then(m, cx, target, on_hit);
    }
    fn shear(&self, m: &mut Mob, cx: &mut Cx, source: u8, tool: &ItemStack) -> bool {
        let ready = self.kind == Sk::Bogged && !m.data.bool(meta::BOGGED_SHEARED);
        if ready {
            shear_bogged(m, cx, source, tool);
        }
        ready
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if super::animal::is_shears(item.id) && self.shear(m, cx, 7, item) {
            super::animal::shorn(m, cx, player);
            return Interact::Damage(1);
        }
        Interact::Pass
    }
    fn xp_reward(&self, m: &mut Mob, _cx: &mut Cx) -> i32 {
        super::equipment_xp(m)
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if state(m).1.is_none() {
            // Loaded from disk (readAdditionalSaveData reassesses).
            self.reassess_weapon(m, cx);
        }
    }
    /// (Before all else: whoever comes back with its land has not felt the snow yet, and freezes
    /// from the start again.)
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        self.tick_freezing(m, cx);
    }
    fn save(&self, m: &Mob, c: &mut crate::nbt::Compound) {
        use crate::nbt::Tag;
        if let (Sk::Skeleton, Kind::Skeleton { freeze, .. }) = (self.kind, &m.kind) {
            let converting = m.data.bool(meta::SKELETON_STRAY_CONVERSION);
            let afflicted = m.in_powder_snow && !wears_freeze_immune(m);
            c.insert("StrayConversionTime", Tag::Int(if converting { freeze.conversion } else { -1 }));
            c.insert("FreezingTime", Tag::Int(if afflicted { freeze.time } else { -1 }));
        }
        if self.kind == Sk::Bogged {
            c.insert("sheared", Tag::Byte(m.data.bool(meta::BOGGED_SHEARED) as i8));
        }
    }
    fn load(&self, m: &mut Mob, c: &crate::nbt::Compound) {
        *state(m).1 = None;
        if self.kind == Sk::Skeleton {
            let time = c.int("FreezingTime").unwrap_or(0) as i32;
            let conv = c.int("StrayConversionTime").unwrap_or(-1) as i32;
            let a = state(m).0;
            a.time = time;
            if conv != -1 {
                a.conversion = conv;
            }
            m.data.set_bool(meta::SKELETON_STRAY_CONVERSION, conv != -1);
        }
        if self.kind == Sk::Bogged {
            m.data.set_bool(meta::BOGGED_SHEARED, c.flag("sheared"));
        }
    }
}

/// `Arrow.addEffect`: an effect added to the arrow's potion contents.
fn add_arrow_effect(arrow: &mut Mob, e: Effect) {
    use crate::nbt::{Compound, Tag};
    let Some(mut item) = pj::proj(arrow).map(|p| p.item.clone()) else { return };
    let mut c = match item.component("potion_contents") {
        Some(Tag::Compound(c)) => c.clone(),
        Some(Tag::String(p)) => {
            let mut c = Compound::new();
            c.insert("potion", Tag::String(p.clone()));
            c
        }
        _ => Compound::new(),
    };
    let mut list = match c.get("custom_effects") {
        Some(Tag::List(_, l)) => l.clone(),
        _ => Vec::new(),
    };
    list.push(Tag::Compound(e.write()));
    c.insert("custom_effects", Tag::List(10, list));
    item.set_component("potion_contents", Tag::Compound(c));
    pj::set_item(arrow, item);
}

/// Whether a bogged has lost its mushrooms.
pub fn sheared(m: &Mob) -> bool {
    m.data.bool(meta::BOGGED_SHEARED)
}

/// `Bogged.shear`: mushrooms from the shearing loot table pop off its head.
pub fn shear_bogged(m: &mut Mob, cx: &mut Cx, source: u8, tool: &ItemStack) {
    cx.push(Action::SoundFrom { id: m.id, java: "entity.bogged.shear", bedrock: "shear", pos: m.pos, volume: 1.0, pitch: 1.0, source, mob: Some((m.ty, false)), except: None });
    drops::roll(m, cx, "shearing/bogged", About::Shearing(tool.clone()), |m, cx, got| {
        let y = m.pos[1] + m.bb().max[1] - m.bb().min[1];
        for stack in got {
            cx.push(Action::DropItem { pos: [m.pos[0], y, m.pos[2]], stack, vel: None });
        }
        m.data.set_bool(meta::BOGGED_SHEARED, true);
    });
}
