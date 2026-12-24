//! `logs/latest.log` and the older logs beside it, as vanilla keeps them: what the terminal
//! shows stays there when the terminal is gone.
//!
//! A new file begins when the server starts, when a day (UTC) begins and when the file got
//! long. The one before it becomes `logs/<day>-<number>.log.gz`, and the oldest of those go
//! when all of them take more room than they may.
//!
//! One process looks after the files: the one that holds `logs/.lock`. Others write into
//! `latest.log` as well: the old and the new process of a live update, and a second server
//! somebody starts in the same folder by mistake.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;

pub const FOLDER: &str = "logs";
const LATEST: &str = "latest.log";

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// The most room all logs together take, in MB.
    pub max_mb: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { enabled: true, max_mb: 100 }
    }
}

/// This process may look after the files: it runs the server.
static MINE: AtomicBool = AtomicBool::new(false);

/// The server is this process's, or not any more.
pub fn is_mine(mine: bool) {
    MINE.store(mine, Ordering::Release);
}

pub struct Logs {
    dir: PathBuf,
    /// How long `latest.log` may get, and how much room the older ones have.
    most: u64,
    room: u64,
    /// Held by the process that looks after the files, and with it `latest.log`, its length
    /// and the day it is of.
    lock: Option<File>,
    latest: Option<(File, u64, String)>,
    /// The server starts here: what is in `latest.log` is of the one before.
    fresh: bool,
    /// Nothing could be written the last time.
    failed: bool,
}

impl Logs {
    pub fn new(dir: PathBuf, s: &Settings, fresh: bool) -> Logs {
        let all = s.max_mb.max(1) << 20;
        let most = (all / 4).min(16 << 20);
        Logs { dir, most, room: all - most, lock: None, latest: None, fresh, failed: false }
    }

    /// Add lines. An error is told once, until it works again.
    pub fn put(&mut self, text: &str) -> io::Result<()> {
        let r = self.write(text, MINE.load(Ordering::Acquire), &crate::watchdog::utc_now().0);
        let before = std::mem::replace(&mut self.failed, r.is_err());
        if before { Ok(()) } else { r }
    }

    fn write(&mut self, text: &str, mine: bool, day: &str) -> io::Result<()> {
        if !mine {
            (self.latest, self.lock) = (None, None);
        } else if self.lock.is_none() {
            std::fs::create_dir_all(&self.dir)?;
            let lock = OpenOptions::new().create(true).truncate(false).write(true).open(self.dir.join(".lock"))?;
            match lock.try_lock() {
                // (Some network drives know no locks.)
                Ok(()) | Err(TryLockError::Error(_)) => self.lock = Some(lock),
                Err(TryLockError::WouldBlock) => {}
            }
            // (Where another server runs, what is there is not from before this one.)
            if std::mem::take(&mut self.fresh) && self.lock.is_some() {
                self.begin(None)?;
            }
        }
        if text.is_empty() {
            return Ok(());
        }
        let path = self.dir.join(LATEST);
        let open = || OpenOptions::new().create(true).append(true).open(&path);
        if self.lock.is_none() {
            std::fs::create_dir_all(&self.dir)?;
            return open()?.write_all(text.as_bytes());
        }
        if let Some((_, len, of)) = &self.latest
            && (of != day || *len > 0 && len + text.len() as u64 > self.most)
        {
            let of = of.clone();
            self.begin(Some(of))?;
        }
        if self.latest.is_none() {
            let f = open()?;
            let len = f.metadata()?.len();
            self.latest = Some((f, len, day.to_string()));
        }
        let (f, len, _) = self.latest.as_mut().unwrap();
        *len += text.len() as u64;
        f.write_all(text.as_bytes())
    }

    /// Put `latest.log` aside: the next line begins a new one. `day`: the one it is of, if known.
    fn begin(&mut self, day: Option<String>) -> io::Result<()> {
        self.latest = None;
        let path = self.dir.join(LATEST);
        if let Ok(m) = std::fs::metadata(&path)
            && m.len() > 0
        {
            let day = day.unwrap_or_else(|| {
                let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                crate::watchdog::civil(at as i64).0
            });
            let n = older(&self.dir).iter().filter(|o| o.day == day).map(|o| o.number).max().unwrap_or(0) + 1;
            std::fs::rename(&path, self.dir.join(format!("{day}-{n}.log")))?;
        }
        // Beside everything else: packing a long one takes a moment.
        let (dir, room) = (self.dir.clone(), self.room);
        let _ = std::thread::Builder::new().name("log-pack".into()).spawn(move || tidy(&dir, room));
        Ok(())
    }
}

/// A log from before, packed or not yet.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Older {
    day: String,
    number: u32,
    packed: bool,
    path: PathBuf,
    len: u64,
}

/// The older logs, the oldest first. (Nothing else in the folder is ever touched.)
fn older(dir: &Path) -> Vec<Older> {
    let named = |name: &str| {
        let (stem, packed) = match name.strip_suffix(".log.gz") {
            Some(s) => (s, true),
            None => (name.strip_suffix(".log")?, false),
        };
        let (day, number) = stem.rsplit_once('-')?;
        let like_a_day = day.len() == 10 && day.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
        like_a_day.then_some((day.to_string(), number.parse().ok()?, packed))
    };
    let mut all: Vec<Older> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let e = e.ok()?;
            let (day, number, packed) = named(e.file_name().to_str()?)?;
            Some(Older { day, number, packed, path: e.path(), len: e.metadata().ok()?.len() })
        })
        .collect();
    all.sort();
    all
}

