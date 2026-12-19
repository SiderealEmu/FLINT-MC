//! A tiny stderr logger (no extra dependencies). `FLINT_LOG=debug` for verbose output.

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

struct Logger(log::LevelFilter);

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= self.0
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
        let _ = writeln!(std::io::stderr().lock(), "[{h:02}:{m:02}:{s:02} {}] {}", r.level(), r.args());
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
