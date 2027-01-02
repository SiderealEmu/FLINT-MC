//! What moving structures look like from afar (`game::shade`). Every second or so the game looks
//! where the blocks of each stand, as near as blocks can stand to that, and tells the players of
//! the level, whose connections show it to those who do not have the structure's entities. A
//! structure whose chunk is put away stays in sight where it was last: that is kept in the
//! world's folder too (`data/minecraft/flint_structures.dat`). While a level is in areas that is
//! done once all of them are through (`shades_of_areas`), for a structure is seen from further
//! away than its area goes.

use super::mobs::Watcher;
use super::*;
use crate::game::mob::decor::moving;
use crate::game::shade::{Cells, Shade, order};
use crate::nbt::{Compound, Tag};
use crate::world::chunk::{palette_entry, state_tag};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

/// How many ticks pass before a structure that moves is looked at again...
const EVERY: u64 = 20;
/// ...and one of more than so many blocks.
const EVERY_BIG: u64 = 40;
const BIG: usize = 500;
/// Bedrock clients are sent a structure's entities when one of its blocks is this near (they draw
/// none that is further away), and lose them this much further out.
const BEDROCK_NEAR: f64 = 80.0;
const BEDROCK_SLACK: f64 = 16.0;
/// The same while it moves. It is not shown as blocks as well then, so it has to be near enough for
/// the client to draw the entities. This is from its middle, which the structures of one ship
/// share: else one half of her would glide while the other comes after it in jumps.
const BEDROCK_NEAR_MOVING: f64 = 64.0;
/// Or so near to any part of it: who stands at the end of a very long one is to see it glide.
const BEDROCK_BESIDE: f64 = 32.0;
/// What has not moved for so many ticks is at rest.
const AT_REST: u64 = 20;
/// A structure that is not in its chunk when that has been in the world for so many ticks is gone.
const LOST: u32 = 200;
const FILE: &str = "flint_structures";

#[derive(Default)]
pub(super) struct Shades {
    /// (An area knows what its level knew as the tick began.)
    known: Arc<BTreeMap<Uuid, Known>>,
    /// What each player was told: how each structure looks (`Known::stamp`), and whether they
    /// have its entities, and those move.
    told: FxHashMap<i32, BTreeMap<Uuid, (u64, bool, bool)>>,
    stamps: u64,
    /// The file was read.
    read: bool,
    /// The file is behind.
    dirty: bool,
    /// These are an area's. What it has to tell its level: structures that are no more, and
    /// players who left.
    aside: bool,
    lost: Vec<Uuid>,
    left: Vec<i32>,
}

impl Shades {
    /// The level can be in areas: it is known which structures there are.
    pub fn were_read(&self) -> bool {
        self.read
    }

    /// Those of an area.
    pub fn beside(&self) -> Shades {
        Shades { read: true, aside: true, ..Default::default() }
    }

    /// An area is about to have its turn.
    pub fn follow(&mut self, all: &Shades) {
        if !Arc::ptr_eq(&self.known, &all.known) {
            self.known = all.known.clone();
        }
    }

    /// An area has had its turn.
    pub fn after(&mut self, of: &mut Shades) {
        // (Not to be copied when it changes.)
        of.known = Default::default();
        of.lost.drain(..).for_each(|id| self.gone(id));
        of.left.drain(..).for_each(|id| self.forget(id));
    }
}

#[derive(Clone)]
struct Known {
    cells: Cells,
    /// The lowest and highest x and z of those.
    room: [i32; 4],
    stamp: u64,
    /// The chunk it is saved with.
    chunk: (i32, i32),
    /// Its number, while it is in the world.
    id: Option<i32>,
    /// What it was like when it was looked at (`Moving::version`), and when.
    version: u64,
    looked: u64,
    /// Where its middle is (x and z), as of this tick.
    at: [f64; 2],
    /// Its version in the last tick, when that was another one, and whether its blocks stood on the
    /// grid then.
    last: u64,
    moved: u64,
    on_grid: bool,
    /// It rests, with its blocks where `cells` has them.
    rests: bool,
    /// Ticks it was missed in its chunk.
    missed: u32,
    only: Option<Arc<[Uuid]>>,
    unsaved: bool,
}

