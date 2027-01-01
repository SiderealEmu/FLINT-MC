//! What a mob, or a person of a plugin's own, does for a plugin until it is told otherwise: its
//! task (follow somebody, stay near a place, walk its rounds, keep away from others) and its
//! orders as a fighter (whom to go after, and how to fight).
//!
//! A task takes the place of the mob's own wandering, as an errand does (`errand`, which comes
//! first), and of nothing else: a sheep that follows still eats. A fighter's orders take the
//! place of its own choice of whom to fight. It fights them as its kind does, or, for kinds
//! that never fight, with the blows or arrows it was given: meanwhile what moves it by itself
//! rests, and so does its brain if it has one. Both are kept with its custom data.

use super::brain::memory::{Mem, Tracker, Val, WalkTarget};
use super::combat;
use super::data::flag as shared;
use super::decor::solid::Spot;
use super::errand::{self, Errand};
use super::goal::flag;
use super::goals::{self, combat::within_melee_range, monster, pos};
use super::kinds::{rabbit, tame};
use super::scene::Ent;
use super::types::Category;
use super::types_gen::{attr, base, id as ty, meta};
use super::{Action, Cx, Difficulty, Mob, OnHit, Spawned, own, projectile, sleep, slot, types};
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

/// What it does while nobody is there to fight.
#[derive(Clone, Debug, PartialEq)]
pub enum Task {
    /// It sets out when they are farther off than `far`, and stands when it is within `near`;
    /// farther off than `jumps` it appears next to them, as pets do.
    Follow { whom: Uuid, near: f32, far: f32, jumps: Option<f32>, speed: f64 },
    /// It does as it likes within `radius` of a place, and comes back when it is farther off.
    Stay { at: [f64; 3], radius: f32, speed: f64 },
    /// It goes from place to place and stands at each for `rest` ticks, round and round or to
    /// the last and back.
    Patrol { places: Vec<[f64; 3]>, rest: u32, back: bool, speed: f64 },
    /// It runs from these when they come nearer than `distance`.
    Avoid { kinds: Vec<String>, distance: f32, speed: f64 },
}

/// How it fights.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Way {
    /// As its kind does.
    #[default]
    Own,
    /// It goes up to them and hits, for so much damage.
    Blows(f32),
    /// It shoots arrows that do about so much.
    Arrows(f32),
}

/// Whom it fights, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Fighter {
    /// Kinds of creatures: `minecraft:zombie`, `#minecraft:raiders`, `gems:knight`, and the
    /// groups of the game's own that no tag has, `#flint:monsters` and `#flint:animals`.
    pub foes: Vec<String>,
    /// How far off it sees them.
    pub sight: f32,
    pub strikes_back: bool,
    /// Whom it guards: it goes after those who hurt them, and those they hurt.
    pub defends: Option<Uuid>,
    /// It also goes after those its kind goes after.
    pub natural_foes: bool,
    pub way: Way,
    /// Ticks between two blows or arrows.
    pub every: u32,
    pub speed: f64,
}

