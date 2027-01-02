//! The locator bar (vanilla `ServerWaypointManager`, `WaypointTransmitter`) and
//! `/waypoint`: living things with a waypoint transmit range show up on the locator bar of
//! players whose receive range reaches them, as an exact block position while their chunk
//! is in the player's view, a chunk while it is near, and a bare direction past 332 blocks.
//!
//! Vanilla updates connections on every move; Flint does it once a tick for the pairs where
//! either side moved, which sends the same packets for the position each tick ends at.
//!
//! Every player tracks every other one, so this is players x players work each tick, and it
//! is kept small per pair: transmitters have a slot, a receiver's connections are an array by
//! slot, and what depends on one side only (its block, its chunk, its icon) is worked out
//! once. What there is to say goes out as one event per receiver: most of it is the same for
//! all of them ("this player is now at this block"), so each different message is written
//! and encoded once (`WaypointBatch`) and receivers get the numbers of theirs.
//!
//! Java clients are not told every block a player walks (see `Conn::told`): a client that has
//! the player's body draws the dot from that, wherever the body goes, as long as the block it
//! was told is within three of it (`TrackedWaypoint.Vec3iWaypoint.position`).

use super::super::player_tracking::Bodies;
use super::*;
use crate::game::attribute;
use crate::game::crew::{Later, crew};
use crate::game::command_out::{CmdEvent, WaypointBatch, WaypointIcon, WaypointKind, WaypointMsg};
use crate::game::mob::MobType;
use crate::game::mob::types_gen::attr as mob_attr;
use crate::world::dim::Dim;
use parking_lot::Mutex;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, HashMap};

/// Vanilla `WaypointTransmitter.REALLY_FAR_DISTANCE`.
const REALLY_FAR: f64 = 332.0;
/// Nearer than this a client draws the largest dot.
const NEAREST: f64 = 128.0;
/// With fewer players than this on a level the locator bar is not worth a helper.
const FEW: usize = if cfg!(test) { 2 } else { 24 };
/// The default style (`WaypointStyleAssets.DEFAULT`).
const DEFAULT_STYLE: &str = "minecraft:default";

/// `Waypoint.Icon` as an entity carries it (`locator_bar_icon`).
#[derive(Clone, Debug, PartialEq, Default)]
pub(in crate::game::sim) struct Icon {
    /// None: the default style.
    pub style: Option<String>,
    pub color: Option<i32>,
}

impl Icon {
    fn has_data(&self) -> bool {
        self.style.is_some() || self.color.is_some()
    }

    pub fn from_nbt(c: &crate::nbt::Compound) -> Icon {
        let style = c.str("style").map(|s| if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }).filter(|s| s != DEFAULT_STYLE);
        Icon { style, color: c.int("color").map(|v| v as i32) }
    }

    pub fn to_nbt(&self) -> crate::nbt::Compound {
        let mut c = crate::nbt::Compound::new();
        c.insert("style", crate::nbt::Tag::String(self.style.clone().unwrap_or_else(|| DEFAULT_STYLE.into())));
        if let Some(v) = self.color {
            c.insert("color", crate::nbt::Tag::Int(v));
        }
        c
    }
}

/// How far (in blocks along the axes) a client may be left behind with the block of a player
/// whose body it has. It takes the dot from the body up to 3; one is kept back for a body that
/// is a hair across the edge of a block there.
const LEFT_BEHIND: i32 = 2;
/// Faster than this in blocks a tick (sprinting and jumping is 0.36), the body on the client is
/// too far behind for that.
const FAST: f64 = 0.6;
/// A client is told the very block of whoever has stood still for so many ticks.
const SETTLED: u32 = 10;

/// What a connection last told the receiver, or would have (`Conn::told`).
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Block([i32; 3]),
    Chunk(i32, i32),
    Azimuth(f32),
}

struct Conn {
    shown: Shown,
    /// The icon it was made with.
    icon: Arc<WaypointIcon>,
    /// The client was left with this block instead of the one in `shown`, as that makes no
    /// difference to what it draws. Settled at the end of each tick (`update`).
    told: Option<[i32; 3]>,
}

/// A transmitter's state this tick.
#[derive(PartialEq)]
struct Tx {
    id: i32,
    uuid: Uuid,
    pos: [f64; 3],
    spectator: bool,
    range: f64,
    icon: IconNow,
    /// A player on foot: clients that have the body know where it is.
    walks: bool,
}

/// `WaypointIcon` before it is known to differ from the last tick's (None: default style).
#[derive(PartialEq)]
struct IconNow {
    style: Option<String>,
    color: Option<i32>,
}

impl IconNow {
    fn make(&self) -> Arc<WaypointIcon> {
        Arc::new(WaypointIcon { style: self.style.clone().unwrap_or_else(|| DEFAULT_STYLE.into()), color: self.color })
    }
    fn is(&self, i: &WaypointIcon) -> bool {
        self.color == i.color && self.style.as_deref().unwrap_or(DEFAULT_STYLE) == i.style
    }
}

/// A receiver's state this tick.
#[derive(PartialEq)]
struct Rx {
    id: i32,
    pos: [f64; 3],
    spectator: bool,
    range: f64,
    /// Chunk view distance (vanilla `getChunkTrackingView`).
    view: i32,
    /// Players a plugin hides from this one: the bar must not give them away.
    cannot_see: Vec<i32>,
    /// The client looks through its own eyes and takes dots from the bodies it has.
    follows: bool,
}

#[derive(Default)]
pub(in crate::game::sim) struct Waypoints {
    /// Mobs whose icon `/waypoint modify` changed: they are tracked from then on, also those
    /// that nobody sees for they transmit no farther than 0.
    by_hand: Vec<i32>,
    /// Each level's connections (vanilla keeps a `ServerWaypointManager` per level). To be had from
    /// `levels()`.
    settled: HashMap<Dim, LevelWaypoints>,
    /// The levels another thread is at.
    away: Vec<Away>,
    /// What came of those that are back, still to be sent.
    said: Vec<Outbox>,
}

/// A level's connections while a helper brings them up to date (`waypoints_begin`).
struct Away {
    dim: Dim,
    work: Arc<Later>,
    done: Arc<Mutex<Option<(LevelWaypoints, Outbox)>>>,
    /// What it goes by.
    sides: Arc<(Vec<Tx>, Vec<Rx>)>,
}

#[derive(Default)]
pub(in crate::game::sim) struct LevelWaypoints {
    /// The transmitters, each in a slot of its own while it transmits.
    slots: Vec<Option<Slot>>,
    slot_of: FxHashMap<i32, usize>,
    /// The receivers, and what each was sent.
    rxs: BTreeMap<i32, RxState>,
    /// Transmitters whose icon `/waypoint modify` changed: untracked everywhere, then
    /// tracked again.
    remake: Vec<i32>,
    /// Players whose team changed (vanilla `remakeConnections`, once per change): tracked
    /// again with the new colour, without untracking first.
    retrack: Vec<i32>,
    /// Players hidden from someone or shown again: every receiver looks at them again, also
    /// when nobody moves.
    relook: Vec<i32>,
}

/// What of a transmitter or receiver decides who sees whom: position, spectating, range.
/// (Vanilla looks at a pair again with every move packet, also when nobody moved.)
type Side = ([f64; 3], bool, f64);

/// A transmitter from one tick to the next.
struct Slot {
    id: i32,
    uuid: Uuid,
    icon: Arc<WaypointIcon>,
    /// What it was at the last update (None: new).
    last: Option<Side>,
    /// Ticks since it last moved.
    still: u32,
    /// Still transmitting this tick.
    live: bool,
}

/// This tick's transmitters by slot, for looking at many at once.
struct Row {
    /// The middle of the block each is in.
    at: [Vec<f64>; 3],
    /// Every receiver has to look at them: they are new, came to another block, or something
    /// else about them changed than where they are.
    stirred: Bits,
    /// They are at another place than last time, or stirred.
    moved: Bits,
    /// Somebody could be out of their range.
    narrow: Bits,
    /// `TxNow::follow`.
    follow: Bits,
}

