//! `/stopwatch` and `execute if stopwatch` (vanilla `StopwatchCommand`, `Stopwatches`):
//! named timers in real time, saved in `data/minecraft/stopwatches.dat` as the milliseconds
//! each has run.

use super::*;
use crate::command::reader::jd;
use crate::nbt::{Compound, Tag};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

/// `Util.getMillis()`: a monotonic clock in milliseconds.
fn now_ms() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let (start, now) = (*START.get_or_init(Instant::now), crate::journal::instant());
    // (The time of a turn that is written down may lie a little before.)
    now.saturating_duration_since(start).as_millis() as i64 - start.saturating_duration_since(now).as_millis() as i64
}

/// `Stopwatch`: when it was (re)started on this clock, plus time it ran before (a save).
#[derive(Clone, Copy)]
struct Watch {
    created: i64,
    before: i64,
}

impl Watch {
    fn elapsed_ms(&self, now: i64) -> i64 {
        self.before + (now - self.created)
    }

    fn elapsed_secs(&self, now: i64) -> f64 {
        self.elapsed_ms(now) as f64 / 1000.0
    }
}

pub(in crate::game::sim) struct Stopwatches {
    watches: BTreeMap<String, Watch>,
    path: PathBuf,
    dirty: bool,
}

impl Stopwatches {
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        self.watches.keys()
    }

    pub fn load(dir: &Path) -> Stopwatches {
        let path = dir.join("data/minecraft/stopwatches.dat");
        let mut s = Stopwatches { watches: BTreeMap::new(), path, dirty: false };
        let Ok(root) = crate::world::read_gzip_nbt(&s.path) else { return s };
        let now = now_ms();
        if let Some(c) = root.compound("data").and_then(|d| d.compound("stopwatches")) {
            for (id, v) in &c.0 {
                if let Some(ms) = v.as_i64() {
                    s.watches.insert(id.clone(), Watch { created: now, before: ms });
                }
            }
        }
        s
    }

    /// Vanilla saves stopwatches whenever there are any (`isDirty` is true while the map is
    /// not empty), with the time each has run so far.
    pub fn save(&mut self) {
        if !self.dirty && self.watches.is_empty() {
            return;
        }
        let now = now_ms();
        let mut w = Compound::new();
        for (id, watch) in &self.watches {
            w.insert(id.clone(), Tag::Long(watch.elapsed_ms(now)));
        }
        let mut d = Compound::new();
        d.insert("stopwatches", Tag::Compound(w));
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(d));
        root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::world::write_gzip_nbt(&self.path, &root) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", self.path.display()),
        }
    }

    /// Seconds a stopwatch has run (`execute if stopwatch`, `/stopwatch query`).
    pub fn elapsed_secs(&self, id: &str) -> CResult<f64> {
        self.watches.get(id).map(|w| w.elapsed_secs(now_ms())).ok_or_else(|| missing(id))
    }
}

fn missing(id: &str) -> CmdError {
    CmdError::tr("commands.stopwatch.does_not_exist", vec![t(id)])
}

/// An identifier as vanilla prints it (`minecraft:` added when there is no namespace).
pub(super) fn full_id(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

impl Sim {
    pub(super) fn cmd_stopwatch(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let id = full_id(a.str("id").unwrap_or(""));
        let sw = &mut self.cmd.stopwatches;
        match a.path().get(1).copied() {
            Some("create") => {
                if sw.watches.contains_key(&id) {
                    return Err(CmdError::tr("commands.stopwatch.already_exists", vec![t(&id)]));
                }
                sw.watches.insert(id.clone(), Watch { created: now_ms(), before: 0 });
                sw.dirty = true;
                ok!(self, src, Text::tr("commands.stopwatch.create.success", vec![t(&id)]), true);
                Ok(1)
            }
            Some("query") => {
                let secs = sw.elapsed_secs(&id)?;
                let scale = a.double("scale").unwrap_or(1.0);
                ok!(self, src, Text::tr("commands.stopwatch.query", vec![t(&id), jd(secs)]), true);
                Ok((secs * scale) as i32)
            }
            Some("restart") => {
                let Some(w) = sw.watches.get_mut(&id) else { return Err(missing(&id)) };
                *w = Watch { created: now_ms(), before: 0 };
                sw.dirty = true;
                ok!(self, src, Text::tr("commands.stopwatch.restart.success", vec![t(&id)]), true);
                Ok(1)
            }
            _ => {
                if sw.watches.remove(&id).is_none() {
                    return Err(missing(&id));
                }
                sw.dirty = true;
                ok!(self, src, Text::tr("commands.stopwatch.remove.success", vec![t(&id)]), true);
                Ok(1)
            }
        }
    }
}
