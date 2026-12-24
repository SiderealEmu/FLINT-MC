//! EXPERIMENT, off unless FLINT_VEIL is set: mobs that a player cannot see are not sent.
//!
//! A mob is kept back only if nothing the player's game could show would show it: not from where
//! the player is, nor from anywhere they or their camera can be until the server hears of it and
//! its answer arrives. For that, rock counts only where it is thick. If a ball of radius r inside
//! solid rock lies on the line from the eye to a mob, no line whose ends are up to r away from
//! those two gets past it. So the rock is worn down by r first, in cubes of 4 blocks, and one
//! line through what is left answers for all of them.
//!
//! FLINT_VEIL: how old, in milliseconds, what a player sees may be (their round trip).

use super::mobs::Watcher;
use super::*;
use crate::data::behavior::solid_render;
use crate::game::mob::Mob;
use crate::world::chunk::{Blocks, Chunk};
use rustc_hash::FxHashMap;
use std::sync::OnceLock;

/// Cubes a side, up to which the rock is worn down (16 blocks).
const LEVELS: usize = 4;
/// The camera behind a player (4 blocks), and what an eye moves by lying down.
const CAMERA: f64 = 5.2;
/// What a mob's body sticks out of its box, and moves until it is shown (blocks).
const BODY: f64 = 1.5;
/// Closer than this nothing is kept back: what a client plays of its own from a mob (bees,
/// blazes, minecarts, all Bedrock's animations) is heard up to 16 blocks away.
const NEAR: f64 = 24.0;
/// A player may break into a run at any time (blocks a second).
const RUN: f64 = 7.2;
/// Looks at a mob without seeing it until it is taken away, and the ticks between them.
const PATIENCE: u8 = 6;
const LOOKS: u64 = 10;

/// How far off a client may play sounds of its own from this mob, where that is further.
fn earshot(name: &str) -> f64 {
    match name {
        "warden" => 84.0,
        "enderman" => 44.0,
        "blaze" | "zombie_villager" | "breeze" => 34.0,
        "nautilus" | "zombie_nautilus" => 36.0,
        _ => NEAR,
    }
}

/// `FLINT_VEIL`, in seconds.
fn lag() -> Option<f64> {
    static LAG: OnceLock<Option<f64>> = OnceLock::new();
    *LAG.get_or_init(|| std::env::var("FLINT_VEIL").ok()?.parse::<f64>().ok().map(|ms| ms / 1e3))
}

/// For the test: a veil without any care, which hides a mob as soon as a block is in the way. It
/// must be caught showing mobs late.
fn careless() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("FLINT_VEIL_CARELESS").is_ok())
}

/// The cubes of 4 blocks of a chunk that are rock throughout, a word a section.
struct Rock {
    edit: u64,
    full: Box<[u64]>,
}

/// The same, worn down by 1 to `LEVELS` cubes. `of`: the edits of the nine chunks it is made of.
struct Cores {
    looked: u64,
    of: [u64; 9],
    left: Box<[[u64; LEVELS]]>,
}

/// What a mob is to those who may see it.
#[derive(Clone, Copy)]
struct Body {
    at: [f64; 3],
    reach: f64,
    earshot: f64,
    tracking: i32,
}

#[derive(Default)]
pub(super) struct Veil {
    rock: FxHashMap<(i32, i32), Rock>,
    cores: FxHashMap<(i32, i32), Cores>,
    /// By player: where they were, and of each mob in range how often in a row they were found
    /// not to see it (`PATIENCE` and more: it is kept back).
    players: FxHashMap<i32, (Option<[f64; 3]>, FxHashMap<i32, u8>)>,
    bodies: Vec<(i32, Body)>,
    pub stats: Stats,
}

#[derive(Default, Debug, Clone)]
pub(super) struct Stats {
    pub ticks: u64,
    pub in_range: u64,
    pub kept: u64,
    pub lines: u64,
    pub shown_again: u64,
    pub rock_made: u64,
    pub cores_made: u64,
    pub nanos: u64,
}

fn rock(c: &Chunk) -> Box<[u64]> {
    let whole = |b: &Blocks| match b {
        Blocks::Single(s) => if solid_render(*s) { !0 } else { 0 },
        Blocks::Paletted { palette, idx } => {
            let solid: Vec<bool> = palette.iter().map(|s| solid_render(*s)).collect();
            if !solid.contains(&true) {
                return 0;
            }
            if !solid.contains(&false) {
                return !0;
            }
            let mut at = [0u16; 4096];
            idx.unpack(&mut at);
            let mut full = !0u64;
            for (i, v) in at.iter().enumerate() {
                if !solid[*v as usize] {
                    full &= !(1 << ((i >> 10) << 4 | (i >> 6 & 3) << 2 | (i >> 2 & 3)));
                }
            }
            full
        }
    };
    c.sections.iter().map(|s| whole(&s.blocks)).collect()
}

