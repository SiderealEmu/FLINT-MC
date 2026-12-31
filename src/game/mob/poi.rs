//! Points of interest (vanilla `PoiManager`, `PoiSection`, `PoiRecord`, `PoiTypes`): the
//! job blocks, beds, bells, beehives, portals, lodestones and lightning rods mobs look for,
//! each with its free tickets (how many more mobs may claim it), kept per chunk section
//! and saved in the dimension's `poi` region files the way vanilla saves them.
//!
//! A level's records live in `Mobs.poi` and follow the entity chunks: a column is read
//! with a chunk's entities (before them, so villagers find their claims) and written when
//! the chunk's entities are put away or saved. Block changes reach it through
//! `Poi::block_changed`, called from `Sim::set_block_limit` where vanilla's `Level.setBlock`
//! calls `updatePOIOnBlockStateChange`; like vanilla (`server.execute`) they are applied at
//! once, but for commands of RCON, which run as a task of their own: once those are over.
//!
//! Differences from vanilla, on purpose:
//! - A column read from disk is checked against its blocks every time (vanilla trusts
//!   sections saved as valid). Claims (tickets) of records still standing are kept, so this
//!   only drops records whose block is gone and adds missing ones: the file can never
//!   disagree with the world, even after a change made while the column was not loaded.
//! - Records within a section come in type order, then position order. Vanilla's order
//!   there follows hash maps (by object identity for the types), which is not repeatable.

use crate::data::reloaded::Reloaded;
use crate::nbt::{Compound, Tag};
use crate::world::chunk::{Blocks, Chunk};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

/// Data version written with point of interest chunks (26.4.1).
pub const DATA_VERSION: i32 = super::store::DATA_VERSION;

/// Vanilla `PoiTypes`, in registration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Kind {
    Armorer,
    Butcher,
    Cartographer,
    Cleric,
    Farmer,
    Fisherman,
    Fletcher,
    Leatherworker,
    Librarian,
    Mason,
    Shepherd,
    Toolsmith,
    Weaponsmith,
    Home,
    Meeting,
    Beehive,
    BeeNest,
    NetherPortal,
    Lodestone,
    LightningRod,
    TestInstance,
}

/// Name, max tickets, valid range.
const INFO: [(&str, i32, i32); 21] = [
    ("armorer", 1, 1),
    ("butcher", 1, 1),
    ("cartographer", 1, 1),
    ("cleric", 1, 1),
    ("farmer", 1, 1),
    ("fisherman", 1, 1),
    ("fletcher", 1, 1),
    ("leatherworker", 1, 1),
    ("librarian", 1, 1),
    ("mason", 1, 1),
    ("shepherd", 1, 1),
    ("toolsmith", 1, 1),
    ("weaponsmith", 1, 1),
    ("home", 1, 1),
    ("meeting", 32, 6),
    ("beehive", 0, 1),
    ("bee_nest", 0, 1),
    ("nether_portal", 0, 1),
    ("lodestone", 0, 1),
    ("lightning_rod", 0, 1),
    ("test_instance", 0, 1),
];

pub const ALL: [Kind; 21] = [
    Kind::Armorer,
    Kind::Butcher,
    Kind::Cartographer,
    Kind::Cleric,
    Kind::Farmer,
    Kind::Fisherman,
    Kind::Fletcher,
    Kind::Leatherworker,
    Kind::Librarian,
    Kind::Mason,
    Kind::Shepherd,
    Kind::Toolsmith,
    Kind::Weaponsmith,
    Kind::Home,
    Kind::Meeting,
    Kind::Beehive,
    Kind::BeeNest,
    Kind::NetherPortal,
    Kind::Lodestone,
    Kind::LightningRod,
    Kind::TestInstance,
];

impl Kind {
    pub fn name(self) -> &'static str {
        INFO[self as usize].0
    }
    pub fn from_name(name: &str) -> Option<Kind> {
        let n = name.strip_prefix("minecraft:").unwrap_or(name);
        INFO.iter().position(|i| i.0 == n).map(|i| ALL[i])
    }
    /// `PoiType.maxTickets`: how many mobs may claim it at once.
    pub fn max_tickets(self) -> i32 {
        INFO[self as usize].1
    }
    /// `PoiType.validRange`: how close a path must end to count as reaching it.
    pub fn valid_range(self) -> i32 {
        INFO[self as usize].2
    }
    /// `#acquirable_job_site`.
    pub fn is_job_site(self) -> bool {
        self.within(&tags().job_sites)
    }
    /// `#village`: job sites, beds and bells.
    pub fn is_village(self) -> bool {
        self.within(&tags().village)
    }
    /// `#bee_home`.
    pub fn is_bee_home(self) -> bool {
        self.within(&tags().bee_homes)
    }
    fn within(self, kinds: &u32) -> bool {
        kinds >> self as u8 & 1 != 0
    }
}

