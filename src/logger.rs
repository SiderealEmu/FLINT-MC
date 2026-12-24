//! A tiny stderr logger (no extra dependencies). `FLINT_LOG=debug` for verbose output.

use std::io::Write;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::{Condvar, Mutex};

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
        let line = format!("[{h:02}:{m:02}:{s:02} {}] {}\n", r.level(), r.args());
        SCREEN.show(line);
        if let Some(kept) = &mut *KEPT.lock() {
            kept.push((r.level(), r.args().to_string()));
        }
    }
    fn flush(&self) {}
}

/// Where lines go to be shown. A thread of its own writes them, because a write can take for
/// ever: when the terminal is held (Ctrl+S), or nothing reads any more what it is piped into.
/// The server must not wait for that. Whoever logs waits for the line to be out, so that none
/// is missing when the process ends; but only for a moment, and not again until all is out.
static SCREEN: Screen = Screen::new();

struct Screen {
    lines: Mutex<Lines>,
    more: Condvar,
    out: Condvar,
}

struct Lines {
    waiting: Vec<String>,
    /// Their length.
    bytes: usize,
    /// Lines there was no room for.
    lost: usize,
    /// How many lines were taken in, and how many of them are out (or lost).
    taken: u64,
    done: u64,
    stuck: bool,
    /// The thread that writes runs.
    writer: bool,
}

impl Screen {
    /// How long a line may take before nobody waits for it any more.
    const PATIENCE: Duration = Duration::from_millis(250);
    /// How much is kept for a screen that is stuck.
    const ROOM: usize = 1 << 20;

    const fn new() -> Screen {
        Screen { lines: Mutex::new(Lines { waiting: Vec::new(), bytes: 0, lost: 0, taken: 0, done: 0, stuck: false, writer: false }), more: Condvar::new(), out: Condvar::new() }
    }

    fn show(&self, line: String) {
        let mut l = self.lines.lock();
        if !l.writer {
            // (No thread to be had: better a line that may take long than none.)
            drop(l);
            let _ = std::io::stderr().lock().write_all(line.as_bytes());
            return;
        }
        if l.bytes + line.len() > Self::ROOM {
            l.lost += 1;
            return;
        }
        l.bytes += line.len();
        l.waiting.push(line);
        l.taken += 1;
        let mine = l.taken;
        self.more.notify_one();
        let until = std::time::Instant::now() + Self::PATIENCE;
        while l.done < mine && !l.stuck {
            if self.out.wait_until(&mut l, until).timed_out() && l.done < mine {
                l.stuck = true;
            }
        }
    }

    /// Write what comes, for as long as the process runs.
    fn write(&self, to: &mut impl Write) {
        let mut l = self.lines.lock();
        loop {
            while l.waiting.is_empty() {
                self.more.wait(&mut l);
            }
            let lines = std::mem::take(&mut l.waiting);
            let lost = std::mem::take(&mut l.lost);
            l.bytes = 0;
            drop(l);
            for line in &lines {
                let _ = to.write_all(line.as_bytes());
            }
            if lost > 0 {
                let _ = to.write_all(format!("({lost} more lines are not shown: the terminal took none for a while)\n").as_bytes());
            }
            l = self.lines.lock();
            l.done += lines.len() as u64;
            l.stuck &= !l.waiting.is_empty();
            self.out.notify_all();
        }
    }
}

/// Show text that is no log line of the server's: what a plugin prints by itself.
pub fn show(text: String) {
    SCREEN.show(text);
}

/// What was logged since somebody asked, where somebody does (`keep`).
static KEPT: parking_lot::Mutex<Option<Vec<(log::Level, String)>>> = parking_lot::Mutex::new(None);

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
    let writer = std::thread::Builder::new().name("log".into()).stack_size(64 << 10).spawn(|| SCREEN.write(&mut std::io::stderr()));
    SCREEN.lines.lock().writer = writer.is_ok();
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
        let screen: &'static Screen = Box::leak(Box::new(Screen::new()));
        screen.lines.lock().writer = true;
        let (held, shown) = (Arc::new(Mutex::new(())), Arc::new(Mutex::new(String::new())));
        let mut terminal = Terminal { held: held.clone(), shown: shown.clone() };
        std::thread::spawn(move || screen.write(&mut terminal));
        // Usually a line is out when whoever logged it goes on.
        for i in 0..100 {
            screen.show(format!("{i}\n"));
            assert!(shown.lock().ends_with(&format!("{i}\n")));
        }
        let hold = held.lock();
        let started = Instant::now();
        let long = "x".repeat(1000);
        for _ in 0..3000 {
            screen.show(format!("{long}\n"));
        }
        assert!(started.elapsed() >= Screen::PATIENCE && started.elapsed() < Screen::PATIENCE * 8, "{:?}", started.elapsed());
        assert!(screen.lines.lock().bytes <= Screen::ROOM);
        drop(hold);
        // It goes on: what there was room for comes out, then the lines are waited for again.
        while screen.lines.lock().stuck {
            std::thread::sleep(Duration::from_millis(5));
        }
        screen.show("last\n".into());
        let shown = shown.lock();
        assert!(shown.ends_with("last\n") && shown.contains("more lines are not shown"));
        assert!(shown.matches(&long).count() > 1000);
    }
}
