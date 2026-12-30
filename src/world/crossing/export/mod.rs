//! The other way: `give` writes a world of Flint's as a Bedrock world, for the game itself and for Mojang's
//! server. The world here is only read, and nobody may have it open meanwhile.

mod beings;
mod land;
mod level;
mod people;
#[cfg(test)]
mod tests;
mod zip;

use super::leveldb::Maker;
use super::{HALF, beside, exists, known, workshop};
use crate::game::links::{Link, Links};
use crate::game::player;
use crate::world::dim::Dim;
use crate::world::region::RegionStore;
use land::Place;
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use uuid::Uuid;

/// What was written and what could not be.
#[derive(Default, Debug)]
pub struct Told {
    pub chunks: u64,
    pub entities: u64,
    pub players: u64,
    pub maps: u64,
    /// Players of Java Edition who are in no Bedrock world.
    pub strangers: u64,
    pub unknown: BTreeMap<String, u64>,
    pub left: BTreeMap<String, u64>,
    pub broken: u64,
    pub unfinished: u64,
    /// Blocks above the roof of the Nether, and frames where something else stands.
    pub too_high: u64,
    pub lost_frames: u64,
    pub remarks: Vec<String>,
    places: Vec<Place>,
    portals: Vec<(Dim, [i32; 3], bool)>,
}

impl Told {
    fn add(&mut self, o: Told) {
        self.chunks += o.chunks;
        self.entities += o.entities;
        self.broken += o.broken;
        self.unfinished += o.unfinished;
        self.too_high += o.too_high;
        self.lost_frames += o.lost_frames;
        o.unknown.into_iter().for_each(|(k, n)| *self.unknown.entry(k).or_default() += n);
        o.left.into_iter().for_each(|(k, n)| *self.left.entry(k).or_default() += n);
        self.places.extend(o.places);
        self.portals.extend(o.portals);
    }

    /// The same for people.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!("{} chunks, {} mobs and other things, {} players and {} maps are in the Bedrock world.", self.chunks, self.entities, self.players, self.maps)];
        let list = super::most_of;
        if !self.unknown.is_empty() {
            out.push(format!("Blocks Bedrock does not have are air there (and in how many parts of chunks they were): {}.", list(&self.unknown)));
        }
        if !self.left.is_empty() {
            out.push(format!("Bedrock does not have these mobs and things, they are not there: {}.", list(&self.left)));
        }
        if self.too_high > 0 {
            out.push(format!("{} blocks above the roof of the Nether are not there: Bedrock's Nether ends at 128.", self.too_high));
        }
        if self.lost_frames > 0 {
            out.push(format!("{} item frames are not there: a frame is a block on Bedrock, and something else stands in the same place.", self.lost_frames));
        }
        if self.strangers > 0 {
            out.push(format!(
                "{} players of Java Edition are not in it: Bedrock knows players by their Xbox account. Those who link their accounts first (/link) take their things along, and one can be the owner of the world: --owner <name>.",
                self.strangers
            ));
        }
        if self.unfinished > 0 {
            out.push(format!("{} chunks that were only begun are left out: Bedrock makes them itself.", self.unfinished));
        }
        if self.broken > 0 {
            out.push(format!("{} chunks are damaged and are not there.", self.broken));
        }
        out.extend(self.remarks.iter().cloned());
        out
    }
}

/// All that is known while the land is written.
struct Job {
    from: PathBuf,
    db: Maker,
    /// The world's age.
    now: i64,
    /// Who plays on Bedrock under another account than here.
    links: HashMap<Uuid, Uuid>,
    /// The numbers of the things that are there already.
    seen: Mutex<HashSet<i64>>,
    news: Mutex<Told>,
    all: u64,
    done: AtomicU64,
    said: Mutex<Instant>,
}

impl Job {
    /// Who a player is on Bedrock.
    fn there(&self, who: Uuid) -> Uuid {
        self.links.get(&who).copied().unwrap_or(who)
    }

    /// Whether nothing has this number yet; from now on something has.
    fn once(&self, id: i64) -> bool {
        self.seen.lock().insert(id)
    }

    fn tell(&self) {
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(mut last) = self.said.try_lock().filter(|l| l.elapsed().as_secs() >= 5) {
            *last = Instant::now();
            log::info!("{} of {} chunks are done ({} %)", done, self.all, done * 100 / self.all.max(1));
        }
    }
}

