//! Taking a backup. While the server runs, the game stands still only for the moment it takes
//! to hand over what is in memory ([`Moment`]); reading and writing the files is done beside it.

use super::gate;
use super::store::{Body, Chunk, Entry, FORMAT, Head, Place, Ptr, Reader, Region, Table, Why, Writer, bad};
use crate::nbt::{self, Compound};
use crate::world::held::Held;
use crate::world::region::{Raw, RegionStore};
use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

/// Where a restore keeps its files until all of them are there (`restore.rs`).
pub const STAGE: &str = ".flint-restore";
/// Files are kept in parts of this size.
const PART: usize = 4 << 20;
/// How much is read of a region at a time, while those who want to write in it wait.
const AT_ONCE: usize = 1 << 20;
/// A file written this shortly before it was looked at may have been written again since, with
/// the same time.
const RACY: u64 = 2_000_000_000;

type Store = Arc<Mutex<RegionStore>>;

/// Everything as it was between two ticks.
#[derive(Default)]
pub struct Moment {
    /// The open dimensions.
    pub worlds: Vec<Held>,
    /// All folders of region files, each frozen as it was.
    pub stores: BTreeMap<PathBuf, Store>,
    /// Entities that stood in chunks whose own were still being read, by the folder of their
    /// dimension's `entities`.
    pub strays: Vec<(PathBuf, Vec<((i32, i32), Vec<Compound>)>)>,
    /// Some stores are frozen by the threads that write in them, when they get there: each lets
    /// go of its end then.
    pub freezing: Option<mpsc::Receiver<()>>,
    /// The small files stay as they are for now.
    pub shut: Option<gate::Shut>,
    pub at: u64,
    /// How long the game stood still.
    pub paused: Duration,
}

impl Moment {
    /// Wait until every store is frozen.
    fn settle(&mut self) {
        if let Some(f) = self.freezing.take() {
            while f.recv().is_ok() {}
        }
    }
}

impl Drop for Moment {
    fn drop(&mut self) {
        self.shut = None;
        self.settle();
        self.stores.values().for_each(|s| s.lock().thaw());
    }
}

/// What to call it.
#[derive(Clone)]
pub struct Ask {
    pub name: Option<String>,
    pub why: Why,
    pub by: Option<String>,
}

pub struct Taken {
    pub head: Head,
    pub paused: Duration,
    pub took: Duration,
}

pub fn seconds() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn nanos(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

/// What is in a world's folder.
#[derive(Default, Debug)]
pub struct Found {
    /// Folders with region files.
    pub dirs: BTreeSet<String>,
    /// All other files.
    pub files: BTreeSet<String>,
}

/// Look through a world's folder, without what is nobody's or only there for a moment.
pub fn find(world: &Path) -> io::Result<Found> {
    let mut found = Found::default();
    look(world, "", &mut found, 0)?;
    // (Too large for a region file, a chunk is beside it: it goes with the region.)
    let Found { dirs, files } = &mut found;
    files.retain(|f| {
        let (dir, name) = f.rsplit_once('/').unwrap_or(("", f));
        !(name.starts_with("c.") && name.ends_with(".mcc") && dirs.contains(dir))
    });
    Ok(found)
}

fn look(folder: &Path, at: &str, found: &mut Found, deep: u32) -> io::Result<()> {
    let list = match std::fs::read_dir(folder) {
        Ok(l) => l,
        // (A dimension that was removed just now.)
        Err(e) if e.kind() == io::ErrorKind::NotFound && deep > 0 => return Ok(()),
        Err(e) => return Err(e),
    };
    for f in list {
        let f = f?;
        let name = f.file_name();
        let Some(name) = name.to_str() else {
            log::warn!("{} has a name nobody can write down, so it is not in the backup", f.path().display());
            continue;
        };
        let Ok(kind) = std::fs::metadata(f.path()) else { continue };
        let path = if at.is_empty() { name.to_string() } else { format!("{at}/{name}") };
        if kind.is_dir() {
            // (Nor the worlds that recordings are played in.)
            let show = path.strip_prefix("dimensions/").is_some_and(|p| p.replacen('/', ":", 1).starts_with(crate::replay::play::WORLDS));
            let ours = name.starts_with(crate::world::made::GONE) || (at.is_empty() && name == STAGE) || show;
            if !ours && deep < 32 {
                look(&f.path(), &path, found, deep + 1)?;
            }
        } else if RegionStore::named(name).is_some() {
            found.dirs.insert(at.to_string());
        } else {
            let passing = [crate::files::PASSING, crate::files::BEFORE, ".dat_old", ".dat_new", ".dat_tmp", ".json.tmp", ".mca.new", ".json.new", ".linking"];
            if name != "session.lock" && !passing.iter().any(|p| name.ends_with(p)) {
                found.files.insert(path);
            }
        }
    }
    Ok(())
}

/// Where a path of a backup is.
pub fn within(world: &Path, path: &str) -> PathBuf {
    path.split('/').filter(|p| !p.is_empty()).fold(world.to_path_buf(), |p, n| p.join(n))
}

/// The small files, and which of them have been read already.
struct Files<'a> {
    world: &'a Path,
    /// Those of the last backup, and when that began to read them.
    base: HashMap<&'a str, &'a Entry>,
    base_at: u64,
    read: BTreeMap<String, (Entry, u64)>,
}

