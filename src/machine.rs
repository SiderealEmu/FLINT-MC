//! Fits Flint to the machine it runs on. The first time a server starts somewhere, this looks at
//! the processor and the memory Flint may use, measures for a second or two how fast they are at
//! what a server does ([`measure`]), and chooses from that the settings that depend on it
//! ([`choose`]). What was measured is kept in `cache/machine.toml`, so later starts only read it.
//!
//! The owner's word counts: a setting that `flint.toml` gives a value is left alone. And what is
//! chosen never changes the game, only how much of the machine is used for it and how far players
//! are shown the land: how far the world *runs* is not chosen here, nor how it is saved.

use crate::config::{Config, USUAL_VIEW};
use crate::world::far::MAX_VIEW;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod about;
mod measure;
pub mod process;

/// `flint --measure`: measure this machine again, say what comes out, and end.
pub const MEASURE_ARG: &str = "--measure";
/// The process that does the measuring: it prints the numbers, and ends.
pub const NUMBERS_ARG: &str = "--measure-numbers";

/// Bump when what is measured changes: then it is measured again.
const FORMAT: u32 = 1;
/// Measured this often at the most when the machine was busy with something else each time.
const TRIES: u32 = 3;
/// Far longer than it takes on the slowest machines.
const LONGEST: Duration = Duration::from_secs(40);

/// What the machine is.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Machine {
    processor: String,
    cores: usize,
    memory_mb: Option<u64>,
}

/// How fast it is: chunks of new land (their terrain) made in a second.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Speeds {
    /// By one thread, with nothing beside it.
    one: f64,
    /// By this many at once, one for each core as a rule.
    threads: usize,
    all: f64,
}

/// What `cache/machine.toml` says.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Known {
    format: u32,
    /// How often it was measured.
    tries: u32,
    measured: String,
    machine: Machine,
    /// None: it could not be measured.
    speeds: Option<Speeds>,
}

/// What is chosen for a machine.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Choice {
    view_distance: u32,
    /// The same with surface chunks for all but the nearest land.
    far_view: u32,
    generation_threads: usize,
    tick_threads: usize,
    worker_threads: usize,
}

/// More threads than this do not make a tick shorter (`game::crew`).
const TICK_THREADS: usize = 12;
/// Never less than vanilla shows by itself, which is also how far the world runs.
const LEAST_VIEW: u32 = 10;
/// A chunk that is ready to be sent takes this many times as long as its terrain: with its caves,
/// ores, trees and light, and packed.
const WHOLE_CHUNK: f64 = 3.2;
/// The view of somebody who comes to new land is there after this many seconds at the most.
const FILLED_IN: f64 = 30.0;
/// Players who are each somewhere else, for whose views there must be memory.
const APART: f64 = 8.0;
/// What Flint needs beside them, and what one of them takes for each chunk of view distance, in
/// MB (measured with players who fly over new land).
const BASE_MB: f64 = 160.0;
const VIEW_MB: f64 = 1.45;
/// The same for surface chunks. Those of a long view are the last to come, long after there is
/// enough to see, so they may take longer.
const FAR_CHUNK: f64 = 1.8;
const FAR_FILLED_IN: f64 = 60.0;
/// What one player's surface chunks take, in MB for each of them.
const FAR_MB: f64 = 0.012;
/// And their real chunks.
const REAL_MB: f64 = 50.0;

/// The settings for a machine. `sure`: the speeds are not from a moment when it was busy.
fn choose(m: &Machine, s: &Speeds, sure: bool) -> Choice {
    // How many cores' worth of work it really does. Fewer than there are where two share one
    // piece of hardware, and where a host gives less than it promises: threads beyond that only
    // take turns with the game, and players feel that as lag.
    let cores = m.cores.max(1);
    let mut real = (s.all / s.one).clamp(0.1, cores as f64);
    if real >= 0.8 * s.threads as f64 {
        real = cores as f64;
    } else if !sure {
        real = real.max(cores as f64 / 2.0);
    }
    let whole = (real + 0.35).floor().max(1.0) as usize;
    // (Each thread has memory of its own.)
    let room = m.memory_mb.map_or(usize::MAX, |mb| (mb as usize / 32).max(1));
    let generation_threads = whole.saturating_sub(1).clamp(1, room);
    let speed = s.one * real.min(generation_threads as f64) / WHOLE_CHUNK;
    // A view is a circle of chunks.
    let around = |chunks: f64| (chunks.max(0.0) / std::f64::consts::PI).sqrt();
    let by_speed = around(speed * FILLED_IN);
    let each = m.memory_mb.map_or(f64::INFINITY, |mb| (mb as f64 * 0.85 - BASE_MB) / APART);
    let by_memory = each / VIEW_MB;
    let far = around(speed * WHOLE_CHUNK / FAR_CHUNK * FAR_FILLED_IN).min(around((each - REAL_MB) / FAR_MB));
    let view_distance = (by_speed.min(by_memory).max(0.0) as u32).clamp(LEAST_VIEW, USUAL_VIEW);
    Choice {
        view_distance,
        // (Never less than without surface chunks, which take more of everything.)
        far_view: (far as u32).clamp(view_distance, MAX_VIEW),
        generation_threads,
        tick_threads: whole.min(TICK_THREADS).min(room),
        worker_threads: whole.max(2).min(cores.max(2)).min(room.max(2)),
    }
}

