//! Evokers (vanilla `Evoker`): spellcasting illagers that keep away from players, call up
//! rows or rings of fangs, summon vexes and turn blue sheep red.

use crate::game::mob::scene::Kinds;
use super::super::fangs;
use super::super::goals::Targeting;
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, RandomStroll};
use super::super::goals::combat::AvoidEntity;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{TYPES, base, id as ty};
use super::super::view::shape_top;
use super::super::{Action, Cx, Mob, SpawnReason, Spawned};
use super::pillager::raider_type;
use super::raider;
use super::spellcaster::{self, CastingSpell, Spell, UseSpell};
use super::{Behavior, vex};
use crate::data::behavior::{Support, sturdy};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::gameevent::GameEvent;
use crate::nbt::Compound;

pub struct Evoker;

pub static EVOKER: Evoker = Evoker;

fn player(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.player
}

fn creaking(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::CREAKING
}

fn villager(_: &Mob, _: &Cx, e: &Ent) -> bool {
    TYPES[e.ty as usize].is_a(base::ABSTRACTVILLAGER)
}

fn iron_golem(_: &Mob, _: &Cx, e: &Ent) -> bool {
    e.ty == ty::IRON_GOLEM
}

/// `EvokerSummonSpellGoal.canUse`: fewer vexes around (within 16 blocks) than a roll of
/// one to eight.
pub fn wants_vexes(m: &mut Mob, cx: &Cx) -> bool {
    let area = m.bb().inflate(16.0, 16.0, 16.0);
    let cond = Targeting::non_combat().range(16.0).ignore_line_of_sight().ignore_invisibility();
    let near: Vec<Ent> = cx.scene.near_of(&area, Kinds::One(ty::VEX)).filter(|e| e.ty == ty::VEX && e.bb.intersects(&area)).cloned().collect();
    let vexes = near.iter().filter(|e| cond.test(m, cx, e)).count() as i32;
    m.rng.int(8) + 1 > vexes
}

/// `EvokerWololoSpellGoal.canUse` (its last part): with mob griefing on, a random blue
/// sheep within 16 blocks (4 up or down) becomes the wololo target.
pub fn find_wololo_target(m: &mut Mob, cx: &Cx) -> bool {
    if !cx.mob_griefing {
        return false;
    }
    let area = m.bb().inflate(16.0, 4.0, 16.0);
    let cond = Targeting::non_combat().range(16.0);
    let mut sheep: Vec<Ent> = cx.scene.near_of(&area, Kinds::One(ty::SHEEP)).filter(|e| e.ty == ty::SHEEP && e.has(Ent::BLUE_WOOL) && e.bb.intersects(&area)).cloned().collect();
    sheep.sort_by_key(|e| e.id);
    sheep.retain(|e| cond.test(m, cx, e));
    if sheep.is_empty() {
        return false;
    }
    let pick = sheep[m.rng.int(sheep.len() as i32) as usize].id;
    spellcaster::set_wololo_target(m, Some(pick));
    true
}

/// `EvokerWololoSpellGoal.performSpellCasting`: the sheep turns red.
pub fn wololo(m: &mut Mob, cx: &mut Cx) {
    if let Some(id) = spellcaster::wololo_target(m) {
        if cx.scene.get(id).is_some_and(|e| e.alive()) {
            cx.push(Action::Wololo { id });
        }
    }
}

/// `EvokerAttackSpellGoal.performSpellCasting`: close to the target, a ring of five fangs
/// and one of eight around the evoker; farther, a row of sixteen towards it.
pub fn cast_fangs(m: &mut Mob, cx: &mut Cx) {
    let Some(t) = m.target.and_then(|id| cx.scene.get(id)).cloned() else { return };
    let min_y = t.pos[1].min(m.pos[1]);
    let max_y = t.pos[1].max(m.pos[1]) + 1.0;
    let angle = super::super::atan2(t.pos[2] - m.pos[2], t.pos[0] - m.pos[0]) as f32;
    let (cos, sin) = (|a: f32| super::super::cos(a) as f64, |a: f32| super::super::sin(a) as f64);
    if m.dist_sqr(t.pos) < 9.0 {
        for i in 0..5 {
            let a = angle + i as f32 * std::f32::consts::PI * 0.4;
            spell_fangs(m, cx, m.pos[0] + cos(a) * 1.5, m.pos[2] + sin(a) * 1.5, min_y, max_y, a, 0);
        }
        for i in 0..8 {
            let a = angle + i as f32 * std::f32::consts::PI * 2.0 / 8.0 + (std::f64::consts::PI * 2.0 / 5.0) as f32;
            spell_fangs(m, cx, m.pos[0] + cos(a) * 2.5, m.pos[2] + sin(a) * 2.5, min_y, max_y, a, 3);
        }
    } else {
        for i in 0..16 {
            let reach = 1.25 * (i + 1) as f64;
            spell_fangs(m, cx, m.pos[0] + cos(angle) * reach, m.pos[2] + sin(angle) * reach, min_y, max_y, angle, i);
        }
    }
}

