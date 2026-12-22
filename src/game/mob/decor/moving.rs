//! Moving structures: a group of blocks that moves and turns as one (plugin API 0.23), such
//! as a lift's cabin, a drawbridge or a windmill's sails.
//!
//! The server has one entity for the whole group, however many blocks it is made of: a block
//! display that shows nothing itself and keeps the blocks (`Kind::Moving`), saved with the
//! world under `flint:structure`. Its position is the middle of the block the structure
//! turns round. Players' clients have an entity for each block they can see, numbered after
//! the structure's own id (`parts`), which exist nowhere but in what is sent:
//!
//! - Java: block displays riding the structure's own, so that one packet moves them all.
//!   Turning is a transformation for each. Clients are told where the structure will be a
//!   few ticks on and glide there (`LEAD`), so it moves smoothly at any frame rate.
//! - Bedrock: falling blocks that do not fall, moved one by one (`MobUpdate::Flight`). They
//!   cannot be turned, so each goes round with the structure standing the nearest way that
//!   blocks can stand (`turn::Quarter`).
//!
//! It passes through everything: nothing stands on it or is pushed by it.

use super::super::data::{Data, Synced, Value};
use super::super::kinds::Kind;
use super::super::track::{MobSpawn, MobUpdate};
use super::super::types_gen::{id, meta};
use super::super::{Mob, slot};
use super::display::read_block;
use crate::data::behavior;
use crate::game::ItemStack;
use crate::game::turn::{self, NO_TURN, Quarter, Quat};
use crate::nbt::{Compound, Tag};
use crate::world::chunk::{palette_entry, state_tag};
use crate::world::missing;
use std::ops::Range;
use std::sync::Arc;
use uuid::Uuid;

/// The most blocks a structure is made of.
pub const MAX_PARTS: usize = 2048;
/// How many ticks ahead Java clients are told where it will be.
const LEAD: u32 = 5;
/// How far a structure may turn on in one glide (degrees): clients take each block there in
/// a straight line, which cuts the corner of its arc by a hair.
const LEAD_TURN: f64 = 15.0;
/// Bedrock clients are told where the blocks are every this many ticks (they smooth over
/// three).
const BEDROCK_EVERY: u32 = 2;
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

/// How Bedrock shows an entity of a structure (`Synced::piece`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    /// The structure's own entity: not at all.
    Middle,
    /// One of its blocks: as this state, the middle of its bottom this far from where the
    /// structure's own entity is said to be.
    Block { state: u16, at: [f32; 3] },
}

#[derive(Clone, Debug)]
pub struct Moving {
    pub parts: Vec<Part>,
    pub turn: Quat,
    pub motion: Motion,
    /// The parts players can see, as indexes: not those shut in by others.
    drawn: Vec<u16>,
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
    flown: bool,
}

pub fn of(m: &Mob) -> Option<&Moving> {
    match &m.kind {
        Kind::Moving(s) => Some(s),
        _ => None,
    }
}

fn of_mut(m: &mut Mob) -> Option<&mut Moving> {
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
        flown: false,
    }));
}

/// The parts that are not shut in on all six sides by blocks nothing shows through.
fn visible(parts: &[Part]) -> Vec<u16> {
    let solid: std::collections::BTreeSet<[i32; 3]> = parts.iter().filter(|p| behavior::solid_render(p.state)).map(|p| p.at).collect();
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
    }
}

impl Moving {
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
        // A block display draws its block from the corner.
        let corner = turn::turned(self.lead_turn, p.at.map(|v| v as f64 - 0.5));
        d.set(meta::DISPLAY_TRANSLATION, Value::Vec3(corner.map(|v| v as f32)));
        d.set(meta::DISPLAY_LEFT_ROTATION, Value::Quat(self.lead_turn.map(|v| v as f32)));
        d.set_int(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, self.lead_ticks() as i32);
        d.force(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, Value::Int(0));
        d.set_int(meta::DISPLAY_BRIGHTNESS_OVERRIDE, self.light[n]);
        d.set_float(meta::DISPLAY_VIEW_RANGE, VIEW_RANGE);
        let state = turn::turn_state(p.state, Quarter::nearest(self.lead_turn));
        d.set_piece(Piece::Block { state, at: self.bottom(p, self.lead_turn).map(|v| v as f32) });
        d.snapshot()
    }

    /// The blocks as they stand on the grid now: how far from the middle one, and as what.
    pub fn on_grid(&self) -> Vec<([i32; 3], u16)> {
        let q = Quarter::nearest(self.turn);
        self.parts.iter().map(|p| (q.apply(p.at), turn::turn_state(p.state, q))).collect()
    }
}

