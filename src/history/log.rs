//! The file the history is kept in: SQLite, one row for each thing that happened, found by chunk
//! and by who did it. A row takes about 60 bytes.
//!
//! Taking something back does not remove its rows: they are marked (`undone`) with the number of
//! the rollback, whose own changes are rows as well (`back`), so that it can be undone too.

use super::{Note, What, Who};
use crate::nbt::{self, Compound, Tag};
use crate::world::dim::Dim;
use rusqlite::{Connection, OptionalExtension, Result, Row, params};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;
use uuid::Uuid;

/// A rollback takes back at most so many things at once.
pub const MOST: usize = 2_000_000;
/// `undone` of what a restored backup took back.
const LOST: i64 = -1;
/// `undone` of the changes a rollback made, once it was undone itself.
const UNDONE_BACK: i64 = -2;
/// So many wait at most before they are written.
const WAITING: usize = 5000;

pub const BLOCK: i64 = 0;
pub const HELD: i64 = 1;
pub const ITEMS: i64 = 2;
pub const GONE: i64 = 3;
pub const CAME: i64 = 4;

pub struct Log {
    db: Connection,
    /// Words in rows (blocks, causes, dimensions) by number.
    words: HashMap<String, i64>,
    who: HashMap<String, i64>,
    waiting: usize,
    since: Instant,
    /// The last row's time: they never go backwards, whatever the clock does.
    last: u64,
}

/// A row, as somebody wants to read it.
#[derive(Debug, Clone)]
pub struct Line {
    pub id: i64,
    pub at: u64,
    pub who: String,
    pub with: String,
    pub dim: String,
    pub pos: [i32; 3],
    pub kind: i64,
    pub old: String,
    pub new: String,
    pub data: Option<Vec<u8>>,
    pub undone: bool,
}

/// Which rows.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    /// A player's name, or a thing's ("#creeper").
    pub who: Option<String>,
    /// A dimension, and the corners of an area in it.
    pub area: Option<(Dim, [i32; 3], [i32; 3])>,
    /// Not before.
    pub since: u64,
}

/// What to do at one place to take back what happened there.
#[derive(Debug, Default)]
pub struct Place {
    pub pos: [i32; 3],
    /// The block that was there, and what it held.
    pub block: Option<(String, Option<Compound>)>,
    /// What changed in it since then, the latest first: slot, before, after.
    pub items: Vec<(u16, Compound, Compound)>,
    /// What stands there again (true), or goes (false).
    pub entities: Vec<(bool, Uuid, Compound)>,
}

/// What others did at a place since: the last rows that count for each kind of thing. Things in
/// a chest and what stands about do not stand in each other's way.
#[derive(Default)]
struct Others {
    block: i64,
    items: i64,
    entities: Vec<(i64, Uuid)>,
}

impl Others {
    fn stands(&self, id: i64, kind: i64, uuid: Option<Uuid>) -> bool {
        match kind {
            BLOCK | HELD => id < self.block.max(self.items),
            ITEMS => id < self.block,
            _ => self.entities.iter().any(|e| e.0 > id && Some(e.1) == uuid),
        }
    }
}

/// All that is to be done.
#[derive(Debug, Default)]
pub struct Plan {
    pub number: u32,
    /// By dimension and chunk.
    pub chunks: BTreeMap<(String, i32, i32), Vec<Place>>,
    pub places: usize,
    /// Places left alone, because somebody else has changed them since.
    pub later: usize,
}

/// A chunk of a dimension in one number, so that a row of chunks is a range of them.
fn chunk_key(dim: i64, x: i32, z: i32) -> i64 {
    dim << 44 | ((x + (1 << 21)) as i64 & 0x3F_FFFF) << 22 | ((z + (1 << 21)) as i64 & 0x3F_FFFF)
}

fn chunk_of(key: i64) -> (i64, i32, i32) {
    (key >> 44, (key >> 22 & 0x3F_FFFF) as i32 - (1 << 21), (key & 0x3F_FFFF) as i32 - (1 << 21))
}

fn within(p: [i32; 3]) -> i64 {
    ((p[1] + 4096) as i64) << 8 | (p[2] & 15) as i64 * 16 | (p[0] & 15) as i64
}

fn pos_of(cx: i32, cz: i32, at: i64) -> [i32; 3] {
    [cx * 16 + (at & 15) as i32, (at >> 8) as i32 - 4096, cz * 16 + (at >> 4 & 15) as i32]
}

