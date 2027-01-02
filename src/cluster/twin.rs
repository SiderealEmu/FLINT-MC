//! The machine that stands in for the lead (`[link] stands_in` in a helper's settings).
//!
//! It has a copy of the whole world on its own disk. First it gets all there is, and from then on hears of
//! everything that is saved, moment for moment, as the lead does from its helpers. When the lead is gone, and the
//! doors say so as well, it starts again as the lead of its copy.

use super::keeper::{Cut, Keeper, is_late};
use super::owners::Machine;
use super::shelf::{Batch, Shelf};
use super::words::{Down, Out};
use crate::config::Config;
use crate::replay::codec::Bytes;
use crate::world::region::{Raw, RegionStore};
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// So many chunks go over at once at first,
const AT_ONCE: usize = 64;
/// and so many such parts are on their way at most.
const PARTS: u32 = 4;
/// Who does not say for so long that a part has come has other worries.
const PATIENCE: Duration = Duration::from_secs(60);

/// What the one that stands in is told. Files are those in the world's folder (`world/..`) and the server's
/// (`server/..`).
#[derive(Serialize, Deserialize)]
pub enum Copy {
    /// What there was when it came. What it has heard since is newer.
    Old { folder: String, chunks: Vec<((i32, i32), (u8, Bytes))> },
    OldFile { path: String, data: Bytes },
    /// That was all.
    All,
    Chunk { folder: String, at: (i32, i32), kind: u8, data: Bytes, late: bool },
    File { path: String, data: Bytes, late: bool },
    Moment,
    Whole,
}

/// The lead's end.
pub struct Twin {
    pub machine: Machine,
    out: Out<Down>,
    cut: Cut,
    /// Whether a moment is on its way. Locked while a helper's goes over, which is not to be torn apart.
    under_way: Mutex<bool>,
    parts: (Mutex<u32>, Condvar),
    /// It has everything.
    pub ready: AtomicBool,
    /// It is gone.
    pub gone: AtomicBool,
}

impl Twin {
    pub fn new(machine: Machine, out: Out<Down>) -> Twin {
        Twin { machine, out, cut: Cut::default(), under_way: Mutex::new(false), parts: Default::default(), ready: AtomicBool::new(false), gone: AtomicBool::new(false) }
    }

    fn say(&self, c: Copy) {
        let _ = self.out.send(Down::Copy(c));
    }

    /// What a helper had at one moment.
    pub fn batch(&self, b: &Batch) {
        let late = self.under_way.lock();
        for (folder, all) in &b.chunks {
            for (at, (kind, data)) in all {
                self.say(Copy::Chunk { folder: folder.clone(), at: *at, kind: *kind, data: data.clone(), late: *late });
            }
        }
        for (path, data) in &b.files {
            self.say(Copy::File { path: format!("world/{path}"), data: data.clone(), late: *late });
        }
    }

    /// A small file has been written. Its path is that in the copy.
    pub fn put(&self, path: String, bytes: &[u8]) {
        let late = path.strip_prefix("world/").is_some_and(|p| is_late(p, &self.cut));
        self.say(Copy::File { path, data: Bytes(bytes.to_vec()), late });
    }

    /// A part has come.
    pub fn came(&self) {
        let mut n = self.parts.0.lock();
        *n = n.saturating_sub(1);
        self.parts.1.notify_all();
    }

    /// Waits until there is room for another part. False: nobody is there any more.
    fn room(&self) -> bool {
        let till = Instant::now() + PATIENCE;
        let mut n = self.parts.0.lock();
        while *n >= PARTS {
            if self.gone.load(Ordering::Acquire) || self.parts.1.wait_until(&mut n, (Instant::now() + Duration::from_millis(200)).min(till)).timed_out() && Instant::now() >= till {
                return false;
            }
        }
        *n += 1;
        !self.gone.load(Ordering::Acquire)
    }