/// Whom it fights now.
#[derive(Clone, Debug)]
struct Foe {
    id: i32,
    /// Where it stood when it began.
    from: [f64; 3],
    /// How far off it lets them get.
    within: f64,
    /// A plugin named them (`set-attack-target`): it goes after them wherever they go.
    ordered: bool,
    /// It chose them itself, as its kind does.
    own: bool,
    unseen: u32,
    next_blow: u32,
    next_look: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Duty {
    pub task: Option<Task>,
    pub fighter: Option<Fighter>,
    /// The way it is on for its task.
    trip: Option<Errand>,
    /// It follows them, and is on its way.
    goes: bool,
    /// Its task moves it now, or has it stand: it does not wander off.
    holds: bool,
    /// Somebody it runs from is near, and it knows no way yet: it looks for one again at once.
    wary: bool,
    /// To which place of its rounds it goes next, and whether it is on its way back.
    leg: usize,
    back: bool,
    /// Which of its task's places are on moving structures, once that was looked at.
    spots: Option<Vec<Option<Spot>>>,
    /// For how many ticks it rests still.
    rest: u32,
    foe: Option<Foe>,
    /// Until when (by its age) it looks for nobody new.
    truce: u32,
    /// Which blows it knows of: when it was hit, and when those it guards were hit and hit
    /// somebody themselves.
    known: [Option<u64>; 3],
}

/// It gives somebody up whom it has not seen for this many ticks.
const UNSEEN: u32 = 60;
/// How long it looks for nobody after giving somebody up.
const TRUCE: u32 = 100;
/// How often it looks around, in ticks.
const LOOK: u32 = 10;
/// From how far off it shoots at most.
const SHOT: f32 = 15.0;

// ---------- giving it one ----------

/// Give it a task, or none: it does as it likes again.
pub fn set_task(m: &mut Mob, task: Option<Task>) -> Result<(), String> {
    if let Some(t) = &task {
        thinks(m)?;
        if m.ty == ty::MANNEQUIN && super::decor::mannequin::is_immovable(m) {
            return Err("they are immovable".into());
        }
        if !errand::finds_ways(m) {
            return Err(format!("a {} finds no ways", m.t.name));
        }
        if matches!(t, Task::Follow { whom, .. } if *whom == m.uuid) {
            return Err("nobody follows themselves".into());
        }
    }
    m.keep_for_plugins(TASK, task.as_ref().map(write_task));
    let mut d = m.duty.take().unwrap_or_default();
    if d.holds {
        d.release(m);
    }
    (d.trip, d.goes, d.rest, d.back) = (None, false, 0, false);
    // (It begins its rounds where it is nearest.)
    d.leg = match &task {
        Some(Task::Patrol { places, .. }) => nearest(m, places),
        _ => 0,
    };
    (d.task, d.spots) = (task, None);
    d.put_back(m);
    Ok(())
}

/// Give it orders as a fighter, or none: it fights whom its kind does.
pub fn set_fighter(m: &mut Mob, cx: &mut Cx, fighter: Option<Fighter>) -> Result<(), String> {
    if let Some(f) = &fighter {
        thinks(m)?;
        match f.way {
            Way::Own if !fights_by_itself(m) => return Err(format!("a {} has no way of its own to fight: say what its blows do", m.t.name)),
            Way::Blows(_) | Way::Arrows(_) if !errand::finds_ways(m) => return Err(format!("a {} finds no ways", m.t.name)),
            _ => {}
        }
    }
    m.keep_for_plugins(FIGHTER, fighter.as_ref().map(write_fighter));
    let mut d = m.duty.take().unwrap_or_default();
    if let Some(old) = d.fighter.take() {
        d.let_go(&old, m, cx);
    }
    m.ai.targets.set_flag(flag::TARGET, fighter.as_ref().is_none_or(|f| f.natural_foes));
    d.truce = 0;
    // (Blows of before do not count.)
    d.known = match &fighter {
        Some(f) => d.blows(f, m, cx).map(|b| b.map(|(_, at)| at)),
        None => [None; 3],
    };
    d.fighter = fighter;
    d.put_back(m);
    Ok(())
}

fn thinks(m: &Mob) -> Result<(), String> {
    if m.no_ai { Err("it does not think (NoAI)".into()) } else { Ok(()) }
}

/// Whether mobs of this kind do anything to whom they are set on.
pub fn fights_by_itself(m: &Mob) -> bool {
    const SHOOTS: [u16; 5] = [ty::SNOW_GOLEM, ty::LLAMA, ty::TRADER_LLAMA, ty::GHAST, ty::SHULKER];
    // (They know how hard they would hit, but do not; and a goat rams whoever stands near it, not
    // whom it is told to.)
    const PEACEFUL: [u16; 4] = [ty::ALLAY, ty::PARROT, ty::FROG, ty::GOAT];
    if PEACEFUL.contains(&m.ty) || m.ty == ty::RABBIT && !rabbit::evil(m) {
        return false;
    }
    m.t.is_a(base::MOB) && (m.t.attr(attr::ATTACK_DAMAGE).is_some() || SHOOTS.contains(&m.ty))
}

/// Whom it fights for a plugin.
pub fn foe(m: &Mob) -> Option<i32> {
    m.duty.as_deref()?.foe.as_ref().map(|f| f.id)
}

/// It is after somebody with the blows or arrows it was given.
pub fn strikes(m: &Mob) -> bool {
    m.duty.as_deref().is_some_and(|d| d.foe.is_some() && d.fighter.as_ref().is_some_and(|f| f.way != Way::Own))
}

/// Its task keeps it from wandering off now.
pub fn holds(m: &Mob) -> bool {
    m.duty.as_deref().is_some_and(|d| d.holds)
}

/// Set a fighter on somebody, or have it let go.
pub fn order(m: &mut Mob, cx: &mut Cx, target: Option<i32>) -> Result<(), String> {
    let Some(mut d) = m.rare_mut().and_then(|r| r.duty.take()) else { return Ok(()) };
    let done = d.order(m, cx, target);
    m.duty = Some(d);
    done
}

// ---------- each tick ----------

/// Whom it goes after (each tick, after its own choice and before it goes at anybody).
pub fn choose(m: &mut Mob, cx: &mut Cx) {
    let Some(mut d) = m.rare_mut().and_then(|r| r.duty.take()) else { return };
    if let Some(f) = d.fighter.take() {
        d.choose(&f, m, cx);
        d.fighter = Some(f);
    }
    m.duty = Some(d);
}

/// What it does for its fighter's orders and its task (each tick, after its goals and before it
/// moves).
pub fn tick(m: &mut Mob, cx: &mut Cx) {
    let waits = cx.ask_targets && strikes(m) && errand::waits(m, cx);
    let (strikes, fights) = (strikes(m), errand::fights(m));
    let Some(mut d) = m.rare_mut().and_then(|r| r.duty.take()) else { return };
    if strikes {
        if !waits && let Some(f) = d.fighter.take() {
            d.strike(&f, m, cx);
            d.fighter = Some(f);
        }
    } else if m.errand.is_some() || fights {
        if let Some(t) = &mut d.trip {
            t.pause(m);
        }
    } else if let Some(mut t) = d.task.take() {
        d.sail(&mut t, cx);
        let held = std::mem::take(&mut d.holds);
        // Pets that sit, passengers and mobs on a lead stay where they are.
        if !(m.sitting || m.vehicle.is_some() || m.leash.is_some()) {
            d.work(&t, m, cx);
        }
        d.task = Some(t);
        if d.holds != held {
            m.ai.goals.set_flag(flag::MOVE, !d.holds);
            if held {
                errand::halt(m);
            }
        }
    }
    m.duty = Some(d);
}

impl Duty {
    /// Nothing is left of one that has neither task nor orders.
    fn put_back(self: Box<Self>, m: &mut Mob) {
        m.duty = (self.task.is_some() || self.fighter.is_some()).then_some(self);
    }