/// The tags of points of interest the game asks for, a bit per kind.
struct Tags {
    job_sites: u32,
    village: u32,
    bee_homes: u32,
}

fn tags() -> &'static Tags {
    static T: Reloaded<Tags> = Reloaded::new();
    let read = |tag: &str| {
        let ids = crate::data::start_files::tag_ids("point_of_interest_type", tag).unwrap_or_default();
        ids.iter().filter_map(|id| Kind::from_name(id)).fold(0, |kinds, k| kinds | 1 << k as u8)
    };
    T.get_or_init(|| Tags { job_sites: read("acquirable_job_site"), village: read("village"), bee_homes: read("bee_home") })
}

/// The point of interest type a block state is (`PoiTypes.forState`): beds count by their
/// head only.
pub fn kind_of(state: u16) -> Option<Kind> {
    static TABLE: OnceLock<Vec<u8>> = OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let r = crate::data::blocks::registry();
        let mut t = vec![u8::MAX; r.state_count()];
        let mut set = |name: &str, k: Kind, head_only: bool| {
            if let Some(b) = r.block(name) {
                for s in b.base..b.base + b.state_count() {
                    if !head_only || r.prop(s, "part") == Some("head") {
                        t[s as usize] = k as u8;
                    }
                }
            }
        };
        for (name, k) in [
            ("blast_furnace", Kind::Armorer),
            ("smoker", Kind::Butcher),
            ("cartography_table", Kind::Cartographer),
            ("brewing_stand", Kind::Cleric),
            ("composter", Kind::Farmer),
            ("barrel", Kind::Fisherman),
            ("fletching_table", Kind::Fletcher),
            ("cauldron", Kind::Leatherworker),
            ("water_cauldron", Kind::Leatherworker),
            ("lava_cauldron", Kind::Leatherworker),
            ("powder_snow_cauldron", Kind::Leatherworker),
            ("lectern", Kind::Librarian),
            ("stonecutter", Kind::Mason),
            ("loom", Kind::Shepherd),
            ("smithing_table", Kind::Toolsmith),
            ("grindstone", Kind::Weaponsmith),
            ("bell", Kind::Meeting),
            ("beehive", Kind::Beehive),
            ("bee_nest", Kind::BeeNest),
            ("nether_portal", Kind::NetherPortal),
            ("lodestone", Kind::Lodestone),
            ("test_instance_block", Kind::TestInstance),
        ] {
            set(name, k, false);
        }
        let names: Vec<&'static str> = r.blocks.iter().map(|b| b.name).collect();
        for n in &names {
            // (A plugin's bed counts as the vanilla one it acts as. Nobody makes their home by a straw bed.)
            let like = r.block(n).map_or(*n, |b| r.acts_as(b.default));
            if like.ends_with("_bed") && like != "straw_bed" {
                set(n, Kind::Home, true);
            }
            // Every lightning rod, the waxed and weathered copper ones too.
            if n.ends_with("lightning_rod") {
                set(n, Kind::LightningRod, false);
            }
        }
        t
    });
    match t.get(state as usize) {
        Some(&k) if k != u8::MAX => Some(ALL[k as usize]),
        _ => None,
    }
}

/// `LevelChunkSection.maybeHas(PoiTypes::hasPoi)`: whether the palette lists one.
fn may_have(b: &Blocks) -> bool {
    b.may_have(|s| kind_of(s).is_some())
}

/// `PoiManager.Occupancy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occupancy {
    HasSpace,
    IsOccupied,
    Any,
}

/// `PoiRecord`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub pos: [i32; 3],
    pub kind: Kind,
    free: i32,
}

impl Record {
    fn new(pos: [i32; 3], kind: Kind) -> Record {
        Record { pos, kind, free: kind.max_tickets() }
    }
    pub fn free_tickets(&self) -> i32 {
        self.free
    }
    pub fn has_space(&self) -> bool {
        self.free > 0
    }
    pub fn is_occupied(&self) -> bool {
        self.free != self.kind.max_tickets()
    }
    fn fits(&self, o: Occupancy) -> bool {
        match o {
            Occupancy::HasSpace => self.has_space(),
            Occupancy::IsOccupied => self.is_occupied(),
            Occupancy::Any => true,
        }
    }
    /// `SectionPos.sectionRelativePos`.
    fn key(&self) -> u16 {
        (((self.pos[0] & 15) << 8) | ((self.pos[2] & 15) << 4) | (self.pos[1] & 15)) as u16
    }
    fn order(&self) -> (Kind, u16) {
        (self.kind, self.key())
    }
}

/// One chunk section's records, in (type, position) order.
#[derive(Clone, Debug, Default)]
struct Section {
    recs: Vec<Record>,
}