fn room(cells: &Cells) -> [i32; 4] {
    cells.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |[x0, z0, x1, z1], ([x, _, z], _)| [x0.min(*x), z0.min(*z), x1.max(*x), z1.max(*z)])
}

impl Shades {
    /// A structure is no more.
    pub fn gone(&mut self, id: Uuid) {
        if !self.known.contains_key(&id) {
            return;
        }
        if self.aside {
            return self.lost.push(id);
        }
        Arc::make_mut(&mut self.known).remove(&id);
        self.dirty = true;
    }

    #[cfg(test)]
    pub fn knows(&self, id: Uuid) -> bool {
        self.known.contains_key(&id)
    }

    /// A player left the level.
    pub fn forget(&mut self, player: i32) {
        match self.aside {
            true => self.left.push(player),
            false => _ = self.told.remove(&player),
        }
    }

    /// The structures too far away for this Bedrock player to see their entities, of which they
    /// have those in `seen`.
    pub fn beyond(&self, w: &Watcher, seen: &[i32]) -> impl Iterator<Item = i32> {
        self.known.values().filter_map(move |k| {
            let id = k.id?;
            let [x0, z0, x1, z1] = k.room.map(f64::from);
            let (dx, dz) = (w.pos[0] - w.pos[0].clamp(x0, x1 + 1.0), w.pos[2] - w.pos[2].clamp(z0, z1 + 1.0));
            let slack = if seen.binary_search(&id).is_ok() { BEDROCK_SLACK } else { 0.0 };
            let edge = dx.hypot(dz);
            let far = match k.rests {
                true => edge > BEDROCK_NEAR + slack,
                false => (w.pos[0] - k.at[0]).hypot(w.pos[2] - k.at[1]) > BEDROCK_NEAR_MOVING + slack && edge > BEDROCK_BESIDE + slack,
            };
            far.then_some(id)
        })
    }

    fn save(&self) -> Compound {
        let one = |(id, k): (&Uuid, &Known)| {
            let mut c = Compound::new();
            let (hi, lo) = id.as_u64_pair();
            c.insert("id", Tag::IntArray([hi >> 32, hi, lo >> 32, lo].map(|v| v as u32 as i32).to_vec()));
            c.insert("chunk", Tag::IntArray(vec![k.chunk.0, k.chunk.1]));
            let mut palette: Vec<u16> = k.cells.iter().map(|c| c.1).collect();
            palette.sort_unstable();
            palette.dedup();
            let cells = k.cells.iter().flat_map(|(p, s)| [p[0], p[1], p[2], palette.binary_search(s).unwrap_or(0) as i32]).collect();
            c.insert("cells", Tag::IntArray(cells));
            c.insert("palette", Tag::List(TAG_COMPOUND, palette.into_iter().map(|s| Tag::Compound(entry(s))).collect()));
            if let Some(only) = &k.only {
                c.insert(mob::save::SEEN_BY, mob::save::uuid_list(only));
            }
            Tag::Compound(c)
        };
        let mut data = Compound::new();
        data.insert("structures", Tag::List(TAG_COMPOUND, self.known.iter().filter(|(_, k)| !k.unsaved).map(one).collect()));
        data
    }