    /// It may wander off again.
    fn release(&mut self, m: &mut Mob) {
        self.holds = false;
        m.ai.goals.set_flag(flag::MOVE, true);
        errand::halt(m);
    }

    // ----- its task -----

    /// Its task's places that are on a moving structure go along with it.
    fn sail(&mut self, task: &mut Task, cx: &Cx) {
        let ships = cx.scene.ships();
        let places = match task {
            Task::Stay { at, .. } => std::slice::from_mut(at),
            Task::Patrol { places, .. } => &mut places[..],
            Task::Follow { .. } | Task::Avoid { .. } => return,
        };
        let spots = self.spots.get_or_insert_with(|| places.iter().map(|&p| Spot::of(ships, p)).collect());
        for (place, spot) in places.iter_mut().zip(spots) {
            if let Some(now) = spot.and_then(|s| s.now(ships)) {
                *place = now;
            }
        }
    }

    fn work(&mut self, task: &Task, m: &mut Mob, cx: &mut Cx) {
        match task {
            &Task::Follow { whom, near, far, jumps, speed } => self.follow(whom, [near, far], jumps, speed, m, cx),
            &Task::Stay { at, radius, speed } => {
                // (One with hardly any room stands there.)
                self.holds = radius < 1.0;
                if self.trip.is_none() && !errand::there(m, at, (radius as f64).max(0.9)) && self.rested() {
                    self.set_out(m, cx, at, speed, radius as f64 / 2.0);
                }
                match self.go_on(m, cx) {
                    // (Nor does it walk on the spot where no way leads any nearer.)
                    Some(there) if !there || !errand::there(m, at, (radius as f64).max(0.9)) => self.rest = TRUCE,
                    _ if self.trip.is_none() && self.holds => stand(m),
                    _ => {}
                }
            }
            Task::Patrol { places, rest, back, speed } => {
                self.holds = true;
                if self.trip.is_none() {
                    if !self.rested() {
                        return stand(m);
                    }
                    self.set_out(m, cx, places[self.leg], *speed, 0.0);
                }
                let place = places[self.leg];
                let Some(there) = self.go_on(m, cx) else { return };
                cx.push(Action::Arrived { id: m.id, place, there });
                // (One that finds no way anywhere does not try that every tick.)
                self.rest = if there { *rest } else { (*rest).max(LOOK) };
                self.next_leg(places.len(), *back);
            }
            Task::Avoid { kinds, distance, speed } => {
                let every = if self.wary { 2 } else { LOOK };
                if self.go_on(m, cx).is_some() || (m.age + m.id as u32) % every == 0 {
                    self.run_from(kinds, *distance as f64, *speed, m, cx);
                }
            }
        }
    }

