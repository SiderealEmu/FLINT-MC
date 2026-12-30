//! Worlds that cross over from Bedrock: `take` makes a world of Java's form out of the folder (or the
//! `.mcworld` file) of a Bedrock world. That one is only read. The new one is written beside its place and gets
//! its name when it is done, so that half a world is never there.

mod chunks;
pub mod export;
mod land;
mod level;
mod leveldb;
mod people;
pub mod shell;
#[cfg(test)]
mod tests;
mod unzip;

pub use people::claim;

use chunks::Job;
use land::{Sections, Spot, tag};
use leveldb::{Cache, Db};
use parking_lot::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};
use uuid::Uuid;

/// What was taken over and what was not.
#[derive(Default, Debug)]
pub struct News {
    pub chunks: u64,
    pub entities: u64,
    pub players: u64,
    pub maps: u64,
    /// Blocks and mobs that Java does not have.
    pub unknown: BTreeMap<String, u64>,
    pub left: BTreeMap<String, u64>,
    pub biomes: BTreeMap<i32, u64>,
    /// Parts of chunks that could not be read, and those written before 2018.
    pub broken: u64,
    pub too_old: u64,
    /// Chunks that Bedrock had only begun.
    pub unfinished: u64,
    pub remarks: Vec<String>,
}

impl News {
    fn add(&mut self, o: News) {
        self.chunks += o.chunks;
        self.entities += o.entities;
        self.broken += o.broken;
        self.too_old += o.too_old;
        o.unknown.into_iter().for_each(|(k, n)| *self.unknown.entry(k).or_default() += n);
        o.left.into_iter().for_each(|(k, n)| *self.left.entry(k).or_default() += n);
        o.biomes.into_iter().for_each(|(k, n)| *self.biomes.entry(k).or_default() += n);
        self.remarks.extend(o.remarks);
    }

    /// The same for people.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!("{} chunks, {} mobs and other things, {} players and {} maps are taken over.", self.chunks, self.entities, self.players, self.maps)];
        let list = most_of;
        if !self.unknown.is_empty() {
            out.push(format!("Blocks Java does not have are air now: {}.", list(&self.unknown)));
        }
        if !self.left.is_empty() {
            out.push(format!("Java does not have these mobs and things, they stayed behind: {}.", list(&self.left)));
        }
        if self.unfinished > 0 {
            out.push(format!("{} chunks that Bedrock had only begun are left out: they are made anew.", self.unfinished));
        }
        if self.too_old > 0 {
            out.push(format!("{} parts of chunks were written by a Bedrock from before 2018 and are empty now. Open the world in today's game, go to those places, and take it over again.", self.too_old));
        }
        if self.broken > 0 {
            out.push(format!("{} parts of chunks are damaged and are empty now.", self.broken));
        }
        out.extend(self.remarks.iter().cloned());
        out
    }
}

/// What there is most of, by name.
fn most_of(all: &BTreeMap<String, u64>) -> String {
    let mut all: Vec<_> = all.iter().collect();
    all.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    let more = if all.len() > 20 { format!(" and {} more kinds", all.len() - 20) } else { String::new() };
    all.iter().take(20).map(|(k, n)| format!("{k} ({n})")).collect::<Vec<_>>().join(", ") + &more
}

/// Whether the world in `dir` is one of Bedrock's.
pub fn is_bedrock(dir: &Path) -> bool {
    dir.join("db/CURRENT").is_file() && dir.join("level.dat").is_file()
}

/// What stands in the way when it is there.
fn exists(what: String) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, what)
}

/// Our own mark in a folder that holds half a world.
const HALF: &str = "flint-is-taking-a-world-over";

/// An empty folder for what is not done yet; one that a server that was stopped left is cleared.
fn workshop(dir: &Path) -> io::Result<()> {
    if dir.exists() {
        if !dir.join(HALF).is_file() {
            return Err(exists(format!("{} is in the way: move it elsewhere first", dir.display())));
        }
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(HALF), "Flint was making a world out of a Bedrock world here and was stopped. This folder can go.\n")
}

