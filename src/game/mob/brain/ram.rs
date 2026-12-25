//! Ramming (vanilla `PrepareRamNearestTarget` and `RamTarget`, which only goats use): walk
//! to a spot in line with the target and some way off, lower the head for a second, then
//! charge through where the target stood.

use super::longjump::walk_type;
use super::memory::{Mem, Status, Tracker, Val, WalkTarget};
use super::{Run, Task, timed};
use crate::data::blocks::registry;
use crate::game::DamageKind;
use crate::game::effect;
use crate::game::mob::goals::{self, Targeting};
use crate::game::mob::kinds::animal::BlockTag;
use crate::game::mob::scene::Ent;
use crate::game::mob::types_gen::attr;
use crate::game::mob::{Action, Cx, Damage, Mob, OnHit, combat};

use Status::{Absent, Present, Registered};

type Sound = (&'static str, &'static str);

/// How a type of mob rams (the constructor arguments of the two behaviours).
#[derive(Clone, Copy)]
pub struct Rammer {
    /// `getTimeBetweenRams`, both ends included; a ram that came to nothing waits the
    /// shortest time.
    pub cooldown: fn(&Mob) -> (i32, i32),
    /// The selector of `ramTargeting`.
    pub target: fn(&Cx, &Ent) -> bool,
    pub min_distance: i32,
    pub max_distance: i32,
    pub walk_speed: f32,
    pub ram_speed: f32,
    /// `ramPrepareTime`.
    pub prepare: u64,
    pub knockback: fn(&Mob) -> f64,
    pub prepare_sound: fn(&Mob) -> Sound,
    pub impact_sound: fn(&Mob) -> Sound,
    pub horn_break_sound: Sound,
    /// `dropHorn`: whether there was one to drop.
    pub drop_horn: fn(&mut Mob, &mut Cx) -> bool,
}

/// The head goes down (entity event 58) or up again (59). Bedrock's goats show it with a flag,
/// kept as their attack pose.
fn head_down(m: &mut Mob, cx: &mut Cx, down: bool) {
    cx.push(Action::EntityEvent { id: m.id, event: if down { 58 } else { 59 } });
    m.data.set_attack_pose(down as u8, false);
}

static SNAPS_HORN: BlockTag = BlockTag::new("snaps_goat_horn");

impl Rammer {
    /// `ramTargeting.test`.
    fn wants(&self, m: &mut Mob, cx: &Cx, e: &Ent) -> bool {
        (self.target)(cx, e) && Targeting::combat().test(m, cx, e)
    }
}

// ----- lining up -----

#[derive(Clone)]
struct Candidate {
    start: [i32; 3],
    /// Where the target stood when the spot was chosen.
    at: [i32; 3],
    target: i32,
}

#[derive(Clone)]
struct Prepare {
    how: Rammer,
    reached: Option<u64>,
    candidate: Option<Candidate>,
}

pub fn prepare_ram(how: Rammer) -> Box<dyn Task> {
    timed(Prepare { how, reached: None, candidate: None })
}

/// `isWalkableBlock`.
fn walkable(m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    m.ai.nav.stable_destination(cx.ways().view(), p) && m.ai.malus(walk_type(cx, p)) == 0.0
}

fn block_of(e: &Ent) -> [i32; 3] {
    e.pos.map(|v| v.floor() as i32)
}

impl Prepare {
    /// `calculateRammingStartPosition`: the nearest of the spots straight north, east, south
    /// and west of the target from which it can take a run-up.
    fn start_position(&self, m: &mut Mob, cx: &Cx, at: [i32; 3]) -> Option<[i32; 3]> {
        if !walkable(m, cx, at) {
            return None;
        }
        let mut spots = Vec::new();
        for (dx, dz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
            let far = (1..=self.how.max_distance).take_while(|i| walkable(m, cx, [at[0] + dx * i, at[1], at[2] + dz * i])).last().unwrap_or(0);
            if far >= self.how.min_distance {
                spots.push([at[0] + dx * far, at[1], at[2] + dz * far]);
            }
        }
        let here = m.block_pos();
        spots.sort_by_key(|p| (0..3).map(|a| (p[a] - here[a]).pow(2)).sum::<i32>());
        spots.into_iter().find(|&p| goals::nav(m, |n, m| n.create_path(m, cx, p, 0)).is_some_and(|p| p.reached))
    }

    /// `chooseRamPosition`.
    fn choose(&mut self, m: &mut Mob, cx: &Cx, target: &Ent) {
        self.reached = None;
        let at = block_of(target);
        self.candidate = self.start_position(m, cx, at).map(|start| Candidate { start, at, target: target.id });
    }
}