    fn follow(&mut self, whom: Uuid, [near, far]: [f32; 2], jumps: Option<f32>, speed: f64, m: &mut Mob, cx: &mut Cx) {
        let Some(w) = cx.scene.by_uuid(whom).filter(|e| goals::seen_by_anyone(e)).cloned() else {
            self.goes = false;
            return;
        };
        let away = w.dist_sqr(m.pos).sqrt();
        if jumps.is_some_and(|j| away > j as f64) && m.age % LOOK == 0 && tame::teleport_near(m, cx, w.pos) {
            self.goes = false;
            return;
        }
        let began = !self.goes && away > far as f64;
        self.goes = away > near as f64 && (self.goes || began);
        self.holds = self.goes;
        if !self.goes {
            return;
        }
        if began {
            sleep::wake(m, cx);
        }
        if m.ai.brain.is_some() {
            let to = WalkTarget::new(Tracker::entity(&w, false), speed as f32, near as i32);
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(to));
        } else if began || m.age % LOOK == 0 {
            goals::nav(m, |n, m| n.move_to_entity(m, cx, w.pos, speed));
        }
        m.ai.look.set_with(w.eye(), 10.0, 40.0);
    }

    /// Whether its rest is over, which goes on by a tick.
    fn rested(&mut self) -> bool {
        self.rest = self.rest.saturating_sub(1);
        self.rest == 0
    }

    fn set_out(&mut self, m: &mut Mob, cx: &mut Cx, to: [f64; 3], speed: f64, close: f64) {
        sleep::wake(m, cx);
        self.trip = Some(Errand::new(m, to, speed, close));
        if m.ai.brain.is_none() {
            goals::nav(m, |n, m| {
                let way = n.way_to(m, cx, to);
                n.move_along(m, cx, way, speed)
            });
        }
    }

    /// On with the way it is on, if any: whether it is there now, or has given up.
    fn go_on(&mut self, m: &mut Mob, cx: &mut Cx) -> Option<bool> {
        let done = self.trip.as_mut()?.step(m, cx);
        self.holds = true;
        if done.is_some() {
            self.trip = None;
            errand::halt(m);
        }
        done
    }

    fn next_leg(&mut self, places: usize, back: bool) {
        if !back {
            self.leg = (self.leg + 1) % places;
            return;
        }
        if self.leg + 1 >= places {
            self.back = true;
        } else if self.leg == 0 {
            self.back = false;
        }
        self.leg = if self.back { self.leg.saturating_sub(1) } else { self.leg + 1 };
    }

    fn run_from(&mut self, kinds: &[String], distance: f64, speed: f64, m: &mut Mob, cx: &mut Cx) {
        let kinds = Group::of(kinds);
        let near = around(m, cx, distance, |e| goals::seen_as_enemy(e) && kinds.has(e));
        let Some(from) = near.first().map(|&(_, _, at)| at) else {
            self.wary = false;
            return;
        };
        let apart = |a: [f64; 3]| (0..3).map(|i| (a[i] - from[i]).powi(2)).sum::<f64>();
        let here = apart(m.pos);
        let to = pos::land_away(m, cx, 16, 7, from).or_else(|| pos::default_away(m, cx, 16, 7, from)).filter(|&to| apart(to) > here);
        self.wary = to.is_none() && self.trip.is_none();
        // (It stays on a way that leads farther off than this one.)
        let Some(to) = to.filter(|&to| self.trip.as_ref().is_none_or(|t| apart(t.to()) < apart(to))) else { return };
        self.set_out(m, cx, to, speed, 1.0);
        self.holds = true;
    }

    // ----- whom it fights -----

