//! The world border for Bedrock players, whose game has none. Three things stand in for it:
//! - Close to an edge the blocks just outside it are shown to the client as invisible
//!   barriers, so that it stops its player there by itself, as smoothly as at any wall. Only
//!   air and still water are covered: anything else would vanish from sight. Where nothing
//!   can be covered (plants, flowing water), or a player is too fast, the game puts them back
//!   (`Sim::border_stop`).
//! - Particles float where the edge is: those of deny blocks, as Geyser shows it. Who has the
//!   pack with Java's look sees Java's wall of light instead (`looks::bedrock::border`).
//! - A red fog rises where the edges of a Java player's screen turn red.

use super::*;
use crate::game::command_out::BorderOp;
use crate::looks::bedrock::border::{self as wall, Moves};
use crate::world::border::Edges;
use std::collections::BTreeMap;

/// How close an edge has to be for barriers, and how far those reach from the player: to the
/// sides, down and up.
const NEAR: f64 = 6.0;
const SIDE: i32 = 5;
const DOWN: i32 = 3;
const UP: i32 = 5;
/// Particles are seen from this far, and come once a second.
const SEEN: f64 = 8.0;
const PARTICLES_EVERY: u32 = 20;
/// Java's wall is seen from further away, and drawn this far to the sides, up and down.
const WALL_SEEN: f64 = 64.0;
const WALL_SIDE: f64 = 40.0;
const WALL_UP: f64 = 32.0;
const PARTICLES_DENY_BLOCK: i32 = 2008;
const FOG: &str = "minecraft:fog_crimson_forest";

type P = (i32, i32, i32);

/// What this client was told about the border around it.
pub(super) struct View {
    /// The blocks it takes for barriers, and whether they are in water.
    barriers: HashMap<P, bool>,
    ticks: u32,
    fog: bool,
    /// What plugins laid over the biome's fog (`set-fogs`). It is kept here because a client is
    /// told all its fogs at once.
    laid: Arc<[String]>,
    /// What `/fog` laid there.
    typed: Vec<String>,
    /// `warningBlocks`, `warningTime`, and while the border moves: where to and how fast.
    warning: (i32, i32),
    /// The edges of a border this player has for themself, in place of the dimension's.
    own: Option<Edges>,
    moving: Option<(f64, f64)>,
    /// Java's wall: what it was doing when last drawn, and the ticks until its next pieces.
    wall: Option<(Moves, u32)>,
}

impl Default for View {
    fn default() -> View {
        View { barriers: HashMap::new(), ticks: 0, fog: false, laid: Arc::new([]), typed: Vec::new(), warning: (5, 300), own: None, moving: None, wall: None }
    }
}

impl View {
    /// Whether a barrier is shown in the place of this block.
    pub(super) fn hides(&self, at: [i32; 3]) -> bool {
        self.barriers.contains_key(&at.into())
    }

    /// Whether one of these blocks has a barrier shown in its place.
    pub(super) fn covers(&self, m: &crate::game::ManyBlocks) -> bool {
        !self.barriers.is_empty() && m.any(|[x, y, z]| self.barriers.contains_key(&(x, y, z)))
    }
}

/// What a client is told of its fogs, the lowest first.
fn fogs<'a>(laid: &'a [String], typed: &'a [String], border: bool) -> Vec<&'a str> {
    laid.iter().chain(typed).map(String::as_str).chain(border.then_some(FOG)).collect()
}

/// The edges as walls: the axis across them (0: x, 2: z), the plane, the row of blocks just
/// outside.
fn walls(e: &Edges) -> [(usize, f64, i32); 4] {
    let (low, high) = (|v: f64| v.floor() as i32 - 1, |v: f64| v.ceil() as i32);
    [(0, e.min[0], low(e.min[0])), (0, e.max[0], high(e.max[0])), (2, e.min[1], low(e.min[1])), (2, e.max[1], high(e.max[1]))]
}

/// The blocks to cover for a player at `at`. A wall that already runs through the player (the
/// border came closer) holds nobody, on Java either.
fn cover(e: &Edges, at: [f64; 3]) -> Vec<P> {
    const HALF: f64 = 0.3 - 0.05;
    let mut out = Vec::new();
    let feet = at.map(|v| v.floor() as i32);
    for (axis, plane, row) in walls(e) {
        let inside = if (row as f64) < plane { at[axis] - HALF >= (row + 1) as f64 } else { at[axis] + HALF <= row as f64 };
        if (plane - at[axis]).abs() > NEAR || !inside {
            continue;
        }
        let along = feet[2 - axis];
        for s in along - SIDE..=along + SIDE {
            for y in feet[1] - DOWN..=feet[1] + UP {
                out.push(if axis == 0 { (row, y, s) } else { (s, y, row) });
            }
        }
    }
    out
}

