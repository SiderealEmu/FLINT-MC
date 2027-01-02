//! Dropped items that lie still. Vanilla works out all of an item's tick anew each time: which
//! fluids it is in, what it stands on, whether something is in its way. For one that lies on the
//! ground all of that comes to the same again and again, for as long as the few blocks around it
//! stay what they are: it only grows older, and its speed goes round in a circle of four ticks
//! (gravity pulls at it for three, and with the fourth it is moved and hits the ground).
//!
//! So a turn that found an item lying still notes what it read (`Resting`), and as long as that
//! holds the next ones only count on (`item_rests`). Whatever is not sure to come to the same is
//! left to a whole turn (`tick_item`, `tick_orb`): the test `resting_items_miss_nothing` holds the two to each
//! other. Something new that a lying item should feel has to be known here.
//!
//! And as it is known beforehand when more will come of that (it looks for others to join, it goes, players are
//! told of its speed), an item is left out of everything until then (`at_rest.rs`, `items_lie_down`), unless one of
//! those blocks changes: thousands of them cost next to nothing. `items_at_rest_miss_nothing` holds that to
//! items that never rest.
//!
//! An orb of experience on the ground is the same, but that it is moved in every tick, looks for others
//! once a second and for players always (`resting_orbs_miss_nothing`).

use super::at_rest::Lying;
use super::item_motion::len2;
use super::mobs::Mark;
use super::stacks::LightPass;
use crate::game::mob::at_rest::Missed;
use crate::game::physics::Whole;
use super::update::P;
use super::*;

/// Most blocks that a lying item can touch or stand on: two by two, three high.
const MOST: usize = 12;
/// Every how many of its ticks an item that lies still looks for others to join.
const JOINS: u32 = 40;
/// What is slower than this is not held up by anything beside it (`Mth.equal`).
const HARDLY: f64 = 1.0e-5_f32 as f64;

/// What the last move of an item found that stayed where it was.
#[derive(Clone, Copy, Debug)]
pub(super) struct Resting {
    pos: [f64; 3],
    /// The blocks it touches, and those under it.
    around: [u16; MOST],
    /// How fast it was sideways, squared: a slower one does not get further.
    speed: f64,
    /// `getBlockSpeedFactor`, and the friction of the ground.
    factor: f64,
    ground: f64,
}

/// No more than so many lie down in a tick: what comes at once (with a player, say) need not all do so at once.
const AT_ONCE: usize = 1024;

/// How fast an item is that lies still, turn by turn.
#[derive(Clone, Copy)]
struct Circle {
    id: i32,
    ticks: u32,
    vel: [f64; 3],
    gravity: f64,
    factor: f64,
    ground: f64,
}

/// What comes of such a turn.
struct Round {
    /// It was moved, and hit the ground.
    moves: bool,
    /// Its speed changed by more than clients can know of.
    due: bool,
}

impl Circle {
    fn moves_next(&self) -> bool {
        (self.ticks.wrapping_add(1) as i64 + self.id as i64) % 4 == 0
    }

    fn turn(&mut self) -> Round {
        let (moves, before) = (self.moves_next(), self.vel);
        self.ticks = self.ticks.wrapping_add(1);
        self.vel[1] -= self.gravity;
        if moves {
            self.vel = [before[0] * self.factor * self.ground, 0.0, before[2] * self.factor * self.ground];
        }
        Round { moves, due: len2([self.vel[0] - before[0], self.vel[1] - before[1], self.vel[2] - before[2]]) > 0.01 }
    }
}

/// How fast an item has to be down to be sure to hit the ground in its move, and not to get far before.
fn comes_down(speed: f64) -> bool {
    speed < -0.03 && speed > -0.19
}

/// The blocks that matter to an item with this box: those it is in or touches, one more below for
/// what is higher than a block (fences), and those it would come to when it falls for four ticks.
fn cells(bb: &Aabb) -> [P; 2] {
    let lo = [bb.min[0] - 0.01, bb.min[1] - 0.2, bb.min[2] - 0.01].map(|c| c.below());
    [[lo[0], lo[1] - 1, lo[2]], bb.max.map(|c| (c + 0.01).below())]
}

/// What is there.
fn around(bb: &Aabb, block: impl Fn(P) -> u16) -> Option<[u16; MOST]> {
    let [lo, hi] = cells(bb);
    let mut found = [u16::MAX; MOST];
    let mut n = 0;
    for y in lo[1]..=hi[1] {
        for z in lo[2]..=hi[2] {
            for x in lo[0]..=hi[0] {
                *found.get_mut(n)? = block([x, y, z]);
                n += 1;
            }
        }
    }
    Some(found)
}