impl Row {
    /// Which of the 64 slots from `w * 64` on are so near to `eye` that a client draws the same
    /// dot for the block they are in and for any that is `LEFT_BEHIND` away from it.
    #[inline]
    fn near(&self, w: usize, eye: [f64; 3]) -> u64 {
        const NEAR: f64 = NEAREST - LEFT_BEHIND as f64;
        let part = w * 64..self.at[0].len().min(w * 64 + 64);
        let [xs, ys, zs] = [0, 1, 2].map(|k| &self.at[k][part.clone()]);
        let mut hits = [0u8; 64];
        for (((hit, x), y), z) in hits.iter_mut().zip(xs).zip(ys).zip(zs) {
            let (dx, dy, dz) = (x - eye[0], y - eye[1], z - eye[2]);
            *hit = (dx * dx + dy * dy + dz * dz < NEAR * NEAR) as u8;
        }
        // Eight bytes of 0 or 1 at a time: the product has them side by side in its top byte.
        let packed = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap()).wrapping_mul(0x0102_0408_1020_4080) >> 56;
        hits.chunks_exact(8).enumerate().fold(0, |m, (i, b)| m | packed(b) << (i * 8))
    }
}

#[derive(Default)]
struct RxState {
    last: Option<Side>,
    /// `Rx::cannot_see` when it last looked at everyone.
    cannot_see: Vec<i32>,
    /// By transmitter slot.
    conns: Vec<Option<Conn>>,
    /// The slots of connections with a `told`.
    held: Bits,
    /// The slots that need a look whenever one of the two moves: no connection, or one that
    /// shows a chunk or a direction. All others show the block the transmitter is in, and do so
    /// until it leaves that block, wherever the receiver goes.
    odd: Bits,
}

/// A bit for each slot.
#[derive(Default, Clone)]
struct Bits(Vec<u64>);

impl Bits {
    fn none(slots: usize) -> Self {
        Self(vec![0; slots.div_ceil(64)])
    }

    fn put(&mut self, i: usize, on: bool) {
        let w = &mut self.0[i / 64];
        *w = *w & !(1 << (i % 64)) | (on as u64) << (i % 64);
    }
}

/// Calls `f` with the place of each bit of a word that is the `w`th of its row.
#[inline]
fn each_bit(mut word: u64, w: usize, mut f: impl FnMut(usize)) {
    while word != 0 {
        f(w * 64 + word.trailing_zeros() as usize);
        word &= word - 1;
    }
}

/// A transmitter as the pairs see it this tick.
struct TxNow {
    slot: usize,
    id: i32,
    uuid: Uuid,
    pos: [f64; 3],
    block: [i32; 3],
    chunk: (i32, i32),
    spectator: bool,
    range: f64,
    icon: Arc<WaypointIcon>,
    remake: bool,
    retrack: usize,
    /// On foot, moving at a walker's pace, with the usual dots: clients that have the body need
    /// not be told every block.
    follow: bool,
    /// The message that says it is at `block` / in `chunk` now, per operation, once written.
    said_block: [Option<u32>; 3],
    said_chunk: [Option<u32>; 3],
}

/// The messages of one update and who gets which.
#[derive(Default)]
struct Outbox {
    msgs: Vec<WaypointMsg>,
    /// Receiver, and the messages it gets in order.
    picks: Vec<(i32, Vec<u32>)>,
}

impl Outbox {
    fn send(&mut self, r: i32, picks: Vec<u32>) {
        if !picks.is_empty() {
            self.picks.push((r, picks));
        }
    }

    fn write(&mut self, op: u8, uuid: Uuid, body: Option<(Arc<WaypointIcon>, WaypointKind)>) -> u32 {
        self.msgs.push(WaypointMsg { op, uuid, body });
        self.msgs.len() as u32 - 1
    }

    /// Track (0) or update (2) with what a connection shows. Everyone told the same shares
    /// the message.
    fn say(&mut self, op: u8, t: &mut TxNow, icon: &Arc<WaypointIcon>, shown: Shown) -> u32 {
        let shared = match shown {
            Shown::Block(b) if b == t.block && Arc::ptr_eq(icon, &t.icon) => &mut t.said_block[op as usize],
            Shown::Chunk(x, z) if (x, z) == t.chunk && Arc::ptr_eq(icon, &t.icon) => &mut t.said_chunk[op as usize],
            _ => return self.write(op, t.uuid, Some((icon.clone(), kind_of(shown)))),
        };
        *shared.get_or_insert_with(|| {
            self.msgs.push(WaypointMsg { op, uuid: t.uuid, body: Some((icon.clone(), kind_of(shown))) });
            self.msgs.len() as u32 - 1
        })
    }
}

fn block_of(p: [f64; 3]) -> [i32; 3] {
    [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32]
}

fn chunk_of(p: [f64; 3]) -> (i32, i32) {
    ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4)
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// `ChunkTrackingView.isInViewDistance` (`isWithinDistance` without the outer ring).
pub(in crate::game::sim) fn in_view(center: (i32, i32), view: i32, c: (i32, i32)) -> bool {
    let dx = ((c.0 - center.0).abs() - 1).max(0) as i64;
    let dz = ((c.1 - center.1).abs() - 1).max(0) as i64;
    let far = dx.max(dz);
    let near = dx.min(dz);
    near * near + far * far < (view as i64) * (view as i64)
}

/// The receiver-to-source direction turned a quarter clockwise, as vanilla's azimuth.
fn azimuth(src: [f64; 3], rx: [f64; 3]) -> f32 {
    let (dx, dz) = (rx[0] - src[0], rx[2] - src[2]);
    // `Vec3.rotateClockwise90`: (x, y, z) -> (-z, y, x).
    crate::game::mob::atan2(dx, -dz) as f32
}

impl Waypoints {
    pub fn by_hand(&self) -> &[i32] {
        &self.by_hand
    }
    /// All levels' connections, once nobody is at them any more.
    fn levels(&mut self) -> &mut HashMap<Dim, LevelWaypoints> {
        for a in std::mem::take(&mut self.away) {
            a.work.finish(crew());
            let (level, out) = a.done.lock().take().expect("the work is done");
            self.settled.insert(a.dim, level);
            self.said.push(out);
        }
        &mut self.settled
    }
    /// A level ticks on its own for now (apart.rs)...
    pub fn take_level(&mut self, d: Dim) -> LevelWaypoints {
        self.levels().remove(&d).unwrap_or_default()
    }
    /// ...and is back.
    pub fn put_level(&mut self, d: Dim, l: LevelWaypoints) {
        self.levels().insert(d, l);
    }
}

impl LevelWaypoints {
    /// Let go of the receivers (`removePlayer`: they drop every connection) and transmitters
    /// (untracked by everyone) that `keep_*` does not hold on to.
    fn retain(&mut self, out: &mut Outbox, keep_rx: impl Fn(i32) -> bool, keep_tx: impl Fn(i32) -> bool) {
        let slots = &self.slots;
        let mut untracked: Vec<Option<u32>> = vec![None; slots.len()];
        let mut untrack = |out: &mut Outbox, i: usize| {
            let uuid = slots[i].as_ref().map(|s| s.uuid).unwrap_or_default();
            *untracked[i].get_or_insert_with(|| out.write(1, uuid, None))
        };
        let gone: Vec<usize> = (0..slots.len()).filter(|&i| slots[i].as_ref().is_some_and(|s| !keep_tx(s.id))).collect();
        self.rxs.retain(|&r, st| {
            let keep = keep_rx(r);
            let mut picks = Vec::new();
            if keep {
                for &i in &gone {
                    if st.conns.get_mut(i).and_then(Option::take).is_some() {
                        picks.push(untrack(out, i));
                    }
                }
            } else {
                picks.extend((0..st.conns.len()).filter(|&i| st.conns[i].is_some()).map(|i| untrack(out, i)));
            }
            out.send(r, picks);
            keep
        });
        for i in gone {
            if let Some(s) = self.slots[i].take() {
                self.slot_of.remove(&s.id);
            }
        }
    }