    fn choose(&mut self, f: &Fighter, m: &mut Mob, cx: &mut Cx) {
        let its_own = m.target.or(m.ai.mind.entity(Mem::AttackTarget));
        if self.foe.is_some() && !self.keeps_on(f, its_own, m, cx) {
            let tired = !self.foe.as_ref().is_some_and(|t| t.own || cx.scene.get(t.id).is_none_or(|e| !e.alive()));
            self.let_go(f, m, cx);
            if tired {
                self.truce = m.age + TRUCE;
            }
        }
        for (i, blow) in self.blows(f, m, cx).into_iter().enumerate() {
            let Some((by, at)) = blow.filter(|&(_, at)| self.known[i] != Some(at)) else { continue };
            self.known[i] = Some(at);
            if self.foe.as_ref().is_none_or(|t| t.id != by && !t.ordered) && self.may_fight(f, m, cx, by) {
                self.go_after(by, false, f, m, cx);
            }
        }
        if self.foe.is_none() && (m.age + m.id as u32) % LOOK == 0 && m.age >= self.truce && !f.foes.is_empty() {
            let foes = Group::of(&f.foes);
            let near = around(m, cx, f.sight as f64, |e| foes.has(e));
            for (_, id, _) in near {
                if self.may_fight(f, m, cx, id) && cx.scene.get(id).cloned().is_some_and(|e| goals::line_of_sight(m, cx, &e)) {
                    self.go_after(id, false, f, m, cx);
                    break;
                }
            }
        }
        // What its kind goes after counts only if it may, and is fought as the plugin said.
        let Some(id) = m.target.or(m.ai.mind.entity(Mem::AttackTarget)) else { return };
        if self.foe.as_ref().is_some_and(|t| t.id == id && (t.own || f.way == Way::Own)) {
            return;
        }
        if !f.natural_foes {
            let _ = errand::set_own_target(m, cx, None);
        } else if self.foe.is_none() && self.may_fight(f, m, cx, id) {
            self.go_after(id, false, f, m, cx);
            if let Some(t) = &mut self.foe {
                t.own = true;
            }
        }
    }

    /// Who hit it, whom it guards and whom these hit, and when.
    fn blows(&self, f: &Fighter, m: &Mob, cx: &Cx) -> [Option<(i32, u64)>; 3] {
        let back = m.last_hurt_by_mob.filter(|_| f.strikes_back).map(|by| (by, m.last_hurt_by_mob_time as u64));
        let guarded = f.defends.and_then(|u| cx.scene.by_uuid(u));
        [guarded.and_then(|g| g.hurt_by), guarded.and_then(|g| g.hurt_mob), back]
    }

    fn may_fight(&self, f: &Fighter, m: &Mob, cx: &Cx, id: i32) -> bool {
        let Some(e) = cx.scene.get(id) else { return false };
        let friend = Some(e.uuid) == f.defends || matches!(&self.task, Some(Task::Follow { whom, .. }) if *whom == e.uuid);
        !friend
            && fair_game(f, m, cx, e)
            && !goals::allied(m, cx.scene, e)
            && e.dist_sqr(m.pos) <= (f.sight as f64 * 1.5).powi(2)
            && !m.hunt.is_some_and(|h| h.off(id, cx.tick))
    }

    /// Whether it is still after whom it was after.
    fn keeps_on(&mut self, f: &Fighter, its_own: Option<i32>, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = &mut self.foe else { return false };
        // (It has let go of them by itself: it cannot reach them.)
        if (t.own || f.way == Way::Own) && its_own != Some(t.id) {
            return false;
        }
        let Some(e) = cx.scene.get(t.id).cloned().filter(|e| fair_game(f, m, cx, e)) else { return false };
        if e.dist_sqr(m.pos) > t.within * t.within {
            return false;
        }
        if t.ordered || t.own {
            return true;
        }
        t.unseen = if goals::line_of_sight(m, cx, &e) { 0 } else { t.unseen + 1 };
        // One with a task does not go far from it.
        let strays = match &self.task {
            Some(Task::Follow { whom, far, .. }) => cx.scene.by_uuid(*whom).is_some_and(|w| w.dist_sqr(m.pos) > (f.sight + far).powi(2) as f64),
            Some(_) => m.dist_sqr(t.from) > (f.sight as f64).max(8.0).powi(2),
            None => false,
        };
        t.unseen <= UNSEEN && !strays
    }

    fn go_after(&mut self, id: i32, ordered: bool, f: &Fighter, m: &mut Mob, cx: &mut Cx) {
        let Some(e) = cx.scene.get(id) else { return };
        let within = if ordered { 128.0 } else { (f.sight as f64 * 1.5).max(e.dist_sqr(m.pos).sqrt() + 8.0) };
        let new = Foe { id, from: m.pos, within, ordered, own: false, unseen: 0, next_blow: 0, next_look: 0 };
        // (Whoever it was busy with keeps their place in time.)
        let new = Foe { next_blow: self.foe.take().map_or(0, |t| t.next_blow), ..new };
        if f.way == Way::Own {
            if errand::set_own_target(m, cx, Some(id)).is_ok() {
                self.foe = Some(new);
            }
            return;
        }
        self.foe = Some(new);
        sleep::wake(m, cx);
        // What moves it by itself rests, its brain included (`brain::tick`).
        m.ai.goals.set_flag(flag::MOVE | flag::LOOK, false);
        errand::halt(m);
    }