/// Writes the world `from` as a Bedrock world: a folder, or a file if `to` ends in `.mcworld`. `owner`: who is the
/// one that plays it alone. `links`: whose Java account belongs to whose Bedrock account.
pub fn give(from: &Path, to: &Path, owner: Option<&str>, links: &Links) -> io::Result<Told> {
    let packed = to.extension().is_some_and(|e| e.eq_ignore_ascii_case("mcworld"));
    let bare = |p: &Path| std::fs::read_dir(p).map_or(!p.exists(), |mut l| l.next().is_none());
    if !bare(to) {
        return Err(exists(format!("{} is there already. Name another place for the Bedrock world", to.display())));
    }
    if super::is_bedrock(from) || !from.join("level.dat").is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("There is no world of Java's form in {}", from.display())));
    }
    // (Nobody may change it meanwhile. Not a word is written into the file.)
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(from.join("session.lock"))?;
    if lock.try_lock().is_err() {
        return Err(io::Error::new(io::ErrorKind::WouldBlock, format!("{} is in use: stop the server first", from.display())));
    }
    let half = beside(to, "_half");
    let result = (|| {
        workshop(&half)?;
        let world = half.join("world");
        std::fs::create_dir(&world)?;
        let news = convert(from, &world, owner, &links.all())?;
        if to.exists() {
            std::fs::remove_dir(to)?;
        }
        if packed {
            log::info!("Packing {}", to.display());
            let file = half.join("packed");
            zip::pack(&world, &file)?;
            std::fs::rename(&file, to)?;
        } else {
            std::fs::rename(&world, to)?;
        }
        Ok(news)
    })();
    if half.join(HALF).is_file() {
        let _ = std::fs::remove_dir_all(&half);
    }
    result
}

fn convert(from: &Path, to: &Path, owner: Option<&str>, links: &[Link]) -> io::Result<Told> {
    let started = Instant::now();
    let data = level::data(from)?;
    if data.int("DataVersion").unwrap_or(0) < crate::data::generated::DATA_VERSION as i64 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{} was last open in an older version. Start Flint with it once, which upgrades it, and try again", from.display())));
    }
    let now = data.long("Time").unwrap_or(0).max(0);
    let mut news = Told::default();
    level::write(from, to, &data, now, &mut news.remarks)?;
    let db = Maker::new(&to.join("db"))?;
    news.maps = people::maps(from, &db)?;
    let mut regions = Vec::new();
    for dim in [Dim::Overworld, Dim::Nether, Dim::End] {
        let store = RegionStore::new(dim.folder(from).join("region"));
        regions.extend(store.regions().into_iter().map(|r| (dim, r)));
    }
    let all = regions.iter().map(|(dim, (x, z))| RegionStore::new(dim.folder(from).join("region")).chunks(*x, *z).len() as u64).sum();
    log::info!("Writing {} as a Bedrock world: {all} chunks", from.display());
    let mut job = Job {
        from: from.into(),
        db,
        now,
        links: links.iter().map(|l| (l.java.uuid, l.bedrock.uuid)).collect(),
        seen: Default::default(),
        news: Mutex::new(news),
        all,
        done: Default::default(),
        said: Mutex::new(Instant::now()),
    };
    persons(&job, from, owner, level::mode(&data))?;
    use rayon::prelude::*;
    regions.into_par_iter().try_for_each(|(dim, region)| job.region(dim, region))?;
    let mut news = std::mem::take(job.news.get_mut());
    // Where structures bring their own mobs forth. (Those in land that is not made yet come with it.)
    news.places.sort_unstable();
    news.places.dedup();
    for of in news.places.chunk_by(|a, b| a.0 == b.0) {
        let mut b = (of.len() as u32).to_le_bytes().to_vec();
        for (_, place, kind) in of {
            place.iter().for_each(|v| b.extend(v.to_le_bytes()));
            b.push(*kind);
        }
        job.db.put(of[0].0.key(super::land::tag::SPAWNERS), b)?;
    }
    if let Some(c) = level::portals(std::mem::take(&mut news.portals)) {
        job.db.put(b"portals".to_vec(), land::bytes(&c))?;
    }
    if let Some(c) = level::dragon(from) {
        job.db.put(b"TheEnd".to_vec(), land::bytes(&c))?;
    }
    job.db.finish()?;
    log::info!("The Bedrock world is written ({:.1} s)", started.elapsed().as_secs_f32());
    Ok(news)
}

fn persons(job: &Job, from: &Path, owner: Option<&str>, usual: i32) -> io::Result<()> {
    let mut all: Vec<Uuid> = Vec::new();
    for f in std::fs::read_dir(from.join("players/data")).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        all.extend(name.strip_suffix(".dat").and_then(|n| Uuid::parse_str(n).ok()));
    }
    all.sort_unstable();
    let owner = match owner {
        Some(name) => {
            let who = known(name).filter(|u| all.contains(u));
            Some(who.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("--owner {name}: nobody of that name has played in this world")))?)
        }
        None => all.first().copied().filter(|_| all.len() == 1),
    };
    let mut news = job.news.lock();
    for who in all {
        let Some(e) = player::read_file(&player::data_path(from, &who)) else { continue };
        let c = people::there(&e, job.there(who), usual);
        let alone = owner == Some(who);
        if alone {
            people::alone(&job.db, &c)?;
        }
        // Mojang gives Java's players random ids; an Xbox account's is made of its number.
        let there = job.there(who);
        if there.get_version_num() == 3 {
            people::known(&job.db, there, &c)?;
        } else if !alone {
            news.strangers += 1;
            continue;
        }
        news.players += 1;
    }
    Ok(())
}