    /// This tick's transmitters in their slots; the ones that are gone are let go of.
    fn seat(&mut self, txs: &[Tx], rxs: &[Rx], out: &mut Outbox) -> Vec<TxNow> {
        let remake = std::mem::take(&mut self.remake);
        let retrack = std::mem::take(&mut self.retrack);
        for s in self.slots.iter_mut().flatten() {
            s.live = false;
        }
        for t in txs {
            if let Some(&i) = self.slot_of.get(&t.id)
                && let Some(s) = self.slots[i].as_mut()
            {
                s.live = true;
            }
        }
        let live: FxHashSet<i32> = self.slots.iter().flatten().filter(|s| s.live).map(|s| s.id).collect();
        let receiving: FxHashSet<i32> = rxs.iter().map(|r| r.id).collect();
        self.retain(out, |r| receiving.contains(&r), |t| live.contains(&t));
        let mut free = (0..self.slots.len()).filter(|&i| self.slots[i].is_none()).collect::<Vec<_>>().into_iter();
        let mut now = Vec::with_capacity(txs.len());
        for t in txs {
            let slot = match self.slot_of.get(&t.id) {
                Some(&i) => i,
                None => {
                    let i = free.next().unwrap_or(self.slots.len());
                    if i == self.slots.len() {
                        self.slots.push(None);
                    }
                    self.slot_of.insert(t.id, i);
                    i
                }
            };
            let s = self.slots[slot].get_or_insert_with(|| Slot { id: t.id, uuid: t.uuid, icon: t.icon.make(), last: None, still: 0, live: true });
            if !t.icon.is(&s.icon) {
                s.icon = t.icon.make();
            }
            let moved = s.last.map_or(f64::INFINITY, |l| dist(l.0, t.pos));
            s.still = if moved > 0.0 { 0 } else { s.still.saturating_add(1) };
            now.push(TxNow {
                slot,
                id: t.id,
                uuid: t.uuid,
                pos: t.pos,
                block: block_of(t.pos),
                chunk: chunk_of(t.pos),
                spectator: t.spectator,
                range: t.range,
                icon: s.icon.clone(),
                remake: remake.contains(&t.id),
                retrack: retrack.iter().filter(|&&id| id == t.id).count(),
                follow: t.walks && moved <= FAST && s.still < SETTLED && s.icon.style == DEFAULT_STYLE,
                said_block: [None; 3],
                said_chunk: [None; 3],
            });
        }
        now
    }

    /// The transmitters by slot, and how far apart any two of all these can be.
    fn row(&self, txs: &[TxNow], rxs: &[Rx], relook: &[i32]) -> (Row, f64) {
        let n = self.slots.len();
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in txs.iter().map(|t| &t.pos).chain(rxs.iter().map(|r| &r.pos)) {
            for k in 0..3 {
                (low[k], high[k]) = (low[k].min(p[k]), high[k].max(p[k]));
            }
        }
        // (A little more, whatever the rounding.)
        let apart = dist(low, high) * 1.000_001 + 1.0;
        let mut row = Row { at: [0; 3].map(|_| vec![0.0; n]), stirred: Bits::none(n), moved: Bits::none(n), narrow: Bits::none(n), follow: Bits::none(n) };
        for t in txs {
            for k in 0..3 {
                row.at[k][t.slot] = t.block[k] as f64 + 0.5;
            }
            let last = self.slots[t.slot].as_ref().and_then(|s| s.last);
            let stirred = t.remake || t.retrack > 0 || relook.contains(&t.id) || last.is_none_or(|(p, spectator, range)| block_of(p) != t.block || (spectator, range) != (t.spectator, t.range));
            row.stirred.put(t.slot, stirred);
            row.moved.put(t.slot, stirred || last.is_none_or(|l| l.0 != t.pos));
            row.narrow.put(t.slot, !(t.range > apart));
            row.follow.put(t.slot, t.follow);
        }
        (row, apart)
    }