    /// Everything there is on the lead's disk goes over. Takes as long as it takes.
    pub fn all(&self, world: &Path, lists: Vec<(String, Vec<u8>)>, store: impl Fn(&str) -> Result<Arc<Mutex<RegionStore>>>) -> Result<(usize, u64)> {
        let found = crate::backup::take::find(world)?;
        let none = || Error::new(ErrorKind::BrokenPipe, "nobody is there any more");
        let (mut n, mut bytes) = (0, 0);
        for (name, data) in lists {
            self.say(Copy::OldFile { path: format!("server/{name}"), data: Bytes(data) });
        }
        for path in found.files {
            // (It may have gone since.)
            let Ok(data) = crate::files::read(&crate::backup::take::within(world, &path)) else { continue };
            if !self.room() {
                return Err(none());
            }
            bytes += data.len() as u64;
            self.say(Copy::OldFile { path: format!("world/{path}"), data: Bytes(data) });
        }
        for folder in found.dirs {
            let Ok(store) = store(&folder) else { continue };
            let regions = store.lock().regions();
            for (rx, rz) in regions {
                let all = store.lock().chunks(rx, rz);
                for part in all.chunks(AT_ONCE) {
                    if !self.room() {
                        return Err(none());
                    }
                    let mut s = store.lock();
                    let read = |&(x, z): &(i32, i32)| {
                        let r = s.read_raw(x, z).inspect_err(|e| log::warn!("The chunk {x} {z} in {folder} cannot be read, and is not in the copy: {e}")).ok()??;
                        Some(((x, z), (r.parts().0, Bytes(r.parts().1.to_vec()))))
                    };
                    let chunks: Vec<_> = part.iter().filter_map(read).collect();
                    // (Before anybody can write something newer.)
                    n += chunks.len();
                    bytes += chunks.iter().map(|c| c.1.1.0.len() as u64).sum::<u64>();
                    self.say(Copy::Old { folder: folder.clone(), chunks });
                }
            }
        }
        self.say(Copy::All);
        Ok((n, bytes))
    }
}

impl Keeper for Twin {
    fn cut(&self) -> &Cut {
        &self.cut
    }
    fn chunk(&self, folder: &str, at: (i32, i32), raw: &Raw, late: bool) {
        let (kind, data) = raw.parts();
        self.say(Copy::Chunk { folder: folder.into(), at, kind, data: Bytes(data.to_vec()), late });
    }
    fn file(&self, path: &str, bytes: &[u8], late: bool) {
        self.say(Copy::File { path: format!("world/{path}"), data: Bytes(bytes.to_vec()), late });
    }
    fn moment(&self) {
        *self.under_way.lock() = true;
        self.say(Copy::Moment);
    }
    fn whole(&self) {
        let mut u = self.under_way.lock();
        self.say(Copy::Whole);
        *u = false;
    }
}

/// Where the copy is.
pub fn folder() -> PathBuf {
    PathBuf::from("stands-in")
}

/// A file in it that says that it is one.
pub const OURS: &str = "a-copy-of-the-lead.txt";

/// In it: this machine has taken over, and the copy is the world now.
const LEADS: &str = "leads.json";
/// The lead's settings.
const SETTINGS: &str = "flint.toml";

#[derive(Serialize, Deserialize)]
struct Leads {
    /// Where doors and helpers come.
    bind: String,
}

/// What this world's settings say, if this machine has taken over. (Its own file is only about the machine.)
pub static SETTINGS_OF_COPY: OnceLock<String> = OnceLock::new();

/// This machine is the lead from its next start on.
pub fn takes_over(dir: &Path, bind: String) -> Result<()> {
    put(&dir.join(LEADS), &serde_json::to_vec(&Leads { bind })?)
}

/// Whether it has taken over, and the settings to go on with.
pub fn goes_on(dir: &Path, own: &Config) -> std::result::Result<Option<Config>, String> {
    let Ok(b) = std::fs::read(dir.join(LEADS)) else { return Ok(None) };
    let l: Leads = serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", dir.join(LEADS).display()))?;
    let text = std::fs::read_to_string(dir.join(SETTINGS)).map_err(|e| format!("{}: {e}", dir.join(SETTINGS).display()))?;
    let mut cfg = Config::parse(&text)?;
    let _ = SETTINGS_OF_COPY.set(text);
    cfg.world = dir.join("world").to_string_lossy().into_owned();
    // (Everybody comes through doors, and what has a password has it in the other machine's settings.)
    (cfg.java.enabled, cfg.bedrock.enabled) = (false, false);
    (cfg.rcon.enabled, cfg.enable_query, cfg.management_server_enabled, cfg.plugins.enabled) = (false, false, false, false);
    cfg.its_own(own);
    (cfg.link.bind, cfg.link.machines) = (l.bind, true);
    Ok(Some(cfg))
}

/// The other end: the copy.
pub struct StandIn {
    dir: PathBuf,
    shelf: Shelf,
    stores: BTreeMap<String, RegionStore>,
    /// All that was there at first has come,
    all: bool,
    /// and a whole moment after that.
    pub whole: bool,
}

/// Nobody can have it write somewhere else.
fn is_plain(path: &str) -> bool {
    !path.split('/').any(|n| n.is_empty() || n == "." || n == ".." || n.contains(['\\', ':']))
}

