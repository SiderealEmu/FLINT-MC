//! Who is where: the entities of a level by the cubes of 16 blocks (sections) they stand in, by
//! type and by UUID, always up to date. Vanilla keeps the same store of sections
//! (`EntitySectionStorage`) and searches it with every look for entities around a place; whoever
//! came into a section first is found first, and players see that order (the item a hopper takes,
//! the entity `@e[distance=..5,limit=1]` names). So this keeps it too.
//!
//! The lists of entities (`moblist.rs`) own it. Nobody has to tell it of a move: an entity lent
//! out to be changed is looked at again when it is back.

use super::tagged::Tags;
use crate::data::reloaded::Reloaded;
use crate::game::mob::at_rest::Missed;
use crate::game::mob::types_gen::{self, base, id};
use crate::game::mob::{Mob, projectile, types};
use crate::game::physics::{Aabb, Whole};
use crate::memory::slim;
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use uuid::Uuid;

/// Shots that others can hit: those that can be batted back (`Projectile.isPickable`:
/// `#redirectable_projectile`), and shulker bullets, which can be shot down
/// (`ShulkerBullet.isPickable`).
pub fn shot_to_hit(ty: u16) -> bool {
    static HIT: Reloaded<Vec<u16>> = Reloaded::new();
    let hit = HIT.get_or_init(|| {
        let back = types::tag("redirectable_projectile").iter().copied();
        back.chain([id::SHULKER_BULLET]).filter(|&t| projectile::is_flown(t)).collect()
    });
    hit.contains(&ty)
}

/// The section an entity counts for, and when it came there.
#[derive(Clone, Copy, Debug, Default)]
pub struct Listed {
    /// Its id in the list; 0 while it has never been in one.
    pub id: i32,
    /// Where it was in the section's list; others going may have moved it.
    slot: u32,
    pub section: i64,
    /// From the level's clock: smaller came first.
    pub since: u64,
    /// When it was last lent out to be changed: if it stands in another section, it came there
    /// then.
    pub lent: u64,
    /// How often in a row it was thought ahead in vain, and for how many times it is left out
    /// for that (`ahead.rs`).
    pub vain: u8,
    pub rest: u8,
    /// It is left out until something is to be done with it (`at_rest.rs`).
    pub asleep: bool,
}

impl Listed {
    /// When it came into the section it is in now, if that is not the one noted.
    fn moved_at(&self) -> Option<u64> {
        (self.lent > self.since).then_some(self.lent)
    }
}

/// An entity as the store sees it.
pub trait Lives {
    fn listed(&self) -> &Listed;
    fn listed_mut(&mut self) -> &mut Listed;
    fn at(&self) -> [f64; 3];
    fn uuid(&self) -> Uuid;
    /// Its number among the types that are kept apart.
    fn kind(&self) -> Option<u16>;
    fn bb(&self) -> Aabb;
    /// Nobody runs into it, stands on it, shoves or hits it: arrows, markers and the like.
    fn aside(&self) -> bool;
    fn gone(&self) -> bool;
    /// Its scoreboard tags (`tagged.rs`).
    fn tags(&self) -> &Tags;
    fn tags_mut(&mut self) -> Option<&mut Tags>;
    /// It was left out for a while (`at_rest.rs`).
    fn catch_up(&mut self, _: Missed) {}
}

/// `Lives::aside` for a type of mob.
pub fn aside(ty: u16) -> bool {
    static ASIDE: Reloaded<Vec<bool>> = Reloaded::new();
    let list = ASIDE.get_or_init(|| {
        let in_the_way = base::LIVINGENTITY | base::VEHICLEENTITY | base::BLOCKATTACHEDENTITY;
        types_gen::TYPES
            .iter()
            .zip(0..)
            .map(|(t, ty)| t.base & in_the_way == 0 && ![id::END_CRYSTAL, id::INTERACTION].contains(&ty) && !shot_to_hit(ty))
            .collect()
    });
    list[ty as usize]
}

impl Lives for Box<Mob> {
    fn listed(&self) -> &Listed {
        &self.listed
    }
    fn listed_mut(&mut self) -> &mut Listed {
        &mut self.listed
    }
    fn at(&self) -> [f64; 3] {
        self.pos
    }
    fn uuid(&self) -> Uuid {
        self.uuid
    }
    fn kind(&self) -> Option<u16> {
        Some(self.ty)
    }
    fn bb(&self) -> Aabb {
        Mob::bb(self)
    }
    fn aside(&self) -> bool {
        aside(self.ty)
    }
    fn gone(&self) -> bool {
        self.removed
    }
    fn tags(&self) -> &Tags {
        &self.tags
    }
    fn tags_mut(&mut self) -> Option<&mut Tags> {
        Some(&mut self.tags)
    }
    fn catch_up(&mut self, missed: Missed) {
        crate::game::mob::at_rest::catch_up(self, missed);
    }
}