/// Where a structure is going to be next tick, for the caller to see whether it can.
pub fn next_pos(m: &Mob) -> [f64; 3] {
    of(m).map_or(m.pos, |s| s.ahead(m.pos, 1).0)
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

/// The ids of a structure's client entities.
pub fn ids(m: &Mob) -> Range<i32> {
    m.id + 1..m.id + 1 + parts(m)
}

/// Its passengers as Java clients have them: its riders, then its blocks.
fn riders(m: &Mob) -> Vec<i32> {
    m.passengers.iter().copied().chain(ids(m)).collect()
}

/// The spawns of a structure's blocks for a new viewer (after the structure's own).
pub fn show_parts(m: &Mob, out: &mut Vec<MobSpawn>) {
    let Some(s) = of(m) else { return };
    let last = s.drawn.len().wrapping_sub(1);
    for n in 0..s.drawn.len() {
        out.push(MobSpawn {
            id: m.id + 1 + n as i32,
            // Made from the structure's own, so that no two entities share one.
            uuid: Uuid::from_u128(m.uuid.as_u128() ^ (n as u128 + 1) << 64),
            ty: m.ty,
            pos: m.tracker.base,
            vel: [0.0; 3],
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
            vehicle_passengers: if n == last { riders(m) } else { Vec::new() },
            vehicle_seats: Vec::new(),
            health: 0.0,
            max_health: 0.0,
            baby: false,
            spawn_data: 0,
            leash: None,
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

/// What the viewers of a structure's blocks need to hear this tick.
pub fn changes(m: &mut Mob, out: &mut Vec<MobUpdate>) {
    let (first, pos) = (m.id + 1, m.pos);
    let Some(s) = of_mut(m) else { return };
    let relit = std::mem::take(&mut s.relit);
    let data = |s: &Moving, n: usize, dirty: u64| MobUpdate::Data { id: first + n as i32, data: s.data(n), dirty, health: 0.0, max_health: 0.0 };
    if std::mem::take(&mut s.turned) {
        let mut lit = relit.iter().peekable();
        for n in 0..s.drawn.len() {
            let l = lit.next_if(|&&r| r as usize == n).map_or(0, |_| LIGHT);
            out.push(data(s, n, TURN | l));
        }
    } else {
        out.extend(relit.iter().map(|&n| data(s, n as usize, LIGHT)));
    }
    if s.flown && (s.motion == Motion::Still || s.age % BEDROCK_EVERY == 0) {
        s.flown = false;
        for n in 0..s.drawn.len() {
            let p = s.bottom(&s.parts[s.drawn[n] as usize], s.turn);
            out.push(MobUpdate::Flight { id: first + n as i32, pos: [0, 1, 2].map(|i| pos[i] + p[i]), yaw: 0.0, pitch: 0.0 });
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
        Tag::Compound(o)
    };
    o.insert("blocks", Tag::List(10, s.parts.iter().map(part).collect()));
    o.insert("turn", doubles(&s.turn));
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
        let was = (palette_entry(block).is_none() && missing::stranger(block).is_some()).then(|| Box::new(block.clone()));
        let state = if was.is_some() { missing::STAND_IN } else { read_block(block) };
        if behavior::air(state) {
            return None;
        }
        Some(Part { at: at.as_slice().try_into().ok()?, state, data: o.compound("data").map(|d| Box::new(d.clone())), was })
    };
    let Some(Tag::List(_, blocks)) = o.get("blocks") else { return };
    let parts: Vec<Part> = blocks.iter().filter_map(part).take(MAX_PARTS).collect();
    if parts.is_empty() {
        return;
    }
    let motion = if let (Some(velocity), Some(axis)) = (read_doubles(o, "velocity"), read_doubles(o, "axis")) {
        Motion::Drive { velocity, axis, degrees: o.get("degrees").and_then(Tag::as_f64).unwrap_or(0.0) }
    } else if let (Some(to), Some(turn), Some(left)) = (read_doubles(o, "to"), read_doubles(o, "to_turn"), o.get("ticks").and_then(Tag::as_i64)) {
        Motion::Glide { to, turn: turn::normal(turn), left: left.clamp(1, i32::MAX as i64) as u32 }
    } else {
        Motion::Still
    };
    become_structure(m, parts, turn::normal(read_doubles(o, "turn").unwrap_or(NO_TURN)), motion);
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
        Part { at, state: block(name), data: None, was: None }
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
        assert_eq!((super::parts(&m), ids(&m)), (26, 101..127));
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
        assert!(list[0].vehicle_passengers.is_empty() && list[1].vehicle_passengers == [101, 102]);
        assert!(list[0].uuid != list[1].uuid && list[0].uuid != m.uuid);
        let d = &list[1].data;
        assert_eq!(vec3(d, meta::DISPLAY_TRANSLATION), [1.5, -0.5, -0.5]);
        assert_eq!(d.piece, Some(Piece::Block { state: block("oak_log"), at: [2.0, -0.5, 0.0] }));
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
                    MobUpdate::Flight { id: 101, pos, .. } => bedrock.push((t, pos[1])),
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
            let mut m = structure(vec![Part { data: Some(Box::new(held.clone())), ..part([1, 0, 0], "chest") }, part([0, 0, 0], "stone")]);
            let s = of_mut(&mut m).unwrap();
            (s.turn, s.motion) = (turn::about([0.0, 1.0, 0.0], 30.0).unwrap(), motion);
            let c = super::super::super::save::save(&m);
            let back = super::super::super::save::load(&c, 7).unwrap();
            let (a, b) = (of(&m).unwrap(), of(&back).unwrap());
            assert_eq!((&a.parts, a.turn, a.motion), (&b.parts, b.turn, b.motion));
            assert_eq!(super::ids(&back), 8..10);
        }
    }
}