/// `createSpellEntity`: fangs on the first block, going down from the top of the span, whose
/// top face is sturdy, standing on top of what fills the spot above it (a slab, snow).
#[allow(clippy::too_many_arguments)]
fn spell_fangs(m: &Mob, cx: &mut Cx, x: f64, z: f64, min_y: f64, max_y: f64, angle: f32, delay: i32) {
    let (bx, bz) = (x.floor() as i32, z.floor() as i32);
    let mut y = max_y.floor() as i32;
    let reg = registry();
    loop {
        let below = cx.view.block(bx, y - 1, bz);
        if sturdy(below, 1, Support::Full) {
            let here = cx.view.block(bx, y, bz);
            let top = if reg.info(here).has(bflag::AIR) { 0.0 } else { shape_top(here) };
            let pos = [x, y as f64 + top, z];
            cx.push(Action::Spawn(Spawned(Box::new(fangs::new(pos, angle.to_degrees(), delay, m.uuid)))));
            cx.push(Action::GameEvent { event: GameEvent::EntityPlace, pos, by: Some(m.id), state: None });
            return;
        }
        y -= 1;
        if y < min_y.floor() as i32 - 1 {
            return;
        }
    }
}

/// `EvokerSummonSpellGoal.performSpellCasting`: three vexes a block up and up to two blocks
/// away, bound to that spot, living 30 to 120 seconds.
pub fn summon_vexes(m: &mut Mob, cx: &mut Cx) {
    let p = m.block_pos();
    for _ in 0..3 {
        let pos = [p[0] - 2 + m.rng.int(5), p[1] + 1, p[2] - 2 + m.rng.int(5)];
        let at = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
        let mut v = Mob::new(ty::VEX, 0, at, SpawnReason::MobSummoned);
        v.yaw = 0.0;
        v.pitch = 0.0;
        let b = v.b;
        b.finalize_spawn(&mut v, cx, &mut Group::default());
        let life = 20 * (30 + m.rng.int(90));
        vex::set_summoned(&mut v, m, pos, life);
        let mob = Spawned(Box::new(v));
        cx.push(match m.team.clone() {
            Some(team) => Action::SpawnInTeam { team, mob },
            None => Action::Spawn(mob),
        });
        let centre = [at[0], at[1] + 0.5, at[2]];
        cx.push(Action::GameEvent { event: GameEvent::EntityPlace, pos: centre, by: Some(m.id), state: None });
    }
}

impl Behavior for Evoker {
    fn create(&self, m: &mut Mob) {
        spellcaster::create(m);
        m.xp_reward = 10;
    }
    fn goals(&self, m: &mut Mob) {
        raider::patrol_goals(m);
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(1, CastingSpell);
        m.ai.goals.add(2, AvoidEntity::new(player, 8.0, 0.6, 1.0).only(Kinds::One(ty::PLAYER)));
        m.ai.goals.add(3, AvoidEntity::new(creaking, 8.0, 0.6, 1.0).only(Kinds::One(ty::CREAKING)));
        m.ai.goals.add(4, UseSpell::new(Spell::SummonVex));
        m.ai.goals.add(5, UseSpell::new(Spell::Fangs));
        m.ai.goals.add(6, UseSpell::new(Spell::Wololo));
        m.ai.goals.add(8, RandomStroll::new(0.6));
        m.ai.goals.add(9, LookAtPlayer::new(LookTarget::Player, 3.0).probability(1.0));
        m.ai.goals.add(10, LookAtPlayer::new(LookTarget::Base(base::MOB), 8.0));
        m.ai.targets.add(1, HurtByTarget::new().ignoring(raider_type).alert_others());
        let mut players = NearestAttackableTarget::players(true);
        players.base.unseen_memory = 300;
        m.ai.targets.add(2, players);
        let mut villagers = NearestAttackableTarget::of(villager, false).only(Kinds::Is(base::ABSTRACTVILLAGER));
        villagers.base.unseen_memory = 300;
        m.ai.targets.add(3, villagers);
        m.ai.targets.add(3, NearestAttackableTarget::of(iron_golem, false).only(Kinds::One(ty::IRON_GOLEM)));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        raider::finalize(m, m.spawn_reason);
        finalize_base(m, cx, group);
    }
    /// `Raider.aiStep`: joining a raid nearby.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        raider::pre_ai_step(m, cx);
    }
    fn ai_step(&self, m: &mut Mob, _cx: &mut Cx) {
        raider::sync_bedrock(m);
    }
    fn custom_ai(&self, m: &mut Mob, _cx: &mut Cx) {
        spellcaster::tick_down(m);
    }
    fn can_attack(&self, _m: &Mob, t: &Ent) -> bool {
        raider::illager_can_attack(t)
    }
    fn update_no_action_time(&self, m: &mut Mob, _cx: &Cx) {
        m.no_action_time += 2;
    }
    fn remove_when_far_away(&self, m: &Mob, dist_sqr: f64) -> bool {
        raider::remove_when_far_away(m, dist_sqr)
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        raider::requires_persistence(m)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        spellcaster::save(m, c);
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        spellcaster::load(m, c);
    }
}