impl Lives for super::Entity {
    fn listed(&self) -> &Listed {
        &self.listed
    }
    fn listed_mut(&mut self) -> &mut Listed {
        &mut self.listed
    }
    fn at(&self) -> [f64; 3] {
        self.pos
    }
    fn uuid(&self) -> Uuid {
        self.uuid
    }
    fn kind(&self) -> Option<u16> {
        None
    }
    fn bb(&self) -> Aabb {
        super::Entity::bb(self)
    }
    fn aside(&self) -> bool {
        false
    }
    fn gone(&self) -> bool {
        false
    }
    fn tags(&self) -> &Tags {
        self.more.as_ref().map_or(Tags::NONE, |m| &m.tags)
    }
    fn tags_mut(&mut self) -> Option<&mut Tags> {
        self.more.as_mut().map(|m| &mut m.tags)
    }
    fn catch_up(&mut self, missed: Missed) {
        self.lay_still(missed);
    }
}

/// `SectionPos.asLong`. Sorted as numbers these are in the order vanilla searches them in:
/// by x, then z and y, where those below zero come after the others.
#[inline]
pub fn section_key(x: i32, y: i32, z: i32) -> i64 {
    (x as i64) << 42 | (z as i64 & 0x3F_FFFF) << 20 | (y as i64 & 0xF_FFFF)
}

#[inline]
pub fn section_of(p: [f64; 3]) -> i64 {
    let [x, y, z] = p.map(|c| c.below() >> 4);
    section_key(x, y, z)
}

/// The sections searched for entities that touch a box (`forEachAccessibleNonEmptySection`):
/// something big that stands farther off is not found.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    lo: [i32; 3],
    hi: [i32; 3],
}

impl Reach {
    pub fn of(area: &Aabb) -> Reach {
        let s = |c: f64| c.below() >> 4;
        Reach { lo: [s(area.min[0] - 2.0), s(area.min[1] - 4.0), s(area.min[2] - 2.0)], hi: [s(area.max[0] + 2.0), s(area.max[1]), s(area.max[2] + 2.0)] }
    }

    pub fn holds(&self, p: [f64; 3]) -> bool {
        let s = p.map(|c| c.below() >> 4);
        (0..3).all(|a| s[a] >= self.lo[a] && s[a] <= self.hi[a])
    }

    fn holds_key(&self, key: i64) -> bool {
        let sign = |v: i64, bits: u32| (v << (64 - bits) >> (64 - bits)) as i32;
        let s = [(key >> 42) as i32, sign(key, 20), sign(key >> 20, 22)];
        (0..3).all(|a| s[a] >= self.lo[a] && s[a] <= self.hi[a])
    }

    fn sections(&self) -> usize {
        (0..3).map(|a| (self.hi[a] as i64 - self.lo[a] as i64 + 1).max(0) as usize).fold(1, usize::saturating_mul)
    }
}

/// So many may be out, or lent out, before their entries are brought up to date.
const FEW: usize = 8;

/// An entity in a section, with its box (a little too big): a search goes through these
/// without a look at the entities themselves, which are all over the memory.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub id: i32,
    lo: [f32; 3],
    hi: [f32; 3],
}

impl Entry {
    fn new(id: i32, b: &Aabb) -> Entry {
        Entry { id, lo: b.min.map(|v| (v as f32).next_down()), hi: b.max.map(|v| (v as f32).next_up()) }
    }

    #[inline]
    fn meets(&self, o: &Entry) -> bool {
        (0..3).fold(true, |m, a| m & (self.lo[a] < o.hi[a]) & (self.hi[a] > o.lo[a]))
    }

    /// How far `p` is at least from where the entity is (squared): it stands in its box (`with`).
    #[inline]
    pub fn dist_sqr(&self, p: [f64; 3]) -> f64 {
        (0..3).fold(0.0, |s, a| {
            let d = (self.lo[a] as f64 - p[a]).max(p[a] - self.hi[a] as f64).max(0.0);
            s + d * d
        })
    }
}