    /// `bodies`: whether a receiver's client has a transmitter's body.
    ///
    /// Vanilla looks at every pair again whenever one of the two moves. Nearly all of them are
    /// shown the block the other is in, and that stays right until the other leaves the block:
    /// so only who came to another block is looked at by everyone, and only the other
    /// connections (`RxState::odd`) by who moved.
    fn update(&mut self, txs: &[Tx], rxs: &[Rx], bodies: &Bodies, out: &mut Outbox) {
        let relook = std::mem::take(&mut self.relook);
        let mut txs = self.seat(txs, rxs, out);
        let (row, apart) = self.row(&txs, rxs, &relook);
        let mut in_slot = vec![usize::MAX; self.slots.len()];
        let mut placed = vec![bodies.find(-1); self.slots.len()];
        for (i, t) in txs.iter().enumerate() {
            in_slot[t.slot] = i;
            placed[t.slot] = bodies.find(t.id);
        }
        let words = row.stirred.0.len();
        for r in rxs {
            let st = self.rxs.entry(r.id).or_default();
            let side = (r.pos, r.spectator, r.range);
            let r_moved = st.last != Some(side);
            // Something else than its place changed, or its own range matters.
            let other_eyes = st.cannot_see != r.cannot_see || !(r.range > apart);
            let at_all = r_moved && (other_eyes || st.last.is_none_or(|l| (l.1, l.2) != (side.1, side.2)));
            if at_all {
                st.cannot_see.clone_from(&r.cannot_see);
            }
            // A moving player updates first with the old chunk view, then again once the
            // view follows (vanilla `setPosRaw`, then `ChunkMap.move`).
            let now_center = chunk_of(r.pos);
            let old_center = st.last.map(|l| chunk_of(l.0)).unwrap_or(now_center);
            st.last = Some(side);
            if st.conns.len() < self.slots.len() {
                st.conns.resize_with(self.slots.len(), || None);
            }
            st.held.0.resize(words, 0);
            st.odd.0.resize(words, 0);
            let mut picks = Vec::new();
            for w in 0..words {
                let special = st.odd.0[w] | row.narrow.0[w];
                let look = match (at_all, r_moved) {
                    (true, _) => u64::MAX,
                    (_, true) => row.stirred.0[w] | special,
                    _ if other_eyes => row.moved.0[w],
                    _ => row.stirred.0[w] | row.moved.0[w] & special,
                };
                each_bit(look, w, |slot| {
                    let Some(t) = in_slot.get(slot).and_then(|&i| txs.get_mut(i)) else { return };
                    if old_center != now_center {
                        pair(t, r, old_center, true, st, out, &mut picks);
                    }
                    pair(t, r, now_center, old_center == now_center, st, out, &mut picks);
                    let plain = t.id == r.id || matches!(st.conns[slot], Some(Conn { shown: Shown::Block(b), .. }) if b == t.block);
                    st.odd.put(slot, !plain);
                });
            }
            // Tell what can no longer wait, whoever moved.
            let viewer = bodies.find(r.id);
            for w in 0..words {
                let held = st.held.0[w];
                if held == 0 {
                    continue;
                }
                let near = row.near(w, r.pos);
                // (What waited last time and was not stirred since is as far behind as it was.)
                let waits = if r.follows { near & row.follow.0[w] & !row.stirred.0[w] & !st.odd.0[w] } else { 0 };
                // (Nearly all of them; what each was told is not even read for it.)
                let mut look = held & !waits;
                each_bit(held & waits, w, |slot| look |= (!bodies.has(viewer, placed[slot]) as u64) << (slot % 64));
                each_bit(look, w, |slot| {
                    let wait = 'wait: {
                        let (Some(c), Some(t)) = (st.conns[slot].as_mut(), in_slot.get(slot).and_then(|&i| txs.get_mut(i))) else { break 'wait false };
                        let Some(told) = c.told else { break 'wait false };
                        let wait = r.follows && told != t.block && c.shown == Shown::Block(t.block) && t.follow && same_dot(told, t.block, r.pos) && bodies.has(viewer, placed[slot]);
                        if !wait {
                            c.told = None;
                            if c.shown != Shown::Block(told) {
                                picks.push(out.say(2, t, &c.icon, c.shown));
                            }
                        }
                        wait
                    };
                    if !wait {
                        st.held.put(slot, false);
                    }
                });
            }
            out.send(r.id, picks);
        }
        for t in &txs {
            if let Some(s) = self.slots[t.slot].as_mut() {
                s.last = Some((t.pos, t.spectator, t.range));
            }
        }
    }
}

/// Whether a client at `eye` that has the body draws the same with the block `told` as with
/// `now`: the dot comes from the body for both, and it is of the same size.
fn same_dot(told: [i32; 3], now: [i32; 3], eye: [f64; 3]) -> bool {
    let size = |b: [i32; 3]| match dist(b.map(|v| v as f64 + 0.5), eye) {
        // `WaypointStyle.sprite` with the four sprites of the default style.
        d if d < NEAREST => 0,
        d if d >= REALLY_FAR => 3,
        d => 1 + ((d - NEAREST) / (REALLY_FAR - NEAREST) * 2.0) as u8,
    };
    (0..3).map(|k| (told[k] - now[k]).abs()).sum::<i32>() <= LEFT_BEHIND && size(told) == size(now)
}

/// One transmitter and one receiver whose chunk view is centred on `center`. `first`: this
/// tick's first look at the pair, which also takes care of changed icons and teams.
fn pair(t: &mut TxNow, r: &Rx, center: (i32, i32), first: bool, st: &mut RxState, out: &mut Outbox, picks: &mut Vec<u32>) {
    if t.id == r.id {
        return;
    }
    let RxState { conns, held, .. } = st;
    let conn = &mut conns[t.slot];
    let d = dist(t.pos, r.pos);
    // `doesSourceIgnoreReceiver`.
    let ignored = r.cannot_see.contains(&t.id) || !r.spectator && (t.spectator || d >= t.range.min(r.range));
    // Nearly every pair: shown at a block, and still there.
    if let Some(Conn { shown: Shown::Block(b), .. }) = conn
        && *b == t.block
        && !ignored
        && !t.remake
        && t.retrack == 0
    {
        return;
    }
    let far = d > REALLY_FAR;
    let visible = in_view(center, r.view, t.chunk);
    if first && t.remake && conn.take().is_some() {
        // A new icon: /waypoint untracks the transmitter everywhere, then tracks it again
        // (`WaypointCommand.mutateIcon`).
        picks.push(out.write(1, t.uuid, None));
    }
    // A client that has the body may be left with the block it was told (what it was told then).
    let mut leave = |c: &Conn, slot: usize, follow: bool, now: Shown| match (c.shown, now) {
        (Shown::Block(b), Shown::Block(_)) if follow && r.follows => {
            held.put(slot, true);
            c.told.or(Some(b))
        }
        _ => None,
    };
    // `createConnection`: a new one, or none where the receiver is ignored.
    let mut connect = |conn: &mut Option<Conn>, t: &mut TxNow| {
        // What a new connection shows (`makeWaypointConnectionWith`).
        let fresh = (!ignored).then(|| {
            if far {
                Shown::Azimuth(azimuth(t.pos, r.pos))
            } else if !visible {
                Shown::Chunk(t.chunk.0, t.chunk.1)
            } else {
                Shown::Block(t.block)
            }
        });
        match fresh {
            Some(shown) => {
                let icon = t.icon.clone();
                // Vanilla tracks again (as when somebody crosses the edges of two blocks in one
                // tick, or runs fast). To a client that shows the player in the same way with the
                // same icon this is the same as an update, which takes fewer bytes.
                let shows = conn.as_ref().is_some_and(|c| Arc::ptr_eq(&c.icon, &icon) && std::mem::discriminant(&c.shown) == std::mem::discriminant(&shown));
                let told = conn.as_ref().filter(|_| shows).and_then(|c| leave(c, t.slot, t.follow, shown));
                if told.is_none() {
                    picks.push(out.say(if shows { 2 } else { 0 }, t, &icon, shown));
                }
                *conn = Some(Conn { shown, icon, told });
            }
            None => {
                if conn.take().is_some() {
                    picks.push(out.write(1, t.uuid, None));
                }
            }
        }
    };
    if first {
        // A team change: `createConnection` again (a connection keeps the icon it was made
        // with until then).
        for _ in 0..t.retrack {
            connect(conn, t);
        }
    }
    let Some(c) = conn else {
        connect(conn, t);
        return;
    };
    let broken = match c.shown {
        Shown::Azimuth(_) => ignored || visible || !far,
        Shown::Chunk(x, z) => (t.chunk.0 - x).abs().max((t.chunk.1 - z).abs()) > 1 || ignored || in_view(center, r.view, (x, z)),
        Shown::Block(b) => (t.block[0] - b[0]).abs() + (t.block[1] - b[1]).abs() + (t.block[2] - b[2]).abs() > 1 || ignored,
    };
    if broken {
        connect(conn, t);
        return;
    }
    // `update`: send only when the position (or angle) moved on.
    let now = match c.shown {
        Shown::Block(_) => Shown::Block(t.block),
        Shown::Chunk(..) => Shown::Chunk(t.chunk.0, t.chunk.1),
        Shown::Azimuth(a) => {
            let n = azimuth(t.pos, r.pos);
            if (n - a).abs() > 0.008_726_646 { Shown::Azimuth(n) } else { Shown::Azimuth(a) }
        }
    };
    if now != c.shown {
        c.told = leave(c, t.slot, t.follow, now);
        c.shown = now;
        if c.told.is_none() {
            picks.push(out.say(2, t, &c.icon, now));
        }
    }
}

impl Sim {
    /// How far a player's client is sent chunks (`getChunkTrackingView`); none for a Java
    /// client that has not said yet how far it looks.
    pub(in crate::game::sim) fn chunk_view(&self, p: &Player) -> Option<i32> {
        match (p.view, p.snap.edition) {
            (v, _) if v > 0 => Some(v.min(self.view_in(&self.world))),
            (_, Edition::Bedrock) if p.chunk_radius > 0 => Some(p.chunk_radius.min(self.view_in(&self.world))),
            (_, Edition::Bedrock) => Some(self.view_in(&self.world)),
            _ => None,
        }
    }

    /// Of a player: as a transmitter (a range of 0: they are none), how far they receive, and how far they see if they do.
    #[inline]
    fn waypoint_side(&self, p: &Player) -> (Side, f64, Option<i32>) {
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let receive = p.attr(39);
        // Crouching multiplies the transmit range by zero (`waypoint_transmit_range_crouch`).
        // A player who stops receiving stops transmitting too (vanilla `removePlayer`
        // untracks them).
        let range = if p.env.sneaking || !(receive > 0.0) || p.age == 0 { 0.0 } else { p.attr(attribute::WAYPOINT_TRANSMIT_RANGE) };
        // The receiver's chunk tracking view; a Java client's first wait for its view
        // distance (it comes right after joining).
        ((pos, p.gamemode == 3, range), receive, if receive > 0.0 { self.chunk_view(p) } else { None })
    }

    /// Whether `waypoint_sides` would still be these. (Who changes an icon, a team or who sees whom takes the
    /// connections back, `Waypoints::levels`: that is not looked at.)
    fn waypoint_sides_are(&self, sides: &(Vec<Tx>, Vec<Rx>)) -> bool {
        let (mut txs, mut rxs) = (sides.0.iter(), sides.1.iter());
        for (&id, p) in self.players.iter().filter(|(_, p)| !p.body_gone()) {
            let (side, receive, view) = self.waypoint_side(p);
            let sends = side.2 <= 0.0 || txs.next().is_some_and(|t| t.id == id && (t.pos, t.spectator, t.range) == side && t.walks == p.vehicle.is_none());
            let receives = view.is_none_or(|view| rxs.next().is_some_and(|r| r.id == id && (r.pos, r.spectator, r.range, r.view) == (side.0, side.1, receive, view)));
            if !sends || !receives {
                return false;
            }
        }
        // (Mobs that are on the bar are few, if there are any.)
        rxs.next().is_none() && (txs.next().is_none() || *sides == self.waypoint_sides())
    }

