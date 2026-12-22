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

use super::*;
use crate::game::attribute;
use crate::game::command_out::{CmdEvent, WaypointBatch, WaypointIcon, WaypointKind, WaypointMsg};
use crate::game::mob::MobType;
use crate::game::mob::types_gen::attr as mob_attr;
use crate::world::dim::Dim;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, HashMap};

/// Vanilla `WaypointTransmitter.REALLY_FAR_DISTANCE`.
const REALLY_FAR: f64 = 332.0;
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
        Icon { style, color: c.int("color").map(|v| v as i32 & 0xFFFFFF) }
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

/// What a connection last told the receiver.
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
}

/// A transmitter's state this tick.
struct Tx {
    id: i32,
    uuid: Uuid,
    pos: [f64; 3],
    spectator: bool,
    range: f64,
    icon: IconNow,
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
struct Rx {
    id: i32,
    pos: [f64; 3],
    spectator: bool,
    range: f64,
    /// Chunk view distance (vanilla `getChunkTrackingView`).
    view: i32,
    /// Players a plugin hides from this one: the bar must not give them away.
    cannot_see: Vec<i32>,
}

#[derive(Default)]
pub(in crate::game::sim) struct Waypoints {
    /// Icons set by `/waypoint` on mobs (players keep theirs in their save).
    pub mob_icons: HashMap<i32, Icon>,
    /// Each level's connections (vanilla keeps a `ServerWaypointManager` per level).
    levels: HashMap<Dim, LevelWaypoints>,
}

#[derive(Default)]
struct LevelWaypoints {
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
    /// Still transmitting this tick.
    live: bool,
}

#[derive(Default)]
struct RxState {
    last: Option<Side>,
    /// By transmitter slot.
    conns: Vec<Option<Conn>>,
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
    mth_atan2(dx, -dz) as f32
}

/// Vanilla `Mth.atan2` (a table and a correction term, not the exact function).
fn mth_atan2(mut y: f64, mut x: f64) -> f64 {
    let d2 = x * x + y * y;
    if d2.is_nan() {
        return f64::NAN;
    }
    let neg_y = y < 0.0;
    if neg_y {
        y = -y;
    }
    let neg_x = x < 0.0;
    if neg_x {
        x = -x;
    }
    let steep = y > x;
    if steep {
        std::mem::swap(&mut x, &mut y);
    }
    // `fastInvSqrt`.
    let half = 0.5 * d2;
    let r = f64::from_bits((6910469410427058090i64 - ((d2.to_bits() as i64) >> 1)) as u64);
    let rinv = r * (1.5 - half * r * r);
    x *= rinv;
    y *= rinv;
    let bias = f64::from_bits(4805340802404319232);
    let yp = bias + y;
    let index = (yp.to_bits() as i32).clamp(0, 256) as f64;
    let phi = (index / 256.0).asin();
    let c_phi = phi.cos();
    let s_phi = yp - bias;
    let sd = y * c_phi - x * s_phi;
    let d = (6.0 + sd * sd) * sd * 0.166_666_666_666_666_66;
    let mut theta = phi + d;
    if steep {
        theta = std::f64::consts::FRAC_PI_2 - theta;
    }
    if neg_x {
        theta = std::f64::consts::PI - theta;
    }
    if neg_y {
        theta = -theta;
    }
    theta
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
            let s = self.slots[slot].get_or_insert_with(|| Slot { id: t.id, uuid: t.uuid, icon: t.icon.make(), last: None, live: true });
            if !t.icon.is(&s.icon) {
                s.icon = t.icon.make();
            }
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
                said_block: [None; 3],
                said_chunk: [None; 3],
            });
        }
        now
    }

    fn update(&mut self, txs: &[Tx], rxs: &[Rx], out: &mut Outbox) {
        let relook = std::mem::take(&mut self.relook);
        let mut txs = self.seat(txs, rxs, out);
        // The transmitters that every receiver has to look at; one that moved itself looks
        // at all of them.
        let moved: Vec<usize> = (0..txs.len())
            .filter(|&i| {
                let t = &txs[i];
                t.remake || t.retrack > 0 || relook.contains(&t.id) || self.slots[t.slot].as_ref().is_none_or(|s| s.last != Some((t.pos, t.spectator, t.range)))
            })
            .collect();
        let all: Vec<usize> = (0..txs.len()).collect();
        for r in rxs {
            let st = self.rxs.entry(r.id).or_default();
            let r_moved = st.last != Some((r.pos, r.spectator, r.range));
            // A moving player updates first with the old chunk view, then again once the
            // view follows (vanilla `setPosRaw`, then `ChunkMap.move`).
            let now_center = chunk_of(r.pos);
            let old_center = st.last.map(|l| chunk_of(l.0)).unwrap_or(now_center);
            st.last = Some((r.pos, r.spectator, r.range));
            if st.conns.len() < self.slots.len() {
                st.conns.resize_with(self.slots.len(), || None);
            }
            let mut picks = Vec::new();
            let look = if r_moved { &all } else { &moved };
            if old_center != now_center {
                for &i in look {
                    pair(&mut txs[i], r, old_center, true, &mut st.conns, out, &mut picks);
                }
            }
            for &i in look {
                pair(&mut txs[i], r, now_center, old_center == now_center, &mut st.conns, out, &mut picks);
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

/// One transmitter and one receiver whose chunk view is centred on `center`. `first`: this
/// tick's first look at the pair, which also takes care of changed icons and teams.
fn pair(t: &mut TxNow, r: &Rx, center: (i32, i32), first: bool, conns: &mut [Option<Conn>], out: &mut Outbox, picks: &mut Vec<u32>) {
    if t.id == r.id {
        return;
    }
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
    // What a new connection would show (`makeWaypointConnectionWith`).
    let fresh = (!ignored).then(|| {
        if far {
            Shown::Azimuth(azimuth(t.pos, r.pos))
        } else if !visible {
            Shown::Chunk(t.chunk.0, t.chunk.1)
        } else {
            Shown::Block(t.block)
        }
    });
    if first && t.remake && conn.take().is_some() {
        // A new icon: /waypoint untracks the transmitter everywhere, then tracks it again
        // (`WaypointCommand.mutateIcon`).
        picks.push(out.write(1, t.uuid, None));
    }
    // `createConnection`: a new one, or none where the receiver is ignored.
    let mut connect = |conn: &mut Option<Conn>, t: &mut TxNow| match fresh {
        Some(shown) => {
            let icon = t.icon.clone();
            picks.push(out.say(0, t, &icon, shown));
            *conn = Some(Conn { shown, icon });
        }
        None => {
            if conn.take().is_some() {
                picks.push(out.write(1, t.uuid, None));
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
        c.shown = now;
        picks.push(out.say(2, t, &c.icon, now));
    }
}

impl Sim {
    /// How far a player's client is sent chunks (`getChunkTrackingView`); none for a Java
    /// client that has not said yet how far it looks.
    pub(in crate::game::sim) fn chunk_view(&self, p: &Player) -> Option<i32> {
        match (p.view, p.snap.edition) {
            (v, _) if v > 0 => Some(v.min(self.s.view_distance)),
            (_, Edition::Bedrock) if p.chunk_radius > 0 => Some(p.chunk_radius.min(self.s.view_distance)),
            (_, Edition::Bedrock) => Some(self.s.view_distance),
            _ => None,
        }
    }

    /// The transmitters and receivers this tick.
    fn waypoint_sides(&self) -> (Vec<Tx>, Vec<Rx>) {
        let mut tx = Vec::new();
        let mut rx = Vec::new();
        for (&id, p) in &self.players {
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            let spectator = p.gamemode == 3;
            // Crouching multiplies the transmit range by zero (`waypoint_transmit_range_crouch`).
            let range = if p.env.sneaking { 0.0 } else { p.attr(attribute::WAYPOINT_TRANSMIT_RANGE) };
            let receive = p.attr(39);
            // A player who stops receiving stops transmitting too (vanilla `removePlayer`
            // untracks them).
            if range > 0.0 && receive > 0.0 && p.age > 0 {
                let icon = p.extra.compound("locator_bar_icon").map(Icon::from_nbt).unwrap_or_default();
                tx.push(Tx { id, uuid: p.snap.uuid, pos, spectator, range, icon: self.waypoint_icon(id, &icon) });
            }
            // The receiver's chunk tracking view; a Java client's first wait for its view
            // distance (it comes right after joining).
            let Some(view) = self.chunk_view(p) else { continue };
            if receive > 0.0 {
                rx.push(Rx { id, pos, spectator, range: receive, view, cannot_see: p.cannot_see.clone() });
            }
        }
        for (&id, m) in &self.mobs.list {
            if m.removed || !m.t.has(MobType::LIVING) {
                continue;
            }
            let range = m.attrs.get(mob_attr::WAYPOINT_TRANSMIT_RANGE);
            if range > 0.0 {
                let icon = self.cmd.waypoints.mob_icons.get(&id).cloned().unwrap_or_default();
                tx.push(Tx { id, uuid: m.uuid, pos: m.pos, spectator: false, range, icon: self.waypoint_icon(id, &icon) });
            }
        }
        (tx, rx)
    }

    /// `Icon.cloneAndAssignStyle`: the entity's own colour, else its team's.
    fn waypoint_icon(&self, id: i32, icon: &Icon) -> IconNow {
        let color = icon.color.or_else(|| {
            if self.cmd.scores.teams.is_empty() {
                return None;
            }
            let holder = self.score_name(id);
            let team = self.cmd.scores.team_of(&holder)?;
            // Black shows as dark grey on the bar.
            (team.color < 16).then(|| if team.color == 0 { 0x303030 } else { team_rgb(team.color) })
        });
        IconNow { style: icon.style.clone(), color }
    }

    /// A player joined or left a team, or their team changed (`ServerScoreboard
    /// .updatePlayerWaypoint`): their locator bar colour may differ.
    pub(in crate::game::sim) fn waypoint_team_changed(&mut self, holder: &str) {
        if let Some(p) = self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(holder)) {
            let (id, d) = (p.snap.id, p.snap.dim);
            self.cmd.waypoints.levels.entry(d).or_default().retrack.push(id);
        }
    }

    /// A plugin hid a player from someone, or shows them again.
    pub(in crate::game::sim) fn waypoint_sight_changed(&mut self, id: i32) {
        if let Some(d) = self.players.get(&id).map(|p| p.snap.dim) {
            let relook = &mut self.cmd.waypoints.levels.entry(d).or_default().relook;
            if !relook.contains(&id) {
                relook.push(id);
            }
        }
    }

    /// Players who left a level that stopped ticking (nobody is left in it) still hold
    /// its connections: untrack them, as vanilla does when a player leaves a level.
    fn waypoint_leave_levels(&mut self, out: &mut Outbox) {
        let here = self.dim();
        for (&d, st) in self.cmd.waypoints.levels.iter_mut() {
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
            for st in std::mem::take(&mut self.cmd.waypoints.levels).values_mut() {
                st.retain(&mut out, |_| false, |_| true);
            }
        } else {
            self.waypoint_leave_levels(&mut out);
            let (txs, rxs) = self.waypoint_sides();
            let here = self.dim();
            self.cmd.waypoints.levels.entry(here).or_default().update(&txs, &rxs, &mut out);
        }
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
                icon.color = Some(*c as i32);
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
        self.ok(src, msg, false);
        Ok(0)
    }

    fn icon_of(&self, id: i32) -> Icon {
        match self.players.get(&id) {
            Some(p) => p.extra.compound("locator_bar_icon").map(Icon::from_nbt).unwrap_or_default(),
            None => self.cmd.waypoints.mob_icons.get(&id).cloned().unwrap_or_default(),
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
                if icon.has_data() {
                    self.cmd.waypoints.mob_icons.insert(id, icon);
                } else {
                    self.cmd.waypoints.mob_icons.remove(&id);
                }
            }
        }
        let d = self.players.get(&id).map_or(self.dim(), |p| p.snap.dim);
        self.cmd.waypoints.levels.entry(d).or_default().remake.push(id);
    }

    /// `/waypoint list`.
    fn waypoint_list(&mut self, src: &Source) -> CResult<i32> {
        // The source's level (commands run in it).
        let dim = self.dim().key();
        let (txs, _) = self.waypoint_sides();
        if txs.is_empty() {
            self.ok(src, Text::tr("commands.waypoint.list.empty", vec![t(dim)]), false);
            return Ok(0);
        }
        let mut names = Text::empty();
        for (i, tx) in txs.iter().enumerate() {
            if i > 0 {
                names = names.append(Text::plain(", "));
            }
            let b = block_of(tx.pos);
            let own = self.icon_of(tx.id);
            let name = self
                .display_name(tx.id)
                .suggest(&format!("/execute in {dim} run tp @s {} {} {}", b[0], b[1], b[2]))
                .hover(Text::key("chat.coordinates.tooltip"))
                .color(&format!("#{:06X}", own.color.unwrap_or(-1) & 0xFFFFFF));
            names = names.append(name);
        }
        let n = txs.len();
        self.ok(src, Text::tr("commands.waypoint.list.success", vec![t(n.to_string()), t(dim), names]), false);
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

    /// What a client shows after its updates: every other player where they are, as exactly
    /// as its view allows, in the colour they had when they were tracked.
    #[test]
    fn clients_end_up_showing_everyone_where_they_are() {
        let mut t = sim("waypoint-model");
        let mut r = fastrand::Rng::with_seed(3);
        let mut rx = BTreeMap::new();
        let far = 1200.0;
        for i in 0..12 {
            let (id, q) = join(&mut t, [(r.f64() - 0.5) * far, -60.0, (r.f64() - 0.5) * far]);
            let p = t.players.get_mut(&id).unwrap();
            (p.view, p.age) = (2 + i % 9, 1);
            rx.insert(id, (q, HashMap::<Uuid, (String, WaypointKind)>::new()));
        }
        for tick in 0..400 {
            for &id in rx.keys() {
                let Some(p) = t.players.get_mut(&id) else { continue };
                match r.u8(0..100) {
                    0..60 => {
                        p.snap.pos.x += (r.f64() - 0.5) * 2.0;
                        p.snap.pos.z += (r.f64() - 0.5) * 2.0;
                    }
                    60 => (p.snap.pos.x, p.snap.pos.z) = ((r.f64() - 0.5) * far, (r.f64() - 0.5) * far),
                    61..64 => p.snap.pos.x += 16.0,
                    64 => p.env.sneaking = !p.env.sneaking,
                    65 => {
                        t.console_command(&format!("waypoint modify p{id} style set s{tick}"), true);
                    }
                    66 => {
                        let hide = p.hidden.is_none().then_some(None);
                        t.plug_hide(id, hide);
                    }
                    _ => {}
                }
            }
            t.tick_waypoints();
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
                        assert!(p.env.sneaking || p.hidden.is_some(), "{} does not see {}", me.snap.name, p.snap.name);
                        continue;
                    };
                    assert!(!p.env.sneaking && p.hidden.is_none());
                    let icon = p.extra.compound("locator_bar_icon").map(Icon::from_nbt).unwrap_or_default();
                    assert_eq!(style, icon.style.as_deref().unwrap_or(DEFAULT_STYLE));
                    let pos = at(p);
                    match *k {
                        WaypointKind::Block(b) => assert_eq!(b, block_of(pos)),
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
    }
}