/// Nine chunks' rock (by z, then x), worn down for the one in the middle. Below the world there
/// is nothing to look from, so its lowest layer rests on rock.
fn wear(nine: [Option<&[u64]>; 9]) -> Box<[[u64; LEVELS]]> {
    let n = nine.iter().flatten().map(|c| c.len()).max().unwrap_or(0);
    let high = n * 4 + LEVELS;
    // Rows of 12 cubes along x, by y, then z.
    let mut rows = vec![[0u16; 12]; high];
    rows[..LEVELS].fill([0xfff; 12]);
    for (i, c) in nine.iter().enumerate() {
        let Some(c) = c else { continue };
        for (s, w) in c.iter().enumerate().filter(|(_, w)| **w != 0) {
            for k in 0..16 {
                rows[LEVELS + s * 4 + (k >> 2)][i / 3 * 4 + (k & 3)] |= ((w >> (k * 4) & 15) as u16) << (i % 3 * 4);
            }
        }
    }
    let mut left = vec![[0u64; LEVELS]; n].into_boxed_slice();
    for l in 0..LEVELS {
        for r in &mut rows {
            let mut x = [0u16; 12];
            for z in 0..12 {
                x[z] = r[z] & r[z] << 1 & r[z] >> 1;
            }
            for z in 0..12 {
                r[z] = x[z] & if z > 0 { x[z - 1] } else { 0 } & if z < 11 { x[z + 1] } else { 0 };
            }
        }
        let mut below = rows[0];
        for y in 0..high {
            let above = if y + 1 < high { rows[y + 1] } else { [0; 12] };
            let here = rows[y];
            for z in 0..12 {
                rows[y][z] = here[z] & above[z] & below[z];
            }
            below = here;
        }
        for (s, w) in left.iter_mut().enumerate() {
            for k in 0..16 {
                w[l] |= ((rows[LEVELS + s * 4 + (k >> 2)][4 + (k & 3)] >> 4 & 15) as u64) << (k * 4);
            }
        }
    }
    left
}

/// Whether a straight line gets from one place to the other past all blocks one cannot see through.
pub(super) fn clear(w: &World, a: [f64; 3], b: [f64; 3]) -> bool {
    let (mut p, mut way, mut per, mut next, mut left) = ([0i32; 3], [0; 3], [0.0; 3], [0.0; 3], 0);
    for i in 0..3 {
        let d: f64 = b[i] - a[i];
        p[i] = a[i].floor() as i32;
        left += (b[i].floor() as i32 - p[i]).abs();
        way[i] = if d > 0.0 { 1 } else { -1 };
        per[i] = 1.0 / d.abs().max(1e-9);
        let into = a[i] - a[i].floor();
        next[i] = if d > 0.0 { 1.0 - into } else { into } * per[i];
    }
    for _ in 0..left {
        let i = if next[0] < next[1] && next[0] < next[2] { 0 } else if next[1] < next[2] { 1 } else { 2 };
        p[i] += way[i];
        next[i] += per[i];
        if w.loaded_block(p[0], p[1], p[2]).is_some_and(solid_render) {
            return false;
        }
    }
    true
}

impl Veil {
    fn cores(&mut self, w: &World, at: (i32, i32), tick: u64) -> &Cores {
        let fresh = self.cores.get(&at).is_some_and(|c| c.looked == tick);
        if !fresh {
            let mut of = [0; 9];
            for (i, e) in of.iter_mut().enumerate() {
                let p = (at.0 + i as i32 % 3 - 1, at.1 + i as i32 / 3 - 1);
                let pos = ChunkPos { x: p.0, z: p.1 };
                let Some(edit) = w.edit_of(pos) else {
                    self.rock.remove(&p);
                    continue;
                };
                *e = edit + 1;
                if self.rock.get(&p).is_none_or(|r| r.edit != edit)
                    && let Some(c) = w.chunk_if_loaded(pos)
                {
                    self.stats.rock_made += 1;
                    let full = rock(&c);
                    // (Mostly light changed, or a flower.)
                    match self.rock.get_mut(&p) {
                        Some(r) if r.full == full => r.edit = edit,
                        _ => {
                            self.rock.insert(p, Rock { edit, full });
                        }
                    }
                }
            }
            if let Some(c) = self.cores.get_mut(&at).filter(|c| c.of == of) {
                c.looked = tick;
            } else {
                self.stats.cores_made += 1;
                let nine = std::array::from_fn(|i| self.rock.get(&(at.0 + i as i32 % 3 - 1, at.1 + i as i32 / 3 - 1)).map(|r| &*r.full));
                self.cores.insert(at, Cores { looked: tick, of, left: wear(nine) });
            }
        }
        &self.cores[&at]
    }

