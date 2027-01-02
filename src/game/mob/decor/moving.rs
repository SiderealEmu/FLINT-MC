//! Moving structures: a group of blocks that moves and turns as one (plugin API 0.23), such
//! as a lift's cabin, a drawbridge or a windmill's sails.
//!
//! The server has one entity for the whole group, however many blocks it is made of: a block
//! display that shows nothing itself and keeps the blocks (`Kind::Moving`), saved with the
//! world under `flint:structure`. Its position is the middle of the block the structure
//! turns round. Players' clients have an entity for each block they can see, with
//! numbers of their own (`ids`), which exist nowhere but in what is sent:
//!
//! - Java: block displays riding the structure's own, so that one packet moves them all.
//!   Turning is a transformation for each. Clients are told where the structure will be a
//!   few ticks on and glide there (`LEAD`), so it moves smoothly at any frame rate.
//! - Bedrock: falling blocks that do not fall, until it moves. From then on something unseen
//!   holds each of them up (`bedrock::held`), which is told where it is and how it is turned
//!   (`MobUpdate::Piece`) and glides there. What nothing can hold as it looks (a door), and
//!   the blocks of a very large structure (`HELD_MOST`, but see `bedrock::hull`), stay falling blocks: the client never
//!   moves one, so they are sent anew in short steps (`bedrock::conn::steps`), and never turns
//!   one, so they stand the nearest way that blocks can (`turn::Quarter`).
//!
//! It passes through everything, unless it is made solid: then players and mobs stand on it,
//! run into it and are carried along (`solid`, `sim::structure_solids`). What its blocks hold
//! can be reached and changed (`sim::structure_contents`), and players can click on those that
//! take clicks (`sim::structure_clicks`).

use super::super::data::{Data, Synced, Value};
use super::super::kinds::Kind;
use super::super::track::{MobSpawn, MobUpdate};
use super::super::types_gen::{id, meta};
use super::super::{Mob, slot};
use super::plates::{self, Along, Plate};
use super::solid::Shape;
use crate::bedrock::hull;
use crate::data::blocks::{flag, registry};
use crate::data::java_blocks::is_held_apart;
use crate::data::{behavior, outlines};
use crate::game::ItemStack;
use crate::game::collide;
use crate::game::turn::{self, NO_TURN, Quarter, Quat};
use crate::nbt::{Compound, Tag};
use crate::world::chunk::{state_of, state_tag};
use crate::world::missing;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use uuid::Uuid;

/// The most blocks a structure is made of.
pub const MAX_PARTS: usize = 2048;
/// How many ticks ahead Java clients are told where it will be.
const LEAD: u32 = 5;
/// How far a structure may turn on in one glide (degrees): clients take each block there in
/// a straight line, which cuts the corner of its arc by a hair.
const LEAD_TURN: f64 = 15.0;
/// Bedrock connections are told where the blocks are every this many ticks.
const BEDROCK_EVERY: u32 = 2;
/// Bedrock clients glide the blocks of structures of up to so many that can be seen, or of so many
/// whole pieces for who sees these (`bedrock::hull`): each is a creature to them.
const HELD_MOST: usize = 600;
/// How far players see the blocks (Java's view range: 1 is 64 blocks). The entity is
/// tracked for 160.
const VIEW_RANGE: f32 = 2.5;
/// Where the save keeps it.
const KEY: &str = "flint:structure";

/// One block of a structure.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// Its place before any turn, counted from the block the structure turns round.
    pub at: [i32; 3],
    pub state: u16,
    /// What the block held where it was picked up (its block entity, without place and id).
    pub data: Option<Box<Compound>>,
    /// The block as it was saved, when its plugin is not here: `state` stands in for it.
    pub was: Option<Box<Tag>>,
    /// Whether players can click on it (`Moving::all_click`: on all of them).
    pub click: bool,
}

impl Part {
    /// A block that holds nothing.
    pub fn new(at: [i32; 3], state: u16) -> Part {
        Part { at, state, data: None, was: None, click: false }
    }
}

/// What a structure is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Still,
    /// On and on: so many blocks and degrees each tick.
    Drive {
        velocity: [f64; 3],
        axis: [f64; 3],
        degrees: f64,
    },
    /// Evenly to a place and a turn, there in `left` ticks.
    Glide {
        to: [f64; 3],
        turn: Quat,
        left: u32,
    },
}

/// How a block goes together with others like it, for the clients that draw them so
/// (`bedrock::hull`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Joined {
    #[default]
    Not,
    /// A part of a plate, whose first block says what is to be drawn.
    Under,
    /// The first block (the lowest each way) of a plate that goes so far along the axes.
    First([u8; 3]),
    /// The first of a row of fences, and what that is joined to beyond its ends (`hull::links`).
    Fences { size: [u8; 3], ends: u8 },
    /// One that nobody sees (a barrier): plugins lay floors and walls of these. Bedrock clients only have
    /// those close to their player.
    Unseen,
}

/// How Bedrock shows an entity of a structure (`Synced::piece`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Piece {
    /// The structure's own entity: not at all.
    Middle,
    /// One of its blocks: as this state, the middle of its bottom this far from where the
    /// structure's own entity is said to be. `tall`: how high it is to stand on (0: it is
    /// not solid). `many`: the structure is too large for its blocks to be held (`HELD_MOST`);
    /// `gathered`: but not for clients that see whole pieces.
    Block {
        state: u16,
        at: [f32; 3],
        tall: f32,
        #[serde(default)]
        many: bool,
        #[serde(default)]
        gathered: bool,
        #[serde(default)]
        joined: Joined,
    },
    /// The same once something holds it for a client (`bedrock::mobs`), which has been told
    /// where that stands.
    Held { state: u16, at: [f32; 3], tall: f32 },
}

#[derive(Clone, Debug)]
pub struct Moving {
    pub parts: Vec<Part>,
    pub turn: Quat,
    pub motion: Motion,
    /// Players can click on every part.
    pub all_click: bool,
    /// What players and mobs stand on and run into (none: they go through it).
    solid: Option<Arc<Shape>>,
    /// Hoppers of the world and the like reach what its blocks hold.
    pub hoppers: bool,
    /// Goes up whenever it moves, turns or changes.
    pub version: u64,
    /// The parts by their place.
    places: BTreeMap<[i32; 3], u16>,
    /// The lowest and the highest place there is a part at, each way (or a bit further).
    room: [[i32; 3]; 2],
    /// The parts players can see, as indexes: not those shut in by others.
    drawn: Vec<u16>,
    /// What players were told those are: they have an entity for each, in this order.
    shown: Vec<([i32; 3], u16)>,
    /// The numbers of those entities (none: they follow the structure's own).
    ids: Vec<i32>,
    /// Which of the drawn parts Bedrock clients can be shown together, if any are, and for each
    /// of these parts what it is of a plate.
    joins: bool,
    plates: Vec<Plate>,
    joined: Vec<Joined>,
    /// Whether these and the blocks by themselves are few enough to glide (`HELD_MOST`).
    gathered: bool,
    /// Whether the blocks that can be seen are too many for each to glide.
    many: bool,
    /// Parts came, went or changed since `drawn` was worked out.
    changed: bool,
    /// Where Java clients are told it is going to be, and in how many ticks they are told
    /// again.
    lead: [f64; 3],
    lead_turn: Quat,
    due: u32,
    /// The light each drawn part is shown in, as Java packs it.
    light: Vec<i32>,
    /// Ticks it has been in the world.
    age: u32,
    // What the viewers have yet to hear.
    turned: bool,
    relit: Vec<u16>,
    restated: Vec<u16>,
    flown: bool,
}

/// Where a line meets a structure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Met {
    pub at: [i32; 3],
    /// The side of the block, before any turn: down, up, north, south, west, east.
    pub face: u8,
    /// How far along the line, 0 to 1.
    pub t: f64,
}

/// The boxes of a block that stop what flies into it, from its low corner.
pub fn bodies(p: &Part) -> impl Iterator<Item = [f64; 6]> + use<> {
    // (Powder snow lets things in.)
    let soft = registry().info(p.state).has(flag::SHAPE_BY_ENTITY) && registry().block_of(p.state).name == "powder_snow";
    let boxes = if soft { &[][..] } else { collide::shape_at(p.state, p.at) };
    boxes.iter().map(|b| b.map(|v| v as f64))
}

