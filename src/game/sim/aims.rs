//! What a flying shot could hit, by place. While shots have their turn, a grid holds the boxes
//! of everything they can hit, so that each looks at its own neighbourhood instead of at
//! every mob and player of the level. The lists of mobs and players log whom anybody lends
//! out to be changed (`moblist.rs`), so the grid misses nothing that moves, grows or comes
//! during the turn, whatever moved it.

use super::moblist::Mark;
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{Mob, MobType, types};
use rustc_hash::FxHashMap;
use std::sync::LazyLock;
use uuid::Uuid;

/// From how many shots in the air on the grid is worth its making.
const WORTH: usize = 4;
/// The side of its cells, as a shift.
const CELL: i32 = 3;
/// A box in more cells than this is looked at by everybody.
const WIDE: i64 = 512;
const END: u32 = u32::MAX;

struct Entry {
    bb: Aabb,
    id: i32,
    /// The next in the same bucket.
    next: u32,
}

/// Boxes by the cells they touch, hashed into buckets. One that has moved since is in it twice:
/// whoever finds something here asks where it is now.
pub struct Aims {
    buckets: Vec<u32>,
    wide: u32,
    entries: Vec<Entry>,
    /// Up to where the grid knows who was touched, among the mobs and among the players.
    known: (Mark, Mark),
}

/// Mobs and players by UUID during the shots' turn, made when the first shot has to look for
/// its owner, and the first id given to an entity after that.
#[derive(Default)]
pub struct Owners {
    turn: bool,
    made: Option<(FxHashMap<Uuid, i32>, i32)>,
}

fn cells(b: &Aabb) -> ([i32; 3], [i32; 3], i64) {
    let lo = b.min.map(|c| c.floor() as i32 >> CELL);
    let hi = b.max.map(|c| c.floor() as i32 >> CELL);
    let n = (0..3).map(|a| (hi[a] as i64 - lo[a] as i64 + 1).max(1)).fold(1i64, |n, k| n.saturating_mul(k));
    (lo, hi, n)
}

impl Aims {
    fn new(about: usize, known: (Mark, Mark)) -> Aims {
        Aims { known, buckets: vec![END; (about * 2).next_power_of_two().max(64)], wide: END, entries: Vec::with_capacity(about * 2) }
    }

    fn bucket(&self, x: i32, y: i32, z: i32) -> usize {
        let h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ (z as u32).wrapping_mul(0xC2B2_AE3D);
        (h ^ (h >> 15)) as usize & (self.buckets.len() - 1)
    }

    fn put(&mut self, id: i32, bb: Aabb) {
        let (lo, hi, n) = cells(&bb);
        let new = |entries: &mut Vec<Entry>, first: &mut u32| {
            entries.push(Entry { bb, id, next: *first });
            *first = entries.len() as u32 - 1;
        };
        if n > WIDE {
            return new(&mut self.entries, &mut self.wide);
        }
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let b = self.bucket(x, y, z);
                    new(&mut self.entries, &mut self.buckets[b]);
                }
            }
        }
    }

    /// The ids of what may be in an area, unsorted and some more than once.
    fn find(&self, area: &Aabb, out: &mut Vec<i32>) {
        let (lo, hi, n) = cells(area);
        if n >= self.entries.len() as i64 {
            out.extend(self.entries.iter().filter(|e| e.bb.intersects(area)).map(|e| e.id));
            return;
        }
        let mut along = |mut at: u32| {
            while at != END {
                let e = &self.entries[at as usize];
                if e.bb.intersects(area) {
                    out.push(e.id);
                }
                at = e.next;
            }
        };
        along(self.wide);
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    along(self.buckets[self.bucket(x, y, z)]);
                }
            }
        }
    }
}

/// Shots that others can hit: those that can be batted back (`Projectile.isPickable`:
/// `#redirectable_projectile`), and shulker bullets, which can be shot down
/// (`ShulkerBullet.isPickable`).
pub(super) fn shot_to_hit(m: &Mob) -> bool {
    static HIT: LazyLock<Vec<u16>> = LazyLock::new(|| {
        let back = types::tag("redirectable_projectile").iter().copied();
        back.chain([ty::SHULKER_BULLET]).filter(|&t| pj::is_flown(t)).collect()
    });
    HIT.contains(&m.ty)
}

