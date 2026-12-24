//! A tiny stderr logger (no extra dependencies). `FLINT_LOG=debug` for verbose output.

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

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
        let _ = std::io::stderr().lock().write_all(line.as_bytes());
    }
    fn flush(&self) {}
}

pub fn init() {
    let level = match std::env::var("FLINT_LOG").as_deref() {
        Ok("trace") => log::LevelFilter::Trace,
        Ok("debug") => log::LevelFilter::Debug,
        Ok("warn") => log::LevelFilter::Warn,
        Ok("error") => log::LevelFilter::Error,
        _ => log::LevelFilter::Info,
    };
    let _ = log::set_boxed_logger(Box::new(Logger(level)));
    log::set_max_level(level);
}