fn bytes(c: &Compound) -> Vec<u8> {
    let mut out = Vec::new();
    nbt::write_root(c, &mut out);
    // (Books and full chests: the rest is not worth it.)
    if out.len() > 256 { lz4_flex::compress_prepend_size(&out) } else { out }
}

pub fn compound(b: &[u8]) -> Option<Compound> {
    if b.first() == Some(&10) && let Ok(c) = nbt::read_root(b) {
        return Some(c);
    }
    nbt::read_root(&lz4_flex::decompress_size_prepended(b).ok()?).ok()
}

/// Slots as they are kept.
fn slots_in(slots: &[(u16, Compound, Compound)]) -> Compound {
    let all = slots.iter().map(|(n, was, is)| {
        let mut c = Compound::new();
        c.insert("s", Tag::Int(*n as i32));
        c.insert("a", Tag::Compound(was.clone()));
        c.insert("b", Tag::Compound(is.clone()));
        Tag::Compound(c)
    });
    let mut c = Compound::new();
    c.insert("l", Tag::List(10, all.collect()));
    c
}

pub fn slots_out(b: &[u8]) -> Vec<(u16, Compound, Compound)> {
    let Some(c) = compound(b) else { return Vec::new() };
    let of = |t: &Tag| {
        let c = t.as_compound()?;
        Some((c.int("s")? as u16, c.compound("a").cloned().unwrap_or_default(), c.compound("b").cloned().unwrap_or_default()))
    };
    c.list("l").unwrap_or_default().iter().filter_map(of).collect()
}