    fn order(&mut self, m: &mut Mob, cx: &mut Cx, target: Option<i32>) -> Result<(), String> {
        let Some(f) = self.fighter.take() else { return Ok(()) };
        let done = match target {
            None => {
                self.let_go(&f, m, cx);
                errand::set_own_target(m, cx, None)
            }
            Some(id) if id == m.id => Err("a mob does not go after itself".into()),
            Some(id) if cx.scene.get(id).is_none_or(|e| !e.living()) => Err(format!("nobody with the id {id} is in its dimension")),
            Some(id) => {
                self.go_after(id, true, &f, m, cx);
                Ok(())
            }
        };
        self.fighter = Some(f);
        done
    }

    fn let_go(&mut self, f: &Fighter, m: &mut Mob, cx: &mut Cx) {
        if self.foe.take().is_none() {
            return;
        }
        if f.way == Way::Own {
            let _ = errand::set_own_target(m, cx, None);
            return;
        }
        if m.t.is_a(base::MOB) {
            m.set_aggressive(false);
        }
        m.stop_using_item();
        m.ai.goals.set_flag(flag::MOVE, m.errand.is_none() && !self.holds);
        m.ai.goals.set_flag(flag::LOOK, true);
        errand::halt(m);
    }

    // ----- fighting in a plugin's way -----

    fn strike(&mut self, f: &Fighter, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = &mut self.foe else { return };
        let Some(e) = cx.scene.get(t.id).cloned() else { return };
        if m.t.is_a(base::MOB) && !m.aggressive() {
            m.set_aggressive(true);
        }
        m.ai.look.set_with(e.eye(), 30.0, 30.0);
        t.next_blow = t.next_blow.saturating_sub(1);
        t.next_look = t.next_look.saturating_sub(1);
        let sees = goals::line_of_sight(m, cx, &e);
        let near = match f.way {
            Way::Arrows(_) => sees && e.dist_sqr(m.pos) <= f.sight.min(SHOT).powi(2) as f64,
            _ => false,
        };
        if near {
            goals::nav(m, |n, _| n.stop());
        } else if t.next_look == 0 {
            t.next_look = 4 + m.rng.int(7) as u32;
            goals::nav(m, |n, m| n.move_to_entity(m, cx, e.pos, f.speed));
        }
        match f.way {
            Way::Own => {}
            Way::Blows(damage) => {
                if t.next_blow == 0 && sees && within_melee_range(m, &e) {
                    t.next_blow = f.every;
                    cx.push(m.blow(false));
                    combat::hit_for(m, cx, e.id, damage, OnHit::default());
                }
            }
            Way::Arrows(damage) => {
                if !near {
                    // (It draws again when it is near enough.)
                    m.stop_using_item();
                    t.next_blow = t.next_blow.max(f.every.min(DRAW));
                    return;
                }
                if t.next_blow <= DRAW && monster::holding_bow(m) && !m.is_using_item() {
                    m.start_using_item(monster::bow_hand(m));
                }
                if t.next_blow == 0 {
                    t.next_blow = f.every;
                    m.stop_using_item();
                    shoot(m, cx, &e, damage);
                }
            }
        }
    }
}

/// How long it draws its bow, in ticks.
const DRAW: u32 = 20;

/// Shoot an arrow at somebody that does about so much damage to them.
fn shoot(m: &mut Mob, cx: &mut Cx, e: &Ent, damage: f32) {
    const SPEED: f32 = 1.6;
    let weapon = monster::holding_bow(m).then(|| m.equipment[monster::bow_hand(m)].clone());
    let held = [slot::OFFHAND, slot::MAINHAND].into_iter().map(|s| &m.equipment[s]);
    let ammo = held.into_iter().find(|s| matches!(s.info().name, "arrow" | "tipped_arrow" | "spectral_arrow")).cloned();
    let ammo = ammo.unwrap_or_else(|| projectile::default_item(ty::ARROW));
    let mut arrow = projectile::mob_arrow(&projectile::Shooter::of_mob(m), &ammo, 1.0, weapon.as_ref(), cx.difficulty);
    if let Some(p) = projectile::proj_mut(&mut arrow) {
        p.base_damage = (damage / SPEED) as f64;
    }
    if weapon.is_some_and(|w| w.enchantment("flame") > 0) {
        arrow.fire_ticks = arrow.fire_ticks.max(2000);
        arrow.data.set_flag(meta::ENTITY_SHARED_FLAGS, shared::ON_FIRE, true);
    }
    let aim = [e.pos[0], e.pos[1] + (e.bb.max[1] - e.bb.min[1]) / 3.0, e.pos[2]];
    let way = projectile::aim_at(arrow.pos, aim, 0.2);
    projectile::shoot(&mut arrow, way, SPEED, 3.0);
    cx.push(m.blow(false));
    cx.sound("entity.arrow.shoot", "bow", m.pos, 1.0, 1.0);
    cx.push(Action::Spawn(Spawned(Box::new(arrow))));
}

