//! The locator bar (vanilla `ServerWaypointManager`, `WaypointTransmitter`) and
//! `/waypoint`: living things with a waypoint transmit range show up on the locator bar of
//! players whose receive range reaches them, as an exact block position while their chunk
//! is in the player's view, a chunk while it is near, and a bare direction past 332 blocks.
//!
//! Vanilla updates connections on every move; Flint does it once a tick for the pairs where
//! either side moved, which sends the same packets for the position each tick ends at.

use super::*;
use crate::game::attribute;
use crate::game::command_out::{CmdEvent, WaypointIcon, WaypointKind};
use crate::game::mob::MobType;
use crate::game::mob::types_gen::attr as mob_attr;
use crate::world::dim::Dim;
use std::collections::HashMap;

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
    icon: WaypointIcon,
    /// The transmitter's UUID (still needed to untrack it once it is gone).
    uuid: Uuid,
}

/// A transmitter's state this tick.
struct Tx {
    id: i32,
    uuid: Uuid,
    pos: [f64; 3],
    spectator: bool,
    range: f64,
    icon: WaypointIcon,
}

/// A receiver's state this tick.
struct Rx {
    id: i32,
    pos: [f64; 3],
    spectator: bool,
    range: f64,
    /// Chunk view distance (vanilla `getChunkTrackingView`).
    view: i32,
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
    /// Receiver -> transmitter -> what it was sent.
    conns: HashMap<i32, HashMap<i32, Conn>>,
    /// Where each side was at the last update.
    last_tx: HashMap<i32, [f64; 3]>,
    last_rx: HashMap<i32, [f64; 3]>,
    /// Transmitters whose icon `/waypoint modify` changed: untracked everywhere, then
    /// tracked again.
    remake: Vec<i32>,
    /// Players whose team changed (vanilla `remakeConnections`, once per change): tracked
    /// again with the new colour, without untracking first.
    retrack: Vec<i32>,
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
fn in_view(center: (i32, i32), view: i32, c: (i32, i32)) -> bool {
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

impl Sim {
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
            let view = match (p.view, p.snap.edition) {
                (v, _) if v > 0 => v.min(self.s.view_distance),
                (_, Edition::Bedrock) if p.chunk_radius > 0 => p.chunk_radius.min(self.s.view_distance),
                (_, Edition::Bedrock) => self.s.view_distance,
                _ => continue,
            };
            if receive > 0.0 {
                rx.push(Rx { id, pos, spectator, range: receive, view });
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
    fn waypoint_icon(&self, id: i32, icon: &Icon) -> WaypointIcon {
        let color = icon.color.or_else(|| {
            let holder = self.score_name(id);
            let team = self.cmd.scores.team_of(&holder)?;
            // Black shows as dark grey on the bar.
            (team.color < 16).then(|| if team.color == 0 { 0x303030 } else { team_rgb(team.color) })
        });
        WaypointIcon { style: icon.style.clone().unwrap_or_else(|| DEFAULT_STYLE.into()), color }
    }

    /// A player joined or left a team, or their team changed (`ServerScoreboard
    /// .updatePlayerWaypoint`): their locator bar colour may differ.
    pub(in crate::game::sim) fn waypoint_team_changed(&mut self, holder: &str) {
        if let Some(p) = self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(holder)) {
            let (id, d) = (p.snap.id, p.snap.dim);
            self.cmd.waypoints.levels.entry(d).or_default().retrack.push(id);
        }
    }

    /// Players who left a level that stopped ticking (nobody is left in it) still hold
    /// its connections: untrack them, as vanilla does when a player leaves a level.
    fn waypoint_leave_levels(&mut self) {
        let here = self.dim();
        let mut sends = Vec::new();
        for (&d, st) in self.cmd.waypoints.levels.iter_mut() {
            if d == here {
                continue;
            }
            let players = &self.players;
            let gone = |id: &i32| players.get(id).is_some_and(|p| p.snap.dim != d);
            st.conns.retain(|&r, list| {
                let keep = players.get(&r).is_some_and(|p| p.snap.dim == d);
                if !keep {
                    sends.extend(list.values().map(|c| (r, c.uuid)));
                }
                keep
            });
            for (&r, list) in st.conns.iter_mut() {
                list.retain(|t, c| {
                    let keep = !gone(t);
                    if !keep {
                        sends.push((r, c.uuid));
                    }
                    keep
                });
            }
            st.last_rx.retain(|r, _| players.get(r).is_some_and(|p| p.snap.dim == d));
            st.last_tx.retain(|t, _| !gone(t));
        }
        for (r, uuid) in sends {
            self.waypoint_send(r, uuid, 1, None);
        }
    }

    /// Every tick of each level: connect, update and break its locator bar connections.
    pub(in crate::game::sim) fn tick_waypoints(&mut self) {
        if !self.rules.bool("locator_bar") {
            // `breakAllConnections`, in every level.
            let levels = std::mem::take(&mut self.cmd.waypoints.levels);
            for st in levels.values() {
                for (&r, list) in &st.conns {
                    for c in list.values() {
                        self.waypoint_send(r, c.uuid, 1, None);
                    }
                }
            }
            return;
        }
        self.waypoint_leave_levels();
        let (txs, rxs) = self.waypoint_sides();
        let here = self.dim();
        let wp = self.cmd.waypoints.levels.entry(here).or_default();
        let remake: std::collections::HashSet<i32> = std::mem::take(&mut wp.remake).into_iter().collect();
        let mut retrack: HashMap<i32, usize> = HashMap::new();
        for id in std::mem::take(&mut wp.retrack) {
            *retrack.entry(id).or_default() += 1;
        }
        // Transmitters and receivers that are gone: untrack them.
        let tx_ids: std::collections::HashSet<i32> = txs.iter().map(|t| t.id).collect();
        let rx_ids: std::collections::HashSet<i32> = rxs.iter().map(|r| r.id).collect();
        let mut sends: Vec<(i32, Uuid, u8, Option<(WaypointIcon, WaypointKind)>)> = Vec::new();
        // Receivers that stopped receiving (`removePlayer`) drop every connection.
        wp.conns.retain(|&r, list| {
            let keep = rx_ids.contains(&r);
            if !keep {
                sends.extend(list.values().map(|c| (r, c.uuid, 1, None)));
            }
            keep
        });
        for (&r, list) in wp.conns.iter_mut() {
            list.retain(|t, c| {
                let keep = tx_ids.contains(t);
                if !keep {
                    sends.push((r, c.uuid, 1, None));
                }
                keep
            });
        }
        wp.last_tx.retain(|t, _| tx_ids.contains(t));
        wp.last_rx.retain(|r, _| rx_ids.contains(r));
        let tx_moved: std::collections::HashSet<i32> =
            txs.iter().filter(|t| wp.last_tx.get(&t.id) != Some(&t.pos) || remake.contains(&t.id) || retrack.contains_key(&t.id)).map(|t| t.id).collect();
        for r in &rxs {
            let r_moved = wp.last_rx.get(&r.id) != Some(&r.pos);
            // A moving player updates first with the old chunk view, then again once the
            // view follows (vanilla `setPosRaw`, then `ChunkMap.move`).
            let now_center = chunk_of(r.pos);
            let old_center = wp.last_rx.get(&r.id).map(|&p| chunk_of(p)).unwrap_or(now_center);
            let centers = if r_moved && old_center != now_center { vec![old_center, now_center] } else { vec![now_center] };
            let list = wp.conns.entry(r.id).or_default();
            for (pass, &center) in centers.iter().enumerate() {
                for t in &txs {
                    if t.id == r.id || !(r_moved || tx_moved.contains(&t.id)) {
                        continue;
                    }
                    let d = dist(t.pos, r.pos);
                    // `doesSourceIgnoreReceiver`.
                    let ignored = !r.spectator && (t.spectator || d >= t.range.min(r.range));
                    let far = d > REALLY_FAR;
                    let visible = in_view(center, r.view, chunk_of(t.pos));
                    // What a new connection would show (`makeWaypointConnectionWith`).
                    let fresh = (!ignored).then(|| {
                        if far {
                            Shown::Azimuth(azimuth(t.pos, r.pos))
                        } else if !visible {
                            let (x, z) = chunk_of(t.pos);
                            Shown::Chunk(x, z)
                        } else {
                            Shown::Block(block_of(t.pos))
                        }
                    });
                    // A new icon: /waypoint untracks the transmitter everywhere, then tracks it
                    // again (`WaypointCommand.mutateIcon`).
                    if pass == 0 && remake.contains(&t.id) && list.remove(&t.id).is_some() {
                        sends.push((r.id, t.uuid, 1, None));
                    }
                    // A team change: `createConnection` again (a connection keeps the icon it
                    // was made with until then).
                    for _ in 0..if pass == 0 { retrack.get(&t.id).copied().unwrap_or(0) } else { 0 } {
                        match fresh {
                            Some(s) => {
                                list.insert(t.id, Conn { shown: s, icon: t.icon.clone(), uuid: t.uuid });
                                sends.push((r.id, t.uuid, 0, Some((t.icon.clone(), kind_of(s)))));
                            }
                            None => {
                                if list.remove(&t.id).is_some() {
                                    sends.push((r.id, t.uuid, 1, None));
                                }
                            }
                        }
                    }
                    match list.get_mut(&t.id) {
                        Some(c) => {
                            let broken = match c.shown {
                                Shown::Azimuth(_) => ignored || visible || !far,
                                Shown::Chunk(x, z) => {
                                    let (cx, cz) = chunk_of(t.pos);
                                    (cx - x).abs().max((cz - z).abs()) > 1 || ignored || in_view(center, r.view, (x, z))
                                }
                                Shown::Block(b) => {
                                    let now = block_of(t.pos);
                                    (now[0] - b[0]).abs() + (now[1] - b[1]).abs() + (now[2] - b[2]).abs() > 1 || ignored
                                }
                            };
                            if broken {
                                match fresh {
                                    Some(s) => {
                                        *c = Conn { shown: s, icon: t.icon.clone(), uuid: t.uuid };
                                        sends.push((r.id, t.uuid, 0, Some((t.icon.clone(), kind_of(s)))));
                                    }
                                    None => {
                                        list.remove(&t.id);
                                        sends.push((r.id, t.uuid, 1, None));
                                    }
                                }
                                continue;
                            }
                            // `update`: send only when the position (or angle) moved on.
                            let now = match c.shown {
                                Shown::Block(_) => Shown::Block(block_of(t.pos)),
                                Shown::Chunk(..) => {
                                    let (x, z) = chunk_of(t.pos);
                                    Shown::Chunk(x, z)
                                }
                                Shown::Azimuth(a) => {
                                    let n = azimuth(t.pos, r.pos);
                                    if (n - a).abs() > 0.008_726_646 { Shown::Azimuth(n) } else { Shown::Azimuth(a) }
                                }
                            };
                            if now != c.shown {
                                c.shown = now;
                                sends.push((r.id, t.uuid, 2, Some((c.icon.clone(), kind_of(now)))));
                            }
                        }
                        _ => match fresh {
                            Some(s) => {
                                list.insert(t.id, Conn { shown: s, icon: t.icon.clone(), uuid: t.uuid });
                                sends.push((r.id, t.uuid, 0, Some((t.icon.clone(), kind_of(s)))));
                            }
                            None => {
                                if list.remove(&t.id).is_some() {
                                    sends.push((r.id, t.uuid, 1, None));
                                }
                            }
                        },
                    }
                }
            }
        }
        for t in &txs {
            wp.last_tx.insert(t.id, t.pos);
        }
        for r in &rxs {
            wp.last_rx.insert(r.id, r.pos);
        }
        for (r, uuid, op, body) in sends {
            self.waypoint_send(r, uuid, op, body);
        }
    }

    fn waypoint_send(&self, r: i32, uuid: Uuid, op: u8, body: Option<(WaypointIcon, WaypointKind)>) {
        if let Some(p) = self.players.get(&r) {
            p.send(Event::Cmd(Arc::new(CmdEvent::Waypoint { op, uuid, body })));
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
