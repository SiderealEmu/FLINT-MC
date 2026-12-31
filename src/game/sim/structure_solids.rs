//! Standing on moving structures (plugin API 0.55): players run into a solid structure,
//! stand on it and are carried along, on a client that knows nothing of such things.
//!
//! Java. The client works out its player's steps by itself, so it has to have something
//! solid there. The only entities that are solid to players and go anywhere a server likes
//! are shulkers that ride something. So each player near a solid structure gets invisible
//! ones of their own, one for each cube of it close by (`mob::decor::solid`), each on an
//! invisible interaction entity that takes it along: a crate. They are moved every tick,
//! together with what carries the player:
//!
//! - Sideways: a push each tick, as much as friction took of the last ones. What the client
//!   is told adds up, however late it hears of it.
//! - Down: a push down, where falling would be too slow to stay on the floor.
//! - Up: no push does it, for a player that goes up is not on the ground: it could not jump
//!   and would slide. But a shulker that opens lifts whatever is above it by as much, in the
//!   client itself, and it does so when it is dead, and dead ones are not solid. So a dead
//!   shulker opens round the player's legs, bit by bit, with another one to take turns with
//!   while it closes; and a third one, upside down, sets the player down again by a hair, so
//!   that the client finds ground under its feet. The floor goes up by exactly what these
//!   lift, never by more: a player whose feet are in the floor falls through it.
//!
//! Everything of one tick goes in one bundle, which clients take at once. A ping goes with
//! it: its answer says which tick a client had seen when it took its next steps, so that
//! where a player stands is held to where the structure was for them.

use super::*;
use crate::game::mob::data::Value;
use crate::game::mob::decor::moving;
use crate::game::mob::decor::solid::{Shape, Ship, Stands};
use crate::game::mob::track::{self, MobSpawn, MobUpdate};
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::{Mob, SpawnReason};
use crate::game::turn::{self, Quat};
use std::collections::{BTreeMap, VecDeque};

type P3 = [f64; 3];

/// How many ticks back it is known where structures were.
const TRAIL: usize = 60;
/// How far round a player there are crates: sideways, down and up. Those there are stay
/// until they are a bit further off (`KEEP`).
const ROUND: P3 = [3.0, 2.5, 2.0];
const KEEP: f64 = 1.5;
/// The most crates one player has, those next to the player first.
const MOST: usize = 160;
/// All of them, what is gone and what comes in the same tick, and the jacks.
const SLOTS: u16 = 400;
/// So many more are over the heads of players who lie or crawl.
pub(super) const LIDS: u16 = 4;
/// How near a player's feet are to what they stand on.
const NEAR: f64 = 0.1;
/// How deep they may be in the floor to be helped out of it.
const SUNK: f64 = 0.9;
/// What of a player stays when they are (`Relative`): all but how fast they fall.
const STAYS: u16 = 0x1ff & !0x40;
/// How fast somebody falls who is to come down on a structure, and how many ticks before that,
/// besides those the news takes, they go along with it.
const FALLING: f64 = 0.2;
const SOON: u64 = 4;
const FAR_DOWN: f64 = 24.0;
/// How far above a structure a player in the air still goes along with it.
const ABOVE: f64 = 6.0;
/// The same as `NEAR` for what the server moves itself.
const STEADY: f64 = 0.02;
/// What a client leaves its player of their speed in a tick, on the ground and in the air, and how
/// fast one who stands on something falls in the next.
#[derive(Clone, Copy)]
struct Drag {
    ground: f64,
    air: f64,
    falls: f64,
}

const DRY: Drag = Drag { ground: 0.6 * 0.91, air: 0.91, falls: 0.0784 };

impl Default for Drag {
    fn default() -> Drag {
        DRY
    }
}
/// The keys that a player goes anywhere with.
const WALKS: u8 = {
    use crate::game::mob::vehicle::boat::key;
    key::LEFT | key::RIGHT | key::UP | key::DOWN | key::JUMP
};
/// Bedrock players who hold none of them stay at their place on a floor (`way_back`): how much of the way
/// back they are sent in a tick, how far at most, and what is near enough.
const BACK: f64 = 0.3;
const HASTE: f64 = 0.3;
const THERE: f64 = 0.02;
/// A structure that is so much further off than it was has leapt.
const LEAP: f64 = 8.0;
/// Further off than this they were put somewhere else.
const ELSEWHERE: f64 = 3.0;
/// What a client saw so many ticks ago tells nothing of where it is, and one that has not answered so many
/// questions is asked no more.
const OLD: u64 = 30;
const ASKS: usize = 40;
/// Java clients are told places in these.
const GRAIN: f64 = 4096.0;

/// Where a structure was at the end of a tick.
#[derive(Clone, Copy, Debug)]
struct Stood {
    tick: u64,
    pos: P3,
    turn: Quat,
}

impl Stood {
    /// Where a point of the structure is.
    fn outside(&self, p: P3) -> P3 {
        let t = turn::turned(self.turn, p);
        [0, 1, 2].map(|i| self.pos[i] + t[i])
    }

    /// Which point of the structure is there.
    fn inside(&self, p: P3) -> P3 {
        turn::turned(turn::undone(self.turn), minus(p, self.pos))
    }
}

/// The solid structures of a level, and what players have to stand on them.
#[derive(Default)]
pub struct Solids {
    trail: BTreeMap<i32, VecDeque<Stood>>,
    pub feet: BTreeMap<i32, Footing>,
}

impl Solids {
    pub fn is_empty(&self) -> bool {
        self.trail.is_empty() && self.feet.is_empty()
    }

    /// Structures and players who go to other areas take along what is known of them.
    pub(super) fn hand_over(&mut self, deal: &areas::Deal, to: &mut areas::Levels) {
        for (id, t) in self.trail.extract_if(.., |id, _| deal.one(*id).is_some()) {
            areas::here(to, deal.one(id).expect("it goes")).mobs.solids.trail.insert(id, t);
        }
        for (id, f) in self.feet.extract_if(.., |id, _| deal.one(*id).is_some()) {
            areas::here(to, deal.one(id).expect("they go")).mobs.solids.feet.insert(id, f);
        }
    }

    /// Whether a structure is somewhere else at once than where its last tick left it. (Whoever stands
    /// on it goes there too.)
    pub(super) fn leapt(&self, id: i32, pos: P3) -> bool {
        self.trail.get(&id).and_then(|t| t.back()).is_some_and(|s| mob::motion::len2(minus(s.pos, pos)) > LEAP * LEAP)
    }

    /// Which block of which structure an entity stands for that only this player has. (For one
    /// of a floor's jacks: no block there is.)
    pub(super) fn block_of(&self, player: i32, entity: i32) -> Option<(i32, [i32; 3])> {
        let f = self.feet.get(&player)?;
        let is = |c: &Crate| c.id == entity || c.cart == entity;
        let jack = f.lifts.iter().flatten().chain(f.sets.iter().flatten()).any(|j| is(&j.on));
        f.crates.iter().find(|(_, c)| is(c)).map(|((s, at, _), _)| (*s, *at)).or(f.on.filter(|_| jack).map(|o| (o.structure, [i32::MIN; 3])))
    }

    /// Where a structure was at the end of `tick`, or as near to it as is known.
    fn stood(&self, id: i32, tick: u64) -> Option<Stood> {
        let t = self.trail.get(&id)?;
        t.iter().rev().find(|s| s.tick <= tick).or(t.front()).copied()
    }
}

/// One shulker on what takes it along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crate {
    /// The interaction entity it rides.
    cart: i32,
    id: i32,
    /// Which of the player's UUIDs it has (`uuid_of`).
    slot: u16,
    /// Where the client has it: the middle of its bottom.
    at: P3,
}

/// A dead shulker that lifts, or sets down, as it opens.
#[derive(Clone, Copy, Debug)]
struct Jack {
    on: Crate,
    size: f64,
    down: bool,
    /// How far it is open on the client, and how far it was told to be (in hundredths).
    peek: f32,
    told: u8,
    /// It is lifting; else it is closing, or closed enough to start.
    lifts: bool,
    /// The tick since which it is round the player's legs. Else it is out of the way.
    here: Option<u64>,
    /// It went somewhere else: a client may have closed it on the way.
    went: bool,
    /// It came to be round the player's legs, closed, as they were to go up at once: it can
    /// lift from there, if not by much.
    new: bool,
    /// The last tick it opened further in, and the one since which it is out of the way.
    opened: u64,
    away: Option<u64>,
}

/// Where a player stands.
#[derive(Clone, Copy, Debug)]
pub struct On {
    pub structure: i32,
    /// Where the feet are in the structure, as it was before any turn.
    at: P3,
    /// How that changed with the last step: what the player does themselves.
    walk: P3,
    /// For how many steps they have been in the air above it.
    pub air: u32,
}