impl Files<'_> {
    /// Read what is not known yet. Files that are gone are left out.
    fn go(&mut self, found: BTreeSet<String>, out: &mut Writer) -> io::Result<()> {
        self.read.retain(|p, _| found.contains(p));
        for path in found {
            let file = within(self.world, &path);
            let now = nanos(SystemTime::now());
            let Ok(meta) = std::fs::metadata(&file) else {
                self.read.remove(&path);
                continue;
            };
            let (len, time) = (meta.len(), meta.modified().map_or(0, nanos));
            let same = |e: &Entry, at: u64| e.len == len && e.time == time && time != 0 && time.saturating_add(RACY) < at;
            if self.read.get(&path).is_some_and(|(e, at)| same(e, *at)) {
                continue;
            }
            if let Some(e) = self.base.get(path.as_str()).filter(|e| same(e, self.base_at)) {
                self.read.insert(path, ((*e).clone(), now));
                continue;
            }
            let mut read = || -> io::Result<Vec<Ptr>> {
                let mut f = std::fs::File::open(&file)?;
                let mut parts = Vec::new();
                loop {
                    let mut part = Vec::new();
                    f.by_ref().take(PART as u64).read_to_end(&mut part)?;
                    if part.is_empty() {
                        return Ok(parts);
                    }
                    parts.push(out.part(&part)?);
                }
            };
            match read() {
                Ok(parts) => _ = self.read.insert(path.clone(), (Entry { path, len, time, parts }, now)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => _ = self.read.remove(&path),
                Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", file.display()))),
            }
        }
        Ok(())
    }
}

/// A folder's path as a backup has it.
fn named(world: &Path, dir: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = dir.strip_prefix(world).ok()?.iter().map(|p| p.to_str()).collect();
    Some(parts?.join("/"))
}