impl StandIn {
    /// An empty copy in this folder.
    pub fn new(dir: &Path, settings: &str) -> Result<StandIn> {
        if dir.exists() {
            if !dir.join(OURS).exists() {
                return Err(Error::new(ErrorKind::AlreadyExists, format!("{} is in the way: it is no copy of a lead's world", dir.display())));
            }
            if dir.join(LEADS).exists() {
                return Err(Error::new(ErrorKind::AlreadyExists, format!("{} has the world that this machine went on with", dir.display())));
            }
            std::fs::remove_dir_all(dir)?;
        }
        std::fs::create_dir_all(dir.join("world"))?;
        std::fs::create_dir_all(dir.join("server"))?;
        std::fs::write(dir.join(OURS), "The world in this folder is a copy, and is made anew at the next start, unless this machine has taken over.\n")?;
        std::fs::write(dir.join(SETTINGS), settings)?;
        Ok(StandIn { dir: dir.into(), shelf: Shelf::default(), stores: BTreeMap::new(), all: false, whole: false })
    }

    fn store<'a>(stores: &'a mut BTreeMap<String, RegionStore>, dir: &Path, folder: &str) -> &'a mut RegionStore {
        stores.entry(folder.into()).or_insert_with(|| RegionStore::new(dir.join("world").join(folder)))
    }

    /// All of it is in the files.
    pub fn flush(&mut self) -> Result<()> {
        self.stores.values_mut().try_for_each(|s| s.flush())
    }

    /// Returns whether the copy has just become whole.
    pub fn hears(&mut self, c: Copy) -> Result<bool> {
        let fits = match &c {
            Copy::Old { folder, .. } | Copy::Chunk { folder, .. } => is_plain(folder),
            Copy::OldFile { path, .. } | Copy::File { path, .. } => is_plain(path) && (path.starts_with("world/") || path.starts_with("server/")),
            _ => true,
        };
        if !fits {
            return Err(Error::new(ErrorKind::InvalidInput, "the lead sent something that belongs nowhere"));
        }
        match c {
            Copy::Old { folder, chunks } => {
                let s = Self::store(&mut self.stores, &self.dir, &folder);
                for (at, (kind, data)) in chunks {
                    if self.shelf.chunk(&folder, at).is_none() && !s.has(at.0, at.1) {
                        s.write_raw(at.0, at.1, Raw::of(kind, data.0, 0))?;
                    }
                }
            }
            Copy::OldFile { path, data } => {
                let to = self.dir.join(&path);
                if self.shelf.file(&path).is_none() && !to.exists() {
                    put(&to, &data.0)?;
                }
            }
            Copy::All => self.all = true,
            Copy::Chunk { folder, at, kind, data, late } => self.shelf.put_chunk(late, folder, at, (kind, data)),
            Copy::File { path, data, late } => self.shelf.put_file(late, path, data),
            Copy::Moment => self.shelf.begins(),
            Copy::Whole => {
                let (stores, dir) = (&mut self.stores, &self.dir);
                let mut done = Ok(());
                self.shelf.whole(|b| done = keep(stores, dir, b));
                done?;
                return Ok(self.all && !std::mem::replace(&mut self.whole, self.all));
            }
        }
        Ok(false)
    }
}

fn keep(stores: &mut BTreeMap<String, RegionStore>, dir: &Path, b: Batch) -> Result<()> {
    for (folder, all) in b.chunks {
        let s = StandIn::store(stores, dir, &folder);
        for (at, (kind, data)) in all {
            s.write_raw(at.0, at.1, Raw::of(kind, data.0, 0))?;
        }
    }
    b.files.into_iter().try_for_each(|(path, data)| put(&dir.join(path), &data.0))
}

fn put(to: &Path, data: &[u8]) -> Result<()> {
    to.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    // (Whole or not at all: this machine may be cut off as well.)
    let mut beside = to.as_os_str().to_owned();
    beside.push(".new");
    std::fs::write(&beside, data)?;
    std::fs::rename(&beside, to)
}

/// What a lead had to say of its stand-in before it stopped, in its world's folder: whoever starts it again has to
/// know whether the world goes on there.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Successor {
    /// Where doors get to it.
    pub address: String,
}

/// Before this machine goes on with its world: another one may have gone on with it meanwhile.
pub fn at_start(cfg: &Config) -> std::result::Result<(), String> {
    let world = Path::new(&cfg.world);
    let Some(s) = Successor::read(world) else { return Ok(()) };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    match rt.block_on(crate::link::program::leads(&s.address, &cfg.link.secret)) {
        Some(true) => Err(format!("The machine at {0} went on with this world when this one was gone, and it is newer there: this one does not start with the old one. To help there: flint --join {0}", s.address)),
        // (Only helping it could not know anything newer.)
        Some(false) => {
            Successor::forget(world);
            Ok(())
        }
        None => {
            log::warn!("A machine at {} stood in for this one, and does not answer now. If it went on with the world, the world is newer there (its folder stands-in), and that one is to be started instead. If it did not, delete {} in this world's folder, or let another machine stand in", s.address, SUCCESSOR);
            Ok(())
        }
    }
}