/// The box of an entity, made as large as to hold its place. (Nearly always it does: a painting that
/// rides something is elsewhere than it hangs.)
#[inline]
fn with(bb: &Aabb, at: [f64; 3]) -> Aabb {
    Aabb { min: std::array::from_fn(|k| bb.min[k].min(at[k])), max: std::array::from_fn(|k| bb.max[k].max(at[k])) }
}

/// Who is in one section: those that matter to others, and those `aside`.
#[derive(Default)]
struct Cube([Vec<Entry>; 2]);

impl Cube {
    /// Take one out.
    fn leave(&mut self, id: i32, slot: u32) {
        for list in &mut self.0 {
            let i = if list.get(slot as usize).is_some_and(|e| e.id == id) { Some(slot as usize) } else { list.iter().position(|e| e.id == id) };
            if let Some(i) = i {
                list.swap_remove(i);
                return;
            }
        }
    }
}

/// The entries of one list.
#[derive(Default)]
pub struct Sections {
    cubes: FxHashMap<i64, Cube>,
    /// Ids by type, going up; some of them may be gone.
    kinds: Vec<Kind>,
    uuids: FxHashMap<Uuid, i32>,
    /// Lent out to be changed: they may be somewhere else by now.
    pub loose: Vec<i32>,
    /// Out of the list: for a moment (its turn, as a rule) or for good.
    out: Vec<(i32, Listed, Uuid, Option<u16>)>,
    /// Any of them may be somewhere else.
    pub adrift: bool,
    /// Counts comings and goings; the lists of a level share it.
    pub clock: Arc<AtomicU64>,
}

#[derive(Default)]
struct Kind {
    ids: Vec<i32>,
    gone: usize,
}

impl Sections {
    /// The next moment on the level's clock. (Only the level's own thread turns it.)
    #[inline]
    pub fn moment(&self) -> u64 {
        let now = self.clock.load(Ordering::Relaxed) + 1;
        self.clock.store(now, Ordering::Relaxed);
        now
    }

    /// One that had its turn just now.
    #[inline]
    pub fn had_turn<T: Lives>(&mut self, e: &mut T) {
        e.listed_mut().lent = self.moment();
        self.settle(e);
    }

    /// The same for one of whom all that counts is known, so that it need not be looked at.
    #[inline]
    pub fn had_turn_at(&mut self, l: &mut Listed, at: [f64; 3], bb: &Aabb, aside: bool) {
        l.lent = self.moment();
        self.settle_at(l, at, bb, aside);
    }

    /// The same for one that is where it was, with the same box.
    #[inline]
    pub fn stayed(&mut self, l: &mut Listed) {
        l.lent = self.moment();
    }

    /// Whether so many entries are to be looked at again that it is time to do so.
    #[inline]
    pub fn full(&self) -> bool {
        self.loose.len() >= FEW || self.adrift
    }

    /// One that is back from being changed.
    #[inline]
    pub fn settle<T: Lives>(&mut self, e: &mut T) {
        let (at, bb, aside) = (e.at(), e.bb(), e.aside());
        self.settle_at(e.listed_mut(), at, &bb, aside);
    }

    #[inline]
    fn settle_at(&mut self, l: &mut Listed, at: [f64; 3], bb: &Aabb, aside: bool) {
        let bb = &with(bb, at);
        let now = section_of(at);
        if now == l.section
            && let Some(c) = self.cubes.get_mut(&now)
        {
            let list = &mut c.0[aside as usize];
            let i = if list.get(l.slot as usize).is_some_and(|o| o.id == l.id) { Some(l.slot as usize) } else { list.iter().position(|o| o.id == l.id) };
            if let Some(i) = i {
                list[i] = Entry::new(l.id, bb);
                l.slot = i as u32;
                return;
            }
        }
        self.leave(*l);
        let since = l.moved_at().unwrap_or_else(|| self.moment());
        self.enter_at(l.id, now, since, l, bb, aside);
    }

    fn enter<T: Lives>(&mut self, id: i32, section: i64, since: u64, e: &mut T) {
        let (bb, aside) = (with(&e.bb(), e.at()), e.aside());
        self.enter_at(id, section, since, e.listed_mut(), &bb, aside);
    }

    fn enter_at(&mut self, id: i32, section: i64, since: u64, l: &mut Listed, bb: &Aabb, aside: bool) {
        let list = &mut self.cubes.entry(section).or_default().0[aside as usize];
        *l = Listed { id, slot: list.len() as u32, section, since, lent: since, ..*l };
        list.push(Entry::new(id, bb));
    }

