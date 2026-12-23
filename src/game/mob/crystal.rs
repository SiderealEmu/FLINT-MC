//! End crystals (vanilla `EndCrystal`): they keep a fire burning under them in the End,
//! blow up (power 6, breaking blocks) when anything but the dragon hurts them, and tell the
//! dragon fight when they go. Their beam target and base are synched data.

use super::kinds::Behavior;
use super::types_gen::{id, meta};
use super::{Action, Cx, Damage, Mob};
use crate::game::DamageKind;
use crate::nbt::{Compound, Tag};

pub struct CrystalBehavior;
pub static CRYSTAL: CrystalBehavior = CrystalBehavior;

/// `setBeamTarget`.
pub fn set_beam_target(m: &mut Mob, t: Option<[i32; 3]>) {
    m.data.set(meta::END_CRYSTAL_BEAM_TARGET, super::data::Value::Pos(t));
}

pub fn beam_target(m: &Mob) -> Option<[i32; 3]> {
    match m.data.get(meta::END_CRYSTAL_BEAM_TARGET) {
        super::data::Value::Pos(p) => *p,
        _ => None,
    }
}

/// `setShowBottom`.
pub fn set_show_bottom(m: &mut Mob, on: bool) {
    m.data.set_bool(meta::END_CRYSTAL_SHOW_BOTTOM, on);
}

/// A crystal as `EndCrystalItem` places it: on top of the clicked block, no base.
pub fn placed(pos: [f64; 3]) -> Mob {
    let mut m = Mob::new(id::END_CRYSTAL, 0, pos, super::SpawnReason::SpawnItemUse);
    set_show_bottom(&mut m, false);
    m
}

/// `EndCrystal.onDestroyedBy`: the fight hears of it.
fn destroyed(m: &Mob, cx: &mut Cx, attacker: Option<i32>) {
    if cx.fight.is_some() {
        cx.push(Action::Fight(super::dragon::FightEvent::CrystalDestroyed { crystal: m.id, uuid: m.uuid, pos: m.block_pos(), attacker }));
    }
}

impl Behavior for CrystalBehavior {
    fn create(&self, m: &mut Mob) {
        m.data.define(meta::END_CRYSTAL_SHOW_BOTTOM, super::data::Value::Bool(true));
        m.solid = false;
    }
    fn pushable(&self, _m: &Mob) -> bool {
        false
    }
    /// (Its tick has no part for fluids.)
    fn pushed_by_fluid(&self, _m: &Mob) -> bool {
        false
    }
    /// `EndCrystal.tick`: blocks and portals, and in a level with a dragon fight, fire fills the crystal's block.
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        super::motion::block_effects(m, cx);
        if super::portal::handle(m, cx) || cx.fight.is_none() {
            return;
        }
        let p = m.block_pos();
        let s = cx.view.block(p[0], p[1], p[2]);
        if s == 0 || crate::data::blocks::registry().block_of(s).name.ends_with("air") {
            // `BaseFireBlock.getState`: plain fire on the bedrock or obsidian it stands on.
            cx.push(Action::SetBlock { pos: p, state: crate::world::worldgen::feature::level::default_state("fire") });
        }
    }
    /// `EndCrystal.hurtServer`: anything but the dragon (and fire, which it is immune to)
    /// destroys it; unless that was an explosion it explodes itself. `/kill` only removes it.
    fn hurt_non_living(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> bool {
        if m.removed {
            return false;
        }
        let attacker = d.attacker.and_then(|a| cx.scene.get(a));
        let creative = attacker.is_some_and(|e| e.player && e.has(super::scene::Ent::CREATIVE));
        if m.invulnerable && !d.kind.bypasses_invulnerability() && !creative {
            return false;
        }
        if d.kind.is_fire() {
            return false;
        }
        if attacker.is_some_and(|e| e.ty == id::ENDER_DRAGON) {
            return false;
        }
        m.removed = true;
        if d.kind != DamageKind::Kill && !d.kind.is_explosion() {
            cx.push(Action::ExplodeBlocks { pos: m.pos, power: 6.0, source: Some(m.id), by: d.attacker });
        }
        destroyed(m, cx, d.attacker);
        true
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(t) = beam_target(m) {
            c.insert("beam_target", Tag::IntArray(vec![t[0], t[1], t[2]]));
        }
        c.insert("ShowBottom", Tag::Byte(m.data.bool(meta::END_CRYSTAL_SHOW_BOTTOM) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let t = match c.get("beam_target") {
            Some(Tag::IntArray(v)) if v.len() == 3 => Some([v[0], v[1], v[2]]),
            _ => None,
        };
        set_beam_target(m, t);
        set_show_bottom(m, c.get("ShowBottom").and_then(|t| t.as_i64()).is_none_or(|v| v != 0));
    }
}