pub fn of(m: &Mob) -> Option<&Moving> {
    match &m.kind {
        Kind::Moving(s) => Some(s),
        _ => None,
    }
}

pub fn of_mut(m: &mut Mob) -> Option<&mut Moving> {
    match &mut m.kind {
        Kind::Moving(s) => Some(s),
        _ => None,
    }
}

/// How many client entities a structure needs beside its own (0 for anything else).
pub fn parts(m: &Mob) -> i32 {
    of(m).map_or(0, |s| s.drawn.len() as i32)
}

/// Make a block display (new, or just read) a structure of these blocks.
pub fn become_structure(m: &mut Mob, parts: Vec<Part>, turn: Quat, motion: Motion) {
    let drawn = visible(&parts);
    m.data.set_int(meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, LEAD as i32);
    m.data.set_piece(Piece::Middle);
    m.kind = Kind::Moving(Box::new(Moving {
        light: vec![-1; drawn.len()],
        shown: drawn.iter().map(|&i| (parts[i as usize].at, parts[i as usize].state)).collect(),
        places: parts.iter().enumerate().map(|(i, p)| (p.at, i as u16)).collect(),
        room: room(&parts),
        ids: Vec::new(),
        joins: false,
        plates: Vec::new(),
        joined: Vec::new(),
        gathered: false,
        many: false,
        changed: false,
        all_click: false,
        solid: None,
        hoppers: false,
        version: 0,
        parts,
        turn,
        motion,
        drawn,
        lead: m.pos,
        lead_turn: turn,
        due: 0,
        age: 0,
        turned: false,
        relit: Vec::new(),
        restated: Vec::new(),
        flown: false,
    }));
    if let Some(s) = of_mut(m) {
        s.joins = hull::offered();
        s.lay_plates();
    }
}

/// Let Bedrock clients be shown its blocks in whole plates, where they can be.
#[cfg(test)]
fn join(m: &mut Mob) {
    if let Some(s) = of_mut(m) {
        s.joins = true;
        s.lay_plates();
    }
}

/// Whether a block can be stood on, but not seen.
fn is_unseen(state: u16) -> bool {
    matches!(registry().block_of(state).name, "barrier" | "light" | "structure_void")
}

fn room(parts: &[Part]) -> [[i32; 3]; 2] {
    let end = |high: bool, i: usize| {
        let all = parts.iter().map(|p| p.at[i]);
        if high { all.max() } else { all.min() }.unwrap_or(0)
    };
    [false, true].map(|high| [0, 1, 2].map(|i| end(high, i)))
}

/// The parts that are not shut in on all six sides by blocks nothing shows through.
fn visible(parts: &[Part]) -> Vec<u16> {
    let solid: BTreeSet<[i32; 3]> = parts.iter().filter(|p| behavior::solid_render(p.state)).map(|p| p.at).collect();
    let shut_in = |[x, y, z]: [i32; 3]| super::STEP.iter().all(|s| solid.contains(&[x + s[0], y + s[1], z + s[2]]));
    (0..parts.len()).filter(|&i| !behavior::air(parts[i].state) && !shut_in(parts[i].at)).map(|i| i as u16).collect()
}

/// The new motion of a structure, from the next tick on.
pub fn set_motion(m: &mut Mob, motion: Motion) {
    if let Some(s) = of_mut(m) {
        s.motion = motion;
        s.due = 0;
    }
}

/// Put a structure somewhere else at once, standing still.
pub fn put(m: &mut Mob, pos: [f64; 3], turn: Quat) {
    m.pos = pos;
    m.old_pos = pos;
    if let Some(s) = of_mut(m) {
        (s.turn, s.motion, s.flown) = (turn, Motion::Still, true);
        s.version += 1;
    }
}

/// What of a structure players see that they did not, after its blocks changed.
#[derive(Debug, PartialEq)]
pub struct Settled {
    /// The client entities whose blocks are gone.
    pub gone: Vec<i32>,
    /// Which of the drawn parts have none yet (`number`, `show_parts`).
    pub new: Vec<usize>,
}

/// Look again at which blocks players can see, after blocks came, went or changed. Where those
/// are others than before: which entities go, and which parts need new ones. (The others stay as
/// they are: a hole shot in a ship is not to build all of her anew on every client.)
pub fn settle(m: &mut Mob) -> Option<Settled> {
    let had = ids(m);
    let s = of_mut(m).filter(|s| s.changed)?;
    s.changed = false;
    (s.drawn, s.room) = (visible(&s.parts), room(&s.parts));
    s.solid = s.solid.is_some().then(|| s.shape());
    let (was_way, joined) = ((s.many, s.gathered), std::mem::take(&mut s.joined));
    s.lay_plates();
    let now: Vec<([i32; 3], u16)> = s.drawn.iter().map(|&i| &s.parts[i as usize]).map(|p| (p.at, p.state)).collect();
    let was = std::mem::replace(&mut s.shown, now);
    // Bedrock clients are shown the blocks of a very large structure in another way.
    let other_way = was_way != (s.many, s.gathered);
    let mut left: BTreeMap<[i32; 3], usize> = was.iter().enumerate().map(|(n, p)| (p.0, n)).collect();
    let (light, relit, restated) = (std::mem::take(&mut s.light), std::mem::take(&mut s.relit), std::mem::take(&mut s.restated));
    let mut new = Vec::new();
    s.ids = Vec::with_capacity(s.shown.len());
    for (n, (at, state)) in s.shown.iter().enumerate() {
        let old = left.get(at).copied().filter(|&o| !other_way && is_held_apart(was[o].1) == is_held_apart(*state));
        let Some(old) = old else {
            new.push(n);
            s.ids.push(0);
            s.light.push(-1);
            continue;
        };
        left.remove(at);
        s.ids.push(had[old]);
        s.light.push(light[old]);
        if relit.contains(&(old as u16)) {
            s.relit.push(n as u16);
        }
        if was[old].1 != *state || joined[old] != s.joined[n] || restated.contains(&(old as u16)) {
            s.restated.push(n as u16);
        }
    }
    let gone: Vec<i32> = left.into_values().map(|n| had[n]).collect();
    (!gone.is_empty() || !new.is_empty()).then_some(Settled { gone, new })
}

/// The numbers of the entities for the parts that had none.
pub fn number(m: &mut Mob, new: &[usize], ids: impl IntoIterator<Item = i32>) {
    if let Some(s) = of_mut(m) {
        new.iter().zip(ids).for_each(|(&n, id)| s.ids[n] = id);
    }
}

impl Moving {
    pub fn part(&self, at: [i32; 3]) -> Option<&Part> {
        self.places.get(&at).map(|&i| &self.parts[i as usize])
    }

    /// A part, to change what it holds. (`set_part` changes the block itself.)
    pub fn part_mut(&mut self, at: [i32; 3]) -> Option<&mut Part> {
        self.places.get(&at).map(|&i| &mut self.parts[i as usize])
    }

    /// Put a block in a place, where there was one or not. What it holds is the caller's to
    /// look after.
    pub fn set_part(&mut self, at: [i32; 3], state: u16) -> &mut Part {
        let next = self.parts.len();
        let i = *self.places.entry(at).or_insert(next as u16) as usize;
        if i == next {
            self.parts.push(Part::new(at, state));
            let [low, high] = self.room;
            self.room = [[0, 1, 2].map(|i| low[i].min(at[i])), [0, 1, 2].map(|i| high[i].max(at[i]))];
        }
        (self.changed, self.version) = (true, self.version + 1);
        let p = &mut self.parts[i];
        (p.state, p.was) = (state, None);
        p
    }

    /// Take a block away; false when there was none.
    pub fn take_part(&mut self, at: [i32; 3]) -> bool {
        let Some(i) = self.places.remove(&at) else { return false };
        self.parts.swap_remove(i as usize);
        if let Some(p) = self.parts.get(i as usize) {
            self.places.insert(p.at, i);
        }
        (self.changed, self.version) = (true, self.version + 1);
        true
    }

    /// Which blocks players can click on: all of them, or those at these places.
    pub fn set_clicks(&mut self, all: bool, these: &BTreeSet<[i32; 3]>) {
        self.all_click = all;
        for p in &mut self.parts {
            p.click = these.contains(&p.at);
        }
        self.version += 1;
    }

    /// What of it players and mobs stand on and run into.
    pub fn solid(&self) -> Option<&Arc<Shape>> {
        self.solid.as_ref()
    }