impl Section {
    fn find(&self, pos: [i32; 3]) -> Option<usize> {
        self.recs.iter().position(|r| r.pos == pos)
    }
    fn insert(&mut self, r: Record) {
        let at = self.recs.partition_point(|o| o.order() < r.order());
        self.recs.insert(at, r);
    }
    /// Whether a job site, bed or bell here is claimed (`PoiManager.isVillageCenter`).
    fn village_center(&self) -> bool {
        self.recs.iter().any(|r| r.kind.is_village() && r.is_occupied())
    }
}

#[derive(Debug, Default)]
struct Column {
    /// By section y, bottom up (vanilla walks them from the lowest).
    secs: BTreeMap<i32, Section>,
    dirty: bool,
}

/// A block whose point of interest type changed, waiting for `apply_changes`.
#[derive(Clone, Copy, Debug)]
struct Change {
    pos: [i32; 3],
    was: Option<Kind>,
    now: Option<Kind>,
}

/// One level's points of interest.
#[derive(Debug, Default)]
pub struct Poi {
    cols: BTreeMap<(i32, i32), Column>,
    pending: Vec<Change>,
    /// Sections holding a claimed job site, bed or bell (`DistanceTracker` sources), as
    /// (x, z, y). Like vanilla's they stay when their column is unloaded.
    centers: BTreeSet<(i32, i32, i32)>,
    /// Sections that were centres once, see `sections_to_village`.
    past_centers: BTreeSet<(i32, i32, i32)>,
    /// Goes up with every change.
    version: u64,
}

/// No points of interest at all (what a mob sees outside the level's mob tick).
pub static NONE: Poi = Poi::empty();

fn sec_of(pos: [i32; 3]) -> (i32, i32, i32) {
    (pos[0] >> 4, pos[1] >> 4, pos[2] >> 4)
}

fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> i64 {
    let d = [(a[0] - b[0]) as i64, (a[1] - b[1]) as i64, (a[2] - b[2]) as i64];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// The sections of a chunk as they were saved.
fn unpack(saved: &Compound, cx: i32, cz: i32) -> BTreeMap<i32, Section> {
    let mut out = BTreeMap::new();
    for (k, t) in saved.compound("Sections").iter().flat_map(|c| &c.0) {
        let (Ok(sy), Some(sec)) = (k.parse::<i32>(), t.as_compound()) else { continue };
        let mut s = Section::default();
        for r in sec.list("Records").unwrap_or(&[]) {
            let Some(r) = r.as_compound() else { continue };
            let pos = match r.get("pos") {
                Some(Tag::IntArray(v)) if v.len() == 3 => [v[0], v[1], v[2]],
                _ => continue,
            };
            let Some(kind) = r.str("type").and_then(Kind::from_name) else { continue };
            if sec_of(pos) != (cx, sy, cz) || s.find(pos).is_some() {
                continue;
            }
            let free = r.int("free_tickets").unwrap_or(0) as i32;
            s.insert(Record { pos, kind, free: free.clamp(0, kind.max_tickets()) });
        }
        out.insert(sy, s);
    }
    out
}

/// The points of interest in a chunk as they were saved, from the lowest section up.
pub fn saved_in(saved: &Compound, cx: i32, cz: i32) -> Vec<Record> {
    unpack(saved, cx, cz).into_values().flat_map(|s| s.recs).collect()
}

/// The points of interest among a chunk's blocks, from the lowest section up.
pub fn built_in(chunk: &Chunk, cx: i32, cz: i32) -> Vec<Record> {
    let mut col = Column::default();
    check_with_blocks(&mut col, cx, cz, chunk);
    col.secs.into_values().flat_map(|s| s.recs).collect()
}

impl Poi {
    pub const fn empty() -> Poi {
        Poi { cols: BTreeMap::new(), pending: Vec::new(), centers: BTreeSet::new(), past_centers: BTreeSet::new(), version: 0 }
    }

    /// Another number after every change.
    pub fn version(&self) -> u64 {
        self.version
    }

    // ------------------------------------------------------------ columns

    /// Whether a chunk's records are in memory.
    pub fn is_loaded(&self, cx: i32, cz: i32) -> bool {
        super::notes::part(super::notes::part::POI);
        self.cols.contains_key(&(cx, cz))
    }

    /// Take a chunk column in: what was saved (`poi` region entry, if any), checked
    /// against the chunk's blocks when the chunk is loaded.
    pub fn load_column(&mut self, cx: i32, cz: i32, saved: Option<&Compound>, chunk: Option<&Chunk>) {
        self.version += 1;
        let mut col = Column { secs: saved.map(|c| unpack(c, cx, cz)).unwrap_or_default(), dirty: false };
        if let Some(chunk) = chunk {
            col.dirty |= check_with_blocks(&mut col, cx, cz, chunk);
        }
        // (Sections it was known to have before it was unloaded may be gone.)
        let mut secs: Vec<i32> = self.centers.range((cx, cz, i32::MIN)..=(cx, cz, i32::MAX)).map(|c| c.2).collect();
        secs.extend(col.secs.keys());
        self.cols.insert((cx, cz), col);
        for sy in secs {
            self.section_changed((cx, sy, cz));
        }
    }

    /// Let a column go; returns what to write when it changed since it was read or saved.
    pub fn unload_column(&mut self, cx: i32, cz: i32) -> Option<Compound> {
        self.version += 1;
        let col = self.cols.remove(&(cx, cz))?;
        col.dirty.then(|| pack(&col))
    }

    /// Every changed column, packed for saving (marked clean).
    pub fn take_dirty(&mut self) -> Vec<((i32, i32), Compound)> {
        self.cols
            .iter_mut()
            .filter(|(_, c)| c.dirty)
            .map(|(p, c)| {
                c.dirty = false;
                (*p, pack(c))
            })
            .collect()
    }

    /// The columns for which `whose` names somebody else become theirs (`give`), with the villages
    /// known there.
    pub fn hand_over(&mut self, whose: impl Fn((i32, i32)) -> Option<usize>, mut give: impl FnMut(usize, Poi)) {
        // (Each gets its columns in order, so that a whole tree is made of them at once.)
        let mut cols = Vec::<Vec<((i32, i32), Column)>>::new();
        for (c, col) in self.cols.extract_if(.., |c, _| whose(*c).is_some()) {
            let a = whose(c).expect("it goes");
            if cols.len() <= a {
                cols.resize_with(a + 1, Vec::new);
            }
            cols[a].push((c, col));
        }
        let mut out: BTreeMap<usize, Poi> = cols.into_iter().enumerate().filter(|(_, l)| !l.is_empty()).map(|(a, l)| (a, Poi { cols: l.into_iter().collect(), ..Poi::empty() })).collect();
        for c in self.centers.extract_if(.., |c| whose((c.0, c.1)).is_some()) {
            out.entry(whose((c.0, c.1)).expect("it goes")).or_default().centers.insert(c);
        }
        for c in self.past_centers.extract_if(.., |c| whose((c.0, c.1)).is_some()) {
            out.entry(whose((c.0, c.1)).expect("it goes")).or_default().past_centers.insert(c);
        }
        if !out.is_empty() {
            self.version += 1;
        }
        out.into_iter().for_each(|(a, p)| give(a, p));
    }

    /// Those that `hand_over` gave.
    pub fn take_over(&mut self, mut from: Poi) {
        self.version += 1;
        if self.cols.is_empty() {
            std::mem::swap(&mut self.cols, &mut from.cols);
        }
        self.cols.extend(from.cols);
        self.centers.extend(from.centers);
        self.past_centers.extend(from.past_centers);
    }

    // ------------------------------------------------------------ changes

    /// A block changed (vanilla `updatePOIOnBlockStateChange`): applied at once, or with
    /// `wait` noted for `apply_changes`.
    #[inline]
    pub fn block_changed(&mut self, pos: [i32; 3], prev: u16, state: u16, wait: bool) {
        let (was, now) = (kind_of(prev), kind_of(state));
        if was != now {
            self.pending.push(Change { pos, was, now });
            if !wait {
                self.apply_changes();
            }
        }
    }

    /// Apply the block changes noted so far, in order (vanilla's queued server tasks).
    pub fn apply_changes(&mut self) {
        for c in std::mem::take(&mut self.pending) {
            if c.was.is_some() {
                self.remove(c.pos);
            }
            if let Some(k) = c.now {
                self.add(c.pos, k);
            }
        }
    }

    /// A chunk's records, from the lowest section up.
    pub fn in_chunk(&self, cx: i32, cz: i32) -> impl Iterator<Item = &Record> {
        super::notes::part(super::notes::part::POI);
        self.cols.get(&(cx, cz)).into_iter().flat_map(|c| c.secs.values()).flat_map(|s| &s.recs)
    }

    /// The sections of all villages (`is_village`).
    pub fn village_sections(&self) -> BTreeSet<[i32; 3]> {
        super::notes::part(super::notes::part::POI);
        let near = |c: i32| c - 1..=c + 1;
        self.centers.iter().flat_map(|&(x, z, y)| near(x).flat_map(move |x| near(y).flat_map(move |y| near(z).map(move |z| [x, y, z])))).collect()
    }

    /// `PoiManager.add`: false when the column is not in memory or the spot already holds
    /// that type.
    pub fn add(&mut self, pos: [i32; 3], kind: Kind) -> bool {
        self.version += 1;
        let (cx, sy, cz) = sec_of(pos);
        let Some(col) = self.cols.get_mut(&(cx, cz)) else { return false };
        let s = col.secs.entry(sy).or_default();
        if let Some(i) = s.find(pos) {
            if s.recs[i].kind == kind {
                return false;
            }
            s.recs.remove(i);
        }
        s.insert(Record::new(pos, kind));
        col.dirty = true;
        self.section_changed((cx, sy, cz));
        true
    }

    /// `PoiManager.remove`.
    pub fn remove(&mut self, pos: [i32; 3]) {
        self.version += 1;
        let (cx, sy, cz) = sec_of(pos);
        let Some(col) = self.cols.get_mut(&(cx, cz)) else { return };
        let Some(s) = col.secs.get_mut(&sy) else { return };
        if let Some(i) = s.find(pos) {
            s.recs.remove(i);
            col.dirty = true;
            self.section_changed((cx, sy, cz));
        }
    }

    fn section_changed(&mut self, at: (i32, i32, i32)) {
        self.version += 1;
        let center = self.cols.get(&(at.0, at.2)).and_then(|c| c.secs.get(&at.1)).is_some_and(Section::village_center);
        let key = (at.0, at.2, at.1);
        if center {
            self.centers.insert(key);
        } else if self.centers.remove(&key) {
            self.past_centers.insert(key);
        }
    }

    fn record_mut(&mut self, pos: [i32; 3]) -> Option<&mut Record> {
        self.version += 1;
        let (cx, sy, cz) = sec_of(pos);
        let s = self.cols.get_mut(&(cx, cz))?.secs.get_mut(&sy)?;
        let i = s.find(pos)?;
        Some(&mut s.recs[i])
    }

    /// The record at a spot.
    pub fn get(&self, pos: [i32; 3]) -> Option<&Record> {
        super::notes::part(super::notes::part::POI);
        let (cx, sy, cz) = sec_of(pos);
        let s = self.cols.get(&(cx, cz))?.secs.get(&sy)?;
        s.find(pos).map(|i| &s.recs[i])
    }

    /// `PoiManager.getType`.
    pub fn kind_at(&self, pos: [i32; 3]) -> Option<Kind> {
        self.get(pos).map(|r| r.kind)
    }

    /// `PoiManager.exists`.
    pub fn exists(&self, pos: [i32; 3], f: impl Fn(Kind) -> bool) -> bool {
        self.kind_at(pos).is_some_and(f)
    }

    /// `PoiRecord.acquireTicket` on the record at a spot.
    pub fn acquire(&mut self, pos: [i32; 3]) -> bool {
        let Some(r) = self.record_mut(pos) else { return false };
        if r.free <= 0 {
            return false;
        }
        r.free -= 1;
        self.ticket_changed(pos);
        true
    }

    /// `PoiManager.release`: give a claim back. False when there was none to give back (or
    /// no record: vanilla throws there, which its callers never let happen).
    pub fn release(&mut self, pos: [i32; 3]) -> bool {
        let Some(r) = self.record_mut(pos) else { return false };
        let ok = r.free < r.kind.max_tickets();
        if ok {
            r.free += 1;
        }
        // Vanilla marks the section changed either way.
        self.ticket_changed(pos);
        ok
    }

    fn ticket_changed(&mut self, pos: [i32; 3]) {
        let (cx, sy, cz) = sec_of(pos);
        if let Some(c) = self.cols.get_mut(&(cx, cz)) {
            c.dirty = true;
        }
        self.section_changed((cx, sy, cz));
    }

    // ------------------------------------------------------------ queries

    /// `PoiManager.getInSquare`: records within `radius` blocks on x and z, chunk by chunk
    /// (z then x), each chunk's sections bottom up.
    pub fn in_square<'a>(&'a self, f: impl Fn(Kind) -> bool + 'a, center: [i32; 3], radius: i32, occ: Occupancy) -> impl Iterator<Item = &'a Record> + 'a {
        super::notes::part(super::notes::part::POI);
        let r = radius.div_euclid(16) + 1;
        let (ccx, ccz) = (center[0] >> 4, center[2] >> 4);
        (ccz - r..=ccz + r)
            .flat_map(move |z| (ccx - r..=ccx + r).map(move |x| (x, z)))
            .filter_map(move |p| self.cols.get(&p))
            .flat_map(|c| c.secs.values())
            .flat_map(|s| s.recs.iter())
            .filter(move |rec| f(rec.kind) && rec.fits(occ))
            .filter(move |rec| (rec.pos[0] - center[0]).abs() <= radius && (rec.pos[2] - center[2]).abs() <= radius)
    }

    /// `PoiManager.getInRange`: within `radius` blocks (a ball).
    pub fn in_range<'a>(&'a self, f: impl Fn(Kind) -> bool + 'a, center: [i32; 3], radius: i32, occ: Occupancy) -> impl Iterator<Item = &'a Record> + 'a {
        let r2 = radius as i64 * radius as i64;
        self.in_square(f, center, radius, occ).filter(move |rec| dist_sqr(rec.pos, center) <= r2)
    }

    /// `PoiManager.getCountInRange`.
    pub fn count_in_range(&self, f: impl Fn(Kind) -> bool, center: [i32; 3], radius: i32, occ: Occupancy) -> usize {
        self.in_range(f, center, radius, occ).count()
    }

    /// `PoiManager.findClosest` (with its position filter): the nearest, the first met on a
    /// tie.
    pub fn find_closest(&self, f: impl Fn(Kind) -> bool, filter: impl Fn([i32; 3]) -> bool, center: [i32; 3], radius: i32, occ: Occupancy) -> Option<[i32; 3]> {
        let mut best: Option<(i64, [i32; 3])> = None;
        for rec in self.in_range(f, center, radius, occ) {
            if !filter(rec.pos) {
                continue;
            }
            let d = dist_sqr(rec.pos, center);
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, rec.pos));
            }
        }
        best.map(|b| b.1)
    }

    /// `PoiManager.findAllClosestFirstWithType`: nearest first (a stable sort, so ties keep
    /// the order they were met in).
    pub fn find_all_closest_first(
        &self,
        f: impl Fn(Kind) -> bool,
        filter: impl Fn([i32; 3]) -> bool,
        center: [i32; 3],
        radius: i32,
        occ: Occupancy,
    ) -> Vec<(Kind, [i32; 3])> {
        let mut v: Vec<(Kind, [i32; 3])> = self.in_range(f, center, radius, occ).filter(|r| filter(r.pos)).map(|r| (r.kind, r.pos)).collect();
        v.sort_by_key(|(_, p)| dist_sqr(*p, center));
        v
    }

    /// `PoiManager.take`: claim the first record in range with space that passes the
    /// filter.
    pub fn take(&mut self, f: impl Fn(Kind) -> bool, filter: impl Fn(Kind, [i32; 3]) -> bool, center: [i32; 3], radius: i32) -> Option<[i32; 3]> {
        let pos = self.in_range(f, center, radius, Occupancy::HasSpace).find(|r| filter(r.kind, r.pos)).map(|r| r.pos)?;
        self.acquire(pos);
        Some(pos)
    }

    /// `PoiManager.getRandom`: a random record in range passing the filter (vanilla
    /// shuffles the list with the mob's random, then takes the first that passes).
    pub fn random(
        &self,
        f: impl Fn(Kind) -> bool,
        filter: impl Fn([i32; 3]) -> bool,
        occ: Occupancy,
        center: [i32; 3],
        radius: i32,
        rng: &mut super::Rng,
    ) -> Option<[i32; 3]> {
        let mut v: Vec<[i32; 3]> = self.in_range(f, center, radius, occ).map(|r| r.pos).collect();
        // `Util.shuffle`: from the end, swap each with a random earlier (or same) slot.
        for i in (1..v.len()).rev() {
            let j = rng.int(i as i32 + 1) as usize;
            v.swap(i, j);
        }
        v.into_iter().find(|p| filter(*p))
    }

    /// `PoiManager.sectionsToVillage`: how many sections (on the farthest axis) to the
    /// nearest section with a claimed job site, bed or bell, if that is five at most. What is
    /// farther is 7 away, but 6 for sections that were within five of a village once, since
    /// the server started: `DistanceTracker` never spreads a 6, and when a village goes it
    /// leaves one behind where it should forget the section. So foxes and zombies still
    /// wander about at night where a village was.
    pub fn sections_to_village(&self, sec: [i32; 3]) -> i32 {
        super::notes::part(super::notes::part::POI);
        const REACH: i32 = 5;
        let nearest = |centers: &BTreeSet<(i32, i32, i32)>| {
            (sec[0] - REACH..=sec[0] + REACH)
                .flat_map(|x| centers.range((x, sec[2] - REACH, i32::MIN)..=(x, sec[2] + REACH, i32::MAX)))
                .map(|&(x, z, y)| (x - sec[0]).abs().max((y - sec[1]).abs()).max((z - sec[2]).abs()))
                .filter(|&d| d <= REACH)
                .min()
        };
        nearest(&self.centers).unwrap_or_else(|| if nearest(&self.past_centers).is_some() { 6 } else { 7 })
    }

    /// `ServerLevel.isCloseToVillage`.
    pub fn is_close_to_village(&self, pos: [i32; 3], sections: i32) -> bool {
        sections <= 6 && self.sections_to_village([pos[0] >> 4, pos[1] >> 4, pos[2] >> 4]) <= sections
    }

    /// `ServerLevel.isVillage`.
    pub fn is_village(&self, pos: [i32; 3]) -> bool {
        self.is_close_to_village(pos, 1)
    }
}