/// Every box of a mob that a shot may hit, and the dragon's whole one, for what a potion or a
/// cloud reaches.
fn boxes(m: &Mob, mut f: impl FnMut(Aabb)) {
    if let Some(d) = mob::dragon::dragon(m) {
        (0..mob::dragon::part::COUNT).for_each(|i| f(d.part_box(i)));
        f(m.bb());
    } else if m.t.has(MobType::LIVING) || m.pickable_object() || shot_to_hit(m) {
        f(m.bb());
    }
}

impl Sim {
    /// The shots' turn begins, with so many of them in the air.
    pub(super) fn aims_begin(&mut self, flying: usize) {
        self.eng.owners = Owners { turn: true, made: None };
        self.eng.aims = None;
        if flying >= WORTH {
            self.aims_anew();
        }
    }

    pub(super) fn aims_end(&mut self) {
        self.eng.owners = Owners::default();
        self.eng.aims = None;
    }

    fn aims_anew(&mut self) {
        let known = (self.mobs.list.touched.mark(), self.players.touched.mark());
        let mut a = Aims::new(self.players.total() + self.mobs.list.len(), known);
        self.players.values().for_each(|p| a.put(p.snap.id, p.bb()));
        self.mobs.list.values().for_each(|m| boxes(m, |bb| a.put(m.id, bb)));
        self.eng.aims = Some(a);
    }

    /// Before each shot: whoever was touched since the last one may be somewhere else.
    pub(super) fn aims_again(&mut self) {
        let Some(mut a) = self.eng.aims.take() else { return };
        let (Some(mobs), Some(players)) = (self.mobs.list.touched.since(a.known.0), self.players.touched.since(a.known.1)) else {
            return self.aims_anew();
        };
        if !mobs.is_empty() || !players.is_empty() {
            for m in mobs.iter().filter_map(|id| self.mobs.list.get(id)) {
                boxes(m, |bb| a.put(m.id, bb));
            }
            for p in players.iter().filter_map(|id| self.players.get(id)) {
                a.put(p.snap.id, p.bb());
            }
            a.known = (self.mobs.list.touched.mark(), self.players.touched.mark());
        }
        self.eng.aims = Some(a);
    }

    /// The ids of the mobs and players that a shot may find in an area, the oldest first (some
    /// may be elsewhere by now); `None` if one has to look at them all.
    pub(super) fn aims_in(&self, area: &Aabb) -> Option<Vec<i32>> {
        let a = self.eng.aims.as_ref()?;
        let mut out = self.mobs.list.touched.since(a.known.0)?.to_vec();
        out.extend(self.players.touched.since(a.known.1)?);
        a.find(area, &mut out);
        out.sort_unstable();
        out.dedup();
        Some(out)
    }

    /// Who has this UUID, among the mobs here and all players online.
    pub(super) fn owner_by_uuid(&mut self, uuid: Uuid) -> Option<i32> {
        let players = || self.players.all().map(|p| (p.snap.uuid, p.snap.id));
        let from = |id: i32| self.mobs.list.range(id..).filter(|(_, m)| !m.removed).map(|(&id, m)| (m.uuid, id));
        if !self.eng.owners.turn {
            return players().chain(from(i32::MIN)).find(|e| e.0 == uuid).map(|e| e.1);
        }
        let (known, next) = self.eng.owners.made.get_or_insert_with(|| {
            // Should two have the same UUID, the older one counts.
            let mut by: FxHashMap<Uuid, i32> = FxHashMap::default();
            players().chain(from(i32::MIN)).for_each(|(u, id)| _ = by.entry(u).or_insert(id));
            (by, self.next_id)
        });
        known.get(&uuid).copied().or_else(|| from(*next).find(|e| e.0 == uuid).map(|e| e.1))
    }
}

#[cfg(test)]
mod tests {
    use super::super::redstone_tests::sim;
    use super::*;