    /// Let players and mobs stand on it and run into it, or not.
    pub fn set_solid(&mut self, solid: bool) {
        if solid != self.solid.is_some() {
            self.solid = solid.then(|| self.shape());
            self.version += 1;
            // (Bedrock clients have it with the blocks.)
            self.restated = (0..self.drawn.len() as u16).collect();
        }
    }

    fn shape(&self) -> Arc<Shape> {
        // (What is shut in by other blocks is nothing to run into.)
        Arc::new(Shape::new(self.drawn.iter().map(|&i| &self.parts[i as usize]).map(|p| (p.at, p.state))))
    }

    /// Work out which of the drawn blocks go together. The plates that are still whole stay: what
    /// is hit of a ship is not to change all of her.
    fn lay_plates(&mut self) {
        let blocks = self.drawn.iter().map(|&i| &self.parts[i as usize]).filter(|_| self.joins);
        let mut left: HashMap<[i32; 3], (u16, Along)> = blocks.filter_map(|p| Some((p.at, hull::alike(p.state)?))).collect();
        // (A row draws a bar between any two of its fences. Those that stand side by side without one stay alone.)
        let apart = |at: &[i32; 3], &(state, along): &(u16, Along)| {
            let Along::Line(axis @ (0 | 2)) = along else { return false };
            let links = |at: [i32; 3]| self.part(at).map_or(0, |p| hull::links(p.state));
            let (low, high) = (1 << axis, 2 << axis);
            [(-1, low, high), (1, high, low)].into_iter().any(|(step, mine, its)| {
                let mut next = *at;
                next[axis] += step;
                left.get(&next).is_some_and(|n| n.0 == state) && (links(*at) & mine == 0 || links(next) & its == 0)
            })
        };
        let apart: Vec<[i32; 3]> = left.iter().filter(|(at, l)| hull::links(l.0) != 0 && apart(at, l)).map(|(at, _)| *at).collect();
        apart.iter().for_each(|at| _ = left.remove(at));
        self.plates.retain(|p| p.cells().all(|c| left.get(&c).is_some_and(|l| l.0 == p.state)));
        self.plates.iter().flat_map(Plate::cells).for_each(|c| _ = left.remove(&c));
        self.plates.extend(plates::lay(left));
        let mut all: HashMap<[i32; 3], Joined> = self.plates.iter().flat_map(Plate::cells).map(|c| (c, Joined::Under)).collect();
        all.extend(self.plates.iter().map(|p| (p.from, self.first(p))));
        let alone = |p: &Part| if is_unseen(p.state) { Joined::Unseen } else { Joined::Not };
        self.joined = self.drawn.iter().map(|&i| &self.parts[i as usize]).map(|p| all.get(&p.at).copied().unwrap_or_else(|| alone(p))).collect();
        let pieces = self.plates.len() + self.joined.iter().filter(|j| **j == Joined::Not).count();
        self.gathered = self.joins && pieces <= HELD_MOST;
        self.many = self.joined.iter().filter(|j| **j != Joined::Unseen).count() > HELD_MOST;
    }

    /// What the first block of a plate is told to be.
    fn first(&self, p: &Plate) -> Joined {
        let links = |at: Option<[i32; 3]>| at.and_then(|at| self.part(at)).map_or(0, |p| hull::links(p.state));
        let (low, high) = (links(p.cells().next()), links(p.cells().last()));
        if low | high == 0 {
            return Joined::First(p.size);
        }
        // (A single one is taken for a part of a row along x if it is joined to something there.)
        let ends = if p.size[2] > 1 || p.size[0] == 1 && low & 3 == 0 { low & 4 | high & 8 } else { low & 1 | high & 2 };
        Joined::Fences { size: p.size, ends }
    }

    /// It was made in this tick or so: players may not have it yet.
    pub fn is_new(&self) -> bool {
        self.age < 2
    }

    pub fn takes_clicks(&self) -> bool {
        self.all_click || self.parts.iter().any(|p| p.click)
    }

    /// How far any corner of a block of it is from its middle, at most.
    pub fn radius(&self) -> f64 {
        let [low, high] = self.room;
        (0..3).map(|i| (low[i].abs().max(high[i].abs()) as f64 + 0.5).powi(2)).sum::<f64>().sqrt()
    }

    /// Where a point of the structure is in the world: as it was before any turn, counted from
    /// the middle of the block at 0 0 0, which is at `pos`.
    pub fn out(&self, pos: [f64; 3], p: [f64; 3]) -> [f64; 3] {
        let t = turn::turned(self.turn, p);
        [0, 1, 2].map(|i| pos[i] + t[i])
    }

    /// The other way round: which point of the structure is at a place in the world.
    pub fn inside(&self, pos: [f64; 3], p: [f64; 3]) -> [f64; 3] {
        turn::turned(turn::undone(self.turn), [0, 1, 2].map(|i| p[i] - pos[i]))
    }

    /// The first block, by its outline, on the line between two points of the world. (Not one
    /// the line starts in: players can stand in a structure.)
    pub fn first_on_line(&self, pos: [f64; 3], from: [f64; 3], to: [f64; 3]) -> Option<Met> {
        self.first_met(self.inside(pos, from), self.inside(pos, to), |p| outlines::boxes(p.state, p.at))
    }

    /// The first block that stops something small that flies from one point of the world to
    /// another in the next tick, while the structure goes on its way, and the point it stops
    /// at in the structure.
    pub fn stops(&self, pos: [f64; 3], from: [f64; 3], to: [f64; 3]) -> Option<(Met, [f64; 3])> {
        let (then, turn) = self.ahead(pos, 1);
        let a = self.inside(pos, from);
        let b = turn::turned(turn::undone(turn), [0, 1, 2].map(|i| to[i] - then[i]));
        let met = self.first_met(a, b, |p| bodies(p))?;
        Some((met, [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * met.t)))
    }

    /// Where a point of the structure is going to be in the world when the next tick is over.
    pub fn soon(&self, pos: [f64; 3], p: [f64; 3]) -> [f64; 3] {
        let (then, turn) = self.ahead(pos, 1);
        let t = turn::turned(turn, p);
        [0, 1, 2].map(|i| then[i] + t[i])
    }

    /// How it is going to be turned then.
    pub fn soon_turned(&self) -> Quat {
        self.ahead([0.0; 3], 1).1
    }

    /// The first block on the line between two points of the structure of which a box is met.
    fn first_met<B: Iterator<Item = [f64; 6]>>(&self, from: [f64; 3], to: [f64; 3], boxes: impl Fn(&Part) -> B) -> Option<Met> {
        // With the low corner of the block at 0 0 0 at 0 0 0.
        let [a, b] = [from, to].map(|p| p.map(|v| v + 0.5));
        let d = [0, 1, 2].map(|i| b[i] - a[i]);
        let [low, high] = self.room;
        let all: [f64; 6] = std::array::from_fn(|i| if i < 3 { low[i] as f64 } else { high[i - 3] as f64 + 1.0 });
        // Only the part of the line that is anywhere near it.
        let (start, end) = turn::through(all, a, d)?;
        let (start, end) = (start.max(0.0), end.min(1.0));
        let mut cell = [0, 1, 2].map(|i| ((a[i] + d[i] * start).floor() as i32).clamp(low[i], high[i]));
        let step = d.map(|v| if v > 0.0 { 1 } else { -1 });
        loop {
            if let Some(p) = self.part(cell) {
                let met = boxes(p).filter_map(|b| {
                    let b = std::array::from_fn(|i| b[i] + cell[i % 3] as f64);
                    let (t, _) = turn::through(b, a, d)?;
                    (0.0..=1.0).contains(&t).then(|| (t, turn::side_met(b, a, d)))
                });
                if let Some((t, face)) = met.min_by(|x, y| x.0.total_cmp(&y.0)) {
                    return Some(Met { at: p.at, face, t });
                }
            }
            // On to the cell the line goes into next.
            let next = |i: usize| if d[i] == 0.0 { f64::INFINITY } else { ((cell[i] + (step[i] > 0) as i32) as f64 - a[i]) / d[i] };
            let i = (0..3).min_by(|&x, &y| next(x).total_cmp(&next(y))).unwrap_or(0);
            if next(i) > end {
                return None;
            }
            cell[i] += step[i];
            if !(low[i]..=high[i]).contains(&cell[i]) {
                return None;
            }
        }
    }