impl Sim {
    /// An item or an orb has had a whole turn with a move in it, which it began at `old` with a speed of
    /// `speed` sideways (squared): does it lie still?
    pub(super) fn item_settles(&mut self, id: i32, old: [f64; 3], speed: f64, factor: f64, ground: f64) {
        let Some(e) = self.entities.get(&id) else { return };
        let on = e.pos == old && e.on_ground && e.support.is_some() && !e.no_blocks && !e.no_physics && e.fall == 0.0 && e.vel[1] == 0.0 && e.stuck == [0.0; 3];
        let felt_nothing = e.felt_nothing && e.wet.is_dry() && matches!(e.moves[..], [m] if m.from == e.pos && m.to == e.pos && m.asked.is_none());
        let rest = (on && felt_nothing).then(|| around(&e.bb(), |p| self.bs(p))).flatten();
        let rest = rest.map(|around| Resting { pos: old, around, speed, factor, ground });
        if let Some(e) = self.entities.secretly_one(id) {
            e.rest = rest;
        }
    }

    /// The turn of an item or an orb that lies still, if that is all there is to it. False: it needs a whole
    /// one.
    pub(super) fn item_rests(&mut self, id: i32, pass: &LightPass) -> bool {
        let Some(e) = self.entities.get(&id) else { return false };
        let Some(rest) = &e.rest else { return false };
        let ticks = e.ticks.wrapping_add(1);
        let is_orb = match &e.body {
            // (With the last tick of its delay mobs see that they may take it.)
            Body::Item { stack, pickup_delay } if !stack.is_empty() && *pickup_delay != 1 => false,
            Body::Xp { .. } if e.following.is_none() => true,
            _ => return false,
        };
        let same = e.pos == rest.pos && e.on_ground && !e.no_physics && !e.no_gravity && e.stuck == [0.0; 3] && e.fall == 0.0;
        let loose = e.ride.is_none() && e.portal.inside.is_none() && e.portal.cooldown <= 0;
        let cold = e.fire <= 0 && !e.on_fire && !e.visual_fire;
        // (It looks for others to join every other second, an orb every second, and goes after five minutes.)
        let alone = if is_orb { ticks % 20 != 1 } else { !ticks.is_multiple_of(JOINS) || !e.mergable() || self.nobody_to_join(e) };
        let unlimited = e.age == entity_save::UNLIMITED_AGE && !is_orb;
        let young = alone && (unlimited || e.age + 1 < DESPAWN_AGE);
        if !(same && loose && cold && young) {
            return false;
        }
        let before = e.vel;
        let mut vel = [before[0], before[1] - e.gravity(), before[2]];
        let speed = vel[0] * vel[0] + vel[2] * vel[2];
        if speed > 1.0e-5_f32 as f64 {
            return false;
        }
        let moves = is_orb || (ticks as i64 + id as i64) % 4 == 0;
        // (It has to fall far enough to be sure to come down, and an orb no further than to stay there.)
        let falls = if is_orb { before[1] == 0.0 } else { comes_down(vel[1]) };
        if moves && !(speed <= rest.speed && vel[0].abs() < HARDLY && vel[2].abs() < HARDLY && falls) {
            return false;
        }
        if is_orb && self.players.iter().any(|(_, p)| len2([e.pos[0] - p.snap.pos.x, e.pos[1] - p.snap.pos.y, e.pos[2] - p.snap.pos.z]) < 65.0) {
            return false;
        }
        let bb = e.bb();
        if !self.nothing_comes(&bb, pass.solids()) || around(&bb, |p| self.bs(p)) != Some(rest.around) {
            return false;
        }
        if moves {
            vel = [vel[0] * rest.factor * rest.ground, 0.0, vel[2] * rest.factor * rest.ground];
        }
        if is_orb {
            // (As in its whole turn, whether it needs them or not.)
            fastrand::f32();
        }
        let Some(e) = self.entities.secretly_one(id) else { return false };
        e.vel = vel;
        e.ticks = ticks;
        e.invulnerable_time -= (e.invulnerable_time > 0) as i32;
        e.extinguish_cooldown -= 1;
        if let Body::Item { pickup_delay, .. } = &mut e.body
            && *pickup_delay > 0
            && *pickup_delay != 32767
        {
            *pickup_delay -= 1;
        }
        if moves {
            e.told.hit = [true, false];
        }
        e.told.due |= !is_orb && len2([vel[0] - before[0], vel[1] - before[1], vel[2] - before[2]]) > 0.01;
        if !unlimited {
            e.age += 1;
        }
        true
    }