impl Run for Prepare {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::LookTarget, Registered), (Mem::RamCooldownTicks, Absent), (Mem::NearestVisibleLivingEntities, Present), (Mem::RamTarget, Absent)]
    }
    fn duration(&self) -> (i32, i32) {
        (160, 160)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let how = self.how;
        let found = super::sense::find_closest(m, cx, |m, e| how.wants(m, cx, e));
        if let Some(e) = found.and_then(|id| cx.scene.get(id)) {
            self.choose(m, cx, e);
        }
    }
    fn can_continue(&mut self, _m: &mut Mob, cx: &mut Cx) -> bool {
        self.candidate.as_ref().and_then(|c| cx.scene.get(c.target)).is_some_and(|e| e.alive())
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(c) = &self.candidate else { return };
        let Some(e) = cx.scene.get(c.target) else { return };
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(c.start), self.how.walk_speed, 0)));
        m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(e, true)));
        if block_of(e) != c.at {
            head_down(m, cx, false);
            goals::nav_of(m).stop();
            self.choose(m, cx, e);
            return;
        }
        if m.block_pos() != c.start {
            return;
        }
        head_down(m, cx, true);
        let since = *self.reached.get_or_insert(cx.tick);
        if cx.tick - since >= self.how.prepare {
            // `getEdgeOfBlock`: the far edge of the target's block.
            let edge = |a: usize| c.at[a] as f64 + 0.5 + 0.5 * (c.at[a] - c.start[a]).signum() as f64;
            m.ai.mind.set(Mem::RamTarget, Val::Vec3([edge(0), c.at[1] as f64, edge(2)]));
            let (java, bedrock) = (self.how.prepare_sound)(m);
            let pitch = combat::voice_pitch(m);
            combat::sound_along(m, cx, java, bedrock, 1.0, pitch);
            self.candidate = None;
        }
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !m.ai.mind.has(Mem::RamTarget) {
            head_down(m, cx, false);
            let wait = (self.how.cooldown)(m).0;
            m.ai.mind.set(Mem::RamCooldownTicks, Val::Int(wait));
        }
    }
}

// ----- the charge -----

#[derive(Clone)]
struct Ram {
    how: Rammer,
    direction: [f64; 2],
}

pub fn ram_target(how: Rammer) -> Box<dyn Task> {
    timed(Ram { how, direction: [0.0; 2] })
}

fn normalize(x: f64, z: f64) -> [f64; 2] {
    let len = (x * x + z * z).sqrt();
    if len < 1.0e-5_f32 as f64 { [0.0; 2] } else { [x / len, z / len] }
}

impl Ram {
    fn finish(&self, m: &mut Mob, cx: &mut Cx) {
        head_down(m, cx, false);
        let (min, max) = (self.how.cooldown)(m);
        let wait = min + m.rng.int(max - min + 1);
        m.ai.mind.set(Mem::RamCooldownTicks, Val::Int(wait));
        m.ai.mind.erase(Mem::RamTarget);
    }

    fn impact(&self, m: &Mob, cx: &mut Cx) {
        let (java, bedrock) = (self.how.impact_sound)(m);
        combat::sound_along(m, cx, java, bedrock, 1.0, 1.0);
    }

    /// `hasRammedHornBreakingBlock`: a block hard enough is right ahead.
    fn hit_hard_block(m: &Mob, cx: &Cx) -> bool {
        let d = normalize(m.vel[0], m.vel[2]);
        let [x, y, z] = [m.pos[0] + d[0], m.pos[1], m.pos[2] + d[1]].map(|v| v.floor() as i32);
        [y, y + 1].iter().any(|&y| SNAPS_HORN.has(registry().block_index(cx.view.block(x, y, z))))
    }

    /// The target takes the hit, and is flung along even when a shield or its invulnerable
    /// moment stopped the damage.
    fn hit(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        let amount = m.attr(attr::ATTACK_DAMAGE) as f32;
        let damage = Damage::by(DamageKind::MobAttackNoAggro, m.id);
        cx.push(Action::Hurt { target, amount, damage: Damage { pos: Some(m.pos), ..damage }, knockback: None, event_only: false, on_hit: OnHit::default() });
        let level = |id| m.effect(id).map_or(0, |e| e.amplifier as i32 + 1);
        let boost = 0.25 * (level(effect::SPEED) - level(effect::SLOWNESS)) as f32;
        let speed = (m.speed as f32 * 1.65).clamp(0.2, 3.0) + boost;
        let power = speed as f64 * (self.how.knockback)(m);
        cx.push(Action::RamKnockback { id: m.id, target, amount, power, direction: self.direction });
    }
}

impl Run for Ram {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::RamCooldownTicks, Absent), (Mem::RamTarget, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (200, 200)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::RamTarget)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        let Some(&Val::Vec3(to)) = m.ai.mind.get(Mem::RamTarget) else { return };
        let here = m.block_pos();
        self.direction = normalize(here[0] as f64 - to[0], here[2] as f64 - to[2]);
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(to, self.how.ram_speed, 0)));
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let bb = m.bb();
        let (me, how) = (m.id, self.how);
        let hit = cx.scene.touching(&bb).filter(|e| e.id != me && e.living()).find(|e| how.wants(m, cx, e)).map(|e| e.id);
        if let Some(target) = hit {
            self.hit(m, cx, target);
            self.finish(m, cx);
            self.impact(m, cx);
        } else if Self::hit_hard_block(m, cx) {
            self.impact(m, cx);
            if (self.how.drop_horn)(m, cx) {
                let (java, bedrock) = self.how.horn_break_sound;
                combat::sound_along(m, cx, java, bedrock, 1.0, 1.0);
            }
            self.finish(m, cx);
        } else {
            // Vanilla also asks whether the walk target is within a quarter block of the ram
            // target; one is a block's centre and the other its edge, so it never is.
            if m.ai.mind.walk_target().is_none() {
                self.finish(m, cx);
            }
        }
    }
}