impl Choice {
    /// Use it for what the owner leaves open.
    fn put(&self, cfg: &mut Config) {
        let left = cfg.left;
        if left.view_distance {
            cfg.view_distance = self.view_distance;
            cfg.far_terrain.fitting = self.far_view;
        }
        if left.generation_threads {
            cfg.generation_threads = self.generation_threads;
        }
        if left.tick_threads {
            cfg.tick_threads = self.tick_threads;
        }
        if left.worker_threads {
            cfg.worker_threads = self.worker_threads;
        }
    }

    /// In words, with what the owner has set instead.
    fn line(&self, cfg: &Config) -> String {
        let (mut chosen, mut set) = (Vec::new(), Vec::new());
        let left = cfg.left;
        let mut say = |open: bool, what: &str, ours: usize, theirs: usize| {
            if open { chosen.push(format!("{what} {ours}")) } else { set.push(format!("{what} {theirs}")) }
        };
        say(left.view_distance, "view distance", self.view_distance as usize, cfg.view_distance as usize);
        // (Set there, it goes for both.)
        let far = &cfg.far_terrain;
        if far.enabled && (left.view_distance || far.view_distance.is_some()) {
            say(far.view_distance.is_none(), "with far terrain", self.far_view as usize, far.view_distance.unwrap_or(0) as usize);
        }
        say(left.generation_threads, "threads for new land", self.generation_threads, cfg.generation_threads);
        if cfg.multi_core_ticking {
            say(left.tick_threads, "threads for each tick", self.tick_threads, cfg.tick_threads);
        }
        say(left.worker_threads, "threads for the network", self.worker_threads, cfg.worker_threads);
        let mut line = format!("Settings for this machine: {}", if chosen.is_empty() { "none to choose".into() } else { chosen.join(", ") });
        if !set.is_empty() {
            line += &format!(". Set in flint.toml: {}", set.join(", "));
        }
        line
    }
}

impl Machine {
    fn this() -> Machine {
        Machine { processor: about::processor(), cores: about::cores(), memory_mb: about::memory_mb() }
    }

    /// Whether this is still the machine something was measured on. (The memory a system tells of
    /// changes a little with its version.)
    fn same(&self, other: &Machine) -> bool {
        let near = |a: u64, b: u64| a.abs_diff(b) * 10 <= a.max(b);
        self.processor == other.processor
            && self.cores == other.cores
            && match (self.memory_mb, other.memory_mb) {
                (Some(a), Some(b)) => near(a, b),
                (a, b) => a == b,
            }
    }
}

impl std::fmt::Display for Machine {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}, {} for Flint", self.processor, count(self.cores, "core"))?;
        match self.memory_mb {
            Some(mb) if mb >= 10_000 => write!(f, ", {:.0} GB of memory", mb as f64 / 1024.0),
            Some(mb) if mb >= 1024 => write!(f, ", {:.1} GB of memory", mb as f64 / 1024.0),
            Some(mb) => write!(f, ", {mb} MB of memory"),
            None => Ok(()),
        }
    }
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl Speeds {
    fn line(&self) -> String {
        let mut line = format!("It makes the terrain of {:.0} chunks a second on one core", self.one);
        if self.threads > 1 {
            line += &format!(" and of {:.0} on {} cores", self.all, self.threads);
        }
        if self.all < 0.55 * self.one * self.threads as f64 {
            line += &format!(", which is the work of only {:.1}", self.all / self.one);
        }
        if self.doubtful() {
            line += ": either something else is running, or this machine's host allows no more";
        }
        line
    }

    fn sound(&self) -> bool {
        self.threads > 0 && [self.one, self.all].iter().all(|n| n.is_finite() && *n > 0.0)
    }

    /// All cores together do so little that perhaps something else kept them busy.
    fn doubtful(&self) -> bool {
        self.all < 0.45 * self.one * self.threads as f64
    }

    /// The better of what two tries say: nothing makes a machine faster than it is.
    fn best_of(self, other: &Speeds) -> Speeds {
        if other.threads != self.threads {
            return self;
        }
        Speeds { one: self.one.max(other.one), all: self.all.max(other.all), ..self }
    }

    /// As TOML, which `Speeds` is read from.
    fn write(&self) -> String {
        format!("one = {:?}\nthreads = {}\nall = {:?}\n", self.one, self.threads, self.all)
    }
}