    /// Where it will be in `n` ticks if nothing changes.
    fn ahead(&self, pos: [f64; 3], n: u32) -> ([f64; 3], Quat) {
        match self.motion {
            Motion::Still => (pos, self.turn),
            Motion::Drive { velocity, axis, degrees } => {
                let on = turn::about(axis, degrees * n as f64).unwrap_or(NO_TURN);
                ([0, 1, 2].map(|i| pos[i] + velocity[i] * n as f64), turn::then(self.turn, on))
            }
            Motion::Glide { to, turn, left } if n >= left => (to, turn),
            Motion::Glide { to, turn, left } => {
                let t = n as f64 / left as f64;
                ([0, 1, 2].map(|i| pos[i] + (to[i] - pos[i]) * t), turn::between(self.turn, turn, t))
            }
        }
    }

    /// How many ticks ahead Java clients are told: fewer when it turns fast.
    fn lead_ticks(&self) -> u32 {
        let speed = match self.motion {
            Motion::Still => 0.0,
            Motion::Drive { degrees, .. } => degrees.abs(),
            Motion::Glide { turn, left, .. } => turn::apart(self.turn, turn) / left.max(1) as f64,
        };
        if speed * LEAD as f64 <= LEAD_TURN { LEAD } else { ((LEAD_TURN / speed) as u32).max(1) }
    }

    /// The middle of a part, from the middle of the structure.
    fn middle(&self, part: &Part, t: Quat) -> [f64; 3] {
        turn::turned(t, part.at.map(|v| v as f64))
    }

    /// Where Bedrock's falling block for a part stands: the middle of its bottom.
    fn bottom(&self, part: &Part, t: Quat) -> [f64; 3] {
        let [x, y, z] = self.middle(part, t);
        [x, y - 0.5, z]
    }

    /// The entity data of the `n`th drawn part.
    fn data(&self, n: usize) -> Arc<Synced> {
        let p = &self.parts[self.drawn[n] as usize];
        let mut d = Data::new(id::BLOCK_DISPLAY);
        super::display::define(&mut d, id::BLOCK_DISPLAY);
        d.set(meta::BLOCK_DISPLAY_BLOCK_STATE, Value::State(p.state));
        d.set_apart(is_held_apart(p.state));
        // A block display draws its block from the corner.
        let corner = turn::turned(self.lead_turn, p.at.map(|v| v as f64 - 0.5));
        d.set(meta::DISPLAY_TRANSLATION, Value::Vec3(corner.map(|v| v as f32)));
        d.set(meta::DISPLAY_LEFT_ROTATION, Value::Quat(self.lead_turn.map(|v| v as f32)));
        d.set_int(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, self.lead_ticks() as i32);
        d.force(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, Value::Int(0));
        d.set_int(meta::DISPLAY_BRIGHTNESS_OVERRIDE, self.light[n]);
        d.set_float(meta::DISPLAY_VIEW_RANGE, VIEW_RANGE);
        let state = turn::turn_state(p.state, Quarter::nearest(self.lead_turn));
        let tall = self.solid.as_ref().map_or(0.0, |s| s.tall(p.at));
        let gathered = self.gathered;
        d.set_piece(Piece::Block { state, at: self.bottom(p, self.lead_turn).map(|v| v as f32), tall, many: self.many, gathered, joined: self.joined[n] });
        d.snapshot()
    }

    /// The blocks as they stand on the grid now: how far from the middle one, and as what.
    pub fn on_grid(&self) -> Vec<([i32; 3], u16)> {
        let q = Quarter::nearest(self.turn);
        self.parts.iter().map(|p| (q.apply(p.at), turn::turn_state(p.state, q))).collect()
    }
}

/// Where the blocks of it that players can see stand in the world, as near as blocks can stand
/// to where they are now.
pub fn seen_on_grid(m: &Mob) -> Vec<([i32; 3], u16)> {
    let Some(s) = of(m) else { return Vec::new() };
    let q = Quarter::nearest(s.turn);
    let middle = m.pos.map(|c| c.floor() as i32);
    let place = |p: &Part| {
        let at = q.apply(p.at);
        ([0, 1, 2].map(|i| middle[i] + at[i]), turn::turn_state(p.state, q))
    };
    s.drawn.iter().map(|&i| place(&s.parts[i as usize])).collect()
}

/// Whether the blocks of a structure are where `seen_on_grid` has them.
pub fn stands_on_grid(m: &Mob) -> bool {
    let Some(s) = of(m) else { return false };
    let close = |a: f64, b: f64| (a - b).abs() < 1e-3;
    let q = Quarter::nearest(s.turn);
    let straight = [[1, 0, 0], [0, 1, 0]].into_iter().all(|way: [i32; 3]| {
        let (is, would_be) = (turn::turned(s.turn, way.map(f64::from)), q.apply(way));
        (0..3).all(|i| close(is[i], would_be[i] as f64))
    });
    straight && m.pos.iter().all(|c| close(c - c.floor(), 0.5))
}

/// Where a structure is going to be next tick, for the caller to see whether it can.
pub fn next_pos(m: &Mob) -> [f64; 3] {
    of(m).map_or(m.pos, |s| s.ahead(m.pos, 1).0)
}

/// Whether that is farther for one tick than any structure is driven (`drive-structure`): only a
/// plugin that sends it to a place can have it go so fast.
pub fn rushes(from: [f64; 3], to: [f64; 3]) -> bool {
    [0, 1, 2].iter().any(|&i| (to[i] - from[i]).abs() > 10.5)
}

/// Move a structure one tick on; `go`: it can go on, else it waits where it is. True when it
/// has just got to where it was sent.
pub fn tick(m: &mut Mob, go: bool) -> bool {
    let pos = m.pos;
    let Some(s) = of_mut(m) else { return false };
    let mut arrived = false;
    let mut now = pos;
    if go && s.motion != Motion::Still {
        (now, s.turn) = s.ahead(pos, 1);
        s.flown = true;
        s.version += 1;
        if let Motion::Glide { left, .. } = &mut s.motion {
            *left = left.saturating_sub(1);
            if *left == 0 {
                s.motion = Motion::Still;
                arrived = true;
            }
        }
    }
    if !go || s.motion == Motion::Still {
        s.due = 0;
        s.look_to(now, s.turn);
    } else {
        if s.due == 0 {
            let (p, t) = s.ahead(now, s.lead_ticks());
            s.look_to(p, t);
            s.due = s.lead_ticks();
        }
        s.due -= 1;
    }
    s.age = s.age.wrapping_add(1);
    m.old_pos = pos;
    m.pos = now;
    arrived
}

impl Moving {
    fn look_to(&mut self, pos: [f64; 3], turn: Quat) {
        if turn::apart(self.lead_turn, turn) > 1e-3 {
            self.turned = true;
            self.lead_turn = turn;
        }
        self.lead = pos;
    }
}

/// Whether the light on a structure is to be looked at again this tick: when its clients are
/// told to move it on, and every second.
pub fn wants_light(m: &Mob) -> bool {
    of(m).is_some_and(|s| s.turned || s.age % 20 == 1 || s.lead != m.tracker.base)
}

/// Look at the light on each part (`light`: block and sky light at a block, as Java packs
/// it).
pub fn relight(m: &mut Mob, light: impl Fn([i32; 3]) -> i32) {
    let Some(s) = of_mut(m) else { return };
    for n in 0..s.drawn.len() {
        let p = s.middle(&s.parts[s.drawn[n] as usize], s.lead_turn);
        let l = light([0, 1, 2].map(|i| (s.lead[i] + p[i]).floor() as i32));
        if l != s.light[n] {
            s.light[n] = l;
            s.relit.push(n as u16);
        }
    }
}

// ---------- what players are sent ----------

/// The place of the block that one of a structure's client entities shows.
pub fn block_shown(m: &Mob, entity: i32) -> Option<[i32; 3]> {
    let s = of(m)?;
    let n = if s.ids.is_empty() { entity.checked_sub(m.id + 1)? as usize } else { s.ids.iter().position(|&id| id == entity)? };
    s.shown.get(n).map(|p| p.0)
}

/// The ids of a structure's client entities, in the order of its drawn parts.
pub fn ids(m: &Mob) -> Vec<i32> {
    match of(m) {
        Some(s) if !s.ids.is_empty() => s.ids.clone(),
        _ => (m.id + 1..m.id + 1 + parts(m)).collect(),
    }
}

