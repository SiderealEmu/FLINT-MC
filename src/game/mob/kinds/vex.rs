//! Vexes (vanilla `Vex`): small flying spirits an evoker summons. They pass through blocks,
//! dart around the spot they were called to, copy their evoker's target and charge at it,
//! and waste away (1 damage a second) once their 30 to 120 seconds are up.

use super::super::goal::{Goal, flag, reduced};
use super::super::goals::Targeting;
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget};
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget, TargetBase};
use super::super::nav::{MoveKind, Op};
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{base, meta};
use super::super::{Action, Cx, Damage, Mob, combat, difficulty, slot};
use super::pillager::raider_type;
use super::{Behavior, Kind};
use crate::data::blocks::{flag as bflag, registry};
use crate::data::items::item_id;
use crate::game::{DamageKind, ItemStack};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// A vex's own state.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// `boundOrigin` ("bound_pos"): the spot it wanders around.
    pub bound: Option<[i32; 3]>,
    /// `limitedLifeTicks` ("life_ticks") when it has a limited life.
    pub life: Option<i32>,
    /// The mob that summoned it ("owner"). Kept here, not in `Mob.owner`, which means tamed.
    pub owner: Option<uuid::Uuid>,
    /// The owner's entity id when last found.
    owner_id: i32,
    /// Its owner is an illager on no team (`Evoker.considersEntityAsAlly`: such a vex is
    /// every teamless evoker's ally).
    pub owner_illager: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Vex(_)) {
        m.kind = Kind::Vex(Box::default());
    }
    match &mut m.kind {
        Kind::Vex(s) => s,
        _ => unreachable!(),
    }
}

fn state(m: &Mob) -> Option<&State> {
    match &m.kind {
        Kind::Vex(s) => Some(s),
        _ => None,
    }
}

pub fn owned_by_illager(m: &Mob) -> bool {
    state(m).is_some_and(|s| s.owner_illager)
}

/// The UUID of the mob that summoned it.
pub fn owner_uuid(m: &Mob) -> Option<uuid::Uuid> {
    state(m).and_then(|s| s.owner)
}

pub fn bound(m: &Mob) -> Option<[i32; 3]> {
    state(m).and_then(|s| s.bound)
}

pub fn life(m: &Mob) -> Option<i32> {
    state(m).and_then(|s| s.life)
}

/// An evoker's vex: `setOwner`, `setBoundOrigin`, `setLimitedLife`.
pub fn set_summoned(v: &mut Mob, owner: &Mob, bound: [i32; 3], life: i32) {
    let teamless_illager = owner.team.is_none() && owner.t.is_a(base::ABSTRACTILLAGER);
    let s = st(v);
    s.owner = Some(owner.uuid);
    s.owner_id = owner.id;
    s.owner_illager = teamless_illager;
    s.bound = Some(bound);
    s.life = Some(life);
}

pub fn charging(m: &Mob) -> bool {
    m.data.byte(meta::VEX_FLAGS) & 1 != 0
}

fn set_charging(m: &mut Mob, on: bool) {
    let f = m.data.byte(meta::VEX_FLAGS);
    m.data.set_byte(meta::VEX_FLAGS, if on { f | 1 } else { f & !1 });
}

/// `Vex.restoreFrom`: a vex that changed dimension still belongs to its evoker.
pub fn copy_owner(from: &Mob, to: &mut Mob) {
    if let Some(s) = state(from) {
        let (owner, illager) = (s.owner, s.owner_illager);
        let s = st(to);
        (s.owner, s.owner_illager) = (owner, illager);
    }
}

/// `getOwner`: the living owner in this level, found by UUID.
fn owner<'a>(m: &mut Mob, cx: &'a Cx) -> Option<&'a super::super::scene::Ent> {
    let u = owner_uuid(m)?;
    let cached = state(m).map_or(0, |s| s.owner_id);
    let e = cx.scene.get(cached).filter(|e| e.uuid == u).or_else(|| cx.scene.by_uuid(u)).filter(|e| e.living())?;
    st(m).owner_id = e.id;
    Some(e)
}