impl Log {
    pub fn open(file: &Path) -> Result<Log> {
        let db = Connection::open(file)?;
        // (In a live update the process before may still be writing its last.)
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        // (Only a new file takes this: rows that go give their room back.)
        db.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        // (What a power cut may cost is the last seconds, never the file.)
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS words(id INTEGER PRIMARY KEY, word TEXT UNIQUE NOT NULL);
             CREATE TABLE IF NOT EXISTS who(id INTEGER PRIMARY KEY, uuid TEXT UNIQUE NOT NULL, name TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS notes(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, who INTEGER NOT NULL, chunk INTEGER NOT NULL, pos INTEGER NOT NULL,
                 kind INTEGER NOT NULL, old INTEGER, new INTEGER, tool INTEGER, data BLOB, back INTEGER, undone INTEGER);
             CREATE INDEX IF NOT EXISTS by_chunk ON notes(chunk);
             CREATE INDEX IF NOT EXISTS by_who ON notes(who);
             CREATE INDEX IF NOT EXISTS by_back ON notes(back) WHERE back IS NOT NULL;
             CREATE INDEX IF NOT EXISTS by_undone ON notes(undone) WHERE undone IS NOT NULL;
             CREATE TABLE IF NOT EXISTS backs(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, by TEXT NOT NULL, undone INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS returns(mark INTEGER PRIMARY KEY, at INTEGER NOT NULL, till INTEGER NOT NULL);",
        )?;
        let last = db.query_row("SELECT at FROM notes ORDER BY id DESC LIMIT 1", [], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0);
        Ok(Log { db, words: HashMap::new(), who: HashMap::new(), waiting: 0, since: Instant::now(), last: last as u64 })
    }

    fn word(&mut self, w: &str) -> Result<i64> {
        if let Some(n) = self.words.get(w) {
            return Ok(*n);
        }
        self.db.prepare_cached("INSERT OR IGNORE INTO words(word) VALUES(?)")?.execute([w])?;
        let n = self.db.prepare_cached("SELECT id FROM words WHERE word = ?")?.query_row([w], |r| r.get(0))?;
        self.words.insert(w.to_string(), n);
        Ok(n)
    }

    fn who(&mut self, w: &Who) -> Result<i64> {
        let (uuid, name) = match w {
            Who::Player(u, n) => (u.to_string(), n.to_string()),
            Who::Thing(t) => (String::from("#") + t, String::from("#") + t),
        };
        let key = format!("{uuid} {name}");
        if let Some(n) = self.who.get(&key) {
            return Ok(*n);
        }
        // (Whoever has another name now goes by that one.)
        self.db.prepare_cached("INSERT INTO who(uuid, name) VALUES(?1, ?2) ON CONFLICT(uuid) DO UPDATE SET name = ?2")?.execute([&uuid, &name])?;
        let n = self.db.prepare_cached("SELECT id FROM who WHERE uuid = ?")?.query_row([&uuid], |r| r.get(0))?;
        self.who.insert(key, n);
        Ok(n)
    }

    fn dim(&mut self, d: Dim) -> Result<i64> {
        self.word(&format!("dim {}", d.key()))
    }

    /// Whether something waits to be written.
    pub fn pending(&self) -> bool {
        self.waiting > 0
    }

    pub fn due(&self) -> bool {
        self.waiting >= WAITING || self.waiting > 0 && self.since.elapsed().as_secs() >= 1
    }

    /// Write what waits, and have it on the disk soon.
    pub fn firm_up(&mut self) -> Result<()> {
        self.settle()?;
        if let Some(file) = self.db.path() {
            crate::files::firm_up(std::path::Path::new(&format!("{file}-wal")));
        }
        Ok(())
    }

    /// Write what waits.
    pub fn settle(&mut self) -> Result<()> {
        if std::mem::take(&mut self.waiting) > 0 {
            self.db.execute_batch("COMMIT")?;
        }
        Ok(())
    }

    pub fn note(&mut self, at: u64, n: &Note) -> Result<()> {
        if self.waiting == 0 {
            self.db.execute_batch("BEGIN")?;
            self.since = Instant::now();
        }
        self.waiting += 1;
        self.last = self.last.max(at);
        let who = self.who(&n.who)?;
        let dim = self.dim(n.dim)?;
        let chunk = chunk_key(dim, n.pos[0] >> 4, n.pos[2] >> 4);
        let tool = if n.with.is_empty() { None } else { Some(self.word(n.with)?) };
        let block = |s: u16| crate::game::state_string(s);
        let (kind, old, new, data) = match &n.what {
            What::Block { old, new, held } => (BLOCK, Some(self.word(&block(*old))?), Some(self.word(&block(*new))?), held.as_ref().map(bytes)),
            What::Held { state, held } => (HELD, Some(self.word(&block(*state))?), None, Some(bytes(held))),
            What::Items { state, slots } => (ITEMS, Some(self.word(&block(*state))?), None, Some(bytes(&slots_in(slots)))),
            What::Entity { came, uuid, kind, data } => {
                let mut c = data.clone();
                c.insert("flint:who", Tag::String(uuid.to_string()));
                (if *came { CAME } else { GONE }, Some(self.word(kind)?), None, Some(bytes(&c)))
            }
        };
        let back = (n.back != 0).then_some(n.back);
        self.db
            .prepare_cached("INSERT INTO notes(at, who, chunk, pos, kind, old, new, tool, data, back) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?
            .execute(params![self.last as i64, who, chunk, within(n.pos), kind, old, new, tool, data, back])?;
        Ok(())
    }

    /// The first row that is not older than this. (Rows are in the order of time.)
    fn first_since(&self, at: u64) -> Result<i64> {
        let (mut lo, mut hi): (i64, i64) = self.db.query_row("SELECT ifnull(min(id), 1), ifnull(max(id), 0) + 1 FROM notes", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut look = self.db.prepare_cached("SELECT id, at FROM notes WHERE id >= ? ORDER BY id LIMIT 1")?;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match look.query_row([mid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).optional()? {
                Some((id, t)) if (t as u64) < at => lo = id + 1,
                _ => hi = mid,
            }
        }
        Ok(lo)
    }

    /// Delete what is older. A little at a time: the game's notes wait meanwhile.
    pub fn forget_before(&mut self, at: u64) -> Result<()> {
        let first = self.first_since(at)?;
        let oldest: i64 = self.db.query_row("SELECT ifnull(min(id), 0) FROM notes", [], |r| r.get(0))?;
        let mut from = oldest;
        while from > 0 && from < first {
            from = (from + 20_000).min(first);
            self.db.execute("DELETE FROM notes WHERE id < ?", [from])?;
        }
        if first > oldest && oldest > 0 {
            self.db.execute("DELETE FROM backs WHERE at < ?", [at as i64])?;
            self.db.execute_batch("PRAGMA incremental_vacuum(4096)")?;
        }
        Ok(())
    }

    /// The names somebody may mean, for a command.
    fn known(&self, who: &str) -> Result<Option<i64>> {
        self.db.query_row("SELECT id FROM who WHERE name = ?1 COLLATE NOCASE OR uuid = ?1 ORDER BY id DESC LIMIT 1", [who], |r| r.get(0)).optional()
    }

    pub fn knows(&self, who: &str) -> bool {
        self.known(who).is_ok_and(|w| w.is_some())
    }

    /// The conditions for these rows: the ranges of chunks they are in (none: anywhere).
    fn ranges(&mut self, w: &Wish) -> Result<Vec<(i64, i64)>> {
        let Some((dim, lo, hi)) = w.area else { return Ok(vec![(i64::MIN, i64::MAX)]) };
        let d = self.dim(dim)?;
        Ok((lo[0] >> 4..=hi[0] >> 4).map(|x| (chunk_key(d, x, lo[2] >> 4), chunk_key(d, x, hi[2] >> 4))).collect())
    }

    /// The latest of these, `skip` of them left out, and whether there are more.
    pub fn look(&mut self, w: &Wish, skip: usize, count: usize) -> Result<(Vec<Line>, bool)> {
        self.settle()?;
        let first = self.first_since(w.since)?;
        let who = w.who.as_deref().map(|n| self.known(n)).transpose()?.map(|w| w.unwrap_or(0));
        let area = w.area;
        let inside = |p: [i32; 3]| area.is_none_or(|(_, lo, hi)| (0..3).all(|a| (lo[a]..=hi[a]).contains(&p[a])));
        let mut found: Vec<Line> = Vec::new();
        let need = skip + count + 1;
        for (from, to) in self.ranges(w)? {
            let anywhere = from == i64::MIN;
            let sql = format!(
                "SELECT n.id, n.at, w.name, t.word, n.chunk, n.pos, n.kind, o.word, e.word, n.data, n.undone FROM notes n JOIN who w ON w.id = n.who
                 LEFT JOIN words t ON t.id = n.tool LEFT JOIN words o ON o.id = n.old LEFT JOIN words e ON e.id = n.new
                 WHERE n.id >= ?1 AND n.back IS NULL {} {} ORDER BY n.id DESC",
                if anywhere { "AND ?2 IS NOT NULL AND ?3 IS NOT NULL" } else { "AND n.chunk BETWEEN ?2 AND ?3" },
                if who.is_some() { "AND n.who = ?4" } else { "AND ?4 IS NULL" },
            );
            let mut q = self.db.prepare_cached(&sql)?;
            let mut rows = q.query(params![first, from, to, who])?;
            let mut got = 0;
            while let Some(r) = rows.next()? {
                let l = line(r)?;
                if inside(l.pos) {
                    found.push(l);
                    got += 1;
                    if got >= need {
                        break;
                    }
                }
            }
        }
        found.sort_by_key(|l| std::cmp::Reverse(l.id));
        let more = found.len() > skip + count;
        let mut found: Vec<Line> = found.into_iter().skip(skip).take(count).collect();
        for l in &mut found {
            l.dim = self.dim_name(l.dim.parse().unwrap_or(0))?;
        }
        Ok((found, more))
    }

    fn dim_name(&self, n: i64) -> Result<String> {
        let w: Option<String> = self.db.prepare_cached("SELECT word FROM words WHERE id = ?")?.query_row([n], |r| r.get(0)).optional()?;
        Ok(w.unwrap_or_default().trim_start_matches("dim ").to_string())
    }

    /// Work out how to take these back, and mark them as such. Err(None): there are too many.
    pub fn plan(&mut self, w: &Wish, by: &str) -> Result<Option<Plan>> {
        self.settle()?;
        let first = self.first_since(w.since)?;
        let who = match &w.who {
            Some(n) => Some(self.known(n)?.unwrap_or(0)),
            None => None,
        };
        let mut rows = Vec::new();
        for (from, to) in self.ranges(w)? {
            let sql = format!(
                "SELECT id, chunk, pos FROM notes WHERE id >= ?1 AND undone IS NULL AND back IS NULL {} {}",
                if from == i64::MIN { "AND ?2 IS NOT NULL AND ?3 IS NOT NULL" } else { "AND chunk BETWEEN ?2 AND ?3" },
                if who.is_some() { "AND who = ?4" } else { "AND ?4 IS NULL" }
            );
            let mut q = self.db.prepare_cached(&sql)?;
            let mut found = q.query(params![first, from, to, who])?;
            while let Some(r) = found.next()? {
                let row: (i64, i64, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
                let (_, x, z) = chunk_of(row.1);
                let p = pos_of(x, z, row.2);
                if w.area.is_none_or(|(_, lo, hi)| (0..3).all(|a| (lo[a]..=hi[a]).contains(&p[a]))) {
                    rows.push(row);
                    if rows.len() > MOST {
                        return Ok(None);
                    }
                }
            }
        }
        // What others have done at these places since: from then on they are theirs.
        let others = if let Some(w) = who { self.others(&rows, first, w)? } else { HashMap::new() };
        let number = self.db.query_row("SELECT ifnull(max(id), 0) + 1 FROM backs", [], |r| r.get::<_, u32>(0))?;
        let (ids, plan) = self.places(rows, &others, number)?;
        self.db.execute_batch("BEGIN")?;
        self.db.execute("INSERT INTO backs(id, at, by) VALUES(?, ?, ?)", params![number, super::now() as i64, by])?;
        {
            let mut q = self.db.prepare_cached("UPDATE notes SET undone = ? WHERE id = ?")?;
            for id in ids {
                q.execute([number as i64, id])?;
            }
        }
        self.db.execute_batch("COMMIT")?;
        Ok(Some(plan))
    }

    /// Take back the last rollback that still stands.
    pub fn plan_undo(&mut self) -> Result<Option<Plan>> {
        self.settle()?;
        let Some(n) = self.db.query_row("SELECT max(id) FROM backs WHERE undone = 0", [], |r| r.get::<_, Option<i64>>(0))? else { return Ok(None) };
        let rows: Vec<(i64, i64, i64)> = {
            let mut q = self.db.prepare("SELECT id, chunk, pos FROM notes WHERE back = ? AND undone IS NULL")?;
            q.query_map([n], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_>>()?
        };
        let first = rows.iter().map(|r| r.0).min().unwrap_or(i64::MAX);
        let others = self.others(&rows, first, 0)?;
        // (Its number is 0: what it does is no rollback, but the end of one.)
        let (_, plan) = self.places(rows, &others, 0)?;
        self.db.execute_batch("BEGIN")?;
        self.db.execute("UPDATE notes SET undone = NULL WHERE undone = ?", [n])?;
        self.db.execute("UPDATE notes SET undone = ? WHERE back = ?", [UNDONE_BACK, n])?;
        self.db.execute("UPDATE backs SET undone = 1 WHERE id = ?", [n])?;
        self.db.execute_batch("COMMIT")?;
        Ok(Some(plan))
    }

    /// What anybody but `who` did in the chunks of these rows since the row `first`.
    fn others(&self, rows: &[(i64, i64, i64)], first: i64, who: i64) -> Result<HashMap<(i64, i64), Others>> {
        let mut all: HashMap<(i64, i64), Others> = HashMap::new();
        let chunks: HashSet<i64> = rows.iter().map(|r| r.1).collect();
        let mut q = self.db.prepare_cached("SELECT id, pos, kind, CASE WHEN kind >= 3 THEN data END FROM notes WHERE chunk = ? AND id >= ? AND who != ? AND undone IS NULL AND back IS NULL")?;
        for c in chunks {
            let mut found = q.query([c, first, who])?;
            while let Some(r) = found.next()? {
                let (id, kind): (i64, i64) = (r.get(0)?, r.get(2)?);
                let o = all.entry((c, r.get(1)?)).or_default();
                match kind {
                    BLOCK | HELD => o.block = o.block.max(id),
                    ITEMS => o.items = o.items.max(id),
                    _ => o.entities.extend(r.get::<_, Option<Vec<u8>>>(3)?.as_deref().and_then(compound).and_then(|c| uuid_of(&c)).map(|u| (id, u))),
                }
            }
        }
        Ok(all)
    }

    /// What was at the places of these rows before them, and which rows count: at each place
    /// those after the last thing somebody else did.
    fn places(&mut self, mut rows: Vec<(i64, i64, i64)>, others: &HashMap<(i64, i64), Others>, number: u32) -> Result<(Vec<i64>, Plan)> {
        let mut plan = Plan { number, ..Plan::default() };
        let mut ids = Vec::with_capacity(rows.len());
        // By place, the latest first.
        rows.sort_unstable_by_key(|&(id, chunk, pos)| (chunk, pos, std::cmp::Reverse(id)));
        let mut q = self.db.prepare_cached("SELECT n.kind, o.word, n.data FROM notes n LEFT JOIN words o ON o.id = n.old WHERE n.id = ?")?;
        let mut dims: HashMap<i64, String> = HashMap::new();
        for at in rows.chunk_by(|a, b| (a.1, a.2) == (b.1, b.2)) {
            let (_, chunk, pos) = at[0];
            let (dim, x, z) = chunk_of(chunk);
            let theirs = others.get(&(chunk, pos));
            let mut place = Place { pos: pos_of(x, z, pos), ..Place::default() };
            let (mut any, mut left) = (false, false);
            for &(id, ..) in at {
                let (kind, old, data): (i64, Option<String>, Option<Vec<u8>>) = q.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                let entity = if kind >= GONE { data.as_deref().and_then(compound) } else { None };
                let uuid = entity.as_ref().and_then(uuid_of);
                if theirs.is_some_and(|o| o.stands(id, kind, uuid)) {
                    left = true;
                    continue;
                }
                any = true;
                ids.push(id);
                match kind {
                    BLOCK | HELD => {
                        // (What happened to the things in it later is in what it held.)
                        place.items.clear();
                        place.block = Some((old.unwrap_or_default(), data.as_deref().and_then(compound)));
                    }
                    ITEMS => place.items.extend(slots_out(data.as_deref().unwrap_or_default()).into_iter().rev()),
                    _ => {
                        if let (Some(mut c), Some(uuid)) = (entity, uuid) {
                            c.remove("flint:who");
                            place.entities.push((kind == GONE, uuid, c));
                        }
                    }
                }
            }
            plan.later += left as usize;
            if !any {
                continue;
            }
            plan.places += 1;
            let dim = match dims.entry(dim) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let w: String = self.db.query_row("SELECT word FROM words WHERE id = ?", [dim], |r| r.get(0))?;
                    e.insert(w.trim_start_matches("dim ").to_string())
                }
            };
            plan.chunks.entry((dim.clone(), x, z)).or_default().push(place);
        }
        Ok((ids, plan))
    }

    /// The world was taken back to how it was at `to`: what happened after that has not
    /// happened. `mark` tells this time from others. It may have been taken back before, so that
    /// what is true is what happened in the stretches of time that led to it.
    pub fn world_went_back(&mut self, mark: u64, to: u64, now: u64) -> Result<()> {
        if self.db.query_row("SELECT 1 FROM returns WHERE mark = ?", [mark as i64], |_| Ok(())).optional()?.is_some() {
            return Ok(());
        }
        let mut before: Vec<(u64, u64)> = {
            let mut q = self.db.prepare("SELECT at, till FROM returns ORDER BY at")?;
            q.query_map([], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)))?.collect::<Result<_>>()?
        };
        self.db.execute_batch("BEGIN")?;
        self.db.execute("INSERT INTO returns(mark, at, till) VALUES(?, ?, ?)", params![mark as i64, now as i64, to as i64])?;
        self.db.execute("UPDATE notes SET undone = NULL WHERE undone = ?", [LOST])?;
        let mut end = to;
        // The stretch that ends at `end` began when the world was last taken back before that.
        let mut lost_after = i64::MAX;
        loop {
            let last = loop {
                match before.pop() {
                    Some(b) if b.0 >= end => {}
                    b => break b,
                }
            };
            let (from, to) = (self.first_since(end + 1)?, lost_after);
            self.db.execute("UPDATE notes SET undone = ? WHERE id >= ? AND id < ? AND undone IS NULL", params![LOST, from, to])?;
            let Some((at, till)) = last else { break };
            lost_after = self.first_since(at + 1)?;
            end = till;
        }
        self.db.execute_batch("COMMIT")
    }

    /// How many rows there are, and since when.
    #[cfg(test)]
    pub fn size(&self) -> Result<(u64, u64)> {
        self.db.query_row("SELECT ifnull(max(id) - min(id) + 1, 0), (SELECT ifnull(min(at), 0) FROM (SELECT at FROM notes ORDER BY id LIMIT 1)) FROM notes", [], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)))
    }
}

/// Which entity it is.
fn uuid_of(c: &Compound) -> Option<Uuid> {
    c.str("flint:who").and_then(|u| Uuid::parse_str(u).ok())
}

fn line(r: &Row) -> Result<Line> {
    let (dim, x, z) = chunk_of(r.get(4)?);
    Ok(Line {
        id: r.get(0)?,
        at: r.get::<_, i64>(1)? as u64,
        who: r.get(2)?,
        with: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
        dim: dim.to_string(),
        pos: pos_of(x, z, r.get(5)?),
        kind: r.get(6)?,
        old: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
        new: r.get::<_, Option<String>>(8)?.unwrap_or_default(),
        data: r.get(9)?,
        undone: r.get::<_, Option<i64>>(10)?.is_some(),
    })
}