/// Its passengers as Java clients have them: its riders, then its blocks.
fn riders(m: &Mob) -> Vec<i32> {
    [&m.passengers[..], &ids(m)].concat()
}

/// The spawns of a structure's blocks for a new viewer (after the structure's own).
pub fn show_parts(m: &Mob, out: &mut Vec<MobSpawn>) {
    let all: Vec<usize> = (0..parts(m) as usize).collect();
    show_some(m, &all, out);
}

/// The spawns of these of its drawn parts.
pub fn show_some(m: &Mob, which: &[usize], out: &mut Vec<MobSpawn>) {
    let Some(s) = of(m) else { return };
    let ids = ids(m);
    for &n in which {
        out.push(MobSpawn {
            id: ids[n],
            // Made from the structure's own, so that no two entities share one.
            uuid: Uuid::from_u128(m.uuid.as_u128() ^ (ids[n] as u32 as u128) << 64),
            ty: m.ty,
            // (See `mob::body::show`.)
            pos: m.pos,
            vel: [0.0; 3],
            told_vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            body_yaw: 0.0,
            on_ground: false,
            data: s.data(n),
            attrs: Vec::new(),
            equipment: Box::new([const { ItemStack::EMPTY }; slot::COUNT]),
            vehicle: Some(m.id),
            passengers: Vec::new(),
            seats: Vec::new(),
            // (Told once, with the last of them.)
            vehicle_passengers: if which.last() == Some(&n) { riders(m).into() } else { Default::default() },
            vehicle_seats: Default::default(),
            health: 0.0,
            max_health: 0.0,
            baby: false,
            spawn_data: 0,
            leash: None,
            instead: None,
        });
    }
}

/// Where the structure's own entity is said to be.
pub fn lead(m: &Mob) -> Option<[f64; 3]> {
    of(m).map(|s| s.lead)
}

/// Its passengers changed: the list Java clients get.
pub fn passengers(m: &Mob) -> Vec<i32> {
    riders(m)
}

const TURN: u64 = 1 << meta::DISPLAY_TRANSLATION
    | 1 << meta::DISPLAY_LEFT_ROTATION
    | 1 << meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION
    | 1 << meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS;
const LIGHT: u64 = 1 << meta::DISPLAY_BRIGHTNESS_OVERRIDE;
const STATE: u64 = 1 << meta::BLOCK_DISPLAY_BLOCK_STATE;

/// What the viewers of a structure's blocks need to hear this tick.
pub fn changes(m: &mut Mob, out: &mut Vec<MobUpdate>) {
    let (ids, pos) = (ids(m), m.pos);
    let Some(s) = of_mut(m) else { return };
    let (turned, relit, restated) = (std::mem::take(&mut s.turned), std::mem::take(&mut s.relit), std::mem::take(&mut s.restated));
    if turned || !relit.is_empty() || !restated.is_empty() {
        let mut dirty = vec![if turned { TURN } else { 0 }; s.drawn.len()];
        relit.iter().for_each(|&n| dirty[n as usize] |= LIGHT);
        // (A client that is told of another block while it turns it starts that turn anew.)
        let state = if s.motion == Motion::Still { STATE } else { STATE | TURN };
        restated.iter().for_each(|&n| dirty[n as usize] |= state);
        for (n, dirty) in dirty.into_iter().enumerate().filter(|(_, d)| *d != 0) {
            out.push(MobUpdate::Data { id: ids[n], data: s.data(n), dirty, health: 0.0, max_health: 0.0 });
        }
    }
    // (What players stand on goes with them.)
    let small = s.drawn.len() <= 100;
    if s.flown && (s.motion == Motion::Still || s.age % BEDROCK_EVERY == 0 || s.solid.is_some() && small) {
        s.flown = false;
        let held = !s.many || s.gathered;
        let turn = s.turn.map(|v| v as f32);
        for n in 0..s.drawn.len() {
            let (id, p) = (ids[n], s.bottom(&s.parts[s.drawn[n] as usize], s.turn));
            let pos = [0, 1, 2].map(|i| pos[i] + p[i]);
            out.push(if held || s.joined[n] == Joined::Unseen { MobUpdate::Piece { id, pos, turn } } else { MobUpdate::Flight { id, pos, yaw: 0.0, pitch: 0.0 } });
        }
    }
}

// ---------- the save ----------

fn doubles(v: &[f64]) -> Tag {
    Tag::List(6, v.iter().map(|&x| Tag::Double(x)).collect())
}

fn read_doubles<const N: usize>(c: &Compound, k: &str) -> Option<[f64; N]> {
    let Some(Tag::List(_, l)) = c.get(k) else { return None };
    let v: Vec<f64> = l.iter().filter_map(Tag::as_f64).filter(|x| x.is_finite()).collect();
    v.try_into().ok()
}

pub fn save(m: &Mob, c: &mut Compound) {
    let Some(s) = of(m) else { return };
    let mut o = Compound::new();
    let part = |p: &Part| {
        let mut o = Compound::new();
        o.insert("at", Tag::IntArray(p.at.to_vec()));
        o.insert("block", p.was.as_deref().cloned().unwrap_or_else(|| state_tag(p.state)));
        if let Some(d) = &p.data {
            o.insert("data", Tag::Compound((**d).clone()));
        }
        if p.click {
            o.insert("click", Tag::Byte(1));
        }
        Tag::Compound(o)
    };
    o.insert("blocks", Tag::List(10, s.parts.iter().map(part).collect()));
    o.insert("turn", doubles(&s.turn));
    if s.all_click {
        o.insert("all_click", Tag::Byte(1));
    }
    if s.solid.is_some() {
        o.insert("solid", Tag::Byte(1));
    }
    if s.hoppers {
        o.insert("hoppers", Tag::Byte(1));
    }
    match s.motion {
        Motion::Still => {}
        Motion::Drive { velocity, axis, degrees } => {
            o.insert("velocity", doubles(&velocity));
            o.insert("axis", doubles(&axis));
            o.insert("degrees", Tag::Double(degrees));
        }
        Motion::Glide { to, turn, left } => {
            o.insert("to", doubles(&to));
            o.insert("to_turn", doubles(&turn));
            o.insert("ticks", Tag::Int(left as i32));
        }
    }
    c.insert(KEY, Tag::Compound(o));
}