    fn load(&mut self, data: &Compound) {
        let Some(Tag::List(_, list)) = data.get("structures") else { return };
        for c in list.iter().filter_map(Tag::as_compound) {
            let (Some(Tag::IntArray(id)), Some(Tag::IntArray(chunk)), Some(Tag::IntArray(cells)), Some(Tag::List(_, palette))) =
                (c.get("id"), c.get("chunk"), c.get("cells"), c.get("palette"))
            else {
                continue;
            };
            let (&[a, b, x, y], &[cx, cz]) = (id.as_slice(), chunk.as_slice()) else { continue };
            let id = Uuid::from_u64_pair((a as u32 as u64) << 32 | b as u32 as u64, (x as u32 as u64) << 32 | y as u32 as u64);
            // (Blocks of a plugin that is not here are left out until the structure is looked at.)
            let states: Vec<Option<u16>> = palette.iter().map(|t| palette_entry(t.as_compound()?.get("block")?)).collect();
            let mut cells: Vec<_> = cells.chunks_exact(4).filter_map(|c| Some(([c[0], c[1], c[2]], (*states.get(c[3] as usize)?)?))).collect();
            cells.sort_by(|a, b| order(&a.0, &b.0));
            let cells: Cells = cells.into();
            self.stamps += 1;
            let k = Known {
                room: room(&cells),
                cells,
                stamp: self.stamps,
                chunk: (cx, cz),
                id: None,
                version: 0,
                looked: 0,
                at: [0.0; 2],
                last: 0,
                moved: 0,
                on_grid: true,
                rests: true,
                missed: 0,
                only: mob::save::read_seen_by(c),
                unsaved: false,
            };
            Arc::make_mut(&mut self.known).entry(id).or_insert(k);
        }
    }
}

const TAG_COMPOUND: u8 = 10;

/// (A list holds one kind of tag, and states come as names or as compounds.)
fn entry(state: u16) -> Compound {
    let mut c = Compound::new();
    c.insert("block", state_tag(state));
    c
}

impl Sim {
    /// Look at the structures again and tell the players what they look like from afar.
    pub(super) fn shade_structures(&mut self, players: &[Watcher]) {
        let mut shades = std::mem::take(&mut self.mobs.shades);
        if !shades.read {
            shades.read = true;
            if let Ok(root) = crate::world::read_gzip_nbt(&self.dim().folder(&self.world.dir).join(format!("data/minecraft/{FILE}.dat"))) {
                shades.load(root.compound("data").unwrap_or(&root));
            }
        }
        if self.mobs_of(self.dim()).any(|m| !m.moving.is_empty()) || !shades.known.is_empty() || shades.told.values().any(|t| !t.is_empty()) {
            self.look_at_structures(&mut shades);
            self.tell_shades(&mut shades, players);
        }
        self.mobs.shades = shades;
    }

    /// `shade_structures` for a level that was in areas, when all of them have had their turns.
    pub(super) fn shades_of_areas(&mut self, d: Dim) {
        match self.scattered(d) {
            true => self.enter_area(d, 0),
            false => self.enter(d),
        }
        let mut shades = std::mem::take(&mut self.mobs.shades);
        for l in self.areas[d.index()].iter_mut().flat_map(|a| a.parts.iter_mut().flatten()) {
            shades.after(&mut l.mobs.shades);
        }
        self.mobs.shades = shades;
        let area = std::mem::replace(&mut self.players.area, levels::EVERY);
        self.shade_structures(&self.watchers());
        self.players.area = area;
    }