impl Known {
    fn read(file: &Path) -> Option<Known> {
        let known: Known = toml::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
        (known.format == FORMAT && known.speeds.as_ref().is_none_or(Speeds::sound)).then_some(known)
    }

    fn text(&self) -> String {
        let m = &self.machine;
        let mut text = format!(
            "# What Flint measured on this machine to choose the settings that flint.toml leaves to it.\n\
             # Nobody but this server reads it. `flint {MEASURE_ARG}`, or deleting this file, measures again.\n\
             format = {}\ntries = {}\nmeasured = {}\n\n[machine]\nprocessor = {}\ncores = {}\n",
            self.format,
            self.tries,
            crate::config::toml_string(&self.measured),
            crate::config::toml_string(&m.processor),
            m.cores
        );
        if let Some(mb) = m.memory_mb {
            text += &format!("memory_mb = {mb}\n");
        }
        if let Some(s) = &self.speeds {
            text += &format!("\n# Chunks whose terrain is made in a second: by one thread, and by so many at once.\n[speeds]\n{}", s.write());
        }
        text
    }

    /// Whether it is good for this machine, or has to be measured (again).
    fn good_for(&self, m: &Machine) -> bool {
        self.machine.same(m) && (self.tries >= TRIES || self.speeds.is_some_and(|s| !s.doubtful()))
    }
}

fn file() -> PathBuf {
    Path::new("cache").join("machine.toml")
}

/// Write what is known, whole or not at all.
fn keep(known: &Known) -> std::io::Result<()> {
    let (file, new) = (file(), file().with_extension("new"));
    std::fs::create_dir_all("cache")?;
    std::fs::write(&new, known.text())?;
    std::fs::rename(new, file)
}

/// Choose the settings that the owner leaves to Flint, before anything uses them. `may_measure`:
/// not when players wait (a live update), or for a server that lives for one test.
pub fn fit(cfg: &mut Config, may_measure: bool) {
    if !cfg.fit_to_machine || !cfg.left.any() {
        return;
    }
    let machine = Machine::this();
    let known = Known::read(&file()).filter(|k| k.machine.same(&machine));
    let measure = may_measure && !known.as_ref().is_some_and(|k| k.good_for(&machine));
    let known = if measure { again(known, machine) } else { known };
    // (Not measured: the usual settings.)
    let Some(Known { machine, speeds: Some(speeds), measured, tries, .. }) = known else { return };
    let choice = choose(&machine, &speeds, !speeds.doubtful() || tries >= TRIES);
    let line = choice.line(cfg);
    choice.put(cfg);
    if measure {
        log::info!("{}.", speeds.line());
        log::info!("{line}. {}", hint());
    } else {
        log::info!("{line} (measured {measured})");
    }
}

fn hint() -> String {
    format!("flint.toml has the last word on each. `flint {MEASURE_ARG}` measures again, fit_to_machine = false turns this off")
}

/// Measure, and keep the result with that of the tries before.
fn again(before: Option<Known>, machine: Machine) -> Option<Known> {
    let mut known = before.unwrap_or(Known { format: FORMAT, tries: 0, measured: String::new(), machine: machine.clone(), speeds: None });
    // Where nothing can be kept, every start would take this long.
    if let Err(e) = keep(&Known { tries: known.tries + 1, ..known.clone() }) {
        log::warn!("Cannot write {}: {e}. So this machine is not measured, and Flint goes with its usual settings", file().display());
        return known.speeds.is_some().then_some(known);
    }
    if known.tries == 0 {
        log::info!("First start on this machine: {machine}");
        log::info!("Measuring how fast it is, to choose settings that fit. This takes a few seconds, and is only done once");
    } else {
        log::info!("Measuring this machine once more, as the last time was no good (try {} of {TRIES}): {machine}", known.tries + 1);
    }
    known.tries += 1;
    known.measured = crate::watchdog::utc_now().0;
    match numbers() {
        Ok(new) => {
            known.speeds = Some(match &known.speeds {
                Some(old) => new.best_of(old),
                None => new,
            });
        }
        Err(e) => log::warn!("This machine could not be measured ({e}). Flint goes with its usual settings"),
    }
    if let Err(e) = keep(&known) {
        log::warn!("Cannot write {}: {e}", file().display());
    }
    Some(known)
}