    /// Whether rock hides all within `m` of `b` from all within `e` of `a`.
    fn hidden(&mut self, w: &World, tick: u64, a: [f64; 3], e: f64, b: [f64; 3], m: f64) -> bool {
        self.stats.lines += 1;
        let low = w.dim.min_y();
        let from = [a[0] / 4.0, (a[1] - low as f64) / 4.0, a[2] / 4.0];
        let to = [b[0] / 4.0, (b[1] - low as f64) / 4.0, b[2] / 4.0];
        if from[1] < 0.0 || to[1] < 0.0 {
            return false;
        }
        let mut p: [i32; 3] = from.map(|v| v.floor() as i32);
        let last: [i32; 3] = to.map(|v| v.floor() as i32);
        let (mut way, mut per, mut next, mut left) = ([0; 3], [0.0; 3], [0.0; 3], 0);
        for i in 0..3 {
            let d = to[i] - from[i];
            way[i] = if d > 0.0 { 1 } else { -1 };
            per[i] = 1.0 / d.abs().max(1e-9);
            let into = from[i] - from[i].floor();
            next[i] = if d > 0.0 { 1.0 - into } else { into } * per[i];
            left += (last[i] - p[i]).abs();
        }
        // (How thick the rock must be at a part of the way, in cubes.)
        let need = |t: f64| (((1.0 - t) * e + t * m) / 4.0).ceil().max(1.0) as usize;
        let (mut chunk, mut words) = ((i32::MAX, 0), &[][..]);
        let mut t = 0.0;
        loop {
            let i = if next[0] < next[1] && next[0] < next[2] { 0 } else if next[1] < next[2] { 1 } else { 2 };
            let end = if left == 0 { 1.0 } else { next[i].min(1.0) };
            let level = need(t).min(need(end));
            if level <= LEVELS {
                let c = (p[0] >> 2, p[2] >> 2);
                if c != chunk {
                    chunk = c;
                    if !self.cores.get(&c).is_some_and(|c| c.looked == tick) {
                        self.cores(w, c, tick);
                    }
                    words = &self.cores[&c].left;
                }
                if words.get((p[1] >> 2) as usize).is_some_and(|w| w[level - 1] >> ((p[1] & 3) << 4 | (p[2] & 3) << 2 | (p[0] & 3)) & 1 != 0) {
                    return true;
                }
            }
            if left == 0 {
                return false;
            }
            p[i] += way[i];
            t = end;
            next[i] += per[i];
            left -= 1;
            if p[1] < 0 {
                return false;
            }
        }
    }
}

impl Mob {
    /// What it takes to see this mob; None where it is always sent: what clients show through
    /// walls or need for something else than the mob.
    fn veiled(&self) -> Option<Body> {
        let boss = matches!(self.t.name, "ender_dragon" | "wither");
        let bound = !self.passengers.is_empty() || self.vehicle.is_some() || self.leash.is_some();
        let beam = matches!(self.t.name, "guardian" | "elder_guardian") && self.target.is_some();
        if self.t.category == crate::game::mob::types::Category::Misc && !matches!(self.t.name, "villager" | "iron_golem" | "snow_golem" | "copper_golem") || boss || bound || beam || self.custom_name.is_some() || self.own.is_some() || self.seen_by.is_some() || self.shines() {
            return None;
        }
        let (w, h) = (self.width(), self.height());
        Some(Body { at: [self.pos[0], self.pos[1] + h / 2.0, self.pos[2]], reach: w.max(h) / 2.0 + BODY, earshot: earshot(self.t.name), tracking: self.t.tracking as i32 })
    }
}