/// `VexChargeAttackGoal`: every so often, a dash at the target's eyes; a hit when the boxes
/// meet.
#[derive(Clone)]
struct ChargeAttack;

impl Goal for ChargeAttack {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).filter(|t| t.alive()) else { return false };
        let tpos = t.pos;
        !m.ai.mover.has_wanted() && m.rng.int(reduced(7)) == 0 && m.dist_sqr(tpos) > 4.0
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.ai.mover.has_wanted() && charging(m) && m.target.and_then(|id| cx.scene.get(id)).is_some_and(|t| t.alive())
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(t) = m.target.and_then(|id| cx.scene.get(id)) {
            m.ai.mover.set_wanted(t.eye(), 1.0);
        }
        set_charging(m, true);
        combat::mob_sound(m, cx, "entity.vex.charge", "charge", 1.0, 1.0);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set_charging(m, false);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
        if m.bb().intersects(&t.bb) {
            let b = m.b;
            b.do_hurt_target(m, cx, t.id);
            // BDS 1.26.71 shows the blow as an attack event (Java clients see nothing).
            cx.push(Action::BedrockAttack { id: m.id });
            set_charging(m, false);
        } else if m.dist_sqr(t.pos) < 9.0 {
            m.ai.mover.set_wanted(t.eye(), 1.0);
        }
    }
    goal_any!();
}

/// `VexRandomMoveGoal`: off to an empty block within 7 blocks (5 up or down) of its bound
/// spot, at a quarter speed.
#[derive(Clone)]
struct RandomMove;

impl Goal for RandomMove {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !m.ai.mover.has_wanted() && m.rng.int(reduced(7)) == 0
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let origin = bound(m).unwrap_or_else(|| m.block_pos());
        let reg = registry();
        for _ in 0..3 {
            let p = [origin[0] + m.rng.int(15) - 7, origin[1] + m.rng.int(11) - 5, origin[2] + m.rng.int(15) - 7];
            if reg.info(cx.view.block(p[0], p[1], p[2])).has(bflag::AIR) {
                let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
                m.ai.mover.set_wanted(at, 0.25);
                if m.target.is_none() {
                    m.ai.look.set_with(at, 180.0, 20.0);
                }
                break;
            }
        }
    }
    goal_any!();
}

/// `VexCopyOwnerTargetGoal`: whatever its owner attacks.
#[derive(Clone)]
struct CopyOwnerTarget {
    base: TargetBase,
}

impl CopyOwnerTarget {
    fn owner_target(m: &mut Mob, cx: &Cx) -> Option<i32> {
        owner(m, cx).filter(|o| !o.player).and_then(|o| o.target)
    }
}

impl Goal for CopyOwnerTarget {
    fn flags(&self) -> u8 {
        flag::TARGET
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = Self::owner_target(m, cx).and_then(|id| cx.scene.get(id)).cloned() else { return false };
        self.base.can_attack(m, cx, &t, Targeting::non_combat().ignore_line_of_sight().ignore_invisibility())
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.base.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let target = Self::owner_target(m, cx);
        m.set_target(target);
        self.base.start();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.base.stop(m);
    }
    goal_any!();
}

pub struct Vex;

pub static VEX: Vex = Vex;

