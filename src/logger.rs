//! A tiny logger (no extra dependencies): what it is told goes to stderr and into a file
//! (`logfile`). `FLINT_LOG=debug` for verbose output.

use std::io::Write;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::{Condvar, Mutex};

use crate::logfile;

struct Logger(log::LevelFilter);

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        // (What puts plugins for an older API together would tell of every step.)
        let most = if m.target().starts_with("wasm_compose") { self.0.min(log::LevelFilter::Warn) } else { self.0 };
        m.level() <= most
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        if r.level() == log::Level::Error {
            crate::upgrade::journal::error(&r.args().to_string());
        }
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
        // One write per line: stderr is unbuffered, and during a live update the old and
        // the new process share the terminal, so a line written in pieces would mix with
        // the other process's lines.
        put(format!("[{h:02}:{m:02}:{s:02} {}] {}\n", r.level(), r.args()), r.level() == log::Level::Error);
        if let Some(kept) = &mut *KEPT.lock() {
            kept.push((r.level(), r.args().to_string()));
        }
    }
    fn flush(&self) {}
}

/// Lines on their way somewhere. A thread of its own writes them, because a write can take for
/// ever: when the terminal is held (Ctrl+S), when nothing reads any more what it is piped into,
/// or when a disk does not answer. The server must not wait for that.
struct Lines {
    state: Mutex<State>,
    more: Condvar,
    out: Condvar,
}

/// The terminal. Whoever logs waits for the line to be out, so that none is missing when the
/// process ends; but only for a moment, and not again until all is out.
static SCREEN: Lines = Lines::new();

/// The file. Only errors are waited for: the process may end right after one. The others are
/// out at the latest when it ends as it should (`finish`).
static FILE: Lines = Lines::new();

struct State {
    waiting: Vec<String>,
    /// Their length.
    bytes: usize,
    /// Lines there was no room for.
    lost: usize,
    /// How many lines were taken in, and how many of them are out.
    taken: u64,
    done: u64,
    stuck: bool,
    /// The thread that writes runs.
    writer: bool,
    /// Nobody wants the lines.
    off: bool,
}

impl Lines {
    /// How long a line may take before nobody waits for it any more.
    const PATIENCE: Duration = Duration::from_millis(250);
    /// How much is kept while nothing goes out.
    const ROOM: usize = 1 << 20;

    const fn new() -> Lines {
        let state = State { waiting: Vec::new(), bytes: 0, lost: 0, taken: 0, done: 0, stuck: false, writer: false, off: false };
        Lines { state: Mutex::new(state), more: Condvar::new(), out: Condvar::new() }
    }

    /// Take a line in, and say which one it is, for `wait`. (None goes out before `start`.)
    fn push(&self, line: String) -> u64 {
        let mut l = self.state.lock();
        if l.off {
            return 0;
        }
        // (One line may be longer than that: all that is wrong with a world's data packs.)
        if l.bytes > 0 && l.bytes + line.len() > Self::ROOM {
            l.lost += 1;
            return 0;
        }
        l.bytes += line.len();
        l.waiting.push(line);
        l.taken += 1;
        self.more.notify_one();
        l.taken
    }

    fn wait(&self, line: u64, patience: Duration) {
        let mut l = self.state.lock();
        let until = std::time::Instant::now() + patience;
        while l.done < line && !l.stuck && l.writer {
            if self.out.wait_until(&mut l, until).timed_out() && l.done < line {
                l.stuck = true;
            }
        }
    }

    /// Hand on what comes, for as long as the process runs: the lines, and how many were left
    /// out after them.
    fn write(&self, mut to: impl FnMut(&[String], usize)) {
        let mut l = self.state.lock();
        loop {
            while l.waiting.is_empty() {
                self.more.wait(&mut l);
            }
            let lines = std::mem::take(&mut l.waiting);
            let lost = std::mem::take(&mut l.lost);
            l.bytes = 0;
            drop(l);
            to(&lines, lost);
            l = self.state.lock();
            l.done += lines.len() as u64;
            l.stuck &= !l.waiting.is_empty();
            self.out.notify_all();
        }
    }

    /// Start the thread that writes. Without one there are no lines.
    fn start(&'static self, name: &str, to: impl FnMut(&[String], usize) + Send + 'static) {
        let writer = std::thread::Builder::new().name(name.into()).stack_size(128 << 10).spawn(move || self.write(to));
        let mut l = self.state.lock();
        (l.writer, l.off) = (writer.is_ok(), writer.is_err());
    }
}

fn to_screen(to: &mut impl Write, lines: &[String], lost: usize) {
    for line in lines {
        let _ = to.write_all(line.as_bytes());
    }
    let _ = to.write_all(left_out(lost).as_bytes());
}

fn left_out(lost: usize) -> String {
    if lost == 0 { String::new() } else { format!("({lost} more lines are not shown: the terminal took none for a while)\n") }
}

fn put(line: String, matters: bool) {
    let kept = FILE.push(line.clone());
    if SCREEN.state.lock().off {
        // (No thread to be had: better a line that may take long than none.)
        let _ = std::io::stderr().lock().write_all(line.as_bytes());
    } else {
        SCREEN.wait(SCREEN.push(line), Lines::PATIENCE);
    }
    if matters {
        FILE.wait(kept, Lines::PATIENCE);
    }
}