/// Take a backup of the world in the folder `world`. `moment` hands over what is in memory,
/// given the folders of region files there are; for a world nobody has open there is none.
/// `stop` ends it early.
pub fn take(place: &Place, world: &Path, ask: Ask, stop: &AtomicBool, moment: Option<&mut dyn FnMut(Vec<PathBuf>) -> io::Result<Moment>>) -> io::Result<Taken> {
    let began = Instant::now();
    let base = place.base();
    let mut out = place.begin()?;
    let (base_head, base_body) = base.unzip();
    let base_body = base_body.unwrap_or_default();
    let found = find(world)?;
    let mut files = Files {
        world,
        base: base_body.files.iter().map(|e| (e.path.as_str(), e)).collect(),
        base_at: base_head.map_or(0, |h| h.at.saturating_mul(1_000_000_000)),
        read: BTreeMap::new(),
    };
    let mut held: BTreeMap<String, BTreeMap<(i32, i32), Table>> = BTreeMap::new();
    let mut m = match moment {
        None => {
            files.go(found.files, &mut out)?;
            let mut m = Moment::default();
            m.at = seconds();
            m.stores = found.dirs.iter().map(|d| within(world, d)).map(|d| (d.clone(), RegionStore::shared(&d))).collect();
            m
        }
        Some(moment) => {
            // Most small files are read now, so that those that change until the moment comes are
            // few, and whoever wants to write one then waits for no time worth speaking of.
            files.go(found.files, &mut out)?;
            let mut m = moment(found.dirs.iter().map(|d| within(world, d)).collect())?;
            files.go(find(world)?.files, &mut out)?;
            m.shut = None;
            m.settle();
            m
        }
    };
    let in_region = |x: i32, z: i32| ((x >> 5, z >> 5), ((x & 31) + (z & 31) * 32) as u16);
    // What was in memory first: the game copies what of it changes for as long as it is held.
    for mut w in std::mem::take(&mut m.worlds) {
        let begun = w.begun();
        let (dir, _) = w.store();
        let Some(dir) = named(world, &dir) else { continue };
        let of = held.entry(dir).or_default();
        for c in std::mem::take(&mut w.chunks) {
            let raw = w.pack(&c)?;
            let (r, i) = in_region(c.pos.x, c.pos.z);
            of.entry(r).or_default().insert(i, Chunk { time: 0, at: out.chunk(&raw)? });
        }
        for (pos, raw) in begun {
            let (r, i) = in_region(pos.x, pos.z);
            if let std::collections::btree_map::Entry::Vacant(e) = of.entry(r).or_default().entry(i) {
                e.insert(Chunk { time: 0, at: out.chunk(&raw)? });
            }
        }
    }
    for (dir, strays) in std::mem::take(&mut m.strays) {
        let (Some(name), Some(store)) = (named(world, &dir), m.stores.get(&dir)) else { continue };
        for ((x, z), more) in strays {
            let (r, i) = in_region(x, z);
            let mut there = Vec::new();
            if store.lock().frozen_table(r)?.is_some_and(|t| t.written[i as usize].is_some()) {
                store.lock().frozen_chunks(r, &[i], &mut |_, raw| {
                    there = raw.ok().flatten().and_then(|r| r.unpack().ok()).map_or_else(Vec::new, |b| crate::game::mob::store::entities(&b));
                    true
                })?;
            }
            there.extend(more);
            let mut buf = Vec::new();
            nbt::write_root(&crate::game::mob::store::chunk(x, z, there), &mut buf);
            held.entry(name.clone()).or_default().entry(r).or_default().insert(i, Chunk { time: 0, at: out.chunk(&Raw::pack(&buf)?)? });
        }
    }
    let mut old = Reader::new(&place.dir);
    let mut body = Body::default();
    let mut head = Head {
        format: FORMAT,
        number: Place::list(&place.dir).last().map_or(1, |h| h.number + 1),
        name: ask.name,
        at: m.at,
        why: ask.why,
        by: ask.by,
        flint: env!("CARGO_PKG_VERSION").into(),
        data_version: crate::data::generated::DATA_VERSION,
        world: world.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        bytes: 0,
        new_bytes: 0,
        chunks: 0,
        new_chunks: 0,
        files: 0,
        broken: 0,
    };
    let base_regions: HashMap<(&str, i32, i32), &Region> = base_body.regions.iter().filter_map(|r| Some(((base_body.dirs.get(r.dir as usize)?.as_str(), r.x, r.z), r))).collect();
    // (What is new in the data file so far, and what is needed of older ones.)
    let mut uses = BTreeMap::new();
    let mut count = |p: Ptr| {
        *uses.entry(p.file).or_insert(0u64) += p.len as u64 + 8;
        p.len as u64
    };
    let mut asked = 0;
    for (dir, store) in &m.stores {
        let Some(name) = named(world, dir) else { continue };
        let mut fresh = held.remove(&name).unwrap_or_default();
        let mut regions: BTreeSet<(i32, i32)> = store.lock().regions().into_iter().collect();
        regions.extend(fresh.keys());
        if regions.is_empty() {
            continue;
        }
        let at = body.dirs.len() as u32;
        body.dirs.push(name.clone());
        for r in regions {
            if stop.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "it was called off"));
            }
            if out.at > asked {
                // (Before the disk is full, since the world is saved on it too.)
                asked = out.at + (64 << 20);
                if crate::world::disk::low(&place.dir) {
                    return Err(io::Error::new(io::ErrorKind::StorageFull, "there is too little space left on the disk"));
                }
            }
            let fresh = fresh.remove(&r).unwrap_or_default();
            let there = store.lock().frozen_table(r)?;
            let before = base_regions.get(&(name.as_str(), r.0, r.1));
            let print = if fresh.is_empty() { there.as_ref().map_or(0, |t| t.print) } else { 0 };
            if fresh.is_empty() && there.as_ref().is_none_or(|t| t.written.iter().all(|w| w.is_none())) {
                // (It came later, or has no chunk: a server that died may leave such a file.)
                store.lock().frozen_done(r);
                continue;
            }
            let known = before.map(|b| old.table(b.table)).transpose();
            let known = known.unwrap_or_else(|e| {
                log::warn!("A part of the last backup cannot be read, so it is read from the world again: {e}");
                None
            });
            let (table, entry) = if let (Some(b), Some(t)) = (before.filter(|b| b.print == print && print != 0), &known) {
                (t.clone(), b.table)
            } else {
                let known = known.unwrap_or_default();
                let mut table = fresh;
                let mut wanted = Vec::new();
                for (i, time) in there.iter().flat_map(|t| t.written.iter().enumerate()).filter_map(|(i, t)| Some((i as u16, (*t)?))) {
                    match known.get(&i) {
                        _ if table.contains_key(&i) => {}
                        Some(c) if c.time == time && time != 0 => _ = table.insert(i, *c),
                        _ => wanted.push((i, time)),
                    }
                }
                read(store, r, &wanted, &mut |i, time, raw| {
                    match raw {
                        Ok(raw) => _ = table.insert(i, Chunk { time, at: out.chunk(&raw)? }),
                        Err(e) => {
                            head.broken += 1;
                            let (x, z) = (r.0 * 32 + i as i32 % 32, r.1 * 32 + i as i32 / 32);
                            log::warn!("Chunk {x} {z} in {} cannot be read ({e}): the backup has {}", dir.display(), if known.contains_key(&i) { "an older one" } else { "nothing of it" });
                            if let Some(c) = known.get(&i) {
                                table.insert(i, *c);
                            }
                        }
                    }
                    Ok(())
                })?;
                match before {
                    Some(b) if known == table => (table, b.table),
                    _ => {
                        let at = out.table(&table)?;
                        (table, at)
                    }
                }
            };
            store.lock().frozen_done(r);
            head.chunks += table.len() as u64;
            head.new_chunks += table.values().filter(|c| c.at.file == out.n).count() as u64;
            head.bytes += count(entry) + table.values().map(|c| count(c.at)).sum::<u64>();
            body.regions.push(Region { dir: at, x: r.0, z: r.1, print, table: entry });
        }
    }
    if m.stores.values().any(|s| s.lock().closed()) {
        return Err(bad("a dimension was removed while the backup was made"));
    }
    let paused = m.paused;
    drop(m);
    body.files = std::mem::take(&mut files.read).into_values().map(|(e, _)| e).collect();
    head.bytes += body.files.iter().flat_map(|e| &e.parts).map(|p| count(*p)).sum::<u64>();
    head.files = body.files.len() as u64;
    head.new_bytes = out.at;
    body.uses = uses;
    if out.at == 0 {
        drop(out);
    } else {
        out.finish()?;
    }
    place.write(&head, &body)?;
    if let Err(e) = place.set_base(None) {
        log::warn!("{}: {e}", place.dir.display());
    }
    Ok(Taken { head, paused, took: began.elapsed() })
}

/// Read these chunks of a frozen region, a few at a time, so that whoever needs the store
/// meanwhile need not wait for long.
fn read(store: &Store, r: (i32, i32), wanted: &[(u16, u32)], f: &mut dyn FnMut(u16, u32, io::Result<Raw>) -> io::Result<()>) -> io::Result<()> {
    let times: HashMap<u16, u32> = wanted.iter().copied().collect();
    let mut rest: Vec<u16> = wanted.iter().map(|w| w.0).collect();
    while !rest.is_empty() {
        let mut got = Vec::new();
        let mut size = 0;
        store.lock().frozen_chunks(r, &rest, &mut |i, raw| {
            size += raw.as_ref().ok().and_then(|r| r.as_ref()).map_or(0, |r| r.len());
            got.push((i, raw.and_then(|r| r.ok_or_else(|| bad("it is gone")))));
            size < AT_ONCE
        })?;
        if got.is_empty() {
            return Err(bad("a region file is gone"));
        }
        rest.drain(..got.len());
        for (i, raw) in got {
            f(i, times[&i], raw)?;
        }
    }
    Ok(())
}