    fn leave(&mut self, l: Listed) {
        if let Some(c) = self.cubes.get_mut(&l.section) {
            c.leave(l.id, l.slot);
            if c.0.iter().all(|l| l.is_empty()) {
                self.cubes.remove(&l.section);
                slim(&mut self.cubes);
            }
        }
    }

    /// One comes into the list, new (true) or back.
    pub fn come<T: Lives>(&mut self, id: i32, e: &mut T) -> bool {
        if let Some(i) = self.out.iter().rposition(|o| o.0 == id) {
            let o = self.out.swap_remove(i);
            if e.listed().id == id && e.listed().since == o.1.since && e.uuid() == o.2 && e.kind() == o.3 {
                self.had_turn(e);
                return false;
            }
            // Something else under the same id.
            self.forget(o);
        }
        self.enter(id, section_of(e.at()), self.moment(), e);
        self.note(id, e.uuid(), e.kind());
        true
    }

    /// Whether one that is not in the list may be out for its turn only.
    pub fn is_out(&self, id: i32) -> bool {
        self.out.iter().any(|o| o.0 == id)
    }

    /// In how many sections a search has to look at most.
    pub fn effort(&self, reach: &Reach) -> usize {
        reach.sections().min(self.cubes.len())
    }

    /// By its UUID and its type.
    fn note(&mut self, id: i32, uuid: Uuid, kind: Option<u16>) {
        self.uuids.insert(uuid, id);
        if let Some(k) = kind {
            let k = k as usize;
            if self.kinds.len() <= k {
                self.kinds.resize_with(k + 1, Kind::default);
            }
            let ids = &mut self.kinds[k].ids;
            if ids.last().is_none_or(|&l| l < id) {
                ids.push(id);
            } else if let Err(i) = ids.binary_search(&id) {
                ids.insert(i, id);
            } else {
                self.kinds[k].gone = self.kinds[k].gone.saturating_sub(1);
            }
        }
    }

    /// One went out of the list. True when it is time to `sweep`.
    pub fn go<T: Lives>(&mut self, id: i32, e: &T) -> bool {
        let full = self.out.len() >= FEW;
        if full {
            for o in std::mem::take(&mut self.out) {
                self.forget(o);
            }
        }
        self.out.push((id, *e.listed(), e.uuid(), e.kind()));
        full
    }

    /// One leaves this list for that of another area (`moblist.rs`, `hand_out`).
    pub fn gives<T: Lives>(&mut self, id: i32, e: &T) {
        self.forget((id, *e.listed(), e.uuid(), e.kind()));
    }

    /// All of them do. (Who is out may come back, and finds its place kept.)
    pub fn gives_all(&mut self) {
        let place = |o: &(i32, Listed, Uuid, Option<u16>)| {
            let cube = self.cubes.get(&o.1.section)?;
            (0..2).find_map(|a| Some((o.1.section, a, *cube.0[a].iter().find(|e| e.id == o.0)?)))
        };
        let kept: Vec<(i64, usize, Entry)> = self.out.iter().filter_map(place).collect();
        self.cubes.clear();
        self.uuids.clear();
        self.loose.clear();
        for k in &mut self.kinds {
            k.ids.clear();
            k.gone = 0;
        }
        for (section, aside, e) in kept {
            self.cubes.entry(section).or_default().0[aside].push(e);
        }
        for i in 0..self.out.len() {
            let (id, _, uuid, kind) = self.out[i];
            self.note(id, uuid, kind);
        }
    }

    /// One comes from there: among the others it stands where it came in time.
    pub fn takes<T: Lives>(&mut self, e: &mut T) {
        let l = *e.listed();
        // (What happens here from now on is later.)
        self.clock.fetch_max(l.since.max(l.lent), Ordering::Relaxed);
        let (bb, aside) = (with(&e.bb(), e.at()), e.aside());
        self.enter_at(l.id, l.section, l.since, e.listed_mut(), &bb, aside);
        e.listed_mut().lent = l.lent;
        self.note(l.id, e.uuid(), e.kind());
    }

    /// One came in where another was still under the same id.
    pub fn replaced<T: Lives>(&mut self, id: i32, old: &T, (uuid, kind): (Uuid, Option<u16>)) {
        // (Of the two entries one goes; `settle` finds the other wherever it is.)
        self.leave(Listed { id, ..*old.listed() });
        if old.uuid() != uuid && self.uuids.get(&old.uuid()) == Some(&id) {
            self.uuids.remove(&old.uuid());
        }
        if old.kind() != kind
            && let Some(k) = old.kind()
        {
            self.kinds[k as usize].gone += 1;
        }
    }

