//! `live-updates.log` next to `flint.toml`: what came of each live update, and why one did
//! not happen. The terminal says it too, but a terminal gets closed, and a script that asks
//! for updates never sees it.
//!
//! Both processes write to it. What the new one says goes wrong before it took over is in
//! there as well, and the old one reads its reason back from there: all it could tell by
//! itself is the exit status.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub const FILE: &str = "live-updates.log";
/// When the file gets longer than this, only its newer half stays.
const MOST: u64 = 256 << 10;

/// This process is taking over and has not got there yet: its errors go into the file.
static LISTENS: AtomicBool = AtomicBool::new(false);

static SPARE: parking_lot::Mutex<Option<std::fs::File>> = parking_lot::Mutex::new(None);

/// From now on write down what goes wrong in this process, until `taken_over`.
pub fn listen() {
    LISTENS.store(true, Ordering::Release);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        error(&p.to_string());
        usual(p);
    }));
}

pub fn taken_over() {
    LISTENS.store(false, Ordering::Release);
}

/// An error the logger tells.
pub fn error(text: &str) {
    if LISTENS.load(Ordering::Acquire) {
        note(text);
    }
}

/// Add an entry. (Nothing depends on the file: where it cannot be written, there is none.)
pub fn note(text: &str) {
    if add(Path::new(FILE), text).is_err() && SPARE.lock().take().is_some() {
        // Perhaps no file can be opened any more: that is what the one kept for this is for.
        let _ = add(Path::new(FILE), text);
        keep_spare();
    }
}

/// The server was told to stop. Written down where updates were asked for before: whoever looks
/// for what became of one also sees why no server runs any more.
pub fn note_stop(by: &str) {
    if Path::new(FILE).exists() {
        note(&format!("The server stops: told to by {by}"));
    }
}

/// Keep a file open that `note` can do without, in case there are too many to open another.
pub fn keep_spare() {
    *SPARE.lock() = std::fs::File::open(".").ok();
}

/// How long the file is, for `said_since`; cut it before if it got too long.
pub fn mark() -> u64 {
    mark_in(Path::new(FILE))
}

/// The last thing a process wrote down since `mark`.
pub fn said_since(mark: u64, pid: u32) -> Option<String> {
    said_in(Path::new(FILE), mark, pid)
}

fn add(path: &Path, text: &str) -> std::io::Result<()> {
    let (date, time) = crate::watchdog::utc_now();
    // One entry, one line, one write: two processes may be at it.
    let text = text.trim().replace("\r\n", "\n").replace('\n', " | ");
    let line = format!("{date} {time} UTC [{}] {text}\n", std::process::id());
    std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(line.as_bytes())
}

fn mark_in(path: &Path) -> u64 {
    let len = std::fs::metadata(path).map_or(0, |m| m.len());
    if len <= MOST {
        return len;
    }
    let Ok(all) = std::fs::read(path) else { return len };
    let half = &all[all.len() - (MOST / 2) as usize..];
    let kept = half.iter().position(|&b| b == b'\n').map_or(&[][..], |at| &half[at + 1..]);
    if std::fs::write(path, kept).is_ok() { kept.len() as u64 } else { len }
}

fn said_in(path: &Path, mark: u64, pid: u32) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(mark)).ok()?;
    let mut new = Vec::new();
    f.take(MOST).read_to_end(&mut new).ok()?;
    let by = format!(" UTC [{pid}] ");
    String::from_utf8_lossy(&new).lines().rev().find_map(|l| Some(l.split_once(&by)?.1.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_tells_who_said_what_and_stays_short() {
        let path = std::env::temp_dir().join(format!("flint-journal-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let me = std::process::id();
        assert_eq!((mark_in(&path), said_in(&path, 0, me)), (0, None));
        add(&path, "first").unwrap();
        let from = mark_in(&path);
        assert_eq!(said_in(&path, from, me), None);
        add(&path, "broken:\n> here\n").unwrap();
        assert_eq!(said_in(&path, from, me).as_deref(), Some("broken: | > here"));
        assert_eq!(said_in(&path, from, me + 1), None);

        for i in 0..4000 {
            add(&path, &format!("{i} {}", "x".repeat(60))).unwrap();
        }
        let len = mark_in(&path);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(len, text.len() as u64);
        assert!(len < MOST && len > MOST / 3, "{len}");
        assert!(text.starts_with("20") && text.lines().last().unwrap().contains("] 3999 "));
        std::fs::remove_file(&path).unwrap();
    }
}