/// Have a process of its own measure, and read what it says.
fn numbers() -> Result<Speeds, String> {
    use std::io::Read;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe)
        .arg(NUMBERS_ARG)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().expect("it is piped");
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        out.read_to_string(&mut text).map(|_| text)
    });
    let begun = std::time::Instant::now();
    let end = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(end) => break end,
            None if begun.elapsed() > LONGEST => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("it took longer than {} seconds", LONGEST.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    if !end.success() {
        return Err(format!("the measuring ended with {end}"));
    }
    let text = reader.join().map_err(|_| "no answer".to_string())?.map_err(|e| e.to_string())?;
    let speeds: Speeds = toml::from_str(&text).map_err(|e| e.message().to_string())?;
    if speeds.sound() { Ok(speeds) } else { Err("the numbers make no sense".into()) }
}

/// What the process with [`NUMBERS_ARG`] does.
pub fn print_numbers() -> i32 {
    let m = Machine::this();
    let threads = m.cores.min(m.memory_mb.map_or(usize::MAX, |mb| mb as usize / 32));
    match crate::vanilla::ensure().and_then(|()| measure::all(threads)) {
        Ok(s) => {
            print!("{}", s.write());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// `flint --measure`.
pub fn measure_again(cfg: &Config) -> i32 {
    let _ = std::fs::remove_file(file());
    let machine = Machine::this();
    let Some(Known { speeds: Some(speeds), .. }) = again(None, machine.clone()) else { return 1 };
    println!("{}.", speeds.line());
    if speeds.doubtful() {
        println!("The next start measures once more, to be sure.");
    }
    println!("{}.", choose(&machine, &speeds, !speeds.doubtful()).line(cfg));
    println!("{}.", if cfg.fit_to_machine { hint() } else { "fit_to_machine is off in flint.toml, so the server does not use this".into() });
    0
}


#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(cores: usize, memory_mb: u64, one: f64, all: f64) -> [usize; 4] {
        let m = Machine { processor: "test".into(), cores, memory_mb: Some(memory_mb) };
        let c = choose(&m, &Speeds { one, threads: cores, all }, true);
        [c.view_distance as usize, c.generation_threads, c.tick_threads, c.worker_threads]
    }

    #[test]
    fn machines_get_what_fits_them() {
        // A desktop with 8 cores of two threads each, and a server where all 64 count.
        assert_eq!(chosen(16, 32_000, 300.0, 3000.0), [36, 9, 10, 10]);
        assert_eq!(chosen(64, 128_000, 230.0, 14_000.0), [36, 63, 12, 64]);
        assert_eq!(chosen(4, 16_000, 230.0, 840.0), [36, 3, 4, 4]);
        // A small board computer, and one fast core.
        assert_eq!(chosen(4, 4000, 45.0, 170.0), [20, 3, 4, 4]);
        assert_eq!(chosen(1, 2000, 230.0, 230.0), [26, 1, 1, 2]);
        // Little memory, and next to none.
        assert_eq!(chosen(4, 512, 230.0, 840.0), [23, 3, 4, 4]);
        assert_eq!(chosen(32, 256, 230.0, 7000.0), [10, 8, 8, 8]);
        // Hosts that show more cores than they give.
        assert_eq!(chosen(4, 8000, 230.0, 460.0), [26, 1, 2, 2]);
        assert_eq!(chosen(32, 8000, 230.0, 920.0)[1..], [3, 4, 4]);
        assert_eq!(chosen(4, 8000, 230.0, 115.0), [18, 1, 1, 2]);
    }

    /// Surface chunks reach further than real ones wherever there is room for them, and never less far.
    #[test]
    fn far_terrain_fits_the_machine_too() {
        let far = |cores: usize, memory_mb: u64, one: f64, all: f64| {
            let m = Machine { processor: "test".into(), cores, memory_mb: Some(memory_mb) };
            let c = choose(&m, &Speeds { one, threads: cores, all }, true);
            [c.view_distance, c.far_view]
        };
        assert_eq!(far(16, 32_000, 300.0, 3000.0), [36, 96]);
        assert_eq!(far(4, 4000, 45.0, 170.0), [20, 37]);
        assert_eq!(far(1, 2000, 230.0, 230.0), [26, 49]);
        assert_eq!(far(4, 512, 230.0, 840.0), [23, 23]);
        assert_eq!(far(32, 256, 230.0, 7000.0), [10, 10]);
    }

    /// One reading while something else was running must not make a fast machine a slow one.
    #[test]
    fn a_doubtful_reading_is_not_believed_at_once() {
        let m = Machine { processor: "test".into(), cores: 16, memory_mb: None };
        let busy = Speeds { one: 200.0, threads: 16, all: 300.0 };
        assert!(busy.doubtful());
        assert_eq!(choose(&m, &busy, false).tick_threads, 8);
        assert_eq!(choose(&m, &busy, true).tick_threads, 1);
        let known = |tries, speeds| Known { format: FORMAT, tries, measured: "2026-12-24".into(), machine: m.clone(), speeds };
        assert!(!known(1, Some(busy)).good_for(&m) && known(TRIES, Some(busy)).good_for(&m));
        let calm = Speeds { one: 190.0, threads: 16, all: 2000.0 };
        assert!(known(1, Some(calm)).good_for(&m) && !known(1, None).good_for(&m));
        assert_eq!(calm.best_of(&busy), Speeds { one: 200.0, threads: 16, all: 2000.0 });
    }

    #[test]
    fn another_machine_is_noticed() {
        let m = Machine { processor: "a".into(), cores: 4, memory_mb: Some(16_000) };
        assert!(m.same(&Machine { memory_mb: Some(15_400), ..m.clone() }));
        assert!(!m.same(&Machine { memory_mb: Some(8000), ..m.clone() }));
        assert!(!m.same(&Machine { cores: 2, ..m.clone() }) && !m.same(&Machine { processor: "b".into(), ..m.clone() }));
    }

    #[test]
    fn what_is_known_is_kept_as_it_was() {
        let file = std::env::temp_dir().join(format!("flint-machine-{}.toml", std::process::id()));
        let machine = Machine { processor: "Some \"CPU\" (9)".into(), cores: 4, memory_mb: Some(15_000) };
        let mut known = Known { format: FORMAT, tries: 1, measured: "2026-12-24".into(), machine, speeds: Some(Speeds { one: 200.0, threads: 4, all: 700.5 }) };
        for speeds in [known.speeds, None] {
            known.speeds = speeds;
            std::fs::write(&file, known.text()).unwrap();
            assert_eq!(Known::read(&file).as_ref(), Some(&known));
        }
        for broken in [known.text().replace("format = 1", "format = 0"), "tries = 1".into(), format!("{}[speeds]\none = 0.0\nthreads = 4\nall = nan\n", known.text())] {
            std::fs::write(&file, broken).unwrap();
            assert_eq!(Known::read(&file), None);
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn the_owner_has_the_last_word() {
        let choice = Choice { view_distance: 20, far_view: 50, generation_threads: 2, tick_threads: 3, worker_threads: 4 };
        let fitted = |text: &str| {
            let mut cfg = Config::parse(text).unwrap();
            choice.put(&mut cfg);
            [cfg.view_distance as usize, cfg.generation_threads, cfg.tick_threads, cfg.worker_threads]
        };
        assert_eq!(fitted(""), [20, 2, 3, 4]);
        assert_eq!(fitted(crate::config::DEFAULT_FILE), [20, 2, 3, 4]);
        assert_eq!(fitted("view_distance = 36\ngeneration_threads = 7"), [36, 7, 3, 4]);
        assert_eq!(fitted("view_distance = \"Auto\"\ntick_threads = 1\nworker_threads = 1"), [20, 2, 1, 1]);
        let line = |text: &str| choice.line(&Config::parse(text).unwrap());
        assert_eq!(line("worker_threads = 9"), "Settings for this machine: view distance 20, with far terrain 50, threads for new land 2, threads for each tick 3. Set in flint.toml: threads for the network 9");
        assert!(line("").contains("view distance 20, with far terrain 50"));
        assert!(line("[far_terrain]\nenabled = false").contains("view distance 20, threads"));
        assert!(line("[far_terrain]\nview_distance = 48").ends_with("Set in flint.toml: with far terrain 48"));
        assert!(!line("view_distance = 24").contains("far terrain"));
        let far = |text: &str| {
            let mut cfg = Config::parse(text).unwrap();
            choice.put(&mut cfg);
            cfg.far().map(|o| o.view_distance)
        };
        assert_eq!([far(""), far("view_distance = 24"), far("[far_terrain]\nview_distance = 48")], [Some(50), Some(24), Some(48)]);
        assert!(Config::parse("view_distance = \"far\"").is_err());
    }
}