    fn forget(&mut self, (id, listed, uuid, kind): (i32, Listed, Uuid, Option<u16>)) {
        self.leave(Listed { id, ..listed });
        if self.uuids.get(&uuid) == Some(&id) {
            self.uuids.remove(&uuid);
        }
        if let Some(k) = kind {
            self.kinds[k as usize].gone += 1;
        }
    }

    /// A type with more ids of gone ones than of others: take those out.
    pub fn sweep(&mut self, there: impl Fn(i32) -> bool) {
        for k in self.kinds.iter_mut().filter(|k| k.gone > FEW && k.gone * 2 > k.ids.len()) {
            let out = &self.out;
            k.ids.retain(|&id| there(id) || out.iter().any(|o| o.0 == id));
            k.gone = 0;
        }
    }

    /// Everything again from the start.
    pub fn renew<'a, T: Lives + 'a>(&mut self, all: impl Iterator<Item = (i32, &'a mut T)>) {
        *self = Sections { clock: self.clock.clone(), ..Default::default() };
        let mut all: Vec<(i32, &mut T)> = all.collect();
        all.sort_unstable_by_key(|e| e.0);
        for (id, e) in all {
            let (was, section) = (*e.listed(), section_of(e.at()));
            let since = if was.id == id && was.section == section { Some(was.since) } else { was.moved_at().filter(|_| was.id == id) };
            self.enter(id, section, since.unwrap_or_else(|| self.moment()), e);
            self.note(id, e.uuid(), e.kind());
        }
    }

    /// The ids of a type, going up; some may be gone.
    pub fn of_kind(&self, ty: u16) -> &[i32] {
        self.kinds.get(ty as usize).map_or(&[], |k| &k.ids)
    }

    /// Whether there may be any of these types. (They may all be gone by now.)
    pub fn may_have(&self, types: &[u16]) -> bool {
        types.iter().any(|&t| self.kinds.get(t as usize).is_some_and(|k| !k.ids.is_empty()))
    }

    pub fn of_uuid(&self, u: Uuid) -> Option<i32> {
        self.uuids.get(&u).copied()
    }

    /// Calls `f` with the entries of those that may touch `area`, until it says so; without those
    /// `aside`, if they are not asked for. The loose ones are extra.
    pub fn ids_in(&self, reach: &Reach, area: &Aabb, aside: bool, mut f: impl FnMut(&Entry) -> bool) -> bool {
        let area = Entry::new(0, area);
        let mut look = |c: &Cube| c.0[..=aside as usize].iter().any(|l| l.iter().any(|e| e.meets(&area) && f(e)));
        if reach.sections() > self.cubes.len() {
            return self.cubes.iter().filter(|(k, _)| reach.holds_key(**k)).any(|(_, c)| look(c));
        }
        let [lo, hi] = [reach.lo, reach.hi];
        (lo[0]..=hi[0])
            .flat_map(|x| (lo[2]..=hi[2]).flat_map(move |z| (lo[1]..=hi[1]).map(move |y| section_key(x, y, z))))
            .filter_map(|k| self.cubes.get(&k))
            .any(look)
    }
}

/// Where an entity stands in vanilla's order of a search by place.
pub fn turn(listed: &Listed, at: [f64; 3]) -> (i64, u64) {
    let now = section_of(at);
    (now, if now == listed.section { listed.since } else { listed.moved_at().unwrap_or(u64::MAX) })
}

impl super::Sim {
    /// Note into which sections the level's players have walked.
    pub(super) fn settle_players(&mut self) {
        let level = self.dim().index() as i32 + 1;
        let moved = |p: &super::Player| (p.listed.id, p.listed.section) != (level, section_of(p.feet()));
        let mut ids: Vec<i32> = self.players.values().filter(|p| moved(p)).map(|p| p.snap.id).collect();
        ids.sort_unstable();
        for id in ids {
            let since = self.mobs.list.sections.moment();
            if let Some(p) = self.players.get_mut(&id) {
                p.listed = Listed { id: level, slot: 0, section: section_of(p.feet()), since, lent: since, ..Listed::default() };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::redstone_tests::sim;
    use super::*;

    #[test]
    fn sections_sort_as_vanilla_searches_them() {
        let mut keys: Vec<[i32; 3]> = vec![[-1, 0, 0], [0, -4, 0], [0, 3, 0], [0, 0, -1], [0, 0, 1], [1, 0, 0], [0, 0, 0]];
        keys.sort_by_key(|&[x, y, z]| section_key(x, y, z));
        assert_eq!(keys, [[-1, 0, 0], [0, 0, 0], [0, 3, 0], [0, -4, 0], [0, 0, 1], [0, 0, -1], [1, 0, 0]]);
        let r = Reach::of(&Aabb { min: [-3.0, 3.0, 13.0], max: [3.0, 16.0, 13.5] });
        assert_eq!((r.lo, r.hi, r.sections()), ([-1, -1, 0], [0, 1, 0], 6));
        for k in &keys {
            let p = k.map(|c| c as f64 * 16.0 + 8.0);
            assert_eq!(r.holds(p), r.holds_key(section_of(p)), "{k:?}");
        }
    }

    /// Entities come, move, leave for a moment or for good: a search always finds what a look
    /// at everything finds, and the first to come into a section is the first found there.
    #[test]
    fn a_search_finds_what_a_look_at_everything_finds() {
        let mut s = sim("sections");
        let mut rng = fastrand::Rng::with_seed(7);
        let spot = |rng: &mut fastrand::Rng| [rng.f64() * 90.0 - 45.0, -60.0 + rng.f64() * 30.0, rng.f64() * 90.0 - 45.0];
        let mut ids: Vec<i32> = Vec::new();
        for round in 0..1500 {
            let at = spot(&mut rng);
            match rng.u32(0..12) {
                0..4 => ids.push(s.summon_nbt(["pig", "marker", "ghast", "arrow"][rng.usize(0..4)], at, &Default::default()).unwrap()),
                4 => ids.push(s.spawn_primed_tnt(at, None, Some(400))),
                5 | 6 if !ids.is_empty() => {
                    let id = ids[rng.usize(0..ids.len())];
                    if let Some(m) = s.mobs.list.get_mut(&id) {
                        m.pos = at;
                    } else if let Some(e) = s.entities.get_mut(&id) {
                        e.pos = at;
                    }
                }
                7 if !ids.is_empty() => {
                    let id = ids.swap_remove(rng.usize(0..ids.len()));
                    if s.mobs.list.remove(&id).is_none() {
                        s.entities.remove(&id);
                    }
                }
                8 if !ids.is_empty() => {
                    let id = ids[rng.usize(0..ids.len())];
                    if let Some(mut m) = s.mobs.list.remove(&id) {
                        m.pos[0] += 9.0;
                        s.mobs.list.insert(id, m);
                    }
                }
                9 if round % 50 == 0 => s.mobs.list.values_mut().for_each(|m| m.pos[2] += 7.0),
                _ => {}
            }
            // (Each search is held against a look at everything in test builds.)
            let r = rng.f64() * 20.0;
            let area = Aabb { min: at, max: at.map(|c| c + 1.0) }.inflate(r, r, r);
            let found = s.mobs.list.near(&area);
            s.entities.near(&area);
            let pigs = [crate::game::mob::types::by_name("pig").unwrap()];
            s.mobs.list.near_of(&area, None, &pigs, |_| true);
            s.mobs.list.near_of(&area.inflate(60.0, 60.0, 60.0), None, &pigs, |_| true);
            for m in &found {
                assert_eq!(s.mobs.list.by_uuid(m.uuid), Some(m.id));
                assert!(s.mobs.list.of_kind(m.ty).any(|o| o.id == m.id));
            }
        }
        assert!(s.mobs.list.len() > 100 && s.entities.len() > 20);
        // First come, first found, whatever the id.
        s.mobs.list.clear();
        let mut pig = |x: f64| s.summon_nbt("pig", [x, -60.0, 4.0], &Default::default()).unwrap();
        let (a, b, c) = (pig(4.0), pig(40.0), pig(5.0));
        let area = Aabb { min: [0.0, -60.0, 0.0], max: [10.0, -50.0, 10.0] };
        let order = |s: &super::super::Sim| s.mobs.list.near(&area).iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(order(&s), [a, c]);
        s.mobs.list.get_mut(&b).unwrap().pos[0] = 6.0;
        s.mobs.list.get_mut(&a).unwrap().pos[0] = 40.0;
        assert_eq!(order(&s), [c, b]);
        s.mobs.list.settle();
        s.mobs.list.get_mut(&a).unwrap().pos[0] = 2.0;
        assert_eq!(order(&s), [c, b, a]);
    }
}
