//! Silverfish (vanilla `Silverfish`, `InfestedBlock`).
//!
//! A silverfish goes for players, and when it is hurt by an entity (or by magic) it calls
//! out the silverfish hiding in infested blocks nearby, half a second later. Left alone it
//! crawls into a stone block beside it, turning the block into its infested kind (under
//! the mob griefing rule).

use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::goals::basic::{Float, RandomStroll};
use super::super::goals::combat::MeleeAttack;
use super::super::goals::nav_of;
use super::super::goals::target::{HurtByTarget, NearestAttackableTarget};
use super::super::{Action, Cx, Damage, Mob, combat};
use super::enderman::ClimbOnTopOfPowderSnow;
use super::{Behavior, Kind};
use crate::data::blocks::registry;
use crate::game::place::DIRS;
use crate::goal_any;

pub struct Silverfish;

pub static SILVERFISH: Silverfish = Silverfish;

/// The blocks silverfish hide in (`InfestedBlock.BLOCK_BY_HOST_BLOCK`), without "infested_".
const HOSTS: [&str; 7] = ["stone", "cobblestone", "stone_bricks", "mossy_stone_bricks", "cracked_stone_bricks", "chiseled_stone_bricks", "deepslate"];

/// `InfestedBlock.isCompatibleHostBlock`.
pub fn is_host(state: u16) -> bool {
    HOSTS.contains(&registry().block_of(state).name)
}

/// Whether the block is an `InfestedBlock`.
pub fn is_infested(state: u16) -> bool {
    registry().block_of(state).name.strip_prefix("infested_").is_some_and(|h| HOSTS.contains(&h))
}

/// The same block under another name, properties kept (deepslate's axis).
fn renamed(state: u16, name: &str) -> u16 {
    let r = registry();
    r.state(name, |k| r.prop(state, k)).unwrap_or(state)
}

/// `InfestedBlock.infestedStateByHost`.
pub fn infested_by_host(state: u16) -> u16 {
    renamed(state, &format!("infested_{}", registry().block_of(state).name))
}

/// `InfestedBlock.hostStateByInfested`.
pub fn host_by_infested(state: u16) -> u16 {
    renamed(state, registry().block_of(state).name.strip_prefix("infested_").unwrap_or("stone"))
}

/// `lookForFriends`: ticks until the silverfish wakes the ones around it (0 when idle).
fn friends(m: &mut Mob) -> &mut i32 {
    if !matches!(m.kind, Kind::Silverfish { .. }) {
        m.kind = Kind::Silverfish { friends: 0 };
    }
    match &mut m.kind {
        Kind::Silverfish { friends } => friends,
        _ => unreachable!(),
    }
}

/// `SilverfishWakeUpFriendsGoal`: half a second after it was hurt, the infested blocks
/// within 10 blocks (5 up and down) break open, nearest first; after each one there is an
/// even chance that the rest stay hidden.
#[derive(Clone)]
struct WakeUpFriends;

impl Goal for WakeUpFriends {
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        *friends(m) > 0
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        *friends(m) -= 1;
        if *friends(m) > 0 {
            return;
        }
        let base = m.block_pos();
        // 0, 1, -1, 2, -2... as vanilla's loops count.
        let next = |o: i32| (if o <= 0 { 1 } else { 0 }) - o;
        let mut y = 0;
        while (-5..=5).contains(&y) {
            let mut x = 0;
            while (-10..=10).contains(&x) {
                let mut z = 0;
                while (-10..=10).contains(&z) {
                    let p = [base[0] + x, base[1] + y, base[2] + z];
                    let state = cx.view.block(p[0], p[1], p[2]);
                    if is_infested(state) {
                        if cx.mob_griefing {
                            cx.push(Action::DestroyBlock { pos: p, drop: true, by: m.id });
                        } else {
                            cx.push(Action::SetBlock { pos: p, state: host_by_infested(state) });
                        }
                        if m.rng.bool() {
                            return;
                        }
                    }
                    z = next(z);
                }
                x = next(x);
            }
            y = next(y);
        }
    }
    goal_any!();
}

/// `SilverfishMergeWithStoneGoal`: a random stroll that now and then ends in the stone
/// beside the silverfish.
#[derive(Clone)]
struct MergeWithStone {
    stroll: RandomStroll,
    dir: usize,
    merge: bool,
}

impl MergeWithStone {
    fn new() -> MergeWithStone {
        MergeWithStone { stroll: RandomStroll::new(1.0).interval(10), dir: 0, merge: false }
    }
    fn cell(&self, m: &Mob) -> [i32; 3] {
        let d = DIRS[self.dir];
        [m.pos[0].floor() as i32 + d.0, (m.pos[1] + 0.5).floor() as i32 + d.1, m.pos[2].floor() as i32 + d.2]
    }
}

impl Goal for MergeWithStone {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.target.is_some() || !nav_of(m).done() {
            return false;
        }
        if cx.mob_griefing && m.rng.int(reduced(10)) == 0 {
            self.dir = m.rng.int(6) as usize;
            let p = self.cell(m);
            if is_host(cx.view.block(p[0], p[1], p[2])) {
                self.merge = true;
                return true;
            }
        }
        self.merge = false;
        self.stroll.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !self.merge && self.stroll.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !self.merge {
            return self.stroll.start(m, cx);
        }
        let p = self.cell(m);
        let state = cx.view.block(p[0], p[1], p[2]);
        if is_host(state) {
            cx.push(Action::SetBlock { pos: p, state: infested_by_host(state) });
            // `spawnAnim`, then it is gone.
            cx.push(Action::EntityEvent { id: m.id, event: 20 });
            m.removed = true;
        }
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.stroll.stop(m, cx);
    }
    goal_any!();
}

impl Behavior for Silverfish {
    fn create(&self, m: &mut Mob) {
        friends(m);
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(1, ClimbOnTopOfPowderSnow);
        m.ai.goals.add(3, WakeUpFriends);
        m.ai.goals.add(4, MeleeAttack::new(1.0, false));
        m.ai.goals.add(5, MergeWithStone::new());
        m.ai.targets.add(1, HurtByTarget::new().alert_others());
        m.ai.targets.add(2, NearestAttackableTarget::players(true));
    }
    /// `MovementEmission.EVENTS`: no step sounds.
    fn step_sound(&self, _m: &mut Mob, _cx: &mut Cx, _pos: [i32; 3], _state: u16) {}
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> Option<bool> {
        if combat::invulnerable_to(m, cx, d.kind) {
            return Some(false);
        }
        // An entity's doing, or `#always_triggers_silverfish` (magic).
        if (d.attacker.is_some() || d.kind.always_triggers_silverfish()) && *friends(m) == 0 {
            *friends(m) = adjusted(&WakeUpFriends, 20);
        }
        None
    }
    fn pre_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        // `tick` turns the body to the head's yaw first...
        m.body_yaw = m.yaw;
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        // ...and `setYBodyRot` turns the mob with its body.
        m.yaw = m.body_yaw;
    }
    /// Silverfish like to stand on the blocks they can hide in.
    fn walk_target_value(&self, _m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        if is_host(cx.view.block(p[0], p[1] - 1, p[2])) { 10.0 } else { -cx.light_cost(p) }
    }
}