fn beside(p: &Path, more: &str) -> PathBuf {
    let mut name = p.file_name().unwrap_or_default().to_os_string();
    name.push(more);
    p.with_file_name(name)
}

/// The world's folder in what was unpacked: some have it inside of another.
fn find(dir: &Path, deep: u32) -> Option<PathBuf> {
    if is_bedrock(dir) {
        return Some(dir.into());
    }
    let mut inside: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|f| f.path()).filter(|p| p.is_dir()).collect();
    inside.sort();
    (deep > 0).then(|| inside.iter().find_map(|d| find(d, deep - 1))).flatten()
}

/// The files of the database and when they were written: whether somebody plays there meanwhile.
fn state(db: &Path) -> io::Result<Vec<(std::ffi::OsString, u64, Option<SystemTime>)>> {
    let mut all = Vec::new();
    for f in std::fs::read_dir(db)? {
        let f = f?;
        // (The file itself is asked: Windows' list of a folder may still tell of a while ago. When a folder
        // was written it tells late as well, and what is in it is looked at.)
        let m = std::fs::metadata(f.path())?;
        all.push((f.file_name(), if m.is_dir() { 0 } else { m.len() }, m.modified().ok().filter(|_| !m.is_dir())));
    }
    all.sort();
    Ok(all)
}

/// Makes the world `to` out of the Bedrock world `from`. `owner`: who played it alone.
pub fn take(from: &Path, to: &Path, owner: Option<&str>) -> io::Result<News> {
    let bare = |p: &Path| std::fs::read_dir(p).map_or(!p.exists(), |mut l| l.next().is_none());
    if !bare(to) {
        return Err(exists(format!("{} is there already. Name another folder for the new world, or move that one elsewhere first", to.display())));
    }
    let (half, unpacked) = (beside(to, "_half"), beside(to, "_unpacked"));
    let result = (|| {
        let source = if from.is_file() {
            log::info!("Unpacking {}", from.display());
            workshop(&unpacked)?;
            unzip::unpack(from, &unpacked).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", from.display())))?;
            find(&unpacked, 2)
        } else {
            find(from, 0)
        };
        let source = source.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("There is no Bedrock world in {} (one has a level.dat and a folder db)", from.display())))?;
        workshop(&half)?;
        let news = convert(&source, &half, to, owner)?;
        std::fs::remove_file(half.join(HALF))?;
        if to.exists() {
            std::fs::remove_dir(to)?;
        }
        std::fs::rename(&half, to)?;
        Ok(news)
    })();
    for dir in [&unpacked, &half] {
        if dir.join(HALF).is_file() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    result
}

/// All that is asked of the keys.
#[derive(Default)]
struct Keys {
    all: HashMap<Spot, Sections>,
    /// Chunks that say how far they are.
    marked: Vec<Spot>,
    players: Vec<Vec<u8>>,
    maps: Vec<i64>,
}