/// Make a block display that was just read a structure, if it was one when it was saved.
pub fn load(m: &mut Mob, c: &Compound) {
    let Some(o) = c.compound(KEY) else { return };
    let part = |t: &Tag| {
        let o = t.as_compound()?;
        let Some(Tag::IntArray(at)) = o.get("at") else { return None };
        // (A block that is not known any more is left out, but not one of a plugin that is
        // missing.)
        let block = o.get("block")?;
        let was = (state_of(block).is_none() && missing::stranger(block).is_some()).then(|| Box::new(block.clone()));
        let state = if was.is_some() { missing::STAND_IN } else { state_of(block).unwrap_or(0) };
        if behavior::air(state) {
            return None;
        }
        let click = o.flag("click");
        Some(Part { at: at.as_slice().try_into().ok()?, state, data: o.compound("data").map(|d| Box::new(d.clone())), was, click })
    };
    let Some(Tag::List(_, blocks)) = o.get("blocks") else { return };
    let parts: Vec<Part> = blocks.iter().filter_map(part).take(MAX_PARTS).collect();
    if parts.is_empty() {
        return;
    }
    let motion = if let (Some(velocity), Some(axis)) = (read_doubles(o, "velocity"), read_doubles(o, "axis")) {
        Motion::Drive { velocity, axis, degrees: o.get("degrees").and_then(Tag::as_f64).unwrap_or(0.0) }
    } else if let (Some(to), Some(turn), Some(left)) = (read_doubles(o, "to"), read_doubles(o, "to_turn"), o.int("ticks")) {
        Motion::Glide { to, turn: turn::normal(turn), left: left.clamp(1, i32::MAX as i64) as u32 }
    } else {
        Motion::Still
    };
    become_structure(m, parts, turn::normal(read_doubles(o, "turn").unwrap_or(NO_TURN)), motion);
    if let Some(s) = of_mut(m) {
        s.all_click = o.flag("all_click");
        s.set_solid(o.flag("solid"));
        s.hoppers = o.flag("hoppers");
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::SpawnReason;
    use super::super::super::track;
    use super::*;

    fn block(name: &str) -> u16 {
        crate::data::blocks::registry().block(name).unwrap().default
    }

    fn part(at: [i32; 3], name: &str) -> Part {
        Part::new(at, block(name))
    }

    fn structure(parts: Vec<Part>) -> Mob {
        let mut m = Mob::new(id::BLOCK_DISPLAY, 100, [0.5, 64.5, 0.5], SpawnReason::Command);
        become_structure(&mut m, parts, NO_TURN, Motion::Still);
        m.tracker = track::Tracker::start(&m);
        changes(&mut m); // (what came along with its spawn)
        m
    }

    fn changes(m: &mut Mob) -> Vec<MobUpdate> {
        let mut out = Vec::new();
        track::changes(m, &mut out);
        out
    }

    fn vec3(d: &Synced, key: u8) -> [f32; 3] {
        match d.get(key) {
            Value::Vec3(v) => *v,
            v => panic!("{v:?}"),
        }
    }

    /// Blocks shut in by others are kept, but no client has an entity for them.
    #[test]
    fn only_blocks_that_can_be_seen_are_shown() {
        let mut parts = Vec::new();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    parts.push(part([x, y, z], "stone"));
                }
            }
        }
        let m = structure(parts.clone());
        assert_eq!((super::parts(&m), ids(&m)), (26, (101..127).collect()));
        parts.iter_mut().find(|p| p.at == [0, 1, 0]).unwrap().state = block("glass");
        assert_eq!(super::parts(&structure(parts)), 27, "seen through the glass");
        assert_eq!(super::parts(&Mob::new(id::BLOCK_DISPLAY, 5, [0.0; 3], SpawnReason::Command)), 0);
    }

    /// A new viewer gets the structure's own entity and one for each block, riding it.
    #[test]
    fn its_blocks_are_shown_riding_it() {
        let m = structure(vec![part([0, 0, 0], "stone"), part([2, 0, 0], "oak_log")]);
        let root = track::spawn(&m);
        assert_eq!((root.pos, root.data.piece), ([0.5, 64.5, 0.5], Some(Piece::Middle)));
        let mut list = Vec::new();
        show_parts(&m, &mut list);
        assert_eq!(list.iter().map(|s| (s.id, s.vehicle, s.pos)).collect::<Vec<_>>(), [(101, Some(100), m.pos), (102, Some(100), m.pos)]);
        assert!(list[0].vehicle_passengers.is_empty() && list[1].vehicle_passengers[..] == [101, 102]);
        assert!(list[0].uuid != list[1].uuid && list[0].uuid != m.uuid);
        let d = &list[1].data;
        assert_eq!(vec3(d, meta::DISPLAY_TRANSLATION), [1.5, -0.5, -0.5]);
        assert_eq!(d.piece, Some(Piece::Block { state: block("oak_log"), at: [2.0, -0.5, 0.0], tall: 0.0, many: false, gathered: false, joined: Joined::Not }));
    }

    /// Java clients are told once every few ticks where it will be; Bedrock ones every other
    /// tick where it is; it ends exactly where it was sent and says so.
    #[test]
    fn it_glides_to_where_it_is_sent() {
        let mut m = structure(vec![part([0, 0, 0], "stone")]);
        assert!(changes(&mut m).is_empty());
        let to = [0.5, 67.5, 0.5];
        set_motion(&mut m, Motion::Glide { to, turn: NO_TURN, left: 12 });
        let (mut java, mut bedrock, mut arrived) = (Vec::new(), Vec::new(), Vec::new());
        for t in 1..=15 {
            if tick(&mut m, true) {
                arrived.push(t);
            }
            for u in changes(&mut m) {
                match u {
                    MobUpdate::Move { id: 100, to, pos: true, rot: false, .. } => java.push((t, to[1])),
                    MobUpdate::Piece { id: 101, pos, turn: [0.0, 0.0, 0.0, 1.0] } => bedrock.push((t, pos[1])),
                    u => panic!("{u:?}"),
                }
            }
        }
        // (A quarter of a block each tick; first told on the first tick, five ticks ahead.)
        assert_eq!(java, [(1, 66.0), (6, 67.25), (11, 67.5)]);
        assert_eq!(arrived, [12]);
        assert_eq!((m.pos, &of(&m).unwrap().motion), (to, &Motion::Still));
        assert_eq!(bedrock.last(), Some(&(12, 67.0)), "the bottom of the block");
        assert!((5..=8).contains(&bedrock.len()), "{bedrock:?}");
    }

    /// Turning: each block's place and turn, the blocks of Bedrock clients as they can stand.
    #[test]
    fn it_turns_round_its_middle() {
        let mut m = structure(vec![part([0, 1, 0], "oak_log")]);
        set_motion(&mut m, Motion::Drive { velocity: [0.0; 3], axis: [1.0, 0.0, 0.0], degrees: 10.0 });
        let mut told = Vec::new();
        for _ in 0..9 {
            tick(&mut m, true);
            for u in changes(&mut m) {
                if let MobUpdate::Data { id: 101, data, dirty, .. } = u {
                    assert_eq!(dirty & TURN, TURN);
                    told.push(data);
                }
            }
        }
        // Ten degrees a tick: one tick ahead each time.
        assert_eq!(told.len(), 9);
        let s = of(&m).unwrap();
        assert!(turn::apart(s.turn, turn::about([1.0, 0.0, 0.0], 90.0).unwrap()) < 1e-6);
        let log = |axis: &str| crate::game::kind::set_str(block("oak_log"), "axis", axis);
        let piece = |d: &Synced| match d.piece {
            Some(Piece::Block { state, .. }) => state,
            p => panic!("{p:?}"),
        };
        assert_eq!((piece(&told[0]), piece(&told[7])), (log("y"), log("z")));
        // What was up is south now.
        assert_eq!(s.on_grid(), [([0, 0, 1], log("z"))]);
        // Stopped, it stays as it is, and clients come back to where it stopped.
        set_motion(&mut m, Motion::Still);
        tick(&mut m, true);
        let last = changes(&mut m);
        assert!(last.iter().any(|u| matches!(u, MobUpdate::Data { .. })));
        tick(&mut m, true);
        assert!(changes(&mut m).is_empty());
    }

    /// Bedrock clients are told how each block is turned as often as where it is, up to where the
    /// structure stops. Very large ones go in steps.
    #[test]
    fn bedrock_is_told_of_turns() {
        let mut m = structure(vec![part([0, 1, 0], "oak_log")]);
        let told = |m: &mut Mob, ticks: u32| {
            let mut out: Vec<[f32; 4]> = Vec::new();
            for _ in 0..ticks {
                tick(m, true);
                out.extend(changes(m).iter().filter_map(|u| if let MobUpdate::Piece { turn, .. } = u { Some(*turn) } else { None }));
            }
            out
        };
        set_motion(&mut m, Motion::Drive { velocity: [0.0; 3], axis: [0.0, 1.0, 0.0], degrees: 0.3 });
        let mut turns = told(&mut m, 21);
        turns.dedup();
        assert_eq!(turns.len(), 10);
        set_motion(&mut m, Motion::Still);
        turns.extend(told(&mut m, 5));
        assert_eq!(turns.last(), Some(&of(&m).unwrap().turn.map(|v| v as f32)));
        let row = |n: i32| (0..n).map(|x| part([x * 2, 0, 0], "stone")).collect();
        let many = |m: &Mob| matches!(of(m).unwrap().data(0).piece, Some(Piece::Block { many: true, .. }));
        assert!(!many(&structure(row(HELD_MOST as i32))));
        let mut m = structure(row(HELD_MOST as i32 + 1));
        assert!(many(&m));
        set_motion(&mut m, Motion::Drive { velocity: [0.1, 0.0, 0.0], axis: [0.0, 1.0, 0.0], degrees: 0.0 });
        let mut all = Vec::new();
        for _ in 0..3 {
            tick(&mut m, true);
            all.extend(changes(&mut m));
        }
        assert!(all.iter().any(|u| matches!(u, MobUpdate::Flight { .. })) && !all.iter().any(|u| matches!(u, MobUpdate::Piece { .. })));
        // With one less, Bedrock clients see each of them in another way.
        assert!(of_mut(&mut m).unwrap().take_part([4, 0, 0]));
        let news = settle(&mut m).unwrap();
        assert_eq!((news.gone.len(), news.new.len()), (HELD_MOST + 1, HELD_MOST));
    }

    /// Same blocks side by side are one plate, and a block that goes changes only the plate it was in.
    #[test]
    fn plates_stay_where_nothing_changes() {
        let deck = |z: i32, name: &str| (0..6).map(|x| part([x, 0, z], name)).collect::<Vec<_>>();
        let mut m = structure([deck(0, "stone"), deck(1, "stone"), deck(2, "oak_planks"), vec![part([0, 1, 0], "chest")]].concat());
        assert!(of(&m).unwrap().joined.iter().all(|j| *j == Joined::Not), "only where the server's owner wants it");
        join(&mut m);
        let said = |m: &Mob| -> BTreeMap<[i32; 3], Joined> {
            let s = of(m).unwrap();
            s.drawn.iter().zip(&s.joined).map(|(&i, j)| (s.parts[i as usize].at, *j)).collect()
        };
        let all = said(&m);
        assert_eq!((all[&[0, 0, 0]], all[&[0, 0, 2]]), (Joined::First([6, 1, 2]), Joined::First([6, 1, 1])));
        assert_eq!((all[&[5, 0, 1]], all[&[0, 1, 0]]), (Joined::Under, Joined::Not));
        changes(&mut m);
        assert!(of_mut(&mut m).unwrap().take_part([5, 0, 1]));
        let news = settle(&mut m).unwrap();
        assert!(news.gone.len() == 1 && news.new.is_empty());
        let now = said(&m);
        assert_eq!(now[&[0, 0, 0]], Joined::First([5, 1, 2]));
        assert_eq!((now[&[5, 0, 0]], now[&[0, 0, 2]]), (Joined::First([1; 3]), Joined::First([6, 1, 1])));
        // Clients hear of the two that are something else now.
        let told: Vec<i32> = changes(&mut m).iter().filter(|u| matches!(u, MobUpdate::Data { .. })).map(|u| u.id()).collect();
        assert_eq!(told.len(), 2, "{told:?}");
    }

    /// A very large structure of few pieces glides for who sees these, and is told of its fences' ends.
    #[test]
    fn a_large_hull_is_gathered() {
        let deck = (0..40).flat_map(|x| (0..20).map(move |z| part([x, 0, z], "oak_planks")));
        let fence = |z: i32, sides: &[&str]| Part::new([0, 1, z], sides.iter().fold(block("oak_fence"), |s, side| registry().with_prop(s, side, "true")));
        let rail = [fence(0, &["south"]), fence(1, &["north", "south"]), fence(2, &["north", "south"]), fence(3, &["north", "east"])];
        let mut m = structure(deck.chain(rail).collect());
        let piece = |m: &Mob, at: [i32; 3]| {
            let s = of(m).unwrap();
            let n = s.drawn.iter().position(|&i| s.parts[i as usize].at == at).unwrap();
            match s.data(n).piece {
                Some(Piece::Block { many, gathered, joined, .. }) => (many, gathered, joined),
                _ => unreachable!(),
            }
        };
        assert_eq!(piece(&m, [0, 0, 0]), (true, false, Joined::Not));
        join(&mut m);
        assert_eq!(piece(&m, [0, 0, 0]), (true, true, Joined::First([6, 1, 6])));
        assert_eq!(piece(&m, [0, 1, 0]).2, Joined::Fences { size: [1, 1, 3], ends: 8 });
        assert_eq!(piece(&m, [0, 1, 3]).2, Joined::Not);
        set_motion(&mut m, Motion::Drive { velocity: [0.1, 0.0, 0.0], axis: [0.0, 1.0, 0.0], degrees: 0.0 });
        let mut all = Vec::new();
        for _ in 0..3 {
            tick(&mut m, true);
            all.extend(changes(&mut m));
        }
        assert!(all.iter().any(|u| matches!(u, MobUpdate::Piece { .. })) && !all.iter().any(|u| matches!(u, MobUpdate::Flight { .. })));
    }

    /// The barriers of a ship do not count for how her blocks are shown, and every client is told where they are.
    #[test]
    fn what_nobody_sees_is_told_apart() {
        let floor = |y: i32, name: &str, n: i32| (0..n).map(|x| part([x * 2, y, 0], name)).collect::<Vec<_>>();
        let mut m = structure([floor(0, "barrier", HELD_MOST as i32 + 1), floor(1, "stone", 3)].concat());
        let many = |m: &Mob| matches!(of(m).unwrap().data(0).piece, Some(Piece::Block { many: true, joined: Joined::Unseen, .. }));
        assert!(!many(&m));
        let go = |m: &mut Mob| {
            set_motion(m, Motion::Drive { velocity: [0.1, 0.0, 0.0], axis: [0.0, 1.0, 0.0], degrees: 0.0 });
            let mut all = Vec::new();
            (0..2).for_each(|_| {
                tick(m, true);
                all.extend(changes(m));
            });
            let pieces = all.iter().filter(|u| matches!(u, MobUpdate::Piece { .. })).count();
            (pieces, all.iter().filter(|u| matches!(u, MobUpdate::Flight { .. })).count())
        };
        assert_eq!(go(&mut m), (HELD_MOST + 4, 0));
        let mut m = structure([floor(0, "barrier", 5), floor(1, "stone", HELD_MOST as i32 + 1)].concat());
        assert!(many(&m));
        assert_eq!(go(&mut m), (5, HELD_MOST + 1));
    }

    /// Every fence that goes into a row has all of its bars, each of them drawn once, and no other: beside walls and
    /// other rows, in corners, in rows too long for one piece, and where one stands beside another without a bar.
    #[test]
    fn rows_of_fences_have_all_their_bars() {
        let (mut rng, mut rows) = (7u32, 0);
        let mut roll = |n: u32| {
            rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (rng >> 16) % n
        };
        let sides = [("west", [-1, 0, 0]), ("east", [1, 0, 0]), ("north", [0, 0, -1]), ("south", [0, 0, 1])];
        for scene in 0..60 {
            let mut there: HashMap<[i32; 3], &str> = HashMap::new();
            for at in (0..9).flat_map(|x| (0..5).map(move |z| [x, 0, z])) {
                // (First a plain rail of nine, then more and more mixed.)
                let name = if scene == 0 { (at[2] == 2).then_some("oak_fence") } else { [Some("oak_fence"), Some("oak_fence"), Some("stone"), None][roll(4) as usize] };
                name.map(|n| there.insert(at, n));
            }
            let mut parts: Vec<Part> = there.iter().map(|(&at, &name)| part(at, name)).collect();
            parts.sort_by_key(|p| p.at);
            for p in parts.iter_mut().filter(|p| there[&p.at] == "oak_fence") {
                for (side, step) in sides {
                    let on = there.contains_key(&[0, 1, 2].map(|i| p.at[i] + step[i])) && (scene < 40 || roll(8) > 0);
                    p.state = registry().with_prop(p.state, side, if on { "true" } else { "false" });
                }
            }
            let mut m = structure(parts.clone());
            join(&mut m);
            let s = of(&m).unwrap();
            let fences = |p: &&Part| there[&p.at] == "oak_fence";
            let mut pieces = Vec::new();
            let mut alone = BTreeSet::new();
            for p in parts.iter().filter(fences) {
                let Some(n) = s.drawn.iter().position(|&i| s.parts[i as usize].at == p.at) else { continue };
                match s.joined[n] {
                    Joined::Not => _ = alone.insert(p.at),
                    Joined::Under | Joined::Unseen => {}
                    Joined::First(size) => pieces.push((p.at, hull::tests::drawn(p.state, size, 0))),
                    Joined::Fences { size, ends } => {
                        rows += 1;
                        pieces.push((p.at, hull::tests::drawn(p.state, size, ends)));
                    }
                }
            }
            for p in parts.iter().filter(fences).filter(|p| s.places.contains_key(&p.at)) {
                let drawn = |off: [f64; 3]| pieces.iter().filter(|(at, hit)| hit([0, 1, 2].map(|i| (p.at[i] - at[i]) as f64 + off[i]))).count();
                let joined = !alone.contains(&p.at);
                assert_eq!(drawn([0.0; 3]), joined as usize, "the post at {:?} of scene {scene}", p.at);
                for (side, step) in sides {
                    let want = (joined && registry().prop(p.state, side) == Some("true")) as usize;
                    for far in [0.2, 0.49] {
                        let off = step.map(|v| v as f64 * far);
                        assert_eq!(drawn([off[0], 0.35, off[2]]), want, "{side} of {:?} in scene {scene}", p.at);
                    }
                }
            }
        }
        assert!(rows > 100, "{rows}");
    }

    #[test]
    fn it_waits_where_it_cannot_go_on() {
        let mut m = structure(vec![part([0, 0, 0], "stone")]);
        set_motion(&mut m, Motion::Drive { velocity: [0.5, 0.0, 0.0], axis: [0.0, 1.0, 0.0], degrees: 0.0 });
        tick(&mut m, true);
        assert_eq!((m.pos[0], next_pos(&m)[0], lead(&m).unwrap()[0]), (1.0, 1.5, 3.5));
        tick(&mut m, false);
        assert_eq!((m.pos[0], lead(&m).unwrap()[0]), (1.0, 1.0));
        tick(&mut m, true);
        assert_eq!(m.pos[0], 1.5);
    }

    #[test]
    fn light_is_sent_when_it_changes() {
        let mut m = structure(vec![part([0, 0, 0], "stone"), part([5, 0, 0], "stone")]);
        relight(&mut m, |p| p[0]);
        let ids: Vec<i32> = changes(&mut m).iter().map(MobUpdate::id).collect();
        assert_eq!(ids, [101, 102]);
        relight(&mut m, |p| if p[0] == 5 { 9 } else { p[0] });
        match changes(&mut m).as_slice() {
            [MobUpdate::Data { id: 102, data, dirty, .. }] => {
                assert_eq!((*dirty, data.get(meta::DISPLAY_BRIGHTNESS_OVERRIDE).as_int()), (LIGHT, 9));
            }
            u => panic!("{u:?}"),
        }
    }

    /// A line meets the first block on it by its outline, whichever way the structure stands,
    /// and the side is the block's own.
    #[test]
    fn lines_meet_its_blocks() {
        // A slab with nothing above its lower half, and a stone behind it.
        let mut m = structure(vec![part([0, 0, 0], "stone_slab"), part([0, 0, 2], "stone"), part([0, 3, 0], "stone")]);
        let met = |m: &Mob, from: [f64; 3], to: [f64; 3]| of(m).unwrap().first_on_line(m.pos, from, to).map(|met| (met.at, met.face, (met.t * 100.0).round()));
        assert_eq!(met(&m, [0.5, 64.2, -2.0], [0.5, 64.2, 8.0]), Some(([0, 0, 0], 2, 20.0)), "the slab's north side");
        assert_eq!(met(&m, [0.5, 64.7, -2.0], [0.5, 64.7, 8.0]), Some(([0, 0, 2], 2, 40.0)), "over the slab");
        assert_eq!(met(&m, [0.5, 66.5, 0.5], [0.5, 61.5, 0.5]), Some(([0, 0, 0], 1, 40.0)), "down on it");
        assert_eq!(met(&m, [0.5, 64.7, 8.0], [0.5, 64.7, 4.0]), None, "too short");
        assert_eq!(met(&m, [5.5, 60.0, 5.5], [5.5, 70.0, 5.5]), None, "past it");
        // From within a block: that one does not count.
        assert_eq!(met(&m, [0.5, 64.7, 2.5], [0.5, 64.7, 9.5]), None);
        // On its head: the slab hangs from above, and what is met from below is its top.
        of_mut(&mut m).unwrap().turn = turn::about([0.0, 0.0, 1.0], 180.0).unwrap();
        assert_eq!(met(&m, [0.5, 62.5, 0.5], [0.5, 72.5, 0.5]), Some(([0, 0, 0], 1, 20.0)));
        assert_eq!(met(&m, [0.5, 64.2, -2.0], [0.5, 64.2, 8.0]), Some(([0, 0, 2], 2, 40.0)));
        let s = of(&m).unwrap();
        let p = s.out(m.pos, [0.25, 3.0, -1.0]);
        let back = s.inside(m.pos, p);
        assert!((0..3).all(|i| (back[i] - [0.25, 3.0, -1.0][i]).abs() < 1e-9), "{back:?}");
    }

    /// Blocks put in, changed and taken out: a change of state goes to clients as it is, and
    /// other blocks to see ask for new entities.
    #[test]
    fn its_blocks_can_be_changed() {
        let mut m = structure(vec![part([0, 0, 0], "stone"), part([1, 0, 0], "lever"), part([0, 1, 0], "stone")]);
        let on = crate::data::blocks::registry().block("lever").unwrap().default + 1;
        of_mut(&mut m).unwrap().set_part([1, 0, 0], on);
        assert_eq!(settle(&mut m), None, "the same blocks to see");
        let told = changes(&mut m);
        assert!(
            matches!(&told[..], [MobUpdate::Data { id: 102, data, .. }] if matches!(data.get(meta::BLOCK_DISPLAY_BLOCK_STATE), Value::State(b) if *b == on)),
            "{told:?}"
        );
        assert!(changes(&mut m).is_empty(), "told once");
        let s = of_mut(&mut m).unwrap();
        s.set_part([0, 2, 0], block("dirt"));
        assert!(s.take_part([0, 0, 0]) && !s.take_part([0, 0, 0]));
        let places: BTreeSet<[i32; 3]> = s.parts.iter().map(|p| p.at).collect();
        assert_eq!(places, [[0, 1, 0], [0, 2, 0], [1, 0, 0]].into());
        assert!(places.iter().all(|&at| s.part(at).is_some_and(|p| p.at == at)), "each is where it is looked for");
        // The stone at the bottom is gone, the dirt on top is new, and the others are who they were.
        let news = settle(&mut m).unwrap();
        assert_eq!((news.gone, news.new.len()), (vec![101], 1));
        number(&mut m, &news.new, [500]);
        let mut shown = Vec::new();
        show_some(&m, &news.new, &mut shown);
        assert_eq!((shown.len(), shown[0].id, &shown[0].vehicle_passengers[..]), (1, 500, &super::passengers(&m)[..]));
        for (id, at) in [(500, [0, 2, 0]), (102, [1, 0, 0]), (103, [0, 1, 0])] {
            assert_eq!(block_shown(&m, id), Some(at));
        }
        assert_eq!((block_shown(&m, 101), super::ids(&m).len()), (None, 3));
        assert!(changes(&mut m).iter().all(|u| u.id() == 100), "nobody is told of those that stay");
        assert_eq!(settle(&mut m), None, "once");
        // Which ones take clicks, also for one that is added to all of them.
        let s = of_mut(&mut m).unwrap();
        assert!(!s.takes_clicks());
        s.set_clicks(false, &[[0, 1, 0]].into());
        assert!(s.takes_clicks() && s.part([0, 1, 0]).unwrap().click && !s.part([0, 2, 0]).unwrap().click);
        s.set_clicks(true, &BTreeSet::new());
        let c = super::super::super::save::save(&m);
        let back = super::super::super::save::load(&c, 7).unwrap();
        assert!(of(&back).unwrap().all_click && of(&back).unwrap().parts.iter().all(|p| !p.click));
    }

    /// The save keeps the blocks with what they hold, the turn and the motion.
    #[test]
    fn it_is_saved_whole() {
        let mut held = Compound::new();
        held.insert("Items", Tag::Int(7));
        for motion in [
            Motion::Still,
            Motion::Drive { velocity: [0.1, 0.0, 0.0], axis: [0.0, 0.0, 1.0], degrees: 3.0 },
            Motion::Glide { to: [9.5, 64.5, 0.5], turn: NO_TURN, left: 40 },
        ] {
            let chest = Part { data: Some(Box::new(held.clone())), click: true, ..part([1, 0, 0], "chest") };
            let mut m = structure(vec![chest, part([0, 0, 0], "stone")]);
            let s = of_mut(&mut m).unwrap();
            (s.turn, s.motion) = (turn::about([0.0, 1.0, 0.0], 30.0).unwrap(), motion);
            let c = super::super::super::save::save(&m);
            let back = super::super::super::save::load(&c, 7).unwrap();
            let (a, b) = (of(&m).unwrap(), of(&back).unwrap());
            assert_eq!((&a.parts, a.turn, a.motion), (&b.parts, b.turn, b.motion));
            assert_eq!(super::ids(&back), [8, 9]);
        }
    }
}