    /// The transmitters and receivers this tick.
    fn waypoint_sides(&self) -> (Vec<Tx>, Vec<Rx>) {
        let mut tx = Vec::new();
        let mut rx = Vec::new();
        for (&id, p) in &self.players {
            // (`ServerLevel.EntityCallbacks.onTrackingEnd`)
            if p.body_gone() {
                continue;
            }
            let (side, receive, view) = self.waypoint_side(p);
            let (pos, spectator, range) = side;
            if range > 0.0 {
                let icon = p.extra.compound("locator_bar_icon").map(Icon::from_nbt).unwrap_or_default();
                tx.push(Tx { id, uuid: p.snap.uuid, pos, spectator, range, icon: self.waypoint_icon(id, &icon), walks: p.vehicle.is_none() });
            }
            if let Some(view) = view {
                rx.push(Rx { id, pos, spectator, range: receive, view, cannot_see: p.cannot_see.clone(), follows: p.snap.edition == Edition::Java && !spectator });
            }
        }
        let by_hand = self.knows().map_or_else(|| self.cmd.waypoints.by_hand(), |s| &s.by_hand);
        for (mobs, _) in self.lists_of(self.dim()) {
            // (Hardly any does.)
            let transmit = mobs.seen_of_busy(|id, m, out: &mut Vec<_>| {
                if !m.removed && m.t.has(MobType::LIVING) {
                    let range = m.attrs.get(mob_attr::WAYPOINT_TRANSMIT_RANGE);
                    if range > 0.0 || by_hand.contains(&id) {
                        out.push((id, range));
                    }
                }
            });
            for (id, range) in transmit {
                if let Some(m) = mobs.get(&id) {
                    let icon = m.locator_icon.as_deref().map(Icon::from_nbt).unwrap_or_default();
                    tx.push(Tx { id, uuid: m.uuid, pos: m.pos, spectator: false, range, icon: self.waypoint_icon(id, &icon), walks: false });
                }
            }
        }
        (tx, rx)
    }

    /// `Icon.cloneAndAssignStyle`: the entity's own colour, else its team's.
    fn waypoint_icon(&self, id: i32, icon: &Icon) -> IconNow {
        let color = icon.color.or_else(|| {
            if self.no_teams() {
                return None;
            }
            let holder = self.score_name(id);
            let team = holder.with(|h| self.teams().team_of(h))?;
            // Black shows as dark grey on the bar.
            (team.color < 16).then(|| if team.color == 0 { 0x303030 } else { team_rgb(team.color) })
        });
        IconNow { style: icon.style.clone(), color }
    }

    /// A player joined or left a team, or their team changed (`ServerScoreboard
    /// .updatePlayerWaypoint`): their locator bar colour may differ.
    pub(in crate::game::sim) fn waypoint_team_changed(&mut self, holder: &str) {
        if let Some(p) = self.players.named(holder) {
            let (id, d) = (p.snap.id, p.snap.dim);
            self.cmd.waypoints.levels().entry(d).or_default().retrack.push(id);
        }
    }

    /// A plugin hid a player from someone, or shows them again.
    pub(in crate::game::sim) fn waypoint_sight_changed(&mut self, id: i32) {
        if let Some(d) = self.players.get(&id).map(|p| p.snap.dim) {
            let relook = &mut self.cmd.waypoints.levels().entry(d).or_default().relook;
            if !relook.contains(&id) {
                relook.push(id);
            }
        }
    }

    /// Players who left a level that stopped ticking (nobody is left in it) still hold
    /// its connections: untrack them, as vanilla does when a player leaves a level.
    fn waypoint_leave_levels(&mut self, out: &mut Outbox) {
        let here = self.dim();
        for (&d, st) in self.cmd.waypoints.levels().iter_mut() {
            if d == here {
                continue;
            }
            let players = &self.players;
            st.retain(out, |r| players.get(&r).is_some_and(|p| p.snap.dim == d), |t| !players.get(&t).is_some_and(|p| p.snap.dim != d));
        }
    }

    /// Every tick of each level: connect, update and break its locator bar connections.
    pub(in crate::game::sim) fn tick_waypoints(&mut self) {
        let mut out = Outbox::default();
        if !self.rules.bool("locator_bar") {
            // `breakAllConnections`, in every level.
            // (One dimension alone can be without: that is not the others' matter.)
            let mut all = if self.rules.split() && self.knows().is_none() {
                let here = self.dim();
                HashMap::from([(here, self.cmd.waypoints.take_level(here))])
            } else if self.knows().is_some() { HashMap::from([(self.dim(), std::mem::take(&mut self.waypoints_here))]) } else { std::mem::take(self.cmd.waypoints.levels()) };
            for st in all.values_mut() {
                st.retain(&mut out, |_| false, |_| true);
            }
        } else {
            let apart = self.knows().is_some();
            if !apart {
                self.waypoint_leave_levels(&mut out);
            }
            let (txs, rxs) = self.waypoint_sides();
            let here = self.dim();
            let mut level = if apart { std::mem::take(&mut self.waypoints_here) } else { self.cmd.waypoints.take_level(here) };
            level.update(&txs, &rxs, &self.bodies(), &mut out);
            if apart { self.waypoints_here = level } else { self.cmd.waypoints.put_level(here, level) }
        }
        self.send_waypoints(out);
    }

    /// Whether a helper does it (not with few players).
    fn waypoints_by_helper(&self) -> bool {
        self.knows().is_none() && self.rules.bool("locator_bar") && self.players.len() >= FEW && crew().helpers() > 0
    }

    /// The same by a helper, if there is one, as soon as those who ride have moved: it takes about as long as all
    /// that is still to come in the tick. `waypoints_told` sends what comes of it.
    pub(in crate::game::sim) fn waypoints_soon(&mut self) {
        if self.waypoints_by_helper() {
            self.waypoints_begin();
        }
    }

    /// At the end of the level's tick: whoever was moved or changed since `waypoints_soon` (by a command block,
    /// for one) has it done once more.
    pub(in crate::game::sim) fn waypoints_settle(&mut self) {
        let begun = if self.waypoints_by_helper() { self.cmd.waypoints.away.iter().find(|a| a.dim == self.dim()).map(|a| a.sides.clone()) } else { None };
        if begun.is_none_or(|b| !self.waypoint_sides_are(&b)) {
            // (What was found out early goes out first: the second time it may be sent at once. Areas have no helper
            // at it, and asking would put them together.)
            if self.knows().is_none() {
                self.waypoints_told();
            }
            self.waypoints_begin();
        }
    }

    fn waypoints_begin(&mut self) {
        if !self.waypoints_by_helper() {
            return self.tick_waypoints();
        }
        let mut out = Outbox::default();
        self.waypoint_leave_levels(&mut out);
        self.send_waypoints(out);
        let (dim, sides) = (self.dim(), Arc::new(self.waypoint_sides()));
        let Some(bodies) = self.bodies().kept() else { return self.tick_waypoints() };
        let level = self.cmd.waypoints.take_level(dim);
        let done = Arc::new(Mutex::new(None));
        let (job, to) = (Mutex::new(Some((level, sides.clone(), bodies))), done.clone());
        let work = crew().soon(1, move |_| {
            let Some((mut level, sides, bodies)) = job.lock().take() else { return };
            let mut out = Outbox::default();
            level.update(&sides.0, &sides.1, &bodies, &mut out);
            *to.lock() = Some((level, out));
        });
        self.cmd.waypoints.away.push(Away { dim, work, done, sides });
    }

    /// What helpers have found out for the locator bars goes out. (Before somebody goes to another level, too:
    /// their client forgets the bar of this one then.)
    pub(in crate::game::sim) fn waypoints_told(&mut self) {
        self.cmd.waypoints.levels();
        for out in std::mem::take(&mut self.cmd.waypoints.said) {
            self.send_waypoints(out);
        }
    }

    /// Before levels tick side by side: whoever has left a level lets go of its connections.
    pub(in crate::game::sim) fn waypoints_before_levels(&mut self) {
        if self.rules.split() || self.rules.bool("locator_bar") {
            let mut out = Outbox::default();
            let players = &self.players;
            for (&d, st) in self.cmd.waypoints.levels().iter_mut() {
                st.retain(&mut out, |r| players.get(&r).is_some_and(|p| p.snap.dim == d), |t| !players.get(&t).is_some_and(|p| p.snap.dim != d));
            }
            self.send_waypoints(out);
        }
    }