fn convert(source: &Path, half: &Path, to: &Path, owner: Option<&str>) -> io::Result<News> {
    let started = Instant::now();
    let folder = source.join("db");
    let before = state(&folder)?;
    let told = level::read(source)?;
    let mut remarks = Vec::new();
    let db = Db::read(&folder, &mut |n| remarks.push(n))?;
    let news = Mutex::new(News { remarks, ..News::default() });
    let keys: Vec<Mutex<Keys>> = (0..32).map(|_| Mutex::default()).collect();
    let part = |n: usize| &keys[n % keys.len()];
    let read = |k: &[u8]| {
        if let Some((spot, kind, y)) = Spot::of_key(k) {
            let mut keys = part((spot.x ^ spot.z.wrapping_mul(7)) as usize & 31).lock();
            match (kind, y) {
                (tag::BLOCKS, Some(y)) => *keys.all.entry(spot).or_default() |= land::sections_of(y),
                (tag::VERSION | tag::VERSION_BEFORE | tag::LEGACY_TERRAIN, _) => drop(keys.all.entry(spot).or_default()),
                (tag::FINALIZED, _) => keys.marked.push(spot),
                _ => {}
            }
        } else if k.starts_with(b"player_") || k == people::ALONE {
            part(0).lock().players.push(k.to_vec());
        } else if let Some(id) = k.strip_prefix(b"map_").and_then(|n| std::str::from_utf8(n).ok()?.parse().ok()) {
            part(0).lock().maps.push(id);
        }
    };
    db.each_key(&read, &|n| news.lock().remarks.push(n));
    let mut keys = keys.into_iter().map(Mutex::into_inner).fold(Keys::default(), |mut all, k| {
        all.all.extend(k.all);
        all.marked.extend(k.marked);
        all.players.extend(k.players);
        all.maps.extend(k.maps);
        all
    });
    // What Bedrock had only begun has no trees yet and no ores.
    let mut cache = Cache::default();
    keys.marked.sort_unstable();
    keys.marked.dedup();
    for spot in &keys.marked {
        if db.get(&spot.key(tag::FINALIZED), &mut cache).ok().flatten().is_some_and(|v| v.starts_with(&[1])) && keys.all.remove(spot).is_some() {
            news.lock().unfinished += 1;
        }
    }
    drop(cache);
    let name = told.str("LevelName").map(str::to_string).filter(|n| !n.is_empty());
    let name = name.or_else(|| std::fs::read_to_string(source.join("levelname.txt")).ok().map(|n| n.trim().to_string())).unwrap_or_else(|| "world".into());
    log::info!("Making a world of Java's form out of the Bedrock world {name:?}: {} chunks", keys.all.len());

    let options = level::options(&told, &mut news.lock().remarks);
    super::begin(half, &options, false)?;
    level::write(half, &told, &name)?;
    let maps = people::maps(&db, &mut keys.maps, half)?;
    news.lock().maps = maps.len() as u64;
    keys.players.sort();
    keys.players.dedup();
    let mut persons = people::all(&db, &keys.players);
    let known = owner.and_then(known);
    persons.iter_mut().filter(|p| p.who.is_none()).for_each(|p| p.who = known);
    // (One who played alone and has been here as well: what they had alone is the newer.)
    persons.sort_by_key(|p| p.who.is_some() && p.who == known);
    for p in &persons {
        let c = people::java(&p.told, p.who, &maps, level::mode(&told));
        match p.who {
            Some(who) => crate::game::player::write_file(&crate::game::player::data_path(half, &who), &c)?,
            None => {
                people::keep(half, c, owner)?;
                news.lock().remarks.push(match owner {
                    Some(name) => format!("{name} has never been on this server: they get what they had when they join."),
                    None => "Who played this world alone has no name in it: the first operator who joins and was never here gets their place, their things and their bed. (Or say who it is: --owner <name>.)".into(),
                });
            }
        }
        news.lock().players += 1;
    }
    let players = persons.iter().filter_map(|p| Some((p.id?, p.who?))).collect::<HashMap<i64, Uuid>>();
    let job = Job {
        db,
        all: keys.all,
        to: half.into(),
        players,
        maps,
        grows: level::grows(&told),
        news,
        blocks: Default::default(),
        done: Default::default(),
        said: Mutex::new(Instant::now()),
    };
    job.run()?;
    level::spawn(half, &told, |x, z| job.ground(x, z))?;
    if state(&folder)? != before {
        return Err(io::Error::new(io::ErrorKind::ResourceBusy, format!("Somebody has {} open and changed it meanwhile. Close the game or stop the server that uses it, and try again", source.display())));
    }
    let news = job.news.into_inner();
    log::info!("The new world is in {} ({:.1} s)", to.display(), started.elapsed().as_secs_f32());
    Ok(news)
}

/// Who has this name: a UUID, or somebody who has been on this server.
fn known(name: &str) -> Option<Uuid> {
    Uuid::parse_str(name).ok().or_else(|| {
        let all: serde_json::Value = serde_json::from_slice(&std::fs::read("usercache.json").ok()?).ok()?;
        let one = all.as_array()?.iter().find(|p| p.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case(name)))?;
        Uuid::parse_str(one.get("uuid")?.as_str()?).ok()
    })
}

