//! Clicks on the blocks of moving structures (plugin API 0.50).
//!
//! What clients draw of a structure (block displays on Java, falling blocks on Bedrock) lets
//! clicks through. So each player near blocks that take clicks gets a few invisible boxes of
//! their own to click on, one for each such block: a grip, an interaction entity that exists
//! nowhere but on that player's client. A grip is where the block is, or, further off than a
//! client lets its player reach for entities, nearer and smaller: just as big to the player's
//! eye, so that the same clicks meet it. (Players reach further for blocks than for
//! entities, and these are blocks.)
//!
//! A client says which grip was clicked. Which block, and which side of it, is worked out
//! here, from where the player looks. (Who plays by touch taps blocks they do not look at:
//! then it is the block of the grip.)

use super::plugins::{api_direction, api_hand, state_string};
use super::*;
use crate::data::outlines;
use crate::game::command_out::CmdEvent;
use crate::game::mob::data::{Data, Value};
use crate::game::mob::decor::moving::{self, Met};
use crate::game::mob::track::{MobSpawn, MobUpdate};
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::view::{self, Region};
use crate::game::turn;
use crate::plugin::{self as pl, Ev};
use uuid::Uuid;

/// The most grips one player has: those nearest to where the player looks.
const MOST: usize = 8;
/// How many blocks are looked at closely for that, at most.
const TRIES: usize = 24;
/// The furthest any player reaches for a block of a structure.
const REACH: f64 = 6.0;
/// A grip nearer than this is where its block is. Java players reach 3 blocks far for
/// entities.
const NEAR: f64 = 2.0;
/// A second look at a scene in which nothing moved comes after this many ticks: a block of
/// the world may have come in the way, or gone.
const AGAIN: u8 = 10;
/// How long a click on a grip that is gone still counts, in ticks: the client did not know.
const LATE: u64 = 20;

type P3 = [f64; 3];

fn minus(a: P3, b: P3) -> P3 {
    [0, 1, 2].map(|i| a[i] - b[i])
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn long(a: P3) -> f64 {
    dot(a, a).sqrt()
}
/// A part of the way from one point to another.
fn towards(a: P3, b: P3, part: f64) -> P3 {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * part)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    pub id: i32,
    pub structure: i32,
    /// The block's place in the structure.
    pub at: [i32; 3],
    /// The middle of the bottom of the box.
    pub pos: P3,
    /// How wide and how high it is.
    pub size: [f32; 2],
}

/// The grips one player has.
#[derive(Default)]
pub struct Grips {
    pub list: Vec<Grip>,
    /// Those that went, and when.
    gone: Vec<(Grip, u64)>,
    /// What there was to see when they were worked out: the eyes, the look and the structures.
    seen: ([f64; 6], u64),
    wait: u8,
    /// The tick of the last click with each button.
    clicked: [u64; 2],
}

/// Where a grip for a box this far from the eyes goes, as a part of the way there: nearer
/// ones stay nearer, so that they are clicked on first.
fn closer(far: f64) -> f64 {
    if far <= NEAR { 1.0 } else { (NEAR + (far - NEAR) * 0.15) / far }
}

/// The box of a block of a structure in the world: its middle, and half of its size each way.
fn box_of(s: &moving::Moving, pos: P3, p: &moving::Part) -> Option<(P3, P3)> {
    let b = outlines::bounds(p.state, p.at)?;
    let middle = [0, 1, 2].map(|i| p.at[i] as f64 - 0.5 + (b[i] + b[i + 3]) / 2.0);
    let half = [0, 1, 2].map(|i| (b[i + 3] - b[i]) / 2.0);
    // What a turned box takes up along each of the world's axes.
    let sides = [0, 1, 2].map(|i| turn::turned(s.turn, std::array::from_fn(|k| if k == i { half[i] } else { 0.0 })));
    Some((s.out(pos, middle), [0, 1, 2].map(|k| sides.iter().map(|v| v[k].abs()).sum())))
}

fn data_of(size: [f32; 2]) -> Arc<crate::game::mob::data::Synced> {
    let mut d = Data::new(ty::INTERACTION);
    d.define(meta::ENTITY_AIR_SUPPLY, Value::Int(300));
    d.define(meta::INTERACTION_WIDTH, Value::Float(1.0));
    d.define(meta::INTERACTION_HEIGHT, Value::Float(1.0));
    d.set_float(meta::INTERACTION_WIDTH, size[0]);
    d.set_float(meta::INTERACTION_HEIGHT, size[1]);
    // The player's own client swings the arm.
    d.set_bool(meta::INTERACTION_RESPONSE, true);
    d.snapshot()
}