    /// Nothing but blocks is near an item: no boat, no ship of a plugin, no lid of a shulker box, no
    /// piston, not the world's border.
    fn nothing_comes(&self, bb: &Aabb, solids: bool) -> bool {
        if !self.mobs.moving.is_empty() || self.passes_are_watched() {
            return false;
        }
        let area = bb.inflate(2.0, 2.0, 2.0);
        let mut free = true;
        self.world.each_lid(|min, max| free &= !Aabb { min, max }.intersects(&area));
        self.world.moved_near(area.min, area.max, |_, _, _| free = false);
        free && self.world.border().distance(bb.min[0], bb.min[2]) > 4.0 && (!solids || self.solids_in_box(&area).is_empty())
    }
}

/// Items that are left out until something is due.
impl Sim {
    /// No other item near that it could join, or that could join it (`merge_item`).
    fn nobody_to_join(&self, e: &Entity) -> bool {
        !self.entities.any_near(&e.bb().inflate(0.5, 0.0, 0.5), |o| o.listed.id != e.listed.id && o.mergable())
    }

    /// Whether a block does something to who is near and not in it: a hopper takes what lies over it. (All
    /// others an item rests on or beside only matter when they change: `Resting`.)
    fn minds_items(&self, p: P) -> bool {
        kind::of(self.bs(p)) == Kind::Hopper
    }

    /// The items that lie still, and that nothing happens to for a while, are left out from now on.
    pub(super) fn items_lie_down(&mut self) {
        if self.entities.rest.never || self.entities.is_empty() || !self.nothing_stirs() {
            return;
        }
        let tick = self.tick as u32;
        let refused = &self.entities.rest.refused;
        let can: Vec<i32> = self.entities.busy().filter(|(id, e)| e.may_lie(tick) && !refused.has(*id)).map(|(id, _)| id).take(AT_ONCE).collect();
        if can.is_empty() {
            return;
        }
        let solids = self.mobs.list.busy().any(|(_, m)| m.solid);
        let ticks = self.ticking_lands(can.iter().filter_map(|id| Some(self.entities.get(id)?.chunk())));
        let (mut who, mut beside) = (Vec::new(), Vec::new());
        for id in can {
            let Some(e) = self.entities.get(&id) else { continue };
            let (bb, ticks) = (e.bb(), ticks.get(&e.chunk()).is_some_and(|t| *t));
            let Some(can) = e.may_miss(ticks) else { continue };
            if ticks {
                let [lo, hi] = cells(&bb);
                let over = || (lo[1]..=hi[1]).any(|y| (lo[2]..=hi[2]).any(|z| (lo[0]..=hi[0]).any(|x| self.minds_items([x, y, z]))));
                if !self.nothing_comes(&bb, solids) || e.rest.as_ref().is_none_or(|r| around(&bb, |p| self.bs(p)) != Some(r.around)) || over() {
                    self.entities.rest.refused.add(id);
                    continue;
                }
                beside.push((id, [lo, hi]));
            }
            who.push(Lying { mark: Mark::new(id, e.pos, e.tracking()), only: e.seen_by().cloned(), can, ticks });
        }
        who.sort_unstable_by_key(|l| l.mark.id);
        self.entities.lie_down(who);
        for (id, [lo, hi]) in beside {
            let mut new = 0;
            for x in lo[0]..=hi[0] {
                for z in lo[2]..=hi[2] {
                    new += (lo[1]..=hi[1]).filter(|&y| self.world.watch_block([x, y, z])).count();
                }
            }
            self.entities.rest.rests_beside(id, [lo, hi], new);
        }
    }

    /// The turns begin: items at rest that something other than a block has come near to have one.
    pub(super) fn wake_items_by_surroundings(&mut self) {
        let border = self.world.border();
        let moved = self.mobs.items_border.replace(border) != Some(border);
        if self.entities.rest.is_empty() {
            return;
        }
        if !self.nothing_stirs() {
            return self.entities.rest.all_beside().into_iter().for_each(|id| self.entities.wake(id));
        }
        let mut wake = Vec::new();
        if moved {
            wake.extend(self.entities.rest.ids().into_iter().filter(|id| self.entities.get(id).is_some_and(|e| border.distance(e.pos[0], e.pos[2]) < 6.0)));
        }
        // (As far as such a thing may get in a tick.)
        let mut near = |min: [f64; 3], max: [f64; 3], far: f64| {
            let area = Aabb { min, max }.inflate(far, far, far);
            wake.extend(self.entities.rest.beside(area.min.map(|v| v.below()), area.max.map(|v| v.below())));
        };
        self.world.each_lid(|min, max| near(min, max, 3.0));
        for (_, m) in self.mobs.list.busy().filter(|(_, m)| m.solid) {
            let bb = m.bb();
            near(bb.min, bb.max, 3.0 + m.vel.iter().fold(0.0f64, |a, v| a.max(v.abs())));
        }
        for id in wake {
            self.entities.wake(id);
            // (It is still there in the next tick, most likely.)
            self.entities.rest.refused.add(id);
        }
    }
}