    fn look_at_structures(&mut self, shades: &mut Shades) {
        let now = self.tick;
        let all: Vec<&mobs::Mobs> = self.mobs_of(self.dim()).collect();
        let mut known = std::mem::take(&mut shades.known);
        let structures = Arc::make_mut(&mut known);
        for (id, m) in all.iter().flat_map(|a| a.moving.keys().filter_map(|id| Some((id, a.list.get(id)?)))).filter(|(_, m)| !m.removed) {
            let Some(s) = moving::of(m) else { continue };
            let chunk = ((m.pos[0].floor() as i32) >> 4, (m.pos[2].floor() as i32) >> 4);
            if let Some(k) = structures.get_mut(&m.uuid)
                && (k.chunk, &k.only, k.unsaved) != (chunk, &m.seen_by, m.unsaved)
            {
                (k.chunk, k.only, k.unsaved) = (chunk, m.seen_by.clone(), m.unsaved);
                shades.dirty = true;
            }
            let (moved, on_grid) = match structures.get_mut(&m.uuid).filter(|k| k.id == Some(*id)) {
                Some(k) => {
                    k.at = [m.pos[0], m.pos[2]];
                    if k.last != s.version {
                        (k.last, k.moved, k.on_grid) = (s.version, now, moving::stands_on_grid(m));
                    }
                    (k.moved, k.on_grid)
                }
                // (A new one, as a rule in place of blocks that stood there.)
                None => (now.wrapping_sub(AT_REST), moving::stands_on_grid(m)),
            };
            let rests = on_grid && s.motion == moving::Motion::Still && now.wrapping_sub(moved) >= AT_REST;
            let was = structures.get(&m.uuid);
            // Its place, its turn and its blocks all count in `version`.
            let same = was.is_some_and(|k| k.id == Some(*id) && k.version == s.version);
            let soon = was.is_some_and(|k| k.id == Some(*id) && now.wrapping_sub(k.looked) < if k.cells.len() > BIG { EVERY_BIG } else { EVERY });
            // (Whoever sees its entities is not to see its blocks stay behind for a moment.)
            let goes_on = was.is_some_and(|k| k.rests == rests);
            if goes_on && (same || soon) {
                continue;
            }
            let mut cells = moving::seen_on_grid(m);
            cells.sort_by(|a, b| order(&a.0, &b.0));
            cells.dedup_by_key(|c| c.0);
            let (cells, stamp) = match was {
                Some(k) if *k.cells == cells[..] => (k.cells.clone(), k.stamp),
                _ => {
                    shades.stamps += 1;
                    shades.dirty = true;
                    (cells.into(), shades.stamps)
                }
            };
            let (version, only, unsaved) = (s.version, m.seen_by.clone(), m.unsaved);
            let k = Known {
                room: room(&cells),
                cells,
                stamp,
                chunk,
                id: Some(*id),
                version,
                looked: now,
                at: [m.pos[0], m.pos[2]],
                last: version,
                moved,
                on_grid,
                rests,
                missed: 0,
                only,
                unsaved,
            };
            structures.insert(m.uuid, k);
        }
        // Those that are not in the world: put away with their chunk, or lost.
        structures.retain(|_, k| {
            if k.id.is_some_and(|id| all.iter().any(|a| a.list.contains_key(&id))) {
                return true;
            }
            k.id = None;
            k.missed = if all.iter().any(|a| a.entities_loaded(k.chunk)) { k.missed + 1 } else { 0 };
            let stays = !k.unsaved && k.missed < LOST;
            shades.dirty |= !stays;
            stays
        });
        shades.known = known;
    }

    fn tell_shades(&self, shades: &mut Shades, players: &[Watcher]) {
        shades.told.retain(|id, _| self.players.contains_key(id));
        for w in players {
            let Some(p) = self.players.get(&w.id) else { continue };
            let told = shades.told.entry(w.id).or_default();
            let seen = self.mobs_of(self.dim()).find_map(|a| a.seen.get(&w.id));
            let shown = |k: &Known| k.only.as_ref().is_none_or(|by| by.contains(&w.uuid));
            told.retain(|id, _| {
                let stays = shades.known.get(id).is_some_and(shown);
                if !stays {
                    p.send(Event::Shade(Shade { id: *id, cells: None, near: false, moves: false }));
                }
                stays
            });
            for (id, k) in shades.known.iter().filter(|(_, k)| shown(k)) {
                let near = k.id.is_some_and(|id| seen.is_some_and(|s| s.binary_search(&id).is_ok()));
                let moves = near && !k.rests;
                if told.get(id) != Some(&(k.stamp, near, moves)) {
                    told.insert(*id, (k.stamp, near, moves));
                    p.send(Event::Shade(Shade { id: *id, cells: Some(k.cells.clone()), near, moves }));
                }
            }
        }
    }

    /// With the world's other data, for the active level.
    pub(super) fn save_shades(&mut self) {
        if !std::mem::take(&mut self.mobs.shades.dirty) {
            return;
        }
        let data = self.mobs.shades.save();
        if let Err(e) = crate::world::write_saved_data(&self.dim().folder(&self.world.dir), FILE, data) {
            log::warn!("could not save where moving structures are: {e}");
        }
    }
}