impl Footing {
    /// They stand still aboard something that moves.
    pub fn stands_still(&self) -> bool {
        self.still == Some(true)
    }
}

impl On {
    /// Where the feet are in the structure.
    #[cfg(test)]
    pub fn place(&self) -> P3 {
        self.at
    }
}

/// What a player has near solid structures.
#[derive(Default)]
pub struct Footing {
    pub on: Option<On>,
    crates: BTreeMap<(i32, [i32; 3], u8), Crate>,
    /// Pairs that take turns to lift, and one that sets down.
    lifts: Vec<[Jack; 2]>,
    sets: Option<[Jack; 2]>,
    /// There are crates that came after the ones that set down.
    fresh: bool,
    /// The last tick they were lifted in, and the one in which a floor came up to them.
    rose: Option<u64>,
    met: u64,
    /// UUIDs for more crates.
    free: Vec<u16>,
    /// How deep the feet are in the floor: the client heard of several ticks at once, and the
    /// floor went up before the player. The tick it was last helped out of there.
    sunk: f64,
    saved: Option<u64>,
    /// How much higher than it is the player has the structure they stand on, and how much
    /// that was in the ticks before.
    above: f64,
    aboves: VecDeque<(u64, f64)>,
    /// The ticks the client was asked about and has not said yet that it saw them.
    asked: VecDeque<u64>,
    /// The pushes sideways it had not seen then.
    pushes: VecDeque<(u64, [f64; 2])>,
    /// How fast it goes because of those before, after its last step.
    flow: [f64; 2],
    grounded: bool,
    drag: Drag,
    /// How far they have yet to be pushed: what was too slow for a client to move by.
    owed: [f64; 2],
    /// For a Bedrock player: where they were, their last step, and what the floor did in the
    /// last ticks, the newest first.
    last: Option<P3>,
    step: P3,
    took: VecDeque<P3>,
    /// The ticks a Bedrock client was asked about, the last one it said it saw, and the one it had seen as it
    /// was at `last`.
    asks: VecDeque<u64>,
    heard: Option<u64>,
    then: Option<u64>,
    /// Since when they hold no key, on a floor; the place on which structure they stay at; and how
    /// far they were sent back there in the ticks their client may not have heard of.
    rests: Option<u64>,
    place: Option<(i32, P3)>,
    fixes: VecDeque<(u64, [f64; 2])>,
    /// Whether they stand still aboard something that moves, as everyone was told (`Event::StandsAboard`; no one
    /// yet: a client may know it from before a live update).
    still: Option<bool>,
    /// The tick of their last jump, and whether they have yet to jump once more.
    leapt: Option<u64>,
    again: bool,
    /// How far up or down their last step was for somebody on the structure they were on, or
    /// over, before and after it.
    own: Option<f64>,
}