impl Entity {
    fn circle(&self) -> Option<Circle> {
        let rest = self.rest.as_ref()?;
        Some(Circle { id: self.listed.id, ticks: self.ticks, vel: self.vel, gravity: self.gravity(), factor: rest.factor, ground: rest.ground })
    }

    /// Whether it may be of those that are left out at all, as far as that can be told at a glance.
    fn may_lie(&self, tick: u32) -> bool {
        let Body::Item { stack, pickup_delay } = &self.body else { return false };
        !stack.is_empty() && (*pickup_delay == 0 || *pickup_delay == NEVER_PICKED_UP) && !self.unheard && !self.gone && !self.is_gift() && self.ride.is_none() && self.is_told(tick)
    }

    /// How much of what comes an item that `may_lie` can miss, if its chunk `ticks` or not. None: nothing.
    fn may_miss(&self, ticks: bool) -> Option<Missed> {
        let turns = if ticks { self.idle_turns()? } else { u32::MAX };
        let can = Missed { turns, rounds: self.untold_rounds(ticks)? };
        (can.turns > 1).then_some(can)
    }

    /// How many turns of an item that lies still only go round in that circle, from the next one on.
    fn idle_turns(&self) -> Option<u32> {
        let rest = self.rest.as_ref()?;
        let same = self.pos == rest.pos && self.on_ground && !self.no_physics && !self.no_gravity && self.stuck == [0.0; 3] && self.fall == 0.0;
        let loose = self.portal.inside.is_none() && self.portal.cooldown <= 0 && self.invulnerable_time <= 0;
        let cold = self.fire <= 0 && !self.on_fire && !self.visual_fire;
        let slow = self.vel[0] * self.vel[0] + self.vel[2] * self.vel[2];
        let slow = slow <= rest.speed && slow <= 1.0e-5_f32 as f64 && self.vel[0].abs() < HARDLY && self.vel[2].abs() < HARDLY;
        // (Its next move; from then on they are all alike.)
        let mut c = self.circle()?;
        while !c.moves_next() {
            c.turn();
        }
        if !(same && loose && cold && slow && comes_down(c.vel[1] - c.gravity) && comes_down(-4.0 * c.gravity)) {
            return None;
        }
        let Body::Item { pickup_delay, .. } = &self.body else { return None };
        let joins = if self.mergable() { JOINS - self.ticks % JOINS } else { u32::MAX };
        // (Before the turn it is gone with. One that nobody can take is a `is_gift` with the one before.)
        let goes = match self.age {
            entity_save::UNLIMITED_AGE => u32::MAX,
            age => (DESPAWN_AGE - age - (*pickup_delay == NEVER_PICKED_UP) as i32).max(0) as u32,
        };
        joins.min(goes).checked_sub(1)
    }

    /// With how many more rounds there is something to tell of an item that lies still (`is_told`).
    pub(super) fn untold_rounds(&self, ticks: bool) -> Option<u32> {
        let (mut told, mut circle) = (self.told.clone(), if ticks { Some(self.circle()?) } else { None });
        for n in 0..=60 {
            if let Some(c) = &mut circle {
                told.due |= c.turn().due;
            }
            if !told.passes(circle.map_or(self.vel, |c| c.vel)) {
                return Some(n);
            }
        }
        None
    }

    /// It was left out: all that would have happened meanwhile.
    pub(super) fn lay_still(&mut self, missed: Missed) {
        let circle = if missed.turns > 0 { self.circle() } else { None };
        debug_assert!(missed.turns == 0 || circle.is_some());
        let mut circle = circle;
        for n in 0..missed.turns.max(missed.rounds) {
            if n < missed.turns
                && let Some(c) = &mut circle
            {
                let round = c.turn();
                self.told.due |= round.due;
                if round.moves {
                    self.told.hit = [true, false];
                }
                self.vel = c.vel;
            }
            if n < missed.rounds {
                let passed = self.told.passes(self.vel);
                debug_assert!(passed, "there was something to tell of an item at rest");
            }
        }
        self.ticks = self.ticks.wrapping_add(missed.turns);
        self.extinguish_cooldown = self.extinguish_cooldown.saturating_sub_unsigned(missed.turns);
        if self.age != entity_save::UNLIMITED_AGE {
            self.age += missed.turns as i32;
        }
    }
}