    fn send_waypoints(&self, out: Outbox) {
        if out.picks.is_empty() {
            return;
        }
        let batch = Arc::new(WaypointBatch { msgs: out.msgs, wire: Default::default() });
        for (r, picks) in out.picks {
            if let Some(p) = self.players.get(&r) {
                p.send(Event::Cmd(Arc::new(CmdEvent::Waypoints { batch: batch.clone(), picks })));
            }
        }
    }

    // ------------------------------------------------------------ the command

    pub(super) fn cmd_waypoint(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        if path.get(1) == Some(&"list") {
            return self.waypoint_list(src);
        }
        let targets = self.arg_entities(a, "waypoint", src)?;
        let Some(&id) = targets.first() else { return Err(CmdError::key("argument.entity.notfound.entity")) };
        self.enter_ent(id);
        let living = self.players.contains_key(&id) || self.mob(id).is_some_and(|m| m.t.has(MobType::LIVING));
        if !living {
            return Err(CmdError::key("argument.waypoint.invalid"));
        }
        let mut icon = self.icon_of(id);
        let msg = match (path.get(3).copied(), path.get(4).copied()) {
            (Some("color"), Some("reset")) => {
                icon.color = None;
                Text::key("commands.waypoint.modify.color.reset")
            }
            (Some("color"), Some("hex")) => {
                let Some(Arg::HexColor(c)) = a.get("color") else { return Err(CmdError::key("command.unknown.argument")) };
                icon.color = Some((*c | 0xFF00_0000) as i32);
                Text::tr("commands.waypoint.modify.color", vec![Text::plain(format!("{:06X}", c & 0xFFFFFF)).color(&format!("#{:06X}", c & 0xFFFFFF))])
            }
            (Some("color"), _) => {
                let Some(Arg::Color(c)) = a.get("color") else { return Err(CmdError::key("command.unknown.argument")) };
                icon.color = Some(team_rgb(*c));
                let name = crate::command::args::TEAM_COLORS[*c as usize];
                Text::tr("commands.waypoint.modify.color", vec![Text::plain(name).color(name)])
            }
            (Some("style"), Some("reset")) => {
                icon.style = None;
                Text::key("commands.waypoint.modify.style")
            }
            _ => {
                let s = a.str("style").unwrap_or("default");
                let s = if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") };
                icon.style = (s != DEFAULT_STYLE).then_some(s);
                Text::key("commands.waypoint.modify.style")
            }
        };
        self.set_icon(id, icon);
        ok!(self, src, msg, false);
        Ok(0)
    }

    fn icon_of(&self, id: i32) -> Icon {
        match self.players.get(&id) {
            Some(p) => p.extra.compound("locator_bar_icon").map(Icon::from_nbt).unwrap_or_default(),
            None => self.mobs.list.get(&id).and_then(|m| m.locator_icon.as_deref()).map(Icon::from_nbt).unwrap_or_default(),
        }
    }

    /// `mutateIcon`: untrack, change, track again (receivers get the new icon).
    fn set_icon(&mut self, id: i32, icon: Icon) {
        match self.players.get_mut(&id) {
            Some(p) => {
                if icon.has_data() {
                    p.extra.insert("locator_bar_icon", crate::nbt::Tag::Compound(icon.to_nbt()));
                } else {
                    p.extra.remove("locator_bar_icon");
                }
            }
            None => {
                let mut by_hand = std::mem::take(&mut self.cmd.waypoints.by_hand);
                by_hand.retain(|&m| m != id && self.ent_anywhere(m).is_some());
                by_hand.push(id);
                self.cmd.waypoints.by_hand = by_hand;
                if let Some(m) = self.mob_mut(id) {
                    m.locator_icon = icon.has_data().then(|| Box::new(icon.to_nbt()));
                }
            }
        }
        let d = self.players.get(&id).map_or(self.dim(), |p| p.snap.dim);
        self.cmd.waypoints.levels().entry(d).or_default().remake.push(id);
    }