/// Where the particles float: on the edges near the player, a block apart.
fn sparks(e: &Edges, at: [f64; 3]) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for (axis, plane, _) in walls(e) {
        if (plane - at[axis]).abs() > SEEN {
            continue;
        }
        for s in -3..=3 {
            for y in -1..=3 {
                let mut p = [at[0].floor() + 0.5 + s as f64, at[1].floor() + 0.5 + y as f64, at[2].floor() + 0.5 + s as f64];
                p[axis] = plane;
                // Not past the corner, where the other edge begins.
                if e.contains(if axis == 0 { at[0] } else { p[0] }, if axis == 0 { p[2] } else { at[2] }) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// The pieces of Java's wall around a player at `at`: the axis across each, whether it is a slim
/// one, and its middle.
fn pieces(e: &Edges, axis: usize, plane: f64, at: [f64; 3]) -> Vec<(bool, [f64; 3])> {
    let mut out = Vec::new();
    let side = 2 - axis;
    let (from, to) = if side == 0 { (e.min[0], e.max[0]) } else { (e.min[1], e.max[1]) };
    let rows = ((at[1] - WALL_UP) / wall::WIDE).floor() as i32..((at[1] + WALL_UP) / wall::WIDE).ceil() as i32;
    let mut put = |slim: bool, middle: f64| {
        for row in rows.clone() {
            let mut p = [0.0, (row as f64 + 0.5) * wall::WIDE, 0.0];
            (p[axis], p[side]) = (plane, middle);
            out.push((slim, p));
        }
    };
    // Laid from one corner on, so that they stay where they are as the player walks along.
    let near = |c: f64, wide: f64| (c - at[side]).abs() <= WALL_SIDE + wide / 2.0;
    let whole = ((to - from) / wall::WIDE).floor();
    let first = ((at[side] - WALL_SIDE - from) / wall::WIDE).floor().max(0.0);
    let mut i = first;
    while i < whole && from + i * wall::WIDE < at[side] + WALL_SIDE {
        put(false, from + (i + 0.5) * wall::WIDE);
        i += 1.0;
    }
    // What is left before the other corner; the last slim one ends right at it.
    let mut s = from + whole * wall::WIDE;
    while to - s > 1.0e-6 {
        let middle = (s + wall::SLIM / 2.0).min(to - wall::SLIM / 2.0);
        if near(middle, wall::SLIM) {
            put(true, middle);
        }
        s += wall::SLIM;
    }
    out
}

impl Conn {
    pub(super) fn border_event(&mut self, op: &BorderOp) {
        let v = &mut self.border;
        let moving = |old: f64, new: f64, ticks: i64| (ticks > 0).then(|| (new, (old - new).abs() / ticks as f64));
        match op {
            BorderOp::Init { old, new, lerp, warning_blocks, warning_time, own, .. } => {
                v.own = *own;
                v.warning = (*warning_blocks, *warning_time);
                v.moving = moving(*old, *new, *lerp);
            }
            BorderOp::Lerp { old, new, ticks } => v.moving = moving(*old, *new, *ticks),
            BorderOp::Size(_) => v.moving = None,
            BorderOp::WarningTime(t) => v.warning.1 = *t,
            BorderOp::WarningBlocks(n) => v.warning.0 = *n,
            BorderOp::Center(_) => {}
            BorderOp::Own(edges) => v.own = Some(*edges),
        }
    }

    /// The client has these chunks anew, without the barriers.
    pub(super) fn border_chunks_sent(&mut self, list: &[ChunkPos]) {
        self.border.barriers.retain(|p, _| !list.contains(&ChunkPos::of_block(p.0, p.2)));
    }

    /// The client goes to another dimension: its blocks are gone, the fog is not.
    pub(super) fn border_forget(&mut self) {
        self.border = View { fog: self.border.fog, laid: self.border.laid.clone(), ..Default::default() };
    }

    /// After a live update nobody knows whether the client has the fog: take it away.
    pub(super) fn border_resume(&mut self) {
        self.border = View { fog: true, ..Default::default() };
    }

    /// Each tick of the client.
    pub(super) fn border_tick(&mut self) {
        let edges = self.border.own.unwrap_or_else(|| self.world.border());
        let at = [self.pos.x, self.pos.y, self.pos.z];
        let distance = edges.distance(at[0], at[2]);
        let java = self.java_look && self.look_parts.border;
        let seen = if java { WALL_SEEN } else { SEEN };
        if distance > seen && self.border.barriers.is_empty() && !self.border.fog && self.border.moving.is_none() {
            return;
        }
        self.border.ticks = self.border.ticks.wrapping_add(1);
        self.border_barriers(&edges, at, distance);
        if java {
            self.border_wall(&edges, at, distance.abs() <= seen);
        } else if distance.abs() <= SEEN && self.border.ticks % PARTICLES_EVERY == 1 {
            for [x, y, z] in sparks(&edges, at) {
                self.send(LEVEL_EVENT, |b| {
                    b.zz32(PARTICLES_DENY_BLOCK);
                    b.vec3(x as f32, y as f32, z as f32);
                    b.zz32(0);
                });
            }
        }
        // A Java client warns within the warning blocks, and within as far as a moving border
        // comes in the warning time.
        let (blocks, time) = self.border.warning;
        let size = edges.max[0] - edges.min[0];
        self.border.moving = self.border.moving.filter(|(to, _)| (to - size).abs() > 1.0e-6);
        let moves = self.border.moving.map_or(0.0, |(to, speed)| (speed * time as f64).min((to - size).abs()));
        let fog = distance < moves.max(blocks as f64) && self.gamemode != 3;
        if fog != self.border.fog {
            self.border.fog = fog;
            self.tell_fogs();
        }
    }

    /// A plugin has other fogs for this player.
    pub(super) fn lay_fogs(&mut self, fogs: Arc<[String]>) {
        if fogs != self.border.laid {
            self.border.laid = fogs;
            self.tell_fogs();
        }
    }

    /// `/fog` has other fogs for this player.
    pub(super) fn typed_fogs(&mut self, fogs: Vec<String>) {
        self.border.typed = fogs;
        self.tell_fogs();
    }

    /// All fogs that lie over the biome's, the border's on top.
    fn tell_fogs(&mut self) {
        let (laid, typed) = (self.border.laid.clone(), self.border.typed.clone());
        let all = fogs(&laid, &typed, self.border.fog);
        self.send(PLAYER_FOG, |b| {
            b.uvar(all.len() as u32);
            for f in &all {
                b.str(f);
            }
        });
    }

    /// Java's wall, a set of pieces after the other.
    fn border_wall(&mut self, edges: &Edges, at: [f64; 3], seen: bool) {
        let size = edges.max[0] - edges.min[0];
        let moves = match self.border.moving {
            Some((to, _)) if to - size > 1.0e-6 => Moves::Grows,
            Some((to, _)) if size - to > 1.0e-6 => Moves::Shrinks,
            _ => Moves::Still,
        };
        if !seen {
            self.border.wall = None;
            return;
        }
        if let Some((was, left)) = &mut self.border.wall
            && *was == moves
            && *left > 1
        {
            *left -= 1;
            return;
        }
        self.border.wall = Some((moves, moves.every()));
        let view = (self.radius.max(2) * 16) as f64;
        for (axis, plane, _) in walls(edges) {
            let off = (plane - at[axis]).abs();
            let Some(bright) = wall::bright(off, view).filter(|_| off <= WALL_SEEN) else { continue };
            for (slim, p) in pieces(edges, axis, plane, at) {
                self.spark(&wall::piece(moves, axis, bright, slim), p.map(|v| v as f32));
            }
        }
    }

    fn border_barriers(&mut self, edges: &Edges, at: [f64; 3], distance: f64) {
        let java_to_bedrock = data::java_to_bedrock();
        let mut want = BTreeMap::new();
        // Like Java's, the walls stand on whole blocks, up to one outside the edges.
        if (-1.0..=NEAR).contains(&distance) && self.gamemode != 3 {
            for p in cover(edges, at) {
                if !self.dim.contains_y(p.1) || !self.loaded.contains(&ChunkPos::of_block(p.0, p.2)) {
                    continue;
                }
                // An item frame is a block here, and hangs in the air.
                let state = self.world.get_block(p.0, p.1, p.2);
                let air = java_to_bedrock[state as usize] == java_to_bedrock[data::generated::AIR as usize];
                if (air || state == data::generated::WATER) && !self.decor.frame_at.contains_key(&p) {
                    want.insert(p, !air);
                }
            }
        }
        let mut gone: Vec<P> = self.border.barriers.iter().filter(|(p, wet)| want.get(p) != Some(wet)).map(|(p, _)| *p).collect();
        gone.sort_unstable();
        for p in gone {
            let wet = self.border.barriers.remove(&p) == Some(true);
            if !want.contains_key(&p) && self.loaded.contains(&ChunkPos::of_block(p.0, p.2)) {
                let state = self.world.get_block(p.0, p.1, p.2);
                self.update_block(p.0, p.1, p.2, state, wet);
            }
        }
        let [dry, wet_barrier] = barrier_states();
        for (p, wet) in want {
            if !self.border.barriers.contains_key(&p) {
                self.update_block(p.0, p.1, p.2, if wet { wet_barrier } else { dry }, wet);
                self.border.barriers.insert(p, wet);
            }
        }
    }

    /// The client gets the real block here: it is no barrier any more.
    pub(super) fn border_uncover(&mut self, p: P) {
        self.border.barriers.remove(&p);
    }
}

/// A barrier in the air and one in water.
fn barrier_states() -> [u16; 2] {
    use std::sync::OnceLock;
    static S: OnceLock<[u16; 2]> = OnceLock::new();
    *S.get_or_init(|| {
        let r = crate::data::blocks::registry();
        let state = r.state("barrier", |_| None).unwrap_or(data::generated::AIR);
        [r.with_prop(state, "waterlogged", "false"), r.with_prop(state, "waterlogged", "true")]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: Edges = Edges { min: [-30.25, -40.0], max: [30.25, 40.0] };

    #[test]
    fn barriers_stand_just_outside_the_near_edges() {
        assert!(cover(&E, [0.0, 64.0, 0.0]).is_empty());
        let one = cover(&E, [28.0, 64.2, 0.5]);
        assert!(one.len() == 99 && one.iter().all(|p| p.0 == 31 && (-5..=5).contains(&p.2) && (61..=69).contains(&p.1)));
        let corner = cover(&E, [-28.0, 64.2, 39.5]);
        // The wall on a whole block, half a block outside the edge, still holds.
        assert_eq!(cover(&E, [30.7, 64.2, 0.5]).len(), 99);
        // One that runs through the player or lies behind them does not.
        assert!(cover(&E, [30.9, 64.2, 0.5]).is_empty() && cover(&E, [33.0, 64.2, 0.5]).is_empty());
        assert!(corner.len() == 198 && corner.iter().all(|p| p.0 == -32 || p.2 == 40), "{corner:?}");
    }

    #[test]
    fn plugins_fogs_lie_under_the_border_s() {
        let laid = ["a:deep".to_string(), "a:clear".to_string()];
        assert_eq!(fogs(&laid, &["a:typed".into()], true), ["a:deep", "a:clear", "a:typed", FOG]);
        assert_eq!((fogs(&laid, &[], false).len(), fogs(&[], &[], true).len(), fogs(&[], &[], false).len()), (2, 1, 0));
    }

    #[test]
    fn particles_float_on_the_edge_itself() {
        assert!(sparks(&E, [0.0, 64.0, 0.0]).is_empty());
        let one = sparks(&E, [25.0, 64.0, 0.0]);
        assert!(one.len() == 35 && one.iter().all(|p| p[0] == 30.25 && p[1] > 62.0 && p[1] < 68.0));
        // At a corner neither row runs past the other.
        assert!(sparks(&E, [29.0, 64.0, 39.0]).iter().all(|p| (p[0] == 30.25 && p[2] < 40.0) || (p[2] == 40.0 && p[0] < 30.25)));
    }

    #[test]
    fn javas_wall_runs_from_corner_to_corner() {
        // Along z: 80 blocks, five wide pieces.
        let one = pieces(&E, 0, 30.25, [25.0, 64.0, 0.0]);
        let middles: std::collections::BTreeSet<i32> = one.iter().map(|(_, p)| p[2] as i32).collect();
        assert_eq!(middles, [-32, -16, 0, 16, 32].into());
        assert!(one.len() == 5 * 4 && one.iter().all(|(slim, p)| !slim && p[0] == 30.25 && (32.0..=96.0).contains(&p[1])));
        // Along x: 60.5 blocks, three wide ones and 12.5 blocks of slim ones that end at the corner.
        let other = pieces(&E, 2, 40.0, [0.0, 64.0, 38.0]);
        let ends = |slim: bool| other.iter().filter(|(s, _)| *s == slim).map(|(_, p)| p[0]).fold(f64::MIN, f64::max);
        assert_eq!((ends(false), ends(true)), (-30.25 + 40.0, 29.25));
        assert_eq!(other.iter().filter(|p| p.0).count(), 7 * 4);
        // In the middle of a long wall only what is near.
        let far = Edges { min: [-3.0e7; 2], max: [3.0e7; 2] };
        let long = pieces(&far, 0, 3.0e7, [3.0e7 - 5.0, 64.0, 7.0]);
        assert!((20..=28).contains(&long.len()) && long.iter().all(|(slim, p)| !slim && (p[2] - 7.0).abs() < 56.0), "{long:?}");
    }

    #[test]
    fn a_barrier_in_water_keeps_the_water() {
        let [dry, wet] = barrier_states();
        assert!(dry != wet && !crate::world::encode::bedrock_water_layer(dry) && crate::world::encode::bedrock_water_layer(wet));
        assert_ne!(data::java_to_bedrock()[dry as usize], data::java_to_bedrock()[data::generated::AIR as usize]);
    }
}