/// Bring a column in line with its chunk's blocks; claims of records still standing stay.
/// Returns whether anything changed.
fn check_with_blocks(col: &mut Column, cx: i32, cz: i32, chunk: &Chunk) -> bool {
    let mut changed = false;
    for (i, sec) in chunk.sections.iter().enumerate() {
        let sy = crate::world::chunk::min_section() + i as i32;
        let had = col.secs.contains_key(&sy);
        if !had && !may_have(&sec.blocks) {
            continue;
        }
        let old = col.secs.remove(&sy).unwrap_or_default();
        let mut s = Section::default();
        if may_have(&sec.blocks) {
            for idx in 0..4096usize {
                let Some(kind) = kind_of(sec.blocks.get(idx)) else { continue };
                let pos = [cx * 16 + (idx & 15) as i32, sy * 16 + (idx >> 8) as i32, cz * 16 + ((idx >> 4) & 15) as i32];
                let rec = match old.find(pos) {
                    Some(j) if old.recs[j].kind == kind => old.recs[j],
                    _ => Record::new(pos, kind),
                };
                s.insert(rec);
            }
        }
        if s.recs != old.recs {
            changed = true;
        }
        if had || !s.recs.is_empty() {
            col.secs.insert(sy, s);
        }
    }
    changed
}