    /// `/waypoint list`.
    fn waypoint_list(&mut self, src: &Source) -> CResult<i32> {
        // The source's level (commands run in it).
        let dim = self.dim().key();
        let (mut txs, _) = self.waypoint_sides();
        txs.sort_unstable_by_key(|t| t.id);
        if txs.is_empty() {
            ok!(self, src, Text::tr("commands.waypoint.list.empty", vec![t(dim)]), false);
            return Ok(0);
        }
        let name = |tx: &Tx| {
            let (id, pos) = (tx.id, tx.pos);
            let b = block_of(pos);
            self.display_name(id)
                .suggest(&format!("/execute in {dim} run tp @s {} {} {}", b[0], b[1], b[2]))
                .hover(Text::key("chat.coordinates.tooltip"))
                .color(&format!("#{:06X}", self.icon_of(id).color.unwrap_or(-1) & 0xFFFFFF))
        };
        let names = Text::list(txs.iter().map(name).collect());
        let n = txs.len();
        ok!(self, src, Text::tr("commands.waypoint.list.success", vec![t(n), t(dim), names]), false);
        Ok(n as i32)
    }
}

fn kind_of(s: Shown) -> WaypointKind {
    match s {
        Shown::Block(b) => WaypointKind::Block(b),
        Shown::Chunk(x, z) => WaypointKind::Chunk(x, z),
        Shown::Azimuth(a) => WaypointKind::Azimuth(a),
    }
}

/// `TeamColor.rgb()` (the chat colour's value).
fn team_rgb(c: u8) -> i32 {
    const RGB: [i32; 16] = [
        0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55,
        0xFFFFFF,
    ];
    RGB.get(c as usize).copied().unwrap_or(0xFFFFFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::sim;

    /// The bar is switched off, or nobody knows any more who is shown whose body, after the helper has begun:
    /// what it says then goes out before what is newer.
    #[test]
    fn what_was_found_out_early_is_sent_before_what_is_newer() {
        for off in [true, false] {
            let mut t = sim("waypoint-late");
            let mut clients = BTreeMap::new();
            for i in 0..3 {
                let (id, q) = join(&mut t, [i as f64 * 20.0, -60.0, 0.0]);
                let p = t.players.get_mut(&id).unwrap();
                (p.view, p.age) = (10, 1);
                clients.insert(id, (q, HashMap::<Uuid, WaypointKind>::new()));
            }
            let first = *clients.keys().next().unwrap();
            for tick in 0..20 {
                t.players.values_mut().for_each(|p| p.snap.pos.x += 3.0);
                t.track_players();
                t.waypoints_soon();
                assert!(!t.cmd.waypoints.away.is_empty(), "a helper has begun");
                let late = tick % 5 == 4;
                if late && off {
                    t.console_command("gamerule locator_bar false", true);
                } else if late {
                    t.take_body(first);
                    assert!(t.bodies().kept().is_none());
                    t.players.get_mut(&first).unwrap().snap.pos.x += 7.0;
                }
                t.waypoints_settle();
                t.waypoints_told();
                for (&id, (q, shown)) in clients.iter_mut() {
                    while let Ok(e) = q.try_recv() {
                        let Event::Cmd(c) = &*e else { continue };
                        let CmdEvent::Waypoints { batch, picks } = &**c else { continue };
                        for m in picks.iter().map(|&i| &batch.msgs[i as usize]) {
                            match (m.op, &m.body) {
                                (0, Some((_, k))) => _ = shown.insert(m.uuid, *k),
                                (1, None) => _ = shown.remove(&m.uuid).expect("it was shown"),
                                (2, Some((_, k))) => *shown.get_mut(&m.uuid).expect("it is shown") = *k,
                                _ => panic!("an operation nobody knows"),
                            }
                        }
                    }
                    if late && off {
                        assert!(shown.is_empty(), "tick {tick}: dots stay without a bar: {shown:?}");
                        continue;
                    }
                    for p in t.players.values().filter(|p| p.snap.id != id) {
                        let b = block_of([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
                        let Some(WaypointKind::Block(s)) = shown.get(&p.snap.uuid) else { panic!("tick {tick}: {:?} for {b:?}", shown.get(&p.snap.uuid)) };
                        assert!((0..3).map(|k| (s[k] - b[k]).abs()).sum::<i32>() <= 2, "tick {tick}: {s:?} for {b:?}");
                    }
                }
                if late && off {
                    t.console_command("gamerule locator_bar true", true);
                }
            }
        }
    }

    /// What a client shows after its updates: every other player where they are, as exactly
    /// as its view allows, in the colour they had when they were tracked. Where a client has
    /// the body of someone who walks, the block may be an older one as long as the client goes
    /// by the body (three blocks at most) and shows a dot of the same size.
    #[test]
    fn clients_end_up_showing_everyone_where_they_are() {
        let mut t = sim("waypoint-model");
        let mut r = fastrand::Rng::with_seed(3);
        let mut rx = BTreeMap::new();
        let far = 1200.0;
        let (mut heading, mut behind, mut exact, mut again) = (HashMap::new(), 0, 0, 0);
        for i in 0..12 {
            let (id, q) = join(&mut t, [(r.f64() - 0.5) * far, -60.0, (r.f64() - 0.5) * far]);
            let p = t.players.get_mut(&id).unwrap();
            (p.view, p.age) = (2 + i % 9 * 2, 1);
            if i % 6 == 5 {
                p.snap.edition = Edition::Bedrock;
            }
            rx.insert(id, (q, HashMap::<Uuid, (String, WaypointKind)>::new()));
        }
        for tick in 0..4000 {
            // Everybody stands still at times.
            let rest = tick % 200 >= 180;
            for &id in rx.keys() {
                let Some(p) = t.players.get_mut(&id) else { continue };
                if rest {
                    continue;
                }
                // Whatever keeps them from walking in plain sight does not last.
                if r.u8(0..12) == 0 {
                    (p.gamemode, p.vehicle, p.env.sneaking) = (1, None, false);
                    let (hidden, icon) = (p.hidden.is_some(), p.extra.get("locator_bar_icon").is_some());
                    if hidden {
                        t.plug_hide(id, None);
                    }
                    if icon {
                        t.console_command(&format!("waypoint modify p{id} style reset"), true);
                    }
                    continue;
                }
                match r.u8(0..200) {
                    0..20 => {
                        p.snap.pos.x += (r.f64() - 0.5) * 2.0;
                        p.snap.pos.z += (r.f64() - 0.5) * 2.0;
                    }
                    20..23 => {
                        heading.insert(id, r.f64() * std::f64::consts::TAU);
                    }
                    23 => p.gamemode = if p.gamemode == 3 { 1 } else { 3 },
                    24 => p.vehicle = if p.vehicle.is_none() { Some(1) } else { None },
                    70.. => {
                        let a = heading.get(&id).copied().unwrap_or_default();
                        p.snap.pos.x += a.cos() * 0.3;
                        p.snap.pos.z += a.sin() * 0.3;
                    }
                    60 => {
                        let far = if r.bool() { far } else { 300.0 };
                        (p.snap.pos.x, p.snap.pos.z) = ((r.f64() - 0.5) * far, (r.f64() - 0.5) * far);
                    }
                    61..64 => p.snap.pos.x += 16.0,
                    64 => p.env.sneaking = !p.env.sneaking,
                    65 => {
                        t.console_command(&format!("waypoint modify p{id} style set s{tick}"), true);
                    }
                    66 => {
                        let hide = p.hidden.is_none().then_some(SeenBy::Nobody);
                        t.plug_hide(id, hide);
                    }
                    _ => {}
                }
            }
            t.track_players();
            // By a helper two times in three, and then something changes at times before the level's tick is over.
            if tick % 3 == 0 {
                t.tick_waypoints();
            } else {
                t.waypoints_soon();
                if !rest && tick % 3 == 2 && r.u8(0..4) == 0 {
                    let id = *rx.keys().nth(r.usize(0..rx.len())).unwrap();
                    let p = t.players.get_mut(&id).unwrap();
                    match r.u8(0..5) {
                        0 => (p.snap.pos.x, p.snap.pos.z) = ((r.f64() - 0.5) * 300.0, (r.f64() - 0.5) * 300.0),
                        1 => p.gamemode = if p.gamemode == 3 { 1 } else { 3 },
                        2 => p.env.sneaking = !p.env.sneaking,
                        3 => {
                            t.console_command(&format!("waypoint modify p{id} style set late{tick}"), true);
                        }
                        _ => {
                            let hide = p.hidden.is_none().then_some(SeenBy::Nobody);
                            t.plug_hide(id, hide);
                        }
                    }
                    again += 1;
                }
                t.waypoints_settle();
                t.waypoints_told();
            }
            for (&id, (q, shown)) in rx.iter_mut() {
                while let Ok(e) = q.try_recv() {
                    let Event::Cmd(c) = &*e else { continue };
                    let CmdEvent::Waypoints { batch, picks } = &**c else { continue };
                    for &i in picks {
                        let m = &batch.msgs[i as usize];
                        match (m.op, &m.body) {
                            (0, Some((icon, k))) => {
                                shown.insert(m.uuid, (icon.style.clone(), *k));
                            }
                            (1, None) => assert!(shown.remove(&m.uuid).is_some(), "untracked twice"),
                            (2, Some((_, k))) => {
                                let c = shown.get_mut(&m.uuid).expect("updated before it was tracked");
                                assert_eq!(std::mem::discriminant(&c.1), std::mem::discriminant(k));
                                c.1 = *k;
                            }
                            other => panic!("{other:?}"),
                        }
                    }
                }
                let me = &t.players[&id];
                let at = |p: &crate::game::player::Player| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
                for p in t.players.values().filter(|p| p.snap.id != id) {
                    let Some((style, k)) = shown.get(&p.snap.uuid) else {
                        assert!(p.env.sneaking || p.hidden.is_some() || p.gamemode == 3, "{} does not see {}", me.snap.name, p.snap.name);
                        continue;
                    };
                    assert!((!p.env.sneaking && p.gamemode != 3 || me.gamemode == 3) && p.hidden.is_none());
                    let icon = p.extra.compound("locator_bar_icon").map(Icon::from_nbt).unwrap_or_default();
                    assert_eq!(style, icon.style.as_deref().unwrap_or(DEFAULT_STYLE));
                    let pos = at(p);
                    match *k {
                        WaypointKind::Block(b) if b == block_of(pos) => exact += 1,
                        WaypointKind::Block(b) => {
                            behind += 1;
                            let now = block_of(pos);
                            assert!((0..3).map(|k| (b[k] - now[k]).abs()).sum::<i32>() <= 2, "{b:?} for {now:?}");
                            assert!(same_dot(b, now, at(me)));
                            assert!(me.sees.contains(&p.snap.id), "the client has no body to go by");
                            assert!(me.snap.edition == Edition::Java && me.gamemode != 3 && p.vehicle.is_none());
                            assert!(tick % 200 < 180 + SETTLED, "still not told where {} stands", p.snap.name);
                        }
                        // (A chunk that has just come into view stays a chunk until the next
                        // move, as in vanilla.)
                        WaypointKind::Chunk(x, z) => assert_eq!((x, z), chunk_of(pos)),
                        WaypointKind::Azimuth(a) => {
                            assert!((a - azimuth(pos, at(me))).abs() <= 0.008_726_646);
                            assert!(dist(pos, at(me)) > REALLY_FAR);
                        }
                    }
                }
            }
        }
        assert!(behind > 1000 && exact > 1000 && again > 100, "all of it happens: {behind} {exact} {again}");
    }

    /// `LevelWaypoints::update` the way vanilla goes about it: whoever moved looks at everyone,
    /// and everyone at whoever moved.
    fn update_plainly(l: &mut LevelWaypoints, txs: &[Tx], rxs: &[Rx], bodies: &Bodies, out: &mut Outbox) {
        let relook = std::mem::take(&mut l.relook);
        let mut txs = l.seat(txs, rxs, out);
        let last = |l: &LevelWaypoints, t: &TxNow| l.slots[t.slot].as_ref().and_then(|s| s.last);
        let moved: Vec<bool> = txs.iter().map(|t| t.remake || t.retrack > 0 || relook.contains(&t.id) || last(l, t) != Some((t.pos, t.spectator, t.range))).collect();
        for r in rxs {
            let st = l.rxs.entry(r.id).or_default();
            let side = Some((r.pos, r.spectator, r.range));
            let r_moved = st.last != side;
            let now_center = chunk_of(r.pos);
            let old_center = st.last.map(|l| chunk_of(l.0)).unwrap_or(now_center);
            st.last = side;
            st.conns.resize_with(l.slots.len(), || None);
            st.held = Bits::none(l.slots.len());
            let mut picks = Vec::new();
            for first in [true, false] {
                if first && old_center == now_center {
                    continue;
                }
                for t in txs.iter_mut().enumerate().filter(|(i, _)| r_moved || moved[*i]).map(|(_, t)| t) {
                    pair(t, r, if first { old_center } else { now_center }, first || old_center == now_center, st, out, &mut picks);
                }
            }
            for t in &mut txs {
                let Some(c) = st.conns[t.slot].as_mut() else { continue };
                let Some(told) = c.told else { continue };
                let wait = r.follows && told != t.block && c.shown == Shown::Block(t.block) && t.follow && same_dot(told, t.block, r.pos) && bodies.has(bodies.find(r.id), bodies.find(t.id));
                if !wait {
                    c.told = None;
                    if c.shown != Shown::Block(told) {
                        picks.push(out.say(2, t, &c.icon, c.shown));
                    }
                }
            }
            out.send(r.id, picks);
        }
        for t in &txs {
            l.slots[t.slot].as_mut().unwrap().last = Some((t.pos, t.spectator, t.range));
        }
    }

    /// Looking only at what can have changed tells everyone the same as looking at it all.
    #[test]
    fn a_quick_look_misses_nothing() {
        struct One {
            pos: [f64; 3],
            heading: f64,
            pace: f64,
            spectator: bool,
            transmit: f64,
            receive: f64,
            view: i32,
            here: bool,
            follows: bool,
            walks: bool,
            color: Option<i32>,
            cannot_see: Vec<i32>,
        }
        let mut said = [0usize; 3];
        for (seed, area) in [(1, 60.0), (2, 260.0), (3, 700.0), (4, 2000.0)] {
            let mut r = fastrand::Rng::with_seed(seed);
            // (More than one word of bits.)
            let n = 90;
            let ids: Vec<i32> = (0..n).map(|i| i * 3 + 1).collect();
            let mut all: Vec<One> = (0..n)
                .map(|i| One {
                    pos: [(r.f64() - 0.5) * area, 64.0, (r.f64() - 0.5) * area],
                    heading: r.f64() * 6.3,
                    pace: 0.2,
                    spectator: false,
                    transmit: 6.0e7,
                    receive: 6.0e7,
                    view: 2 + i % 12,
                    here: r.bool(),
                    follows: i % 7 != 0,
                    walks: i % 11 != 0,
                    color: None,
                    cannot_see: Vec::new(),
                })
                .collect();
            let (mut quick, mut plain) = (LevelWaypoints::default(), LevelWaypoints::default());
            let mut rows = vec![u64::MAX; n as usize * 2];
            for tick in 0..1500 {
                for i in 0..n as usize {
                    let hide = ids[r.usize(0..n as usize)];
                    let p = &mut all[i];
                    match r.u16(0..1200) {
                        0..60 => p.heading = r.f64() * 6.3,
                        60..90 => p.pace = *r.choice(&[0.0, 0.0, 0.05, 0.22, 0.36, 0.9, 1.7]).unwrap(),
                        90..95 => p.pos = [(r.f64() - 0.5) * area, 64.0, (r.f64() - 0.5) * area],
                        95..97 => p.spectator = !p.spectator,
                        97..99 => p.transmit = *r.choice(&[6.0e7, 6.0e7, area * 0.3, area]).unwrap(),
                        99..101 => p.receive = *r.choice(&[6.0e7, 6.0e7, area * 0.3, area]).unwrap(),
                        101..104 => p.view = r.i32(2..20),
                        104..107 => p.here = !p.here,
                        107 => p.follows = !p.follows,
                        108 => p.walks = !p.walks,
                        109 => p.color = r.bool().then(|| r.i32(0..99)),
                        110 => {
                            // (Now and then nobody is told to look again: whoever moves does.)
                            if p.cannot_see.contains(&hide) { p.cannot_see.clear() } else { p.cannot_see.push(hide) }
                            if r.bool() {
                                quick.relook.push(hide);
                                plain.relook.push(hide);
                            }
                        }
                        111 => {
                            quick.remake.push(ids[i]);
                            plain.remake.push(ids[i]);
                        }
                        112 => {
                            quick.retrack.push(ids[i]);
                            plain.retrack.push(ids[i]);
                        }
                        113..118 => p.pos[1] += r.f64() * 4.0 - 2.0,
                        118 => rows[i * 2 + r.usize(0..2)] = r.u64(..) | r.u64(..),
                        _ => {}
                    }
                    p.pos[0] += p.heading.cos() * p.pace;
                    p.pos[2] += p.heading.sin() * p.pace;
                }
                let mut txs = Vec::new();
                let mut rxs = Vec::new();
                for (i, p) in all.iter().enumerate() {
                    if p.here {
                        txs.push(Tx { id: ids[i], uuid: Uuid::from_u128(ids[i] as u128), pos: p.pos, spectator: p.spectator, range: p.transmit, icon: IconNow { style: None, color: p.color }, walks: p.walks });
                    }
                    if p.here || i % 5 == 0 {
                        rxs.push(Rx { id: ids[i], pos: p.pos, spectator: p.spectator, range: p.receive, view: p.view, cannot_see: p.cannot_see.clone(), follows: p.follows && !p.spectator });
                    }
                }
                let bodies = Bodies::of(&ids, rows.clone());
                let mut told = |plainly: bool| {
                    let mut out = Outbox::default();
                    if plainly { update_plainly(&mut plain, &txs, &rxs, &bodies, &mut out) } else { quick.update(&txs, &rxs, &bodies, &mut out) }
                    let mut all = BTreeMap::<i32, Vec<(Uuid, String)>>::new();
                    for (id, picks) in &out.picks {
                        let msgs = picks.iter().map(|&k| &out.msgs[k as usize]);
                        all.entry(*id).or_default().extend(msgs.map(|m| (m.uuid, format!("{} {:?}", m.op, m.body))));
                    }
                    // (About one of them in the order it was said; between two it makes no difference.)
                    all.values_mut().for_each(|l| l.sort_by_key(|m| m.0));
                    all
                };
                let (a, b) = (told(false), told(true));
                assert_eq!(a, b, "seed {seed}, tick {tick}");
                a.values().flatten().for_each(|m| said[(m.1.as_bytes()[0] - b'0') as usize] += 1);
            }
        }
        assert!(said.iter().all(|&n| n > 10_000), "all of it happens: {said:?}");
    }

    #[test]
    fn a_walker_is_told_every_third_block() {
        let mut t = sim("waypoint-walker");
        let (a, _qa) = join(&mut t, [0.5, -60.0, 0.5]);
        let (b, mut qb) = join(&mut t, [20.5, -60.0, 0.5]);
        for id in [a, b] {
            let p = t.players.get_mut(&id).unwrap();
            (p.view, p.age) = (10, 1);
        }
        let mut told = |t: &mut crate::game::sim::redstone_tests::TestSim, blocks: usize| {
            let mut n = 0;
            for _ in 0..blocks * 4 {
                t.players.get_mut(&a).unwrap().snap.pos.z += 0.25;
                t.track_players();
                t.tick_waypoints();
                while let Ok(e) = qb.try_recv() {
                    if let Event::Cmd(c) = &*e
                        && let CmdEvent::Waypoints { picks, .. } = &**c
                    {
                        n += picks.len();
                    }
                }
            }
            n
        };
        assert_eq!(told(&mut t, 30), 11, "where it is, then every third of 30 blocks");
        // A spectator may look through other eyes: every block.
        t.players.get_mut(&b).unwrap().gamemode = 3;
        assert_eq!(told(&mut t, 30), 30);
    }
}
