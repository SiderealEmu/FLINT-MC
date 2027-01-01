//! What a plugin tells a mob, or a person of its own (`decor::mannequin`), to do: to walk
//! somewhere, and whom to go after.
//!
//! An errand takes the place of the mob's own wandering, not of its fights: while it has
//! somebody to fight it does that, and it goes on afterwards. Mobs with goals leave out those
//! that move them (`Flag.MOVE`) while they are on one; mobs with a brain are told the place as
//! their walk target, before any idle thought of theirs could be.
//!
//! What it does until it is told otherwise is its duty (`duty`), which waits for an errand.

use super::brain::memory::{Mem, Val, WalkTarget};
use super::decor::solid::Spot;
use super::kinds::{piglin_base, warden};
use super::types_gen::id as ty;
use super::{Action, Cx, Mob, duty, goals};

/// Where a plugin sent a mob.
#[derive(Clone, Debug)]
pub struct Errand {
    to: [f64; 3],
    speed: f64,
    /// How near to it is near enough.
    close: f64,
    /// Where it was when last looked at (on a moving structure that it was sent to: there), and how often
    /// in a row it had not moved since.
    was: [f64; 3],
    still: u8,
    /// The nearest it has been to the place, and for how many looks it came no nearer.
    nearest: f64,
    no_nearer: u8,
    /// Where that is on a moving structure, once it was looked at whether it is on one.
    spot: Option<Option<Spot>>,
}

/// How often the mob's progress is looked at, in ticks.
const LOOK: u32 = 20;
/// It gives up after standing still for this many looks (4 seconds)...
const STILL: u8 = 4;
/// ... or after walking about for this many without getting any nearer (30 seconds).
const NO_NEARER: u8 = 30;

/// Whether mobs of this type find their way anywhere: the others hop, hover or stay put.
pub fn finds_ways(m: &Mob) -> bool {
    const NONE: [u16; 11] =
        [ty::SLIME, ty::MAGMA_CUBE, ty::SULFUR_CUBE, ty::PHANTOM, ty::GHAST, ty::VEX, ty::BAT, ty::SQUID, ty::GLOW_SQUID, ty::SHULKER, ty::ENDER_DRAGON];
    !NONE.contains(&m.ty)
}

fn away(m: &Mob, to: [f64; 3]) -> f64 {
    (0..3).map(|i| (to[i] - m.pos[i]).powi(2)).sum::<f64>().sqrt()
}

/// It stands in the block it was sent to, or as near as its size lets it.
pub fn there(m: &Mob, to: [f64; 3], close: f64) -> bool {
    let flat = (to[0] - m.pos[0]).hypot(to[2] - m.pos[2]);
    flat <= (m.width() / 2.0).max(0.7).max(close) && (to[1] - m.pos[1]).abs() < close.max(1.5)
}

/// Whether it is after somebody, in its own way or as a plugin's fighter.
pub fn fights(m: &Mob) -> bool {
    m.target.is_some() || m.ai.mind.has(Mem::AttackTarget) || duty::strikes(m)
}

/// Whom it is after.
pub fn goes_after(m: &Mob) -> Option<i32> {
    duty::foe(m).or(m.target)
}

impl Errand {
    pub fn new(m: &Mob, to: [f64; 3], speed: f64, close: f64) -> Errand {
        Errand { to, speed, close, was: m.pos, still: 0, nearest: away(m, to), no_nearer: 0, spot: None }
    }
    pub fn to(&self) -> [f64; 3] {
        self.to
    }

    /// Meanwhile it does something else: the time that takes does not count.
    pub fn pause(&mut self, m: &Mob) {
        (self.was, self.still, self.nearest, self.no_nearer) = (m.pos, 0, away(m, self.to), 0);
    }

    /// Keep the mob on it for a tick. Whether it is there, or false when it gives up; None: it
    /// is still on its way.
    pub fn step(&mut self, m: &mut Mob, cx: &mut Cx) -> Option<bool> {
        let ships = cx.scene.ships();
        let spot = self.spot.get_or_insert_with(|| Spot::of(ships, self.to));
        if let Some(now) = spot.and_then(|s| s.now(ships)) {
            self.to = now;
        }
        if there(m, self.to, self.close) {
            return Some(true);
        }
        // Ways lead from the middle of a block to the middle of the next, and end when a mob is near enough
        // to that for its size. Where it was sent may be at that block's edge.
        let here = |p: [i32; 3]| (p[0] as f64 + 0.5 - self.to[0]).hypot(p[2] as f64 + 0.5 - self.to[2]) < 1.5;
        let ended = m.ai.nav.path.as_ref().is_some_and(|p| p.reached && p.done() && here(p.target));
        if ended && there(m, self.to, 0.9 + m.width()) {
            return Some(true);
        }
        if m.age % LOOK == 0 {
            let frame = |p: [f64; 3]| spot.and_then(|s| s.aboard(ships, p)).unwrap_or(p);
            let (at, to) = (frame(m.pos), frame(self.to));
            let d = away(m, self.to);
            let moved = (0..3).map(|i| (at[i] - self.was[i]).powi(2)).sum::<f64>().sqrt();
            self.still = if moved < 0.25 { self.still + 1 } else { 0 };
            self.no_nearer = if d < self.nearest - 0.25 { 0 } else { self.no_nearer + 1 };
            self.nearest = self.nearest.min(d);
            self.was = at;
            if self.still > 0 && [0, 2].iter().all(|&i| at[i].floor() == to[i].floor()) && (at[1] - to[1]).abs() < 1.5 {
                return Some(true);
            }
            if self.still >= STILL || self.no_nearer >= NO_NEARER {
                return Some(false);
            }
        }
        walk(m, cx, self.to, self.speed);
        None
    }
}