/// A column as vanilla saves it: `{Sections: {"<y>": {Valid, Records}}, DataVersion}`.
fn pack(col: &Column) -> Compound {
    let mut secs = Compound::new();
    for (sy, s) in &col.secs {
        let mut sec = Compound::new();
        sec.insert("Valid", Tag::Byte(1));
        let recs = s
            .recs
            .iter()
            .map(|r| {
                let mut c = Compound::new();
                c.insert("pos", Tag::IntArray(r.pos.to_vec()));
                c.insert("type", Tag::String(format!("minecraft:{}", r.kind.name())));
                if r.free != 0 {
                    c.insert("free_tickets", Tag::Int(r.free));
                }
                Tag::Compound(c)
            })
            .collect();
        sec.insert("Records", Tag::List(10, recs));
        secs.insert(sy.to_string(), Tag::Compound(sec));
    }
    let mut c = Compound::new();
    c.insert("Sections", Tag::Compound(secs));
    c.insert("DataVersion", Tag::Int(DATA_VERSION));
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> u16 {
        crate::data::blocks::registry().block(name).unwrap().base
    }

    fn with_col() -> Poi {
        let mut p = Poi::default();
        p.load_column(0, 0, None, None);
        p
    }

    #[test]
    fn block_states_map_to_types() {
        let r = crate::data::blocks::registry();
        assert_eq!(kind_of(state("composter")), Some(Kind::Farmer));
        assert_eq!(kind_of(state("water_cauldron")), Some(Kind::Leatherworker));
        assert_eq!(kind_of(state("bell")), Some(Kind::Meeting));
        assert_eq!(kind_of(state("stone")), None);
        let bed = r.block("red_bed").unwrap();
        let heads = (bed.base..bed.base + bed.state_count()).filter(|&s| kind_of(s) == Some(Kind::Home)).count();
        assert_eq!(heads as u16 * 2, bed.state_count(), "only the head of a bed counts");
        let straw = r.block("straw_bed").unwrap();
        assert!((straw.base..straw.base + straw.state_count()).all(|s| kind_of(s).is_none()), "a straw bed is no home");
        assert_eq!(kind_of(state("waxed_oxidized_lightning_rod")), Some(Kind::LightningRod));
        assert!(Kind::Weaponsmith.is_job_site() && !Kind::Home.is_job_site() && Kind::Home.is_village() && !Kind::Beehive.is_village());
        assert_eq!(Kind::from_name("minecraft:bee_nest"), Some(Kind::BeeNest));
    }

    #[test]
    fn tickets_and_claims() {
        let mut p = with_col();
        assert!(p.add([3, -60, 4], Kind::Farmer));
        assert!(!p.add([3, -60, 4], Kind::Farmer), "already there");
        assert!(p.add([5, -60, 4], Kind::Meeting));
        assert_eq!(p.get([5, -60, 4]).unwrap().free_tickets(), 32);
        assert_eq!(p.sections_to_village([0, -4, 0]), 7, "nothing claimed yet");
        let got = p.take(|k| k.is_job_site(), |_, _| true, [0, -60, 0], 16);
        assert_eq!(got, Some([3, -60, 4]));
        assert_eq!(p.take(|k| k.is_job_site(), |_, _| true, [0, -60, 0], 16), None, "its one ticket is gone");
        assert_eq!(p.count_in_range(|k| k == Kind::Farmer, [0, -60, 0], 16, Occupancy::IsOccupied), 1);
        assert_eq!(p.sections_to_village([0, -4, 0]), 0);
        assert_eq!(p.sections_to_village([3, -4, -2]), 3);
        assert_eq!(p.sections_to_village([7, -4, 0]), 7);
        assert!(p.is_village([20, -50, 0]) && !p.is_village([40, -60, 0]));
        assert!(p.release([3, -60, 4]));
        assert!(!p.release([3, -60, 4]), "nothing left to give back");
        assert_eq!(p.sections_to_village([0, -4, 0]), 6, "a village was here");
    }

    #[test]
    fn closest_and_order() {
        let mut p = Poi::default();
        for cx in -1..=1 {
            for cz in -1..=1 {
                p.load_column(cx, cz, None, None);
            }
        }
        p.add([10, -60, 10], Kind::Home);
        p.add([-3, -60, -3], Kind::Home);
        p.add([3, -60, 3], Kind::Home);
        assert_eq!(
            p.find_closest(|k| k == Kind::Home, |_| true, [0, -60, 0], 32, Occupancy::Any),
            Some([-3, -60, -3]),
            "a tie goes to the first met: chunk z -1 first"
        );
        let all = p.find_all_closest_first(|k| k == Kind::Home, |_| true, [0, -60, 0], 32, Occupancy::Any);
        assert_eq!(all.iter().map(|a| a.1).collect::<Vec<_>>(), vec![[-3, -60, -3], [3, -60, 3], [10, -60, 10]]);
        assert_eq!(p.in_square(|_| true, [0, -60, 0], 5, Occupancy::Any).count(), 2);
        assert_eq!(p.in_range(|_| true, [0, -60, 0], 4, Occupancy::Any).count(), 0, "3,3 is 4.24 away");
        assert_eq!(p.find_closest(|k| k == Kind::Home, |_| true, [40, -60, 0], 8, Occupancy::Any), None);
    }

    #[test]
    fn changes_wait_if_told_to() {
        let mut p = with_col();
        p.block_changed([1, -60, 1], state("air"), state("lectern"), true);
        p.block_changed([2, -60, 1], state("stone"), state("dirt"), true);
        assert_eq!(p.kind_at([1, -60, 1]), None);
        p.apply_changes();
        assert_eq!(p.kind_at([1, -60, 1]), Some(Kind::Librarian));
        p.block_changed([1, -60, 1], state("lectern"), state("air"), true);
        p.apply_changes();
        assert_eq!(p.kind_at([1, -60, 1]), None);
        // A change in a column not in memory is dropped (the column is checked against its
        // blocks when it comes in).
        p.block_changed([100, -60, 1], state("air"), state("lectern"), true);
        p.apply_changes();
        assert_eq!(p.kind_at([100, -60, 1]), None);
    }

    #[test]
    fn saved_columns_round_trip_and_follow_the_blocks() {
        let mut p = with_col();
        p.add([1, -60, 1], Kind::Home);
        p.add([2, 70, 1], Kind::Meeting);
        p.acquire([1, -60, 1]);
        p.acquire([2, 70, 1]);
        let saved = p.unload_column(0, 0).expect("changed, so it is written");
        assert!(saved.compound("Sections").unwrap().compound("-4").is_some());
        assert!(saved.compound("Sections").unwrap().compound("4").is_some());
        let mut q = Poi::default();
        q.load_column(0, 0, Some(&saved), None);
        assert_eq!(q.get([1, -60, 1]).unwrap().free_tickets(), 0);
        assert_eq!(q.get([2, 70, 1]).unwrap().free_tickets(), 31);
        assert!(q.unload_column(0, 0).is_none(), "nothing changed since it was read");
        // Against real blocks: the bed's spot now holds a bed head (claim kept), the bell
        // is gone and a composter stands where nothing was saved.
        let r = crate::data::blocks::registry();
        let mut chunk = Chunk::empty(0);
        let head = r.state("red_bed", |p| match p {
            "part" => Some("head"),
            _ => None,
        });
        chunk.set(1, -60 - crate::world::min_y(), 1, head.unwrap());
        chunk.set(5, 10 - crate::world::min_y(), 5, state("composter"));
        let mut q = Poi::default();
        q.load_column(0, 0, Some(&saved), Some(&chunk));
        assert_eq!(q.get([1, -60, 1]).map(|r| (r.kind, r.free_tickets())), Some((Kind::Home, 0)));
        assert_eq!(q.kind_at([2, 70, 1]), None);
        assert_eq!(q.kind_at([5, 10, 5]), Some(Kind::Farmer));
        let again = q.unload_column(0, 0).expect("it changed against the blocks");
        assert!(again.compound("Sections").unwrap().compound("4").is_some_and(|s| s.list("Records").unwrap().is_empty()), "the emptied section is saved empty");
    }
}