fn minus(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Whether a client lets its player stand still instead of going that slowly.
fn too_slow(v: [f64; 2]) -> bool {
    v[0] * v[0] + v[1] * v[1] < 9.0e-6
}

/// How fast a player goes on, sideways, after a tick at that speed.
fn slowed(v: [f64; 2], keeps: f64) -> [f64; 2] {
    if too_slow(v) { [0.0; 2] } else { v.map(|v| v * keeps) }
}

/// Down to what a client can be told. (With a hair on top, so that a sum that ought to be
/// just that stays there.)
fn grain(v: f64) -> f64 {
    (v * GRAIN + 1.0e-4).floor() / GRAIN
}

/// `Shulker.getPhysicalPeek`.
fn open(peek: f32) -> f32 {
    0.5 - mob::sin((0.5 + peek) * std::f32::consts::PI) * 0.5
}

/// `Shulker.updatePeekAmount`, a tick of it.
fn opens(peek: f32, told: u8) -> f32 {
    let to = told as f32 * 0.01;
    if peek < to { (peek + 0.05).min(to) } else { (peek - 0.05).max(to) }
}

impl Jack {
    /// How far it lifts in a tick when it is told to open this far.
    fn gives(&self, told: u8) -> f64 {
        ((open(opens(self.peek, told)) - open(self.peek)) * self.size as f32).max(0.0) as f64
    }

    /// Tell it to open this far: how far it lifts what is above it.
    fn turn(&mut self, told: u8, now: u64, updates: &mut Vec<MobUpdate>) -> f64 {
        let d = self.gives(told);
        if d > 0.0 {
            self.opened = now;
        }
        if self.told != told || self.went {
            self.told = told;
            updates.push(self.tell());
        }
        (self.peek, self.went) = (opens(self.peek, told), false);
        d
    }

    /// How far it is open, in hundredths.
    fn at(&self) -> u8 {
        (self.peek * 100.0).round() as u8
    }

    /// Go along with a player whose feet are there by now and go up by `rise` in the next
    /// tick, or out of the way (which is under them). Clients open it first and take it there
    /// then.
    fn follow(&mut self, feet: P3, rise: f64, wanted: bool, now: u64, updates: &mut Vec<MobUpdate>) {
        let to = self.place(if wanted { feet } else { [feet[0], feet[1] - AWAY, feet[2]] }, rise);
        let from = self.on.at;
        let off = |i: usize| (to[i] - from[i]).abs();
        // (The small ones have less room to miss the player.)
        let near = if self.down { 0.1 } else { 0.25 };
        if off(0) > near || off(1) > 0.1 || off(2) > near {
            self.on.go(to, updates);
            self.went = true;
        }
        if !wanted || (0..3).any(|i| off(i) > 2.0) {
            self.rest();
        }
        (self.here, self.away) = if wanted { (self.here.or(Some(now)), None) } else { (None, self.away.or(Some(now))) };
    }

    /// Lift by `up`, or as near to that as it can: how much it does.
    fn lift(&mut self, up: f64, steps: u8, now: u64, updates: &mut Vec<MobUpdate>) -> f64 {
        let open = self.at();
        let off = |more: u8| (up - self.gives(open + more)).abs();
        let more = (0..=steps).min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap_or(0);
        self.turn(open + more, now, updates)
    }

    /// It is not round the player's legs any more, or it has to get there first.
    fn rest(&mut self) {
        (self.here, self.lifts, self.new) = (None, false, false);
    }

    /// Nobody needs it now: to where it can start from. It may open only where it lifts nobody.
    fn idle(&mut self, now: u64, updates: &mut Vec<MobUpdate>) {
        let clear = self.away.is_some_and(|t| now >= t + LATE);
        self.lifts = false;
        self.turn(if self.at() < LOW && !clear { self.told } else { LOW }, now, updates);
    }

    /// It can start to lift: the client has it that far open too.
    fn set(&self, now: u64) -> bool {
        self.at() == LOW && now >= self.opened + LATE
    }

    /// The client has it round the player's legs, even if it hears of two ticks at once.
    fn ready(&self, now: u64) -> bool {
        self.here.is_some_and(|t| now >= t + 2)
    }
}

/// How far a jack that lifts is open when it starts and when the other one takes over: in
/// between it opens fast enough.
const LOW: u8 = 30;
const HIGH: u8 = 70;
/// How much further one opens in a tick at most. Clients open them by 5 at most, however far
/// they are told to, and may hear of two ticks at once.
const STEPS: u8 = 2;
/// A client may hear of so many ticks at once.
const LATE: u64 = 3;
/// How much further one that is new opens in a tick at most: as far as clients do.
const NEW_STEPS: u8 = 5;
/// How much one pair can surely lift in a tick, and how many pairs there are at most.
const PAIR: f64 = 0.075;
const PAIRS: usize = 8;
/// How many there are for anyone who stands on a structure, for it may go up any time.
const READY: usize = 3;
/// The most a player can be lifted in a tick: the jacks have to stay within their body.
const FASTEST: f64 = 0.9;
/// For how many ticks a Bedrock client may take to get a structure to where it is, and how far
/// from a floor's top the feet may be then.
const LAG: u64 = 8;
const NEAR_BEDROCK: f64 = 0.3;
/// How fast one that jumped goes up when it is told to jump again.
const AGAIN: f64 = 0.36;
/// How far down jacks are out of the way, where no click gets to them.
const AWAY: f64 = 4.5;
/// How far up players are put at most when what they stood on becomes blocks.
const LANDS: f64 = 1.0;
/// The size of those that set down: small, or players would click on them.
const SETS: f64 = 0.3;

impl Footing {
    fn new() -> Footing {
        Footing { free: (0..SLOTS).rev().collect(), ..Footing::default() }
    }

    /// The last tick of which the client has seen everything there was to see.
    fn known(&self, now: u64) -> u64 {
        self.asked.front().map_or(now, |t| t - 1)
    }

    /// They were lifted just now, so they may be again in the next tick, and have to be set
    /// down.
    fn rising(&self, now: u64) -> bool {
        self.rose.is_some_and(|t| now < t + 5)
    }

    fn keeps(&self) -> f64 {
        if self.grounded { self.drag.ground } else { self.drag.air }
    }

    /// How fast the client goes because of pushes when the next one arrives.
    fn flows(&self) -> [f64; 2] {
        let keeps = self.keeps();
        self.pushes.iter().fold(self.flow, |f, (_, p)| slowed([f[0] + p[0], f[1] + p[1]], keeps))
    }

    /// The client took a step: what was pushed until then is on its way.
    fn stepped(&mut self, grounded: bool) {
        let known = self.known(u64::MAX);
        while let Some((_, p)) = self.pushes.pop_front_if(|p| p.0 <= known) {
            (self.flow[0], self.flow[1]) = (self.flow[0] + p[0], self.flow[1] + p[1]);
        }
        self.flow = slowed(self.flow, self.keeps());
        self.grounded = grounded;
    }
}

/// The UUIDs of a player's crates and what they ride: always the same few, for clients keep
/// a list of those that shove nobody.
fn uuid_of(slot: u16, cart: bool) -> uuid::Uuid {
    uuid::Uuid::from_u128(0x464c_494e_5400_4000_8000 << 48 | (cart as u128) << 16 | slot as u128)
}

/// A shulker for one client: unseen and still.
fn shulker(id: i32, at: P3, size: f64, dead: bool) -> Mob {
    let mut m = Mob::new(ty::SHULKER, id, at, SpawnReason::Command);
    m.data.set_flag(meta::ENTITY_SHARED_FLAGS, mob::data::flag::INVISIBLE, true);
    m.data.set_bool(meta::ENTITY_SILENT, true);
    m.attrs.set_base(attr::SCALE, size);
    if dead {
        m.health = 0.0;
        m.data.set_float(meta::LIVING_ENTITY_HEALTH, 0.0);
    }
    m
}

/// A client's own entities are not to shove its player: said before there are any.
pub(super) fn nobody_shoved() -> Event {
    Event::ShoveNobody((0..SLOTS + LIDS).map(|s| uuid_of(s, false)).collect())
}

impl Crate {
    /// One that is no part of a structure, but over somebody's head (`plugin_poses`).
    /// `n`: which of up to [`LIDS`] it is.
    pub(super) fn lid([cart, id]: [i32; 2], n: u16, at: P3) -> Crate {
        Crate { cart, id, slot: SLOTS + n, at }
    }

    /// The ids of the two entities it is made of.
    pub(super) fn both(&self) -> [i32; 2] {
        [self.id, self.cart]
    }

    pub(super) fn is_near(&self, to: P3, far: f64) -> bool {
        (0..3).all(|i| (to[i] - self.at[i]).abs() <= far)
    }

    pub(super) fn show(&self, size: f64, dead: bool, out: &mut Vec<MobSpawn>) {
        let mut cart = Mob::new(ty::INTERACTION, self.cart, self.at, SpawnReason::Command);
        cart.data.set_float(meta::INTERACTION_WIDTH, 0.0);
        cart.data.set_float(meta::INTERACTION_HEIGHT, 0.0);
        let mut m = shulker(self.id, self.at, size, dead);
        for (m, cart) in [(&mut cart, true), (&mut m, false)] {
            m.uuid = uuid_of(self.slot, cart);
            m.tracker = track::Tracker::start(m);
        }
        out.push(track::spawn(&cart));
        let mut s = track::spawn(&m);
        s.vehicle = Some(self.cart);
        s.vehicle_passengers = [self.id].into();
        out.push(s);
    }

    pub(super) fn go(&mut self, to: P3, out: &mut Vec<MobUpdate>) {
        if self.at == to {
            return;
        }
        let far = (0..3).any(|i| (to[i] - self.at[i]).abs() > 7.0);
        out.push(MobUpdate::Move {
            id: self.cart,
            ty: ty::INTERACTION,
            from: self.at,
            to,
            pos: true,
            rot: false,
            sync: far,
            near: false,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            on_ground: false,
            path: Default::default(),
        });
        self.at = to;
    }
}

impl Jack {
    fn new(on: Crate, size: f64, down: bool) -> Jack {
        Jack { on, size, down, peek: 0.0, told: 0, lifts: false, here: None, went: false, new: false, opened: 0, away: Some(0) }
    }

    fn tell(&self) -> MobUpdate {
        let mut m = shulker(self.on.id, self.on.at, self.size, true);
        m.data.set(meta::SHULKER_ATTACH_FACE, Value::Int(self.down as i32));
        m.data.set_byte(meta::SHULKER_PEEK, self.told);
        let dirty = 1 << meta::SHULKER_PEEK | 1 << meta::SHULKER_ATTACH_FACE;
        MobUpdate::Data { id: self.on.id, data: m.data.snapshot(), dirty, health: 0.0, max_health: 0.0 }
    }

    /// Where it has to be for a player with the feet there who goes up by `rise`: its edge
    /// at the shins until the end.
    fn place(&self, feet: P3, rise: f64) -> P3 {
        let opened = self.size * open(self.peek) as f64;
        let edge = feet[1] + rise.max(0.0) + 0.3;
        let y = if self.down { edge + opened } else { edge - self.size - opened };
        [grain(feet[0]), grain(y), grain(feet[2])]
    }
}

impl Sim {
    /// A tick of every solid structure is over: remember where each one is.
    pub(super) fn trail_structures(&mut self) {
        let (tick, list) = (self.tick, &self.mobs.list);
        let solid = |id: &i32| list.get(id).filter(|m| !m.removed).and_then(|m| Some((m.pos, moving::of(m)?))).filter(|(_, s)| s.solid().is_some());
        let s = &mut self.mobs.solids;
        s.trail.retain(|id, _| solid(id).is_some());
        for &id in self.mobs.moving.keys() {
            let Some((pos, m)) = solid(&id) else { continue };
            let t = s.trail.entry(id).or_default();
            let now = Stood { tick, pos, turn: m.turn };
            // (One that stands still needs no more than that.)
            if t.back().is_some_and(|l| (l.pos, l.turn) == (now.pos, now.turn)) && t.len() == 1 {
                continue;
            }
            if t.back().is_some_and(|l| l.tick == tick) {
                t.pop_back();
            }
            t.push_back(now);
            while t.len() > TRAIL {
                t.pop_front();
            }
        }
    }

    /// A solid structure, where it was at the end of a tick, and of the one before.
    fn stood_lately(&self, id: i32, tick: u64) -> Option<(Arc<Shape>, Stood, Stood)> {
        let s = &self.mobs.solids;
        Some((self.solid_shape(id)?, s.stood(id, tick)?, s.stood(id, tick.saturating_sub(1))?))
    }

    fn solid_shape(&self, id: i32) -> Option<Arc<Shape>> {
        moving::of(self.mobs.list.get(&id).filter(|m| !m.removed)?)?.solid().cloned()
    }

    /// The solid structures of this level, for what runs into them.
    pub(super) fn ships(&self) -> Vec<Ship> {
        let ship = |id: &i32| {
            let m = self.mobs.list.get(id).filter(|m| !m.removed)?;
            let s = moving::of(m)?;
            Some(Ship::new(*id, s.solid()?.clone(), m.pos, s.turn))
        };
        self.mobs.moving.keys().filter_map(ship).collect()
    }

    /// Mobs, items and the like with their feet on a structure that is, or was, at `pos` with
    /// that turn.
    fn feet_on(&self, shape: &Shape, (pos, turn): (P3, Quat)) -> Vec<(i32, Aabb)> {
        let r = shape.radius() + 1.0;
        let mut all = self.entities_in_box(&Aabb { min: pos.map(|v| v - r), max: pos.map(|v| v + r) });
        all.retain(|(id, b)| {
            self.vehicle_of(*id).is_none() && !self.flies(*id) && {
                let mut on = false;
                let under = Aabb { min: [b.min[0], b.min[1] - STEADY, b.min[2]], max: [b.max[0], b.min[1] + STEADY, b.max[2]] };
                Stands { shape, pos, turn }.each_box(&under, |c| on |= (c.max[1] - b.min[1]).abs() < STEADY);
                on
            }
        });
        all
    }

    /// A solid structure went from one place to another: mobs, items and the like that stood
    /// on it go along, and so do those that are in its way now, as far as other blocks let
    /// them. (Players: `track_solids`.)
    pub(super) fn take_along(&mut self, id: i32, was: (P3, Quat), now: (P3, Quat)) {
        let Some(shape) = self.solid_shape(id) else { return };
        let mut goes = self.feet_on(&shape, was);
        let stood = goes.len();
        let r = shape.radius() + 1.0;
        for (e, b) in self.entities_in_box(&Aabb { min: now.0.map(|v| v - r), max: now.0.map(|v| v + r) }) {
            let hit = |(pos, turn): (P3, Quat)| {
                let mut hit = false;
                Stands { shape: &shape, pos, turn }.each_box(&b.inflate(-1.0e-3, -1.0e-3, -1.0e-3), |_| hit = true);
                hit
            };
            if self.vehicle_of(e).is_none() && !self.flies(e) && !goes.iter().any(|g| g.0 == e) && hit(now) && !hit(was) {
                goes.push((e, b));
            }
        }
        for (i, (e, b)) in goes.into_iter().enumerate() {
            let feet = [(b.min[0] + b.max[0]) / 2.0, b.min[1], (b.min[2] + b.max[2]) / 2.0];
            let there = turn::turned(now.1, turn::turned(turn::undone(was.1), minus(feet, was.0)));
            let grounded = i < stood && self.is_grounded(e);
            let place = |sim: &Self| sim.mobs.list.get(&e).map(|m| m.pos);
            let before = place(self);
            self.nudge_entity(e, minus([0, 1, 2].map(|i| now.0[i] + there[i]), feet));
            if let (Some(a), Some(b)) = (before, place(self)) {
                // (No steps of its own: a sailor who stands aboard does not walk.)
                self.mobs.list.get_mut(&e).into_iter().for_each(|m| mob::body::carried(m, minus(b, a)));
            }
            // (Who is only moved sideways has met no floor on that way, but the one under them came
            // along. In the air they could hardly walk, and would find no way.)
            if grounded && !self.is_grounded(e) {
                if let Some(m) = self.mobs.list.get_mut(&e) {
                    m.on_ground = true;
                } else if let Some(l) = self.entities.get_mut(&e) {
                    l.on_ground = true;
                }
            }
        }
    }

    fn is_grounded(&self, id: i32) -> bool {
        self.mobs.list.get(&id).map_or_else(|| self.entities.get(&id).is_some_and(|e| e.on_ground), |m| m.on_ground)
    }

    /// A client has seen everything up to a tick (`Event::Stamp`).
    pub(super) fn saw_tick(&mut self, id: i32, tick: u32) {
        if let Some(f) = self.mobs.solids.feet.get_mut(&id) {
            // (Only the low bits come back.)
            if let Some(n) = f.asked.iter().position(|t| *t as u32 == tick) {
                f.asked.drain(..=n);
            }
            if let Some(n) = f.asks.iter().position(|t| *t as u32 == tick) {
                f.heard = f.asks.drain(..=n).last();
            }
        }
    }

    /// A tick of a client is over.
    pub(super) fn tick_over(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let grounded = p.snap.pos.on_ground;
        if let Some(f) = self.mobs.solids.feet.get_mut(&id) {
            f.stepped(grounded);
        }
    }

    /// Whether a player stands on a structure, or has just jumped off its floor.
    pub(super) fn on_structure(&self, id: i32) -> bool {
        self.mobs.solids.feet.get(&id).is_some_and(|f| f.on.is_some())
    }

    /// Whether their feet are on the floor of a structure.
    pub(super) fn has_landed(&self, id: i32) -> bool {
        self.mobs.solids.feet.get(&id).is_some_and(|f| f.on.is_some_and(|o| o.air == 0))
    }

    /// Whether a block of a solid structure reaches into `area`, where the player's client has it.
    pub(super) fn structure_near(&self, id: i32, area: &Aabb) -> bool {
        let solids = &self.mobs.solids;
        let seen = solids.feet.get(&id).map_or(self.tick, |f| f.known(self.tick));
        solids.trail.keys().any(|&s| {
            let Some((shape, then, _)) = self.stood_lately(s, seen) else { return false };
            let mut any = false;
            Stands { shape: &shape, pos: then.pos, turn: then.turn }.each_in(area, |_| any = true);
            any
        })
    }

    /// Who stands on a structure of this level, lowest id first.
    pub(super) fn standing_on(&self, structure: i32) -> Vec<i32> {
        let feet = &self.mobs.solids.feet;
        let mut ids: Vec<i32> = feet.iter().filter(|(_, f)| f.on.is_some_and(|o| o.structure == structure)).map(|(&id, _)| id).collect();
        if let Some(shape) = self.solid_shape(structure)
            && let Some(m) = self.mobs.list.get(&structure)
            && let Some(s) = moving::of(m)
        {
            ids.extend(self.feet_on(&shape, (m.pos, s.turn)).into_iter().map(|e| e.0));
        }
        ids.sort_unstable();
        ids
    }

    /// How far a player who took a step down fell, `down` in the world: on a floor that sinks it
    /// is less by what that sank, so that who jumps on a lift lands as softly as on the earth.
    pub(super) fn fell(&mut self, id: i32, down: f64) -> f64 {
        let own = self.mobs.solids.feet.get_mut(&id).and_then(|f| f.own.take());
        own.map_or(down, |own| down.min((-own).max(0.0)))
    }

    /// A player took a step: do they stand on a structure now?
    pub(super) fn stepped_on(&mut self, id: i32, pos: Pos) {
        let on = |s: &Sim| s.mobs.solids.feet.get(&id).and_then(|f| f.on);
        let was = on(self);
        self.step_on(id, pos);
        let own = was.zip(on(self)).filter(|(was, now)| was.structure == now.structure).and_then(|(was, now)| {
            let turn = moving::of(self.mobs.list.get(&now.structure)?)?.turn;
            Some(turn::turned(turn, minus(now.at, was.at))[1])
        });
        if let Some(f) = self.mobs.solids.feet.get_mut(&id) {
            f.own = own;
        }
    }

    fn step_on(&mut self, id: i32, pos: Pos) {
        let Some(p) = self.players.get(&id) else { return };
        let (width, now) = (p.width(), self.tick);
        let feet = [pos.x, pos.y, pos.z];
        let bedrock = p.snap.edition == Edition::Bedrock;
        if self.mobs.solids.feet.get(&id).and_then(|f| f.on).is_some_and(|o| self.solid_shape(o.structure).is_none()) {
            // (`let_go` has that to do.)
            return;
        }
        let Some(f) = self.mobs.solids.feet.get_mut(&id) else { return };
        if bedrock {
            f.step = minus(feet, f.last.replace(feet).unwrap_or(feet));
            f.then = f.heard;
            let on = self.bedrock_on(id, feet, width, pos.on_ground);
            if let Some(f) = self.mobs.solids.feet.get_mut(&id) {
                if on.is_some_and(|o| o.air == 1) && f.step[1] > 0.15 {
                    (f.leapt, f.again) = (Some(now), true);
                }
                f.on = on;
            }
            return;
        }
        // (Clients say where they are when everything of a tick is over.)
        let seen = f.known(now);
        if let Some(on) = f.on.filter(|_| seen < f.met) {
            // It has yet to hear of the floor that came up to it.
            if let Some((_, at, _)) = self.stood_lately(on.structure, now) {
                let at = at.inside([feet[0], at.outside(on.at)[1], feet[2]]);
                self.mobs.solids.feet.entry(id).and_modify(|f| f.on = Some(On { at, ..on }));
            }
            return;
        }
        let (was, above) = (f.on, f.aboves.iter().rev().find(|a| a.0 <= seen).map_or(0.0, |a| a.1));
        let (mut on, mut sunk) = (None, 0.0);
        let ids: Vec<i32> = self.mobs.solids.trail.keys().copied().collect();
        let sinks = -self.players[&id].melee.known[1];
        for s in ids {
            let mine = was.filter(|w| w.structure == s);
            if !pos.on_ground && mine.is_none() && sinks < FALLING {
                continue;
            }
            let Some((shape, then, before)) = self.stood_lately(s, seen) else { continue };
            let rose = (then.pos[1] - before.pos[1]).max(0.0);
            if !pos.on_ground && mine.is_none() {
                // Who is about to fall onto it goes along from here on, like one who jumped: a
                // floor on its way up would be past the feet before there is word that they came
                // down on it.
                let far = (sinks + rose) * (now.saturating_sub(seen).min(10) + SOON) as f64;
                let below = Aabb::at(feet, width, 0.0).inflate(-0.01, 0.0, -0.01);
                let below = Aabb { min: [below.min[0], feet[1] - far, below.min[2]], ..below };
                let mut over = false;
                Stands { shape: &shape, pos: then.pos, turn: then.turn }.each_in(&below, |b| over |= b.bb.max[1] <= feet[1]);
                if over {
                    on = Some(On { structure: s, at: then.inside(feet), walk: [0.0; 3], air: 1 });
                    break;
                }
                continue;
            }
            // How far the feet are above the floor: a hair, or as far as that went down in
            // this tick, for clients let their player follow in the next.
            let up = if mine.is_some() { above } else { 0.0 };
            let fell = (before.pos[1] - then.pos[1]).max(0.0) + NEAR;
            // (Its crates go after what they ride only when the player has taken its step.)
            let lands = sinks >= FALLING && mine.is_none_or(|w| w.air > 0);
            let deep = if mine.is_some_and(|w| w.air == 0) { SUNK } else { NEAR + if lands { rose } else { 0.0 } };
            let mut gap: Option<f64> = None;
            let under = Aabb::at(feet, width, 0.0).inflate(-0.01, 0.0, -0.01);
            let under = Aabb { min: [under.min[0], feet[1] - fell, under.min[2]], max: [under.max[0], feet[1] + deep, under.max[2]] };
            Stands { shape: &shape, pos: then.pos, turn: then.turn }.each_in(&under.offset([0.0, -up, 0.0]), |b| {
                let g = feet[1] - up - b.bb.max[1];
                if -deep < g && g < fell {
                    gap = Some(gap.map_or(g, |v| v.min(g)));
                }
            });
            if let Some(g) = gap {
                // (Who comes down with the jacks round their legs is lifted by those in a moment.)
                let lifts = if lands && mine.is_some() { rose } else { 0.0 };
                sunk = if g < -0.001 - lifts { -g } else { 0.0 };
                on = Some(On { structure: s, at: then.inside([feet[0], feet[1] - up - g, feet[2]]), walk: [0.0; 3], air: 0 });
                break;
            }
            if let Some(w) = mine.filter(|_| !pos.on_ground) {
                // In the air it goes along for as long as it is above the structure.
                let below = Aabb { min: [under.min[0], feet[1] - up - ABOVE, under.min[2]], max: [under.max[0], feet[1] - up, under.max[2]] };
                let mut over = false;
                Stands { shape: &shape, pos: then.pos, turn: then.turn }.each_in(&below, |_| over = true);
                if over {
                    on = Some(On { at: then.inside([feet[0], feet[1] - up, feet[2]]), air: w.air + 1, ..w });
                    break;
                }
            }
        }
        if let (Some(o), Some(w)) = (&mut on, was)
            && o.structure == w.structure
        {
            let d = minus(o.at, w.at);
            o.walk = if mob::motion::len2(d) < 1.0 { d } else { [0.0; 3] };
        }
        let Some(f) = self.mobs.solids.feet.get_mut(&id) else { return };
        if on.map(|o| o.structure) != was.map(|w| w.structure) {
            f.above = 0.0;
            f.aboves.clear();
        }
        f.sunk = if f.saved.is_some_and(|t| t > seen) { 0.0 } else { sunk };
        f.on = on;
    }

    /// Give every player what they need to stand on the structures near them, and carry those
    /// who stand on one.
    pub(super) fn track_solids(&mut self) {
        if self.mobs.solids.is_empty() {
            return;
        }
        let mut had = std::mem::take(&mut self.mobs.solids.feet);
        let mut ids: Vec<i32> = self.watchers().iter().map(|w| w.id).collect();
        ids.sort_unstable();
        for id in ids {
            let mut f = had.remove(&id).unwrap_or_else(Footing::new);
            if self.update_footing(id, &mut f) {
                self.mobs.solids.feet.insert(id, f);
            }
        }
    }

    /// Which block of which solid structure an entity shows: a Bedrock client can click on it.
    pub(super) fn solid_block(&self, entity: i32) -> Option<(i32, [i32; 3])> {
        let of = |id: &i32| Some((*id, moving::block_shown(self.mobs.list.get(id)?, entity)?));
        self.mobs.solids.trail.keys().find_map(of)
    }

    /// The structures a player can get to soon.
    fn solids_near(&self, id: i32) -> Vec<(i32, Arc<Shape>)> {
        let p = &self.players[&id];
        if p.dead || p.gamemode == 3 || p.vehicle.is_some() || p.sleep.bed.is_some() {
            return Vec::new();
        }
        let (feet, seen) = (p.feet(), self.mobs.seen.get(&id).map_or(&[][..], |s| &s[..]));
        let near = |id: &i32| {
            let (m, shape) = (self.mobs.list.get(id)?, self.solid_shape(*id)?);
            // (One that was made just now is there in a moment.)
            let seen = seen.binary_search(id).is_ok() || moving::of(m)?.is_new();
            (seen && mob::motion::len2(minus(m.pos, feet)).sqrt() < shape.radius() + 12.0).then_some((*id, shape))
        };
        self.mobs.solids.trail.keys().filter_map(near).collect()
    }

    /// The structure whose floor came up into a player's feet in this tick, with the place on
    /// it they are at, and how far above the floor they are (less than nothing).
    fn lifted_by(&self, id: i32, near: &[(i32, Arc<Shape>)]) -> Option<((i32, P3), f64)> {
        let p = &self.players[&id];
        let (feet, width) = (p.feet(), p.width());
        near.iter().find_map(|(s, _)| {
            let (shape, at, was) = self.stood_lately(*s, self.tick)?;
            let up = at.pos[1] - was.pos[1];
            let mut top: Option<f64> = None;
            let under = Aabb::at(feet, width, 0.0).inflate(-0.01, 0.0, -0.01);
            let under = Aabb { min: under.min, max: [under.max[0], feet[1] + up + NEAR, under.max[2]] };
            if up <= 0.0 {
                return None;
            }
            Stands { shape: &shape, pos: at.pos, turn: at.turn }.each_in(&under, |b| {
                if b.bb.max[1] < feet[1] + up + NEAR {
                    top = Some(top.map_or(b.bb.max[1], |t| t.max(b.bb.max[1])));
                }
            });
            let top = top?;
            // (As it was before this tick's step up.)
            Some(((*s, at.inside([feet[0], top, feet[2]])), feet[1] - top + up))
        })
    }

    /// The structure a Bedrock player stands on, or is in the air over. Its blocks are as
    /// solid as boats to their client, which gets them to where they are said to be in its
    /// own time: anywhere they were lately will do.
    fn bedrock_on(&self, id: i32, feet: P3, width: f64, grounded: bool) -> Option<On> {
        let f = self.mobs.solids.feet.get(&id)?;
        let was = f.on;
        let lately = f.leapt.is_some_and(|t| self.tick < t + 6);
        let jumps = lately || !grounded && f.step[1] > f.took.iter().fold(0.0, |m, t| t[1].max(m)) + 0.15;
        let under = |deep: f64, high: f64| {
            let b = Aabb::at(feet, width, 0.0).inflate(-0.01, 0.0, -0.01);
            Aabb { min: [b.min[0], feet[1] - deep, b.min[2]], max: [b.max[0], feet[1] + high, b.max[2]] }
        };
        for &structure in self.mobs.solids.trail.keys() {
            let mine = was.filter(|w| w.structure == structure);
            if !grounded && mine.is_none() {
                continue;
            }
            let mut best: Option<(f64, On)> = None;
            // (First where their client had it: on a floor that stays level all others are as near.)
            let seen = f.heard.map(|t| self.tick - t.min(self.tick)).filter(|&ago| ago <= OLD);
            for ago in seen.into_iter().chain(0..LAG).filter(|_| !jumps) {
                let Some((shape, then, _)) = self.stood_lately(structure, self.tick - ago.min(self.tick)) else { continue };
                Stands { shape: &shape, pos: then.pos, turn: then.turn }.each_in(&under(NEAR_BEDROCK, NEAR_BEDROCK), |b| {
                    let gap = feet[1] - b.bb.max[1];
                    if gap.abs() < NEAR_BEDROCK && best.as_ref().is_none_or(|b| gap.abs() < b.0 - 1.0e-6) {
                        let at = then.inside([feet[0], b.bb.max[1], feet[2]]);
                        best = Some((gap.abs(), On { structure, at, walk: [0.0; 3], air: 0 }));
                    }
                });
            }
            if let Some((_, on)) = best {
                return Some(on);
            }
            let (Some(w), Some((shape, then, _))) = (mine, self.stood_lately(structure, self.tick)) else { continue };
            let mut over = false;
            Stands { shape: &shape, pos: then.pos, turn: then.turn }.each_in(&under(ABOVE, 0.0), |_| over = true);
            if over && (!grounded || lately) {
                return Some(On { at: then.inside(feet), air: w.air + 1, ..w });
            }
        }
        None
    }

    /// How far a Bedrock player who holds no key is to go in this tick, sideways, to be back at their place
    /// on the floor: each speed a client is told takes the place of the one before, so whenever it
    /// hears of two at once, or of none, they are left behind or run ahead. None: they walk, or it is not
    /// known what their client has seen.
    fn way_back(&self, id: i32, f: &mut Footing) -> Option<[f64; 2]> {
        let (p, now) = (&self.players[&id], self.tick);
        let Some(on) = f.on.filter(|o| o.air == 0 && p.ride_keys & WALKS == 0 && p.hurt_time == 0) else {
            (f.rests, f.place) = (None, None);
            f.fixes.clear();
            return None;
        };
        let since = *f.rests.get_or_insert(now);
        f.heard.filter(|t| now - t <= OLD)?;
        // (By then it had heard that they are not to go on as they did.)
        let Some((then, feet)) = f.then.filter(|&t| t > since && now - t <= OLD).zip(f.last) else { return Some([0.0; 2]) };
        let floor = self.mobs.solids.stood(on.structure, then)?;
        let (_, place) = *f.place.get_or_insert((on.structure, floor.inside(feet)));
        let off = minus(floor.outside(place), feet);
        if f.place.is_some_and(|p| p.0 != on.structure) || off[0].hypot(off[2]) > ELSEWHERE {
            f.place = None;
            f.fixes.clear();
            return Some([0.0; 2]);
        }
        f.fixes.retain(|x| x.0 > then);
        let left = [0, 2].map(|i| off[i] - f.fixes.iter().map(|x| x.1[i / 2]).sum::<f64>());
        let far = left[0].hypot(left[1]);
        if far < THERE {
            return Some([0.0; 2]);
        }
        let fix = left.map(|v| v * BACK.min(HASTE / far));
        f.fixes.push_back((now, fix));
        Some(fix)
    }

    /// Asks a Bedrock client on a structure to say when it has seen this tick.
    fn ask_bedrock(&self, id: i32, f: &mut Footing) {
        if f.on.is_none() {
            f.asks.clear();
            (f.heard, f.then) = (None, None);
        } else if f.asks.len() < ASKS {
            f.asks.push_back(self.tick);
            self.players[&id].send(Event::Stamp(self.tick as u32));
        }
    }

    /// Whether a player stands still, by themselves, on something that takes them along: everyone hears of
    /// it as that changes.
    fn stands_aboard(&mut self, id: i32, f: &mut Footing, there: bool) {
        let now = self.tick;
        let still = there
            && self.players.get(&id).is_some_and(|p| p.ride_keys & WALKS == 0)
            && f.on.filter(|o| o.air == 0).is_some_and(|o| {
                let at = |tick| self.mobs.solids.stood(o.structure, tick).map(|s: Stood| s.outside(o.at));
                at(now).zip(at(now.saturating_sub(5))).is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[2] - b[2]) > 0.01)
            });
        if f.still.replace(still) != Some(still) {
            self.broadcast(Event::StandsAboard { id, on: still });
        }
    }

    /// The player themselves for who is on a structure (`Event::OpenScreen`): what a menu opens on goes along with them.
    pub(super) fn goes_along(&self, id: i32, kind: menu::MenuKind) -> Option<i32> {
        (matches!(kind, menu::MenuKind::Chest(_)) && self.on_structure(id)).then_some(id)
    }

    /// Takes a Bedrock player along with the floor, or pushes them: their client is told how
    /// fast it goes, which is as fast as that and as they go themselves. (There is no more to
    /// be had: it has no way to add to its speed.)
    fn take_bedrock_along(&mut self, id: i32, f: &mut Footing, near: &[(i32, Arc<Shape>)]) {
        f.on = f.on.filter(|o| near.iter().any(|n| n.0 == o.structure));
        let floor = f.on.filter(|o| o.air == 0).and_then(|o| Some((o, self.stood_lately(o.structure, self.tick)?)));
        let back = self.way_back(id, f);
        let d = match (floor, f.on) {
            (Some((on, (_, at, was))), _) => {
                let place = f.place.filter(|_| back.is_some()).map_or(on.at, |(_, p)| [p[0], on.at[1], p[2]]);
                minus(at.outside(place), was.outside(place))
            }
            // (In the air they go on as they were.)
            (None, Some(_)) => {
                // What was on its way when they jumped has them on the ground again, or so
                // their client thinks: so they jump once more, from a bit higher up.
                let moves = |t: &&P3| t.iter().any(|v| v.abs() > 1.0e-4);
                if std::mem::take(&mut f.again)
                    && let Some(took) = f.took.iter().find(moves)
                {
                    let up = took[1].max(0.0) + AGAIN;
                    self.players[&id].send(Event::Impulse([f.step[0] * f.drag.air, up, f.step[2] * f.drag.air]));
                }
                return;
            }
            (None, None) => self.pushed_by(id, near).unwrap_or_default(),
        };
        // (As the floor stops they are told so, or they would slide on.)
        let went = |t: &P3| t[0].hypot(t[2]) > 1.0e-4;
        let stops = back.is_some() && f.took.front().is_some_and(went);
        if d.iter().any(|v| v.abs() > 1.0e-4) || stops || back.is_some_and(|b| b != [0.0; 2]) {
            // (Their last step was with the floor as it went some ticks ago: most likely so
            // that they did least themselves.)
            let own = |t: &P3| [0, 2].map(|i| f.step[i] - t[i]);
            let least = |a: &[f64; 2], b: &[f64; 2]| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1]));
            let own = f.took.iter().map(own).min_by(least).unwrap_or([f.step[0], f.step[2]]).map(|v| (v * f.drag.ground).clamp(-0.4, 0.4));
            let own = back.unwrap_or(own);
            let up = if d[1] > 0.0 { d[1] } else { d[1] - f.drag.falls };
            self.players[&id].send(Event::Impulse([d[0] + own[0], up, d[2] + own[1]]));
        }
        f.took.push_front(d);
        f.took.truncate(LAG as usize);
    }

    /// The floor of a structure that a player over it falls to, if they fall.
    fn falls_to(&self, id: i32, on: On, feet: P3) -> Option<f64> {
        let p = &self.players[&id];
        if on.air == 0 || p.melee.known[1] > -FALLING {
            return None;
        }
        let (shape, at, _) = self.stood_lately(on.structure, self.tick)?;
        let under = Aabb::at(feet, p.width(), 0.0).inflate(-0.01, 0.0, -0.01);
        let mut top: Option<f64> = None;
        Stands { shape: &shape, pos: at.pos, turn: at.turn }.each_in(&Aabb { min: [under.min[0], feet[1] - FAR_DOWN, under.min[2]], ..under }, |b| {
            if b.bb.max[1] <= feet[1] {
                top = Some(top.map_or(b.bb.max[1], |t| t.max(b.bb.max[1])));
            }
        });
        top
    }

    /// How far a structure that comes from the side pushes a player who is in its way.
    fn pushed_by(&self, id: i32, near: &[(i32, Arc<Shape>)]) -> Option<P3> {
        let p = &self.players[&id];
        let feet = p.feet();
        // (The feet may be on a floor that the wall slides over.)
        let body = Aabb::at([feet[0], feet[1] + 0.05, feet[2]], p.width(), p.height() - 0.1);
        near.iter().find_map(|(s, _)| {
            let (shape, at, was) = self.stood_lately(*s, self.tick)?;
            let d = minus(at.outside(was.inside(feet)), feet);
            if d[0].abs().max(d[2].abs()) < 1.0e-3 {
                return None;
            }
            // (A bit before it is there: they are not to be in it.)
            let ahead = |i: usize| if i == 1 { 0.0 } else { -d[i] - d[i].signum() * 0.05 };
            let mut hit = false;
            let area = Aabb { min: [0, 1, 2].map(|i| body.min[i] + ahead(i).min(0.0)), max: [0, 1, 2].map(|i| body.max[i] + ahead(i).max(0.0)) };
            Stands { shape: &shape, pos: at.pos, turn: at.turn }.each_in(&area, |_| hit = true);
            hit.then_some([d[0], 0.0, d[2]])
        })
    }

    fn new_crate(&mut self, f: &mut Footing, at: P3) -> Crate {
        let slot = f.free.pop().unwrap_or(0);
        Crate { cart: self.alloc_id(), id: self.alloc_id(), slot, at }
    }

    /// The crates round a player whose feet are there (as their client has the floor).
    #[allow(clippy::too_many_arguments)]
    fn update_crates(
        &mut self,
        id: i32,
        f: &mut Footing,
        near: &[(i32, Arc<Shape>)],
        feet: P3,
        shown: &mut Vec<MobSpawn>,
        updates: &mut Vec<MobUpdate>,
        gone: &mut Vec<Crate>,
    ) {
        let now = self.tick;
        let speed = self.players[&id].melee.known;
        let mut round = Aabb::at(feet, 0.6, 1.8).inflate(ROUND[0], 0.0, ROUND[0]);
        (round.min[1], round.max[1]) = (round.min[1] - ROUND[1], round.max[1] + ROUND[2]);
        if f.on.is_none_or(|o| o.air > 0) {
            // On the way to it: what it gets to while the news is under way.
            for i in 0..3 {
                let v = (speed[i] * 8.0).clamp(-24.0, 24.0);
                if v < 0.0 { round.min[i] += v } else { round.max[i] += v }
            }
        }
        let keep = round.inflate(KEEP, KEEP, KEEP);
        let mut want: Vec<(f64, (i32, [i32; 3], u8), P3, f64)> = Vec::new();
        for (s, shape) in near {
            let Some(at) = self.mobs.solids.stood(*s, now) else { continue };
            let up = if f.on.is_some_and(|o| o.structure == *s) { f.above } else { 0.0 };
            Stands { shape, pos: at.pos, turn: at.turn }.each_in(&keep, |b| {
                let key = (*s, b.at, b.nth);
                if b.bb.intersects(&round) || f.crates.contains_key(&key) {
                    let m = [(b.bb.min[0] + b.bb.max[0]) / 2.0, b.bb.min[1] + up, (b.bb.min[2] + b.bb.max[2]) / 2.0];
                    let far = (m[0] - feet[0]).powi(2) + (m[1] + b.size / 2.0 - feet[1] - 0.5).powi(2) + (m[2] - feet[2]).powi(2);
                    want.push((far, key, m, b.size));
                }
            });
        }
        want.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        want.truncate(MOST);
        let mut old = std::mem::take(&mut f.crates);
        for (_, key, m, size) in want {
            let at = m.map(grain);
            let c = match old.remove(&key) {
                Some(mut c) => {
                    c.go(at, updates);
                    c
                }
                None => {
                    let c = self.new_crate(f, at);
                    c.show(size, false, shown);
                    f.fresh = true;
                    c
                }
            };
            f.crates.insert(key, c);
        }
        gone.extend(old.into_values());
    }

    /// A structure is solid from now on. It may be made of the very blocks that players stand
    /// on: they get its crates at once.
    pub(super) fn solid_at_once(&mut self) {
        self.trail_structures();
        let mut ids: Vec<i32> = self.watchers().iter().map(|w| w.id).collect();
        ids.sort_unstable();
        for id in ids {
            let near = self.solids_near(id);
            if near.is_empty() || self.players[&id].snap.edition != Edition::Java {
                continue;
            }
            let mut f = self.mobs.solids.feet.remove(&id).unwrap_or_else(Footing::new);
            self.shove_nobody(id, &f);
            let pos = self.players[&id].snap.pos;
            let (mut shown, mut updates, mut gone) = (Vec::new(), Vec::new(), Vec::new());
            let feet = [pos.x, pos.y + if f.on.is_some() { f.above } else { 0.0 }, pos.z];
            self.update_crates(id, &mut f, &near, feet, &mut shown, &mut updates, &mut gone);
            // (Nobody waits for its answer: nothing has moved yet.)
            self.tell_footing(id, &mut f, Vec::new(), (gone, shown, updates), false);
            let off = f.on.is_none();
            self.mobs.solids.feet.insert(id, f);
            if off {
                self.stepped_on(id, pos);
            }
        }
    }

    fn shove_nobody(&self, id: i32, f: &Footing) {
        if f.crates.is_empty() && f.lifts.is_empty() {
            self.players[&id].send(nobody_shoved());
        }
    }

    /// Put a player up by as much as the floor is over the feet.
    fn raise(&mut self, id: i32, up: f64) {
        // (Not in with the rest: what puts players somewhere is counted.)
        let by = Pos { x: 0.0, y: up, z: 0.0, yaw: 0.0, pitch: 0.0, on_ground: false };
        if let Some(p) = self.players.get_mut(&id) {
            p.snap.pos.y += by.y;
            p.send(Event::TeleportBy { pos: p.snap.pos, by, rel: STAYS });
        }
    }

    /// A structure was put down as blocks: whoever stood on it stands on those.
    pub(super) fn landed(&mut self, structure: i32) {
        let on = |f: &Footing| f.on.filter(|o| o.structure == structure);
        let ids: Vec<i32> = self.mobs.solids.feet.iter().filter(|(_, f)| on(f).is_some()).map(|(id, _)| *id).collect();
        let stood = self.mobs.solids.trail.get(&structure).and_then(|t| t.back().copied());
        for id in ids {
            let Some(mut f) = self.mobs.solids.feet.remove(&id) else { continue };
            let feet = stood.zip(f.on).map(|(s, on)| s.outside(on.at)).map(|p| [p[0], p[1] + f.above, p[2]]);
            self.let_go(id, &mut f, feet);
            self.mobs.solids.feet.insert(id, f);
        }
    }

    /// The structure a player stood on is there no more. If it is blocks now, their feet may be
    /// a hair too low for those, for clients could not have its floor any nearer, or by half a
    /// block, for blocks go on the grid: they are to stand on them, and not in them. `feet`:
    /// where the client has them, if not where it said last.
    fn let_go(&mut self, id: i32, f: &mut Footing, feet: Option<P3>) {
        let on = f.on.take();
        f.above = 0.0;
        f.aboves.clear();
        let p = &self.players[&id];
        if on.is_none() || p.dead || p.vehicle.is_some() {
            return;
        }
        let feet = feet.unwrap_or([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
        let body = Aabb::at(feet, p.width(), LANDS).inflate(-1.0e-3, 0.0, -1.0e-3);
        let tops = physics::block_boxes(&self.world, &Aabb { min: [body.min[0], body.min[1] - 0.01, body.min[2]], ..body }).into_iter().map(|b| b.max[1]);
        let Some(top) = tops.filter(|&t| t <= body.max[1]).max_by(f64::total_cmp) else { return };
        // (With a hair on top, for what is lower by the smallest bit falls through.)
        let up = top - feet[1] + 1.0e-3;
        if up > if p.snap.edition == Edition::Java { 5.0e-4 } else { 0.02 } {
            self.raise(id, up);
        }
    }

    /// `LivingEntity.travel`: on a deck under water a push lasts longer than on a dry one, and
    /// nobody falls fast.
    fn drag(&self, p: &Player) -> Drag {
        use crate::data::behavior::{LAVA, WATER, fluid};
        // (What a plugin shows there is what the client is in: air in a submarine, a wave's water.)
        let fluid = match p.shown_at(p.snap.dim, p.feet().map(|v| v.floor() as i32)) {
            Some(shown) => fluid(shown).0,
            None if p.env.in_water => WATER,
            None if p.env.in_lava => LAVA,
            None => return DRY,
        };
        let shoes = p.attr(attribute::WATER_MOVEMENT_EFFICIENCY);
        match fluid {
            _ if p.is_flying() => DRY,
            LAVA => Drag { ground: 0.5, air: 0.5, falls: 0.02 },
            WATER if p.effect_level(effect::DOLPHINS_GRACE) > 0 => Drag { ground: 0.96, air: 0.96, falls: 0.005 },
            WATER => {
                let bare = if p.sprinting { 0.9 } else { 0.8 };
                let keeps = |shoes: f64| bare + (DRY.ground - bare) * shoes;
                Drag { ground: keeps(shoes), air: keeps(shoes * 0.5), falls: 0.005 }
            }
            _ => DRY,
        }
    }

    /// False when the player needs nothing of it any more.
    fn update_footing(&mut self, id: i32, f: &mut Footing) -> bool {
        f.drag = self.drag(&self.players[&id]);
        let near = self.solids_near(id);
        let (now, mut out) = (self.tick, Vec::new());
        if near.is_empty() {
            let jacks = f.lifts.iter().flatten().chain(f.sets.iter().flatten()).map(|j| j.on);
            let gone: Vec<i32> = f.crates.values().copied().chain(jacks).flat_map(|c| [c.id, c.cart]).collect();
            if !gone.is_empty() {
                self.players[&id].send(Event::MobsHidden(gone));
            }
            self.let_go(id, f, None);
            if f.still == Some(true) {
                self.stands_aboard(id, f, false);
            }
            return false;
        }
        self.stands_aboard(id, f, true);
        if self.players[&id].snap.edition == Edition::Bedrock {
            self.take_bedrock_along(id, f, &near);
            self.ask_bedrock(id, f);
            return true;
        }
        self.shove_nobody(id, f);
        if f.on.is_some_and(|o| !near.iter().any(|n| n.0 == o.structure)) {
            self.let_go(id, f, None);
        }

        let (mut shown, mut updates, mut gone) = (Vec::new(), Vec::new(), Vec::<Crate>::new());
        let mut feet = self.players[&id].feet();
        // How far it goes in this tick, and most likely in the next: up as far as it can.
        let mut goes = [0.0; 3];
        if f.on.is_none_or(|o| o.air > 0 && self.players[&id].melee.known[1] > -FALLING)
            && let Some((s, above)) = self.lifted_by(id, &near)
        {
            // It comes from below: they stand on it from now on, with the floor held back until
            // they are up.
            f.above = if f.on.is_some_and(|o| o.structure == s.0) { f.above.min(above) } else { above };
            f.on = Some(On { structure: s.0, at: s.1, walk: [0.0; 3], air: 0 });
            f.met = now;
        }
        let stood = f.on.and_then(|o| self.stood_lately(o.structure, now));
        // What takes the player along: the floor, or a wall that pushes.
        let d = match (&stood, f.on) {
            (Some((_, at, was)), Some(on)) => Some(minus(at.outside(on.at), was.outside(on.at))),
            _ => self.pushed_by(id, &near),
        };
        if let Some(d) = d {
            // Sideways, and down.
            let flows = f.flows();
            let to = [d[0] + f.owed[0], d[2] + f.owed[1]];
            let mut push = [to[0] - flows[0], 0.0, to[1] - flows[1]];
            if d[1] < -0.9 * f.drag.falls && f.grounded && f.on.is_some() {
                push[1] = d[1] + f.drag.falls - 0.02;
            }
            if push.iter().any(|v| v.abs() > 5.0e-4) {
                out.push(Event::Impulse(push));
                f.pushes.push_back((now, [push[0], push[2]]));
                f.owed = if too_slow(to) { to } else { [0.0; 2] };
            } else {
                f.pushes.push_back((now, [0.0; 2]));
                f.owed = if too_slow(flows) { to } else { [push[0], push[2]] };
            }
        } else {
            f.owed = [0.0; 2];
        }
        if let (Some((_, at, _)), Some(on), Some(d)) = (stood, f.on, d) {
            // Where the client has the feet by the time it hears of this.
            let late = (now - f.known(now).min(now)).min(10) as f64;
            feet = at.outside([0, 1, 2].map(|i| on.at[i] + if i == 1 { 0.0 } else { on.walk[i] * late }));
            // (For who falls to it the jacks are to be there before they are.)
            feet[1] = self.falls_to(id, on, feet).unwrap_or(feet[1]);
            // Up: as far as the jacks go, and the floor with it. (It never goes up without
            // them, not by a hair.)
            let up = if d[1] > 0.0 || f.above < -0.008 { d[1].max(0.0) - f.above } else { 0.0 };
            let rises = self.lift(f, up, d, [feet[0], feet[1] - d[1] + f.above, feet[2]], &mut shown, &mut updates);
            f.above += rises - d[1];
            if d[1] <= 0.0 {
                f.above = f.above.min(0.0);
            }
            f.aboves.push_back((now, f.above));
            if f.aboves.len() > TRAIL {
                f.aboves.pop_front();
            }
            goes = [d[0], rises, d[2]];
            if f.sunk > 0.0 {
                self.raise(id, f.sunk + 0.1);
                (f.sunk, f.saved) = (0.0, Some(now));
            }
        } else {
            // (The client may have closed them on the way to where they are.)
            for j in f.lifts.iter_mut().flatten() {
                j.rest();
                j.idle(now, &mut updates);
            }
        }

        let feet = [feet[0], feet[1] + if f.on.is_some() { f.above } else { 0.0 }, feet[2]];
        self.update_crates(id, f, &near, feet, &mut shown, &mut updates, &mut gone);

        // Those that set down go last: clients tick entities in the order they came, and the
        // floor has to be up by then.
        if f.rising(now) && f.on.is_some_and(|o| o.air == 0) {
            if std::mem::take(&mut f.fresh)
                && let Some(j) = f.sets.take()
            {
                gone.extend(j.iter().map(|j| j.on));
            }
            self.set_down(f, feet, goes, &mut shown, &mut updates);
        } else {
            f.sets.iter_mut().flatten().for_each(|j| _ = j.turn(j.told, now, &mut updates));
        }

        let moves = near.iter().any(|(s, _)| self.mobs.solids.trail.get(s).is_some_and(|t| t.len() > 1 && t[t.len() - 1].pos != t[t.len() - 2].pos));
        if self.tell_footing(id, f, out, (gone, shown, updates), moves) {
            f.asked.push_back(now);
        }
        // (One that never answers, or never says where it is, does not pile them up.)
        if f.asked.len() > TRAIL {
            f.asked.pop_front();
        }
        if f.pushes.len() > TRAIL {
            f.pushes.pop_front();
        }
        true
    }

    /// Everything of a tick at once, so that a client has all of it or nothing. `ask`: also
    /// when there is nothing to tell, for it is to say when it had seen this tick. Whether it is
    /// asked to.
    fn tell_footing(
        &self,
        id: i32,
        f: &mut Footing,
        mut out: Vec<Event>,
        (gone, shown, updates): (Vec<Crate>, Vec<MobSpawn>, Vec<MobUpdate>),
        ask: bool,
    ) -> bool {
        if !gone.is_empty() {
            // (Before the new ones come, one of which may have its UUID.)
            out.push(Event::MobsHidden(gone.iter().flat_map(|c| [c.id, c.cart]).collect()));
            f.free.extend(gone.iter().map(|c| c.slot));
        }
        if !shown.is_empty() {
            out.push(Event::MobsShown(shown));
        }
        if !updates.is_empty() {
            out.push(Event::MobUpdates(updates.into()));
        }
        let ask = ask || !out.is_empty();
        if ask {
            out.push(Event::Stamp(self.tick as u32));
            self.players[&id].send(Event::Together(out));
        }
        ask
    }

    /// Lift a player with the feet at `feet` by `up`, or nearly: how much the floor may go up.
    /// `speed`: how much that is each tick.
    fn lift(&mut self, f: &mut Footing, up: f64, goes: P3, feet: P3, shown: &mut Vec<MobSpawn>, updates: &mut Vec<MobUpdate>) -> f64 {
        let (now, speed) = (self.tick, goes[1]);
        if up > 0.0 {
            f.rose = Some(now);
        }
        let wanted = f.rising(now);
        // (A bit more than that, to catch up with.)
        let pairs = ((speed * 1.25 / PAIR).ceil() as usize).clamp(READY, PAIRS);
        while f.lifts.len() < pairs {
            let pair = [0, 1].map(|_| {
                let mut j = Jack::new(self.new_crate(f, feet), 3.0, false);
                if wanted {
                    // No time to open it out of their way first.
                    (j.new, j.here, j.away) = (true, Some(now), None);
                    j.on.at = j.place(feet, up.min(FASTEST));
                } else {
                    j.on.at = j.place([feet[0], feet[1] - AWAY, feet[2]], 0.0);
                }
                j.on.show(j.size, true, shown);
                j
            });
            f.lifts.push(pair);
        }
        let mut left = up.min(FASTEST);
        for pair in &mut f.lifts {
            // One of the two opens, for as long as it gets anywhere by that, and the other
            // closes until it can start again. The first pairs do what they can, the others
            // stand by.
            if !pair.iter().any(|j| j.lifts && j.at() < HIGH) {
                let next = pair.iter().position(|j| !j.lifts && !j.new && j.set(now) && j.ready(now));
                (0..2).for_each(|i| pair[i].lifts = next == Some(i));
            }
            for j in pair.iter_mut().filter(|j| !j.new) {
                if j.lifts && wanted {
                    left -= j.lift(left, STEPS, now, updates);
                } else {
                    j.idle(now, updates);
                }
            }
        }
        // The new ones share what is left.
        let mut new = f.lifts.iter().flatten().filter(|j| j.new).count();
        for j in f.lifts.iter_mut().flatten().filter(|j| j.new) {
            left -= j.lift(left / new as f64, NEW_STEPS, now, updates);
            new -= 1;
            j.new = wanted && j.at() < LOW;
        }
        // They go where they are needed in the next tick.
        let total = up.min(FASTEST) - left;
        let next = (left.max(0.0) + speed).clamp(0.0, FASTEST);
        for j in f.lifts.iter_mut().flatten() {
            j.follow(
                [feet[0] + goes[0], feet[1] + total, feet[2] + goes[2]],
                next,
                wanted && (j.lifts || j.new || j.here.is_some() && j.at() == LOW || j.set(now)),
                now,
                updates,
            );
        }
        grain(total - 1.0e-6).max(0.0)
    }

    /// Set a player down by a hair, on the floor.
    fn set_down(&mut self, f: &mut Footing, feet: P3, goes: P3, shown: &mut Vec<MobSpawn>, updates: &mut Vec<MobUpdate>) {
        let (now, rise) = (self.tick, goes[1]);
        if f.sets.is_none() {
            let pair = [0, 1].map(|_| {
                let mut j = Jack::new(self.new_crate(f, feet), SETS, true);
                j.on.at = j.place(feet, rise);
                j.on.show(j.size, true, shown);
                j
            });
            f.sets = Some(pair);
        }
        let pair = f.sets.as_mut().expect("just made");
        let first = pair[1].lifts as usize;
        let mut done = false;
        for i in [first, 1 - first] {
            let j = &mut pair[i];
            let open = j.at();
            j.lifts = !done && if j.lifts { open < 95 } else { open <= 5 };
            let to = if !j.lifts || open < 5 { 5 } else { open + 1 };
            j.turn(to, now, updates);
            j.follow([feet[0] + goes[0], feet[1], feet[2] + goes[2]], rise, true, now, updates);
            done |= j.lifts;
        }
    }
}