impl Grip {
    fn spawn(&self) -> MobSpawn {
        MobSpawn {
            id: self.id,
            // (No other entity has one like it.)
            uuid: Uuid::from_u128(0x464c_494e_5400_4000_8000 << 48 | self.id as u32 as u128),
            ty: ty::INTERACTION,
            pos: self.pos,
            vel: [0.0; 3],
            told_vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            body_yaw: 0.0,
            on_ground: false,
            data: data_of(self.size),
            attrs: Vec::new(),
            equipment: Box::new([const { ItemStack::EMPTY }; mob::slot::COUNT]),
            vehicle: None,
            passengers: Vec::new(),
            seats: Vec::new(),
            vehicle_passengers: Default::default(),
            vehicle_seats: Default::default(),
            health: 0.0,
            max_health: 0.0,
            baby: false,
            spawn_data: 0,
            leash: None,
            instead: None,
        }
    }

    /// Whether a line from the eyes meets it, or nearly.
    fn on_line(&self, eye: P3, look: P3) -> bool {
        let (w, h) = (self.size[0] as f64 / 2.0 + 0.1, self.size[1] as f64);
        let [x, y, z] = self.pos;
        turn::through([x - w, y - 0.1, z - w, x + w, y + h + 0.1, z + w], eye, look).is_some_and(|(_, leave)| leave > 0.0)
    }
}