impl Sim {
    /// Before anyone is told of mobs this tick: what there is to hide.
    pub(super) fn veil_begin(&mut self) {
        if lag().is_none() {
            return;
        }
        let bodies = self.mobs.list.iter().filter_map(|(&id, m)| Some((id, m.veiled()?))).collect();
        let v = &mut self.mobs.veil;
        v.bodies = bodies;
        v.stats.ticks += 1;
        if self.tick % 1200 == 0 {
            let tick = self.tick;
            v.cores.retain(|_, c| c.looked + 1200 > tick);
            let cores = &v.cores;
            v.rock.retain(|p, _| (0..9).any(|i| cores.contains_key(&(p.0 + i % 3 - 1, p.1 + i / 3 - 1))));
            if std::env::var("FLINT_VEIL_LOG").is_ok() {
                eprintln!("veil: {:?}", v.stats);
            }
        }
        let players = &self.players;
        v.players.retain(|id, _| players.get(id).is_some());
    }

    /// The mobs in range of this player that they are not to be sent, lowest id first.
    pub(super) fn veil(&mut self, w: &Watcher, seen: &[i32]) -> Vec<i32> {
        let Some(lag) = lag() else { return Vec::new() };
        let began = std::time::Instant::now();
        let (world, tick) = (self.world.clone(), self.tick);
        let spectator = self.players.get(&w.id).is_none_or(|p| p.gamemode == 3);
        let v = &mut self.mobs.veil;
        let (was, mut looks) = v.players.remove(&w.id).unwrap_or_default();
        let step = was.map_or(f64::MAX, |p| (0..3).map(|i| (w.pos[i] - p[i]).powi(2)).sum::<f64>().sqrt());
        // (0.15 s: what waits for the tick's end, and for a client's next frame.)
        let margin = if careless() { 0.0 } else { CAMERA + (step * 20.0 * 1.2).max(RUN) * (lag + 0.15) };
        let eye = [w.pos[0], w.pos[1] + 1.62, w.pos[2]];
        let bodies = std::mem::take(&mut v.bodies);
        let (mut kept, mut now) = (Vec::new(), FxHashMap::default());
        if !spectator && margin <= (LEVELS * 4) as f64 {
            for (id, b) in &bodies {
                let d = [b.at[0] - eye[0], b.at[1] - eye[1], b.at[2] - eye[2]];
                if !w.sees(b.tracking, [b.at[0], 0.0, b.at[2]]) {
                    continue;
                }
                v.stats.in_range += 1;
                if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= b.earshot * b.earshot && !careless() {
                    continue;
                }
                let before = looks.remove(id);
                let had = seen.binary_search(id).is_ok();
                // One that is shown is looked at now and then, one that is not, always.
                if had && (tick + *id as u64) % LOOKS != 0 {
                    if let Some(n) = before {
                        now.insert(*id, n);
                    }
                    continue;
                }
                if if careless() { !clear(&world, eye, b.at) } else { v.hidden(&world, tick, eye, margin, b.at, b.reach) } {
                    let n = if had && !careless() { before.unwrap_or(0) + 1 } else { PATIENCE };
                    now.insert(*id, n);
                    if n >= PATIENCE {
                        kept.push(*id);
                    }
                } else if !had && before.is_some() {
                    v.stats.shown_again += 1;
                }
            }
        }
        v.bodies = bodies;
        v.stats.kept += kept.len() as u64;
        v.stats.nanos += began.elapsed().as_nanos() as u64;
        v.players.insert(w.id, (Some(w.pos), now));
        kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rock worn down is rock with rock all round it.
    #[test]
    fn worn_rock_is_thick_rock() {
        let mut rng = fastrand::Rng::with_seed(3);
        for round in 0..40 {
            let holes = [3, 30, 200, 2000][round % 4];
            let mut nine: Vec<Vec<u64>> = vec![vec![!0; 6]; 9];
            for _ in 0..holes {
                nine[rng.usize(..9)][rng.usize(..6)] &= !(1 << rng.u32(..64));
            }
            let full = |x: i32, y: i32, z: i32| y < 0 || y < 24 && nine[(z / 4 * 3 + x / 4) as usize][(y / 4) as usize] >> ((y & 3) << 4 | (z & 3) << 2 | (x & 3)) & 1 != 0;
            let worn = wear(std::array::from_fn(|i| Some(&nine[i][..])));
            for (y, z, x) in (0..24).flat_map(|y| (4..8).flat_map(move |z| (4..8).map(move |x| (y, z, x)))) {
                for l in 1..=4 {
                    let thick = (-l..=l).all(|a| (-l..=l).all(|b| (-l..=l).all(|c| full(x + a, y + b, z + c))));
                    let got = worn[(y / 4) as usize][l as usize - 1] >> ((y & 3) << 4 | (z & 3) << 2 | (x & 3)) & 1 != 0;
                    assert_eq!(got, thick, "{x} {y} {z}, {l} cubes");
                }
            }
        }
    }
}