/// Have it stand where it is, for a tick: a brain that is on its way already, to where it is, has
/// no thought of a stroll.
fn stand(m: &mut Mob) {
    if m.ai.brain.is_some() {
        let here = WalkTarget::point(m.pos, 1.0, 1);
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(here));
    }
}

/// Whether anybody may fight this one at all.
fn fair_game(f: &Fighter, m: &Mob, cx: &Cx, e: &Ent) -> bool {
    e.id != m.id
        && e.living()
        && goals::seen_as_enemy(e)
        && !(e.player && cx.difficulty == Difficulty::Peaceful)
        && (f.way != Way::Own || goals::can_attack(m, cx, e))
}

/// Those around it, the nearest first: how far off each is (squared), its id and where it is.
fn around(m: &Mob, cx: &Cx, within: f64, ok: impl Fn(&Ent) -> bool) -> Vec<(f64, i32, [f64; 3])> {
    let area = m.bb().inflate(within, within, within);
    let found = cx.scene.touching(&area).filter(|e| e.id != m.id && e.living() && ok(e));
    let mut found: Vec<_> = found.map(|e| (e.dist_sqr(m.pos), e.id, e.pos)).filter(|&(d, ..)| d <= within * within).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    found
}

fn nearest(m: &Mob, places: &[[f64; 3]]) -> usize {
    let far = |p: &[f64; 3]| m.dist_sqr(*p);
    (0..places.len()).min_by(|&a, &b| far(&places[a]).total_cmp(&far(&places[b]))).unwrap_or(0)
}

// ---------- kinds ----------