/// Show text that is no log line of the server's: what a plugin prints by itself.
pub fn show(text: String) {
    put(text, false);
}

/// From now on what is logged goes into a file too, with what was so far; or none of it does.
/// `fresh`: a server starts, and does not go on where another one is (a live update).
pub fn to_file(to: &logfile::Settings, fresh: bool) {
    if !to.enabled {
        let mut l = FILE.state.lock();
        (l.off, l.waiting) = (true, Vec::new());
        return;
    }
    logfile::is_mine(fresh);
    let mut logs = logfile::Logs::new(logfile::FOLDER.into(), to, fresh);
    FILE.start("log-file", move |lines, lost| {
        let mut text = lines.concat();
        if lost > 0 {
            text.push_str(&format!("({lost} more lines are missing: they could not be written for a while)\n"));
        }
        if let Err(e) = logs.put(&text) {
            // (No error: this thread would wait for itself.)
            log::warn!("Lines are missing in {}/latest.log: {e}", logfile::FOLDER);
        }
    });
}

/// The files are this process's now, since it runs the server; or not any more.
pub fn file_is_mine(mine: bool) {
    logfile::is_mine(mine);
    // (The thread looks when something comes. The new process writes along until the old one
    // has let go of the files.)
    let mark = FILE.push(String::new());
    if !mine {
        FILE.wait(mark, Lines::PATIENCE);
    }
}

/// Before the process ends: see that what was logged is in the file, unless it takes too long.
pub fn finish() {
    crate::terminal::close();
    let last = FILE.state.lock().taken;
    FILE.wait(last, Duration::from_secs(2));
}

/// What was logged since somebody asked, where somebody does (`keep`).
static KEPT: Mutex<Option<Vec<(log::Level, String)>>> = Mutex::new(None);

/// Keep what is logged from now on for `taken`: a test of a plugin reads it.
pub fn keep() {
    *KEPT.lock() = Some(Vec::new());
}

pub fn taken() -> Vec<(log::Level, String)> {
    KEPT.lock().as_mut().map(std::mem::take).unwrap_or_default()
}

pub fn init() {
    let level = match std::env::var("FLINT_LOG").as_deref() {
        Ok("trace") => log::LevelFilter::Trace,
        Ok("debug") => log::LevelFilter::Debug,
        Ok("warn") => log::LevelFilter::Warn,
        Ok("error") => log::LevelFilter::Error,
        _ => log::LevelFilter::Info,
    };
    SCREEN.start("log", |lines, lost| {
        crate::terminal::show(lines, &left_out(lost), || to_screen(&mut std::io::stderr(), lines, lost));
    });
    // What a thread says when it panics goes to the terminal by itself.
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let (_, time) = crate::watchdog::utc_now();
        let who = std::thread::current();
        let kept = FILE.push(format!("[{time} ERROR] thread '{}' {p}\n", who.name().unwrap_or("<unnamed>")));
        if cfg!(panic = "abort") {
            crate::terminal::close();
        }
        usual(p);
        FILE.wait(kept, Lines::PATIENCE);
    }));
    let _ = log::set_boxed_logger(Box::new(Logger(level)));
    log::set_max_level(level);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    /// Takes nothing while `held` is locked.
    struct Terminal {
        held: Arc<Mutex<()>>,
        shown: Arc<Mutex<String>>,
    }

    impl Write for Terminal {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let _held = self.held.lock();
            self.shown.lock().push_str(std::str::from_utf8(b).unwrap());
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_terminal_that_takes_nothing_holds_nobody_up() {
        let screen: &'static Lines = Box::leak(Box::new(Lines::new()));
        let (held, shown) = (Arc::new(Mutex::new(())), Arc::new(Mutex::new(String::new())));
        let mut terminal = Terminal { held: held.clone(), shown: shown.clone() };
        // What comes before anybody writes waits, and holds nobody up either.
        let show = |line: String| screen.wait(screen.push(line), Lines::PATIENCE);
        show("early\n".into());
        screen.start("test", move |lines, lost| to_screen(&mut terminal, lines, lost));
        // Usually a line is out when whoever logged it goes on.
        for i in 0..100 {
            show(format!("{i}\n"));
            assert!(shown.lock().ends_with(&format!("{i}\n")));
        }
        assert!(shown.lock().starts_with("early\n0\n"));
        let hold = held.lock();
        let started = Instant::now();
        let long = "x".repeat(1000);
        for _ in 0..3000 {
            show(format!("{long}\n"));
        }
        assert!(started.elapsed() >= Lines::PATIENCE && started.elapsed() < Lines::PATIENCE * 8, "{:?}", started.elapsed());
        assert!(screen.state.lock().bytes <= Lines::ROOM);
        drop(hold);
        // It goes on: what there was room for comes out, then the lines are waited for again.
        while screen.state.lock().stuck {
            std::thread::sleep(Duration::from_millis(5));
        }
        show("last\n".into());
        let shown = shown.lock();
        assert!(shown.ends_with("last\n") && shown.contains("more lines are not shown"));
        assert!(shown.matches(&long).count() > 1000);
    }
}