/// Where to look for a way to `to`: no higher and no lower than the world goes. Beyond it is nothing but air,
/// and who walks looks for the ground below a place block by block, for seconds when it is 2^31 blocks up.
pub fn in_world(cx: &Cx, [x, y, z]: [f64; 3]) -> [f64; 3] {
    let low = cx.dim.min_y as f64;
    [x, y.clamp(low - 1.0, low + cx.dim.height as f64), z]
}

/// Keep a mob walking to a place, for a tick.
pub fn walk(m: &mut Mob, cx: &mut Cx, to: [f64; 3], speed: f64) {
    if m.ai.brain.is_some() {
        let w = WalkTarget::point(in_world(cx, to), speed as f32, 0);
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(w));
    } else if m.age % 10 == 0 && m.ai.nav.done() {
        goals::nav(m, |n, m| {
            let way = n.way_to(m, cx, to);
            n.move_along(m, cx, way, speed)
        });
    }
}

/// Have it stand.
pub fn halt(m: &mut Mob) {
    m.ai.mind.erase(Mem::WalkTarget);
    goals::nav(m, |n, _| n.stop());
}

/// Send a mob to a place. Whether there is a way all the way there.
pub fn send(m: &mut Mob, cx: &mut Cx, to: [f64; 3], speed: f64) -> Result<bool, String> {
    if m.no_ai {
        return Err("it does not think (NoAI)".into());
    }
    if m.ty == ty::MANNEQUIN && super::decor::mannequin::is_immovable(m) {
        return Err("they are immovable".into());
    }
    if !finds_ways(m) {
        return Err(format!("a {} finds no ways", m.t.name));
    }
    let way = goals::nav(m, |n, m| n.way_to(m, cx, to));
    let all_the_way = there(m, to, 0.0) || way.as_ref().is_some_and(|p| p.reached);
    m.errand = Some(Box::new(Errand::new(m, to, speed, 0.0)));
    if m.ai.brain.is_none() && !fights(m) {
        m.ai.goals.set_flag(super::goal::flag::MOVE, false);
        goals::nav(m, |n, m| n.move_along(m, cx, way, speed));
    }
    Ok(all_the_way)
}

/// Let a mob do as it likes again.
pub fn call_off(m: &mut Mob) {
    if m.rare_mut().and_then(|r| r.errand.take()).is_some() {
        halt(m);
    }
}

/// Whether the mob's own wandering waits for an errand or its duty.
pub fn busy(m: &Mob) -> bool {
    duty::strikes(m) || (m.errand.is_some() || duty::holds(m)) && !fights(m)
}

/// Keep a mob on its errand (each tick, after its goals and before it moves).
pub fn tick(m: &mut Mob, cx: &mut Cx) {
    let Some(mut e) = m.rare_mut().and_then(|r| r.errand.take()) else { return };
    if there(m, e.to, e.close) || !fights(m) {
        if let Some(there) = e.step(m, cx) {
            halt(m);
            cx.push(Action::Arrived { id: m.id, place: e.to, there });
            return;
        }
    } else {
        e.pause(m);
    }
    m.errand = Some(e);
}

/// Whom a mob went after when plugins last heard (`on-target`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hunt {
    pub target: i32,
    /// A plugin called it off: until this game time the mob leaves them alone.
    pub until: Option<u64>,
}

impl Hunt {
    /// It is to leave `target` alone now.
    pub fn off(&self, target: i32, now: u64) -> bool {
        self.target == target && self.until.is_some_and(|u| now < u)
    }
    /// Plugins know that it is after `target`, and let it.
    pub fn on(&self, target: i32) -> bool {
        self.target == target && self.until.is_none()
    }
}

/// Between finding somebody and going at them, while a plugin listens: a mob lets go at once
/// of whom it is to leave alone, and stands by for a tick if nobody was asked yet. (It could
/// hit whom it finds next to it in the same tick.)
pub fn waits(m: &mut Mob, cx: &mut Cx) -> bool {
    let Some(target) = goes_after(m) else { return false };
    if m.hunt.is_some_and(|h| h.off(target, cx.tick)) {
        let _ = set_target(m, cx, None);
        return false;
    }
    !m.hunt.is_some_and(|h| h.on(target))
}

/// Set a mob on somebody, or have it let go.
pub fn set_target(m: &mut Mob, cx: &mut Cx, target: Option<i32>) -> Result<(), String> {
    match m.duty.as_ref().is_some_and(|d| d.fighter.is_some()) {
        true => duty::order(m, cx, target),
        false => set_own_target(m, cx, target),
    }
}

/// The same with whom it goes after in its own way.
pub fn set_own_target(m: &mut Mob, cx: &mut Cx, target: Option<i32>) -> Result<(), String> {
    let target = match target {
        Some(id) if id == m.id => return Err("a mob does not go after itself".into()),
        Some(id) => Some(cx.scene.get(id).filter(|e| e.living()).ok_or_else(|| format!("nobody with the id {id} is in its dimension"))?),
        None => None,
    };
    if m.ai.brain.is_none() {
        m.set_target(target.map(|e| e.id));
        return Ok(());
    }
    m.ai.mind.erase(Mem::CantReachWalkTargetSince);
    match target {
        Some(e) if m.ty == ty::WARDEN => warden::set_on(m, cx, e.id),
        Some(e) => {
            if matches!(m.ty, ty::PIGLIN | ty::PIGLIN_BRUTE) {
                piglin_base::set_anger_target(m, cx, e);
            }
            m.ai.mind.set(Mem::AttackTarget, Val::Entity(e.id));
        }
        None => {
            m.ai.mind.erase(Mem::AngryAt);
            m.ai.mind.erase(Mem::AttackTarget);
        }
    }
    super::brain::sync_target(m, cx);
    Ok(())
}