/// In the world's folder.
pub const SUCCESSOR: &str = "stand-in.json";

impl Successor {
    pub fn read(world: &Path) -> Option<Successor> {
        serde_json::from_slice(&std::fs::read(world.join(SUCCESSOR)).ok()?).ok()
    }

    pub fn write(&self, world: &Path) {
        let b = serde_json::to_vec(self).expect("it is plain text");
        if let Err(e) = put(&world.join(SUCCESSOR), &b) {
            log::error!("{SUCCESSOR} could not be written: {e}");
        }
    }

    pub fn forget(world: &Path) {
        let _ = std::fs::remove_file(world.join(SUCCESSOR));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(s: &str) -> Raw {
        Raw::of(3, s.as_bytes().to_vec(), 0)
    }

    fn on_disk(dir: &Path, at: (i32, i32)) -> Option<String> {
        let r = RegionStore::new(dir.join("world/region")).read_raw(at.0, at.1).unwrap()?;
        Some(String::from_utf8(r.parts().1.to_vec()).unwrap())
    }

    /// What was there comes first and never over something newer, and only whole moments are on the disk.
    #[test]
    fn a_copy_is_as_at_one_moment() {
        let dir = std::env::temp_dir().join(format!("flint-twin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (here, there) = (dir.join("lead"), dir.join("copy"));
        std::fs::create_dir_all(here.join("players/data")).unwrap();
        std::fs::write(here.join("level.dat"), "level 1").unwrap();
        std::fs::write(here.join("players/data/a.dat"), "a 1").unwrap();
        let store = Arc::new(Mutex::new(RegionStore::new(here.join("region"))));
        for at in [(0, 0), (1, 0), (40, 2)] {
            store.lock().write_raw(at.0, at.1, chunk("old")).unwrap();
        }
        store.lock().flush().unwrap();

        let (out, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let t = Twin::new(1, out);
        // (Changed while the rest is on its way.)
        t.chunk("region", (1, 0), &chunk("new"), false);
        t.file("players/data/a.dat", b"a 2", false);
        t.all(&here, vec![("ops.json".into(), b"[]".to_vec())], |f| {
            assert_eq!(f, "region");
            Ok(store.clone())
        })
        .unwrap();

        let mut copy = StandIn::new(&there, "").unwrap();
        let mut hear = |copy: &mut StandIn| {
            let mut whole = false;
            while let Ok(Down::Copy(c)) = heard.try_recv() {
                whole |= copy.hears(c).unwrap();
            }
            copy.flush().unwrap();
            whole
        };
        let file = |f: &str| std::fs::read_to_string(there.join(f)).ok();
        assert!(!hear(&mut copy), "without a whole moment it is nothing yet");
        assert_eq!((on_disk(&there, (0, 0)).as_deref(), on_disk(&there, (1, 0))), (Some("old"), None));
        assert_eq!((file("server/ops.json").as_deref(), file("world/level.dat").as_deref()), (Some("[]"), Some("level 1")));

        t.moment();
        t.chunk("region", (0, 0), &chunk("moment"), false);
        t.file("players/data/a.dat", b"a 3", true);
        assert!(!hear(&mut copy) && on_disk(&there, (0, 0)).as_deref() == Some("old"), "half a moment shows nowhere");
        t.whole();
        assert!(hear(&mut copy), "now it has all");
        assert_eq!(on_disk(&there, (0, 0)).as_deref(), Some("moment"));
        assert_eq!(on_disk(&there, (1, 0)).as_deref(), Some("new"));
        assert_eq!(on_disk(&there, (40, 2)).as_deref(), Some("old"));
        assert_eq!(file("world/players/data/a.dat").as_deref(), Some("a 2"), "what is newer waits for the next moment");
        t.moment();
        t.whole();
        assert!(!hear(&mut copy), "that is said once");
        assert_eq!(file("world/players/data/a.dat").as_deref(), Some("a 3"));

        // It can only be made anew while it is a copy.
        drop(copy);
        drop(StandIn::new(&there, "motd = \"of the lead\"").unwrap());
        takes_over(&there, "0.0.0.0:4000".into()).unwrap();
        assert!(StandIn::new(&there, "").is_err());
        let cfg = goes_on(&there, &Config::default()).unwrap().unwrap();
        assert_eq!((cfg.motd.as_str(), cfg.link.bind.as_str(), cfg.link.machines, cfg.java.enabled), ("of the lead", "0.0.0.0:4000", true, false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_is_written_elsewhere() {
        assert!(is_plain("world/players/data/a.dat"));
        for p in ["../x", "world/../../x", "/etc/x", "world//x", "world/a\\b", "c:/x", ""] {
            assert!(!is_plain(p), "{p}");
        }
    }
}