/// Pack what is not packed yet, and delete the oldest until the rest fits in `room`.
fn tidy(dir: &Path, room: u64) {
    static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _one = ONE.lock();
    let trim = || {
        let mut all = older(dir);
        let mut sum: u64 = all.iter().map(|o| o.len).sum();
        while sum > room && !all.is_empty() {
            let o = all.remove(0);
            sum -= o.len;
            let _ = std::fs::remove_file(o.path);
        }
        all
    };
    for o in trim().into_iter().filter(|o| !o.packed) {
        // (Where there is no room to pack it, it stays as it is.)
        let packing = dir.join(".packing");
        let done = pack(&o.path, &packing).and_then(|()| std::fs::rename(&packing, o.path.with_extension("log.gz")));
        let _ = std::fs::remove_file(if done.is_ok() { &o.path } else { &packing });
    }
    trim();
}

fn pack(from: &Path, to: &Path) -> io::Result<()> {
    let mut z = flate2::write::GzEncoder::new(File::create(to)?, flate2::Compression::default());
    io::copy(&mut File::open(from)?, &mut z)?;
    z.finish()?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flint-logs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        older(dir).iter().map(|o| o.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    fn latest(dir: &Path) -> String {
        std::fs::read_to_string(dir.join(LATEST)).unwrap_or_default()
    }

    /// Wait for the packing beside.
    fn packed(dir: &Path) -> Vec<String> {
        for _ in 0..1000 {
            if older(dir).iter().all(|o| o.packed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        names(dir)
    }

    #[test]
    fn a_new_file_for_each_start_and_day() {
        let dir = folder("days");
        let s = Settings::default();
        let mut a = Logs::new(dir.clone(), &s, true);
        a.write("one\n", true, "2026-12-23").unwrap();
        a.write("two\n", true, "2026-12-23").unwrap();
        assert_eq!((latest(&dir).as_str(), names(&dir).len()), ("one\ntwo\n", 0));
        a.write("next day\n", true, "2026-12-24").unwrap();
        assert_eq!(latest(&dir), "next day\n");
        assert_eq!(packed(&dir), ["2026-12-23-1.log.gz"]);
        let mut text = String::new();
        flate2::read::GzDecoder::new(File::open(dir.join("2026-12-23-1.log.gz")).unwrap()).read_to_string(&mut text).unwrap();
        assert_eq!(text, "one\ntwo\n");

        // Another server in the same folder, by mistake: it takes nothing away.
        let mut b = Logs::new(dir.clone(), &s, true);
        b.write("me too\n", true, "2026-12-24").unwrap();
        a.write("still here\n", true, "2026-12-24").unwrap();
        assert_eq!(latest(&dir), "next day\nme too\nstill here\n");
        drop(b);

        // A live update: the new process writes along, then the files are its own.
        let mut new = Logs::new(dir.clone(), &s, false);
        new.write("loading\n", false, "2026-12-24").unwrap();
        a.write("", false, "2026-12-24").unwrap();
        new.write("took over\n", true, "2026-12-24").unwrap();
        assert!(new.lock.is_some());
        a.write("relaying\n", false, "2026-12-24").unwrap();
        assert!(latest(&dir).ends_with("still here\nloading\ntook over\nrelaying\n"));
        new.write("later\n", true, "2026-12-25").unwrap();
        a.write("left\n", false, "2026-12-25").unwrap();
        assert_eq!(latest(&dir), "later\nleft\n");
        drop((a, new));

        // The next start puts the last file aside, whatever day it is.
        Logs::new(dir.clone(), &s, true).write("again\n", true, "2026-12-25").unwrap();
        assert_eq!(latest(&dir), "again\n");
        assert_eq!(packed(&dir).len(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn logs_take_only_so_much_room() {
        let dir = folder("room");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.log"), "somebody's own").unwrap();
        std::fs::write(dir.join("2026-12-01-x.log.gz"), "and this").unwrap();
        let mut l = Logs::new(dir.clone(), &Settings { enabled: true, max_mb: 1 }, true);
        // Lines that do not pack well.
        let mut seed = 1u64;
        let mut noise = || {
            (0..64 << 10).map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (b'!' + (seed >> 40) as u8 % 90) as char
            }).collect::<String>()
        };
        for _ in 0..40 {
            l.write(&noise(), true, "2026-12-24").unwrap();
            assert!(std::fs::metadata(dir.join(LATEST)).unwrap().len() <= 256 << 10);
        }
        packed(&dir);
        tidy(&dir, l.room);
        let left = older(&dir);
        assert!(left.iter().map(|o| o.len).sum::<u64>() <= 768 << 10);
        // The newest stay.
        assert_eq!(left.last().unwrap().number, 9);
        assert!(left.len() >= 2 && left[0].number > 1, "{left:?}");
        assert!(dir.join("notes.log").exists() && dir.join("2026-12-01-x.log.gz").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_told_once() {
        let dir = folder("file");
        std::fs::write(&dir, "a file where the folder should be").unwrap();
        let mut l = Logs::new(dir.clone(), &Settings::default(), true);
        assert!(l.put("a\n").is_err());
        assert!(l.put("b\n").is_ok());
        std::fs::remove_file(&dir).unwrap();
        assert!(l.put("c\n").is_ok());
        assert_eq!(latest(&dir), "c\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