/// Kinds of creatures by name.
enum Kinds {
    One(String),
    Tag(std::sync::Arc<crate::data::entity_tags::EntityTag>),
    Of(&'static [Category]),
}

struct Group(Vec<Kinds>);

const MONSTERS: &[Category] = &[Category::Monster];
const ANIMALS: &[Category] =
    &[Category::Creature, Category::Axolotls, Category::UndergroundWaterCreature, Category::WaterCreature, Category::WaterAmbient, Category::Ambient];

impl Group {
    fn of(names: &[String]) -> Group {
        let one = |n: &String| match n.as_str() {
            "#flint:monsters" => Kinds::Of(MONSTERS),
            "#flint:animals" => Kinds::Of(ANIMALS),
            n if n.starts_with('#') => Kinds::Tag(crate::data::entity_tags::get(&n[1..])),
            n => Kinds::One(n.to_string()),
        };
        Group(names.iter().map(one).collect())
    }
    fn has(&self, e: &Ent) -> bool {
        self.0.iter().any(|k| match k {
            Kinds::One(n) => n == e.own.unwrap_or(own::type_id(e.ty)),
            Kinds::Tag(t) => t.has(types::get(e.ty).name),
            Kinds::Of(c) => c.contains(&types::get(e.ty).category),
        })
    }
}

/// The names of kinds as they are kept, or which of them there is not.
pub fn kinds(names: &[String]) -> Result<Vec<String>, String> {
    let one = |n: &String| {
        let (mark, name) = n.strip_prefix('#').map_or(("", n.as_str()), |t| ("#", t));
        let name = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
        let known = match mark {
            "" => own::named(&name).is_some(),
            _ => matches!(name.as_str(), "flint:monsters" | "flint:animals") || !crate::data::entity_tags::get(&name).names().is_empty(),
        };
        if known { Ok(format!("{mark}{name}")) } else { Err(format!("there are no creatures called {n:?}")) }
    };
    names.iter().map(one).collect()
}

// ---------- keeping it ----------

const TASK: &str = "flint:task";
const FIGHTER: &str = "flint:fighter";

/// What a saved mob does, by its custom data.
pub fn load(m: &mut Mob) {
    let (task, fighter) = match m.custom_data.as_deref() {
        Some(c) => (c.compound(TASK).and_then(read_task), c.compound(FIGHTER).and_then(read_fighter)),
        None => (None, None),
    };
    if m.duty.is_some() {
        m.duty = None;
    }
    if task.is_none() && fighter.is_none() {
        return;
    }
    let leg = match &task {
        Some(Task::Patrol { places, .. }) => nearest(m, places),
        _ => 0,
    };
    m.ai.targets.set_flag(flag::TARGET, fighter.as_ref().is_none_or(|f| f.natural_foes));
    m.duty = Some(Box::new(Duty { task, fighter, leg, ..Duty::default() }));
}

fn words(l: &[String]) -> Tag {
    Tag::List(8, l.iter().cloned().map(Tag::String).collect())
}

fn place(p: &[f64; 3]) -> Tag {
    Tag::List(6, p.iter().copied().map(Tag::Double).collect())
}

fn write_task(t: &Task) -> Tag {
    let mut c = Compound::new();
    let (kind, speed) = match t {
        Task::Follow { whom, near, far, jumps, speed } => {
            c.insert("whom", Tag::String(whom.to_string()));
            c.insert("near", Tag::Float(*near));
            c.insert("far", Tag::Float(*far));
            if let Some(j) = jumps {
                c.insert("jumps", Tag::Float(*j));
            }
            ("follow", speed)
        }
        Task::Stay { at, radius, speed } => {
            c.insert("at", place(at));
            c.insert("radius", Tag::Float(*radius));
            ("stay", speed)
        }
        Task::Patrol { places, rest, back, speed } => {
            c.insert("places", Tag::List(9, places.iter().map(place).collect()));
            c.insert("rest", Tag::Int(*rest as i32));
            c.insert("back", Tag::Byte(*back as i8));
            ("patrol", speed)
        }
        Task::Avoid { kinds, distance, speed } => {
            c.insert("kinds", words(kinds));
            c.insert("distance", Tag::Float(*distance));
            ("avoid", speed)
        }
    };
    c.insert("kind", Tag::String(kind.into()));
    c.insert("speed", Tag::Double(*speed));
    Tag::Compound(c)
}

fn read_words(c: &Compound, k: &str) -> Vec<String> {
    c.list(k).unwrap_or(&[]).iter().filter_map(|t| t.as_str().map(str::to_string)).collect()
}

fn read_task(c: &Compound) -> Option<Task> {
    let speed = c.float("speed").unwrap_or(1.0);
    let float = |k: &str, usual: f32| c.float(k).map_or(usual, |v| v as f32);
    Some(match c.str("kind")? {
        "follow" => Task::Follow {
            whom: c.str("whom")?.parse().ok()?,
            near: float("near", 3.0),
            far: float("far", 6.0),
            jumps: c.float("jumps").map(|v| v as f32),
            speed,
        },
        "stay" => Task::Stay { at: c.numbers("at")?, radius: float("radius", 8.0), speed },
        "patrol" => {
            let places: Vec<[f64; 3]> = c.list("places")?.iter().filter_map(|t| t.numbers()).collect();
            if places.is_empty() {
                return None;
            }
            Task::Patrol { places, rest: c.int("rest").unwrap_or(0).max(0) as u32, back: c.flag("back"), speed }
        }
        "avoid" => Task::Avoid { kinds: read_words(c, "kinds"), distance: float("distance", 8.0), speed },
        _ => return None,
    })
}

fn write_fighter(f: &Fighter) -> Tag {
    let mut c = Compound::new();
    c.insert("foes", words(&f.foes));
    c.insert("sight", Tag::Float(f.sight));
    c.insert("strikes_back", Tag::Byte(f.strikes_back as i8));
    if let Some(u) = f.defends {
        c.insert("defends", Tag::String(u.to_string()));
    }
    c.insert("natural_foes", Tag::Byte(f.natural_foes as i8));
    match f.way {
        Way::Own => {}
        Way::Blows(d) => c.insert("blows", Tag::Float(d)),
        Way::Arrows(d) => c.insert("arrows", Tag::Float(d)),
    }
    c.insert("every", Tag::Int(f.every as i32));
    c.insert("speed", Tag::Double(f.speed));
    Tag::Compound(c)
}

fn read_fighter(c: &Compound) -> Option<Fighter> {
    let way = match (c.float("blows"), c.float("arrows")) {
        (Some(d), _) => Way::Blows(d as f32),
        (_, Some(d)) => Way::Arrows(d as f32),
        _ => Way::Own,
    };
    Some(Fighter {
        foes: read_words(c, "foes"),
        sight: c.float("sight")? as f32,
        strikes_back: c.flag("strikes_back"),
        defends: c.str("defends").and_then(|s| s.parse().ok()),
        natural_foes: c.flag("natural_foes"),
        way,
        every: c.int("every").unwrap_or(20).clamp(1, 12000) as u32,
        speed: c.float("speed").unwrap_or(1.0),
    })
}