    fn place(i: i32) -> [f64; 3] {
        [(i * 37 % 61) as f64 * 0.7 - 20.0, -60.0 + (i % 9) as f64, (i * 53 % 59) as f64 * 0.7 - 20.0]
    }

    /// With the grid and without it: the same answers in the same order, also about what was
    /// moved, grew, came or went since it was made, though nobody told it.
    #[test]
    fn the_grid_finds_what_a_look_at_everything_finds() {
        let mut s = sim("aims");
        let mut ids = Vec::new();
        for i in 0..240 {
            let kind = ["pig", "minecart", "ghast", "armor_stand", "small_fireball", "arrow", "end_crystal", "shulker_bullet"][i as usize % 8];
            ids.push(s.summon_nbt(kind, place(i), &Default::default()).unwrap());
        }
        let dragon = s.summon_nbt("ender_dragon", [3.0, -50.0, 3.0], &Default::default()).unwrap();
        let shot = s.summon_nbt("wind_charge", [0.0, 80.0, 0.0], &Default::default()).unwrap();
        s.aims_begin(WORTH);
        let check = |s: &mut Sim, some: bool| {
            let shot = s.mobs.list.get(&shot).unwrap().clone();
            let mut found = 0;
            for i in 0..200 {
                let p = place(i * 7 + 3);
                let far = if i % 20 == 0 { 300.0 } else { 1.0 + (i % 5) as f64 };
                let area = Aabb { min: p, max: [p[0] + far, p[1] + 1.5, p[2] + 1.0] };
                let list = |v: Vec<projectile::Target>| v.into_iter().map(|t| (t.id, t.bb.min)).collect::<Vec<_>>();
                assert_eq!(s.aims_in(&area).is_some(), some);
                let near = list(s.hit_targets_in(&shot, &area));
                let grid = s.eng.aims.take();
                assert_eq!(near, list(s.hit_targets_in(&shot, &area)));
                s.eng.aims = grid;
                found += near.len();
            }
            assert!(found > 50, "{found}");
        };
        check(&mut s, true);
        for (n, id) in ids.iter().enumerate().filter(|(n, _)| n % 5 == 0) {
            s.mobs.list.get_mut(id).unwrap().pos = place(n as i32 + 400);
        }
        s.mobs.list.remove(&ids[3]);
        s.summon_nbt("cow", [0.5, -59.0, 0.5], &Default::default()).unwrap();
        check(&mut s, true);
        s.aims_again();
        check(&mut s, true);
        for m in s.mobs.list.values_mut().filter(|m| m.id % 3 == 0) {
            m.pos[0] += 9.0;
        }
        // Any of them may be elsewhere: a look at everything, until the next shot.
        check(&mut s, false);
        s.aims_again();
        check(&mut s, true);
        let bb = mob::dragon::dragon(&s.mobs.list[&dragon]).unwrap().part_box(0);
        assert!(s.targets_in(&bb).iter().any(|t| t.id == dragon + 1));
        s.aims_end();
        assert!(s.aims_in(&bb).is_none());
    }

    /// Owners by UUID: those that were here, those that came since, not those that went.
    #[test]
    fn owners_are_found_by_uuid() {
        let mut s = sim("owners");
        let a = s.summon_nbt("pig", place(1), &Default::default()).unwrap();
        let b = s.summon_nbt("pig", place(2), &Default::default()).unwrap();
        let uuid = |s: &Sim, id: i32| s.mobs.list[&id].uuid;
        s.aims_begin(1);
        let (ua, ub) = (uuid(&s, a), uuid(&s, b));
        assert_eq!((s.owner_by_uuid(ua), s.owner_by_uuid(ub)), (Some(a), Some(b)));
        let c = s.summon_nbt("pig", place(3), &Default::default()).unwrap();
        let uc = uuid(&s, c);
        assert_eq!(s.owner_by_uuid(uc), Some(c));
        assert_eq!(s.owner_by_uuid(Uuid::new_v4()), None);
        s.aims_end();
        s.mobs.list.remove(&a);
        assert_eq!((s.owner_by_uuid(ua), s.owner_by_uuid(ub)), (None, Some(b)));
    }
}