impl Behavior for Vex {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Vex(Box::default());
        m.ai.mover.kind = MoveKind::Custom;
        m.xp_reward = 3;
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(4, ChargeAttack);
        m.ai.goals.add(8, RandomMove);
        m.ai.goals.add(9, LookAtPlayer::new(LookTarget::Player, 3.0).probability(1.0));
        m.ai.goals.add(10, LookAtPlayer::new(LookTarget::Base(base::MOB), 8.0));
        m.ai.targets.add(1, HurtByTarget::new().ignoring(raider_type).alert_others());
        m.ai.targets.add(2, CopyOwnerTarget { base: TargetBase::new(false, false) });
        m.ai.targets.add(3, NearestAttackableTarget::players(true));
    }
    /// `finalizeSpawn`: an iron sword it never drops.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        m.set_item(slot::MAINHAND, ItemStack::new(item_id("iron_sword").unwrap_or(0), 1));
        m.drop_chances[slot::MAINHAND] = 0.0;
        let local = difficulty::at(cx, m.block_pos());
        difficulty::populate_enchantments(m, &local);
        finalize_base(m, cx, group);
    }
    /// `Vex.tick` sets `noPhysics` for the whole of its tick: it flies through blocks.
    fn pre_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        m.no_physics = true;
    }
    /// The rest of `Vex.tick`: no gravity, and a limited life running out.
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        m.no_physics = false;
        m.set_no_gravity(true);
        let Some(life) = st(m).life.as_mut() else { return };
        *life -= 1;
        if *life <= 0 {
            *life = 20;
            cx.push(Action::Hurt {
                target: m.id,
                amount: 1.0,
                damage: Damage::of(DamageKind::Starve),
                knockback: None,
                event_only: false,
                on_hit: Default::default(),
            });
        }
    }
    /// `VexMoveControl`: straight at the wanted point, slowing down once there.
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.ai.mover.op != Op::MoveTo {
            return;
        }
        let w = m.ai.mover.wanted;
        let d = [w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let bb = m.bb();
        // `AABB.getSize`: the mean edge.
        let size = (bb.max[0] - bb.min[0] + bb.max[1] - bb.min[1] + bb.max[2] - bb.min[2]) / 3.0;
        if len < size {
            m.ai.mover.op = Op::Wait;
            m.vel = [m.vel[0] * 0.5, m.vel[1] * 0.5, m.vel[2] * 0.5];
            return;
        }
        let k = m.ai.mover.speed * 0.05 / len;
        m.vel = [m.vel[0] + d[0] * k, m.vel[1] + d[1] * k, m.vel[2] + d[2] * k];
        let (dx, dz) = match m.target.and_then(|id| cx.scene.get(id)) {
            None => (m.vel[0], m.vel[2]),
            Some(t) => (t.pos[0] - m.pos[0], t.pos[2] - m.pos[2]),
        };
        m.yaw = -(super::super::atan2(dx, dz) as f32) * (180.0 / std::f32::consts::PI);
        m.body_yaw = m.yaw;
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        refresh_owner(m, cx);
        // Bedrock shows its target as actor data (BDS 1.26.71, probe `evoker`).
        let target = m.target.filter(|&id| cx.scene.get(id).is_some_and(|t| t.alive())).unwrap_or(0);
        m.data.set_attack_pose(0, false, target);
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(b) = bound(m) {
            c.insert("bound_pos", Tag::IntArray(b.to_vec()));
        }
        if let Some(l) = life(m) {
            c.insert("life_ticks", Tag::Int(l));
        }
        if let Some(u) = owner_uuid(m) {
            c.insert("owner", super::super::save::uuid_tag(u));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let bound = match c.get("bound_pos") {
            Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
            _ => None,
        };
        let life = c.int("life_ticks").map(|l| l as i32);
        let owner = c.get("owner").and_then(super::super::save::uuid_of);
        let s = st(m);
        s.owner = owner;
        s.bound = bound;
        s.life = life;
        s.owner_id = 0;
    }
}

/// Keeps a vex's ally flag up to date: whether its owner is an illager on no team.
pub fn refresh_owner(m: &mut Mob, cx: &Cx) {
    if owner_uuid(m).is_none() {
        return;
    }
    let illager = owner(m, cx).map(|o| o.team.is_none() && super::super::types::get(o.ty).is_a(base::ABSTRACTILLAGER));
    if let Some(i) = illager {
        st(m).owner_illager = i;
    }
}