impl Sim {
    /// The first block of a structure of this level on a line, of the structures `of` says yes
    /// to.
    pub(super) fn structure_on_line(&self, from: P3, to: P3, of: impl Fn(i32) -> bool) -> Option<(i32, Met)> {
        let mut best: Option<(i32, Met)> = None;
        for &id in self.mobs.moving.keys().filter(|&&id| of(id)) {
            let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed) else { continue };
            let Some(met) = moving::of(m).and_then(|s| s.first_on_line(m.pos, from, to)) else { continue };
            if best.is_none_or(|(_, b)| met.t < b.t) {
                best = Some((id, met));
            }
        }
        best
    }

    pub(super) fn api_structure_hit(&self, id: i32, met: Met, from: P3, to: P3) -> Option<pl::StructureHit> {
        let part = moving::of(self.mobs.list.get(&id)?)?.part(met.at)?;
        let d = minus(to, from);
        let [x, y, z] = met.at;
        Some(pl::StructureHit {
            pos: pl::StructurePos { structure: id, x, y, z },
            block: state_string(part.state),
            face: api_direction(met.face),
            at: pl::Vec3 { x: from[0] + d[0] * met.t, y: from[1] + d[1] * met.t, z: from[2] + d[2] * met.t },
            distance: long(d) * met.t,
        })
    }

    /// Whether a block of the world is on the way from the eyes to a point of a structure (up
    /// to a hair before it: blocks of the two can touch).
    fn world_in_way(&self, from: P3, to: P3) -> bool {
        view::clip_outline(&Region::new(&self.world), from, towards(from, to, 0.99)).is_some()
    }

    /// Give every player the grips they need now.
    pub(super) fn track_grips(&mut self) {
        let wanted = self.plugins.wants(Ev::StructureClick);
        let with: Vec<i32> = if wanted {
            let takes = |id: &i32| self.mobs.list.get(id).filter(|m| !m.removed).and_then(|m| moving::of(m)).is_some_and(|s| s.takes_clicks());
            self.mobs.moving.keys().copied().filter(takes).collect()
        } else {
            Vec::new()
        };
        if with.is_empty() && self.mobs.grips.is_empty() {
            return;
        }
        let now = self.tick;
        // (Players who are not in this level any more, or left, have none.)
        let mut had = std::mem::take(&mut self.mobs.grips);
        let mut ids: Vec<i32> = self.watchers().iter().map(|w| w.id).collect();
        ids.sort_unstable();
        for id in ids {
            let mut g = had.remove(&id).unwrap_or_default();
            self.update_grips(id, &with, &mut g, now);
            g.gone.retain(|(_, t)| now.saturating_sub(*t) < LATE);
            if !(g.list.is_empty() && g.gone.is_empty()) {
                self.mobs.grips.insert(id, g);
            }
        }
    }

    fn update_grips(&mut self, id: i32, with: &[i32], g: &mut Grips, now: u64) {
        let p = &self.players[&id];
        let (eye, pos) = (p.eye(), p.snap.pos);
        let look = mob::motion::view_vector(pos.pitch, pos.yaw);
        let reach = p.block_reach().min(REACH);
        // The structures in reach that the player's client has.
        let near: Vec<i32> = if p.dead || p.gamemode == 3 {
            Vec::new()
        } else {
            let seen = self.mobs.seen.get(&id).map_or(&[][..], |s| &s[..]);
            let close = |id: &i32| {
                let m = &self.mobs.list[id];
                seen.binary_search(id).is_ok() && moving::of(m).is_some_and(|s| long(minus(m.pos, eye)) <= s.radius() + reach)
            };
            with.iter().copied().filter(close).collect()
        };
        if near.is_empty() && g.list.is_empty() {
            return;
        }
        let state = near.iter().filter_map(|id| Some((*id, moving::of(&self.mobs.list[id])?.version)));
        let state = state.fold(near.len() as u64, |h, (id, v)| (h ^ id as u64).wrapping_mul(0x0100_0000_01b3).wrapping_add(v));
        let seen = ([eye[0], eye[1], eye[2], look[0], look[1], look[2]], state);
        if seen == g.seen && g.wait > 0 {
            g.wait -= 1;
            return;
        }
        (g.seen, g.wait) = (seen, AGAIN);

        let list = self.grips_wanted(&near, eye, look, reach);
        let (mut shown, mut updates) = (Vec::new(), Vec::new());
        let mut old = std::mem::take(&mut g.list);
        for (structure, at, pos, size) in list {
            let Some(i) = old.iter().position(|o| (o.structure, o.at) == (structure, at)) else {
                let new = Grip { id: self.alloc_id(), structure, at, pos, size };
                shown.push(new.spawn());
                g.list.push(new);
                continue;
            };
            let mut had = old.swap_remove(i);
            if (0..3).any(|i| (had.pos[i] - pos[i]).abs() > 0.02) {
                let (id, from) = (had.id, had.pos);
                // (Java's short way of saying it goes no further than 8 blocks.)
                let sync = long(minus(pos, from)) > 7.0;
                let ty = mob::types_gen::id::INTERACTION;
                let (yaw, pitch, head_yaw) = (0.0, 0.0, 0.0);
                updates.push(MobUpdate::Move { id, ty, from, to: pos, pos: true, rot: false, sync, near: false, yaw, pitch, head_yaw, on_ground: false, path: Default::default() });
                had.pos = pos;
            }
            if (0..2).any(|i| (had.size[i] - size[i]).abs() > 0.04) {
                let dirty = 1 << meta::INTERACTION_WIDTH | 1 << meta::INTERACTION_HEIGHT;
                updates.push(MobUpdate::Data { id: had.id, data: data_of(size), dirty, health: 0.0, max_health: 0.0 });
                had.size = size;
            }
            g.list.push(had);
        }
        let p = &self.players[&id];
        if !old.is_empty() {
            p.send(Event::MobsHidden(old.iter().map(|o| o.id).collect()));
            g.gone.extend(old.into_iter().map(|o| (o, now)));
        }
        if !shown.is_empty() {
            p.send(Event::MobsShown(shown));
        }
        if !updates.is_empty() {
            p.send(Event::MobUpdates(updates.into()));
        }
    }

    /// The blocks a player with eyes there can click on, those nearest to where the player
    /// looks first, each with the place and the size of its grip.
    fn grips_wanted(&self, near: &[i32], eye: P3, look: P3, reach: f64) -> Vec<(i32, [i32; 3], P3, [f32; 2])> {
        struct Found {
            off: f64,
            structure: i32,
            at: [i32; 3],
            middle: P3,
            half: P3,
        }
        let mut found = Vec::new();
        for &structure in near {
            let m = &self.mobs.list[&structure];
            let Some(s) = moving::of(m) else { continue };
            // (Counted in the structure's own frame, which is quick for a big one.)
            let me = s.inside(m.pos, eye);
            let close = |p: &&moving::Part| (s.all_click || p.click) && long(minus(p.at.map(|v| v as f64), me)) <= reach + 0.9;
            for p in s.parts.iter().filter(close) {
                let Some((middle, half)) = box_of(s, m.pos, p) else { continue };
                let to = minus(middle, eye);
                // How far the box is, and not one the player's head is in.
                let gap = long([0, 1, 2].map(|i| (to[i].abs() - half[i]).max(0.0)));
                if gap <= reach && gap > 0.0 {
                    found.push(Found { off: -dot(to, look) / long(to), structure, at: p.at, middle, half });
                }
            }
        }
        found.sort_by(|a, b| a.off.total_cmp(&b.off).then(a.structure.cmp(&b.structure)).then(a.at.cmp(&b.at)));
        // What the player looks at has one even if its middle is hidden.
        let end = [0, 1, 2].map(|i| eye[i] + look[i] * reach);
        let ahead = self.structure_on_line(eye, end, |_| true).filter(|(_, met)| !self.world_in_way(eye, towards(eye, end, met.t)));
        let ahead = ahead.map(|(id, met)| (id, met.at));
        found
            .into_iter()
            .take(TRIES)
            .filter(|f| {
                if ahead == Some((f.structure, f.at)) {
                    return true;
                }
                let seen = match self.structure_on_line(eye, f.middle, |_| true) {
                    Some((id, met)) if (id, met.at) == (f.structure, f.at) => towards(eye, f.middle, met.t),
                    Some(_) => return false,
                    None => f.middle, // (it is hollow there)
                };
                !self.world_in_way(eye, seen)
            })
            .take(MOST)
            .map(|f| {
                let k = closer(long(minus(f.middle, eye)));
                let [w, h] = [f.half[0].max(f.half[2]) * 2.0, f.half[1] * 2.0].map(|v| (v * k).max(0.1));
                let c = towards(eye, f.middle, k);
                (f.structure, f.at, [c[0], c[1] - h / 2.0, c[2]], [w as f32, h as f32])
            })
            .collect()
    }

    /// A player clicked on an entity: true when that is one of their grips, or of the crates
    /// that make a structure solid, and plugins have heard of it.
    pub(super) fn grip_clicked(&mut self, id: i32, target: i32, hand: u8, attack: bool) -> bool {
        let grip = self.mobs.grips.get(&id).and_then(|g| g.list.iter().chain(g.gone.iter().map(|(g, _)| g)).find(|g| g.id == target).copied());
        let hit = match grip {
            Some(grip) => self.grip_click(id, grip, attack),
            None => match self.mobs.solids.block_of(id, target).or_else(|| self.solid_block(target)) {
                Some((structure, at)) => self.structure_click(id, structure, at, true, attack),
                None => return false,
            },
        };
        let Some(target) = hit else { return true };
        if !attack && self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock) {
            // A Bedrock client sees an invisible stand there and does not swing at it.
            self.broadcast(Event::Cmd(Arc::new(CmdEvent::SwingArm { id, hand: 0, kind: 1, duration: 6 })));
        }
        let Some(player) = self.api_player(id) else { return true };
        let click = pl::StructureClick { target, attack, hand: api_hand(hand) };
        self.with_plugins(|rt, h| rt.on_structure_click(h, &player, &click));
        true
    }

    /// The block a player means with a click on a grip.
    pub(super) fn grip_click(&mut self, id: i32, grip: Grip, attack: bool) -> Option<pl::StructureHit> {
        let p = self.players.get(&id)?;
        let aimed = grip.on_line(p.eye(), mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw));
        self.structure_click(id, grip.structure, grip.at, aimed, attack)
    }

    /// The block a player means who clicked on what stands for a block of a structure. `aimed`:
    /// they look at it, so what they look at counts more.
    pub(super) fn structure_click(&mut self, id: i32, structure: i32, at: [i32; 3], aimed: bool, attack: bool) -> Option<pl::StructureHit> {
        // (A client may tell of both hands, or say it twice.)
        let now = self.tick + 1;
        if std::mem::replace(&mut self.mobs.grips.entry(id).or_default().clicked[attack as usize], now) == now {
            return None;
        }
        let p = self.players.get(&id).filter(|p| !p.dead && p.gamemode != 3)?;
        let (eye, reach) = (p.eye(), p.block_reach() + 1.0);
        let look = mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw);
        let end = [0, 1, 2].map(|i| eye[i] + look[i] * reach);
        let clickable = |s: &Sim, id: i32, at: [i32; 3]| {
            let part = s.mobs.list.get(&id).filter(|m| !m.removed).and_then(|m| moving::of(m)).and_then(|s| s.part(at).map(|p| s.all_click || p.click));
            part.unwrap_or(false)
        };
        let ahead = if aimed { self.structure_on_line(eye, end, |_| true) } else { None };
        let mut hit = ahead.filter(|(id, met)| clickable(self, *id, met.at)).and_then(|(id, met)| self.api_structure_hit(id, met, eye, end));
        if hit.is_none() && clickable(self, structure, at) {
            // Not quite aimed at, or tapped: the block of the grip, from the side that is seen.
            let m = &self.mobs.list[&structure];
            let middle = moving::of(m).and_then(|s| box_of(s, m.pos, s.part(at)?)).map(|(middle, _)| middle);
            hit = middle.and_then(|middle| {
                let met = match self.structure_on_line(eye, middle, |_| true) {
                    Some((id, met)) => Some(met).filter(|met| (id, met.at) == (structure, at))?,
                    None => Met { at, face: 1, t: 1.0 }, // (it is hollow there)
                };
                self.api_structure_hit(structure, met, eye, middle)
            });
        }
        hit.filter(|h| h.distance <= reach && !self.world_in_way(eye, [h.at.x, h.at.y, h.at.z]))
    }
}
