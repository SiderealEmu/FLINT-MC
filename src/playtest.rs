//! `flint --test-plugin`: plugin authors try out their plugins without starting a game.
//!
//! A test is a few lines of plain words (`script`): who joins, what they do, what they are to see.
//! Every test gets a server of its own, with a new flat world and the plugins in it, and is
//! played once with Java players and once with Bedrock ones, so that it says at the same time
//! whether both have the same. That server is a process of its own (`flint --play-test`) in a
//! folder that is gone afterwards; as many run side by side as the machine has cores. What
//! happens inside is `game::sim::playtest`.

pub mod script;

use crate::config::Config;
use crate::game::Edition;
use crate::plugin::{is_pack, is_script};
use script::{Script, Step, What};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const ARG: &str = "--test-plugin";
/// Play one test, in the folder it was made for.
pub const PLAY_ARG: &str = "--play-test";

/// How the tests' own program hears that it is to be such a server.
#[cfg(test)]
pub const TOLD: &str = "FLINT_TOLD";

/// Whether this is one.
#[cfg(test)]
pub fn is_told() -> bool {
    static TOLD_SO: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os(TOLD).is_some());
    *TOLD_SO
}

/// What a server that plays a test reads and writes in its folder.
const PART: &str = "test.json";
const REPORT: &str = "report.json";
const LOG: &str = "log.txt";

/// How long a test may take. (It goes as fast as it can: this is for one that hangs.)
const LONGEST: Duration = Duration::from_secs(300);

/// The land of a test: the flat world of vanilla's own server, layer by layer.
const LAND: &str = r#"{"biome":"minecraft:plains","layers":[{"block":"minecraft:bedrock","height":1},{"block":"minecraft:dirt","height":2},{"block":"minecraft:grass_block","height":1}]}"#;

/// Where builds put plugins: Rust's, then those of the kits for other languages.
const BUILT: [&str; 6] = ["target/wasm32-wasip2/release", "target/wasm32-wasip2/debug", "dist", "build", "bin", "."];

// ---------- a test in its own server ----------

/// A test, or what is of it between two restarts of its server.
#[derive(Debug)]
pub struct Part {
    pub steps: Vec<Step>,
    /// Which edition players have who do not say.
    pub edition: Option<Edition>,
    pub first: bool,
    /// There is more of the test after a restart.
    pub goes_on: bool,
    /// The world is the flat one tests get unless they bring settings of their own.
    pub flat: bool,
    /// What time it is, in milliseconds since 1970. None: the time it really is.
    pub clock: Option<i64>,
    pub report: PathBuf,
}

/// Which part of which test, as its server is told.
#[derive(serde::Serialize, serde::Deserialize)]
struct Order {
    file: PathBuf,
    test: usize,
    part: usize,
    bedrock: Option<bool>,
    /// The folder for the plugins' machine code, which all tests share.
    code: PathBuf,
    /// What time it was when the server stopped the last time.
    clock: Option<i64>,
}

/// How it went.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Report {
    pub failed: Option<Failed>,
    pub ticks: u32,
    pub clock: i64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Failed {
    pub line: usize,
    pub step: String,
    /// What was wrong, and what there was instead.
    pub why: Vec<String>,
}

pub fn write_report(path: &Path, report: &Report) {
    if let Err(e) = fs::write(path, serde_json::to_string(report).unwrap_or_default()) {
        log::error!("cannot write {}: {e}", path.display());
    }
}

/// The steps between the restarts of a server.
fn parts(steps: &[Step]) -> Vec<Vec<Step>> {
    steps.split(|s| s.what == What::Restart).map(<[Step]>::to_vec).collect()
}

/// What a server started with [`PLAY_ARG`] is to play, with the folder of the plugins' code.
pub fn ordered() -> Result<(Part, PathBuf), String> {
    let read = |p: &Path| fs::read_to_string(p).map_err(|e| format!("cannot read {}: {e}", p.display()));
    let order: Order = serde_json::from_str(&read(Path::new(PART))?).map_err(|e| e.to_string())?;
    let script = Script::read(&read(&order.file)?)?;
    if order.test >= script.tests.len() {
        return Err("there is no such test".into());
    }
    let mut parts = parts(&script.steps(order.test));
    if order.part >= parts.len() {
        return Err("the test has no such part".into());
    }
    let goes_on = order.part + 1 < parts.len();
    let edition = order.bedrock.map(|b| if b { Edition::Bedrock } else { Edition::Java });
    let part = Part { steps: parts.swap_remove(order.part), edition, first: order.part == 0, goes_on, flat: false, clock: order.clock, report: REPORT.into() };
    Ok((part, order.code))
}

/// The settings of a server that plays a test: nobody else is let in.
pub fn settle(cfg: &mut Config, part: &mut Part) {
    (cfg.java.enabled, cfg.bedrock.enabled, cfg.rcon.enabled) = (false, false, false);
    (cfg.enable_query, cfg.management_server_enabled, cfg.upgrade.watch) = (false, false, false);
    // (The players of a test walk as they are told, not by a game's physics.)
    cfg.anticheat.enabled = false;
    cfg.bstats.enabled = false;
    cfg.world = "world".into();
    cfg.plugins.enabled = true;
    cfg.plugins.folder = "plugins".into();
    part.flat = cfg.level_type.contains("flat") && cfg.generator_settings == LAND;
}

// ---------- all tests ----------

/// A file of tests.
struct File {
    path: PathBuf,
    script: Script,
}

/// A test on one of the editions it is for.
struct Job {
    file: usize,
    test: usize,
    edition: Option<Edition>,
}

struct Outcome {
    failed: Option<Failed>,
    ticks: u32,
    took: Duration,
}

/// What the command line asks for.
#[derive(Debug, Default, PartialEq)]
struct Asked {
    plugins: Vec<PathBuf>,
    tests: Vec<PathBuf>,
    /// Only tests with one of these words in their names.
    names: Vec<String>,
}

/// Test plugins, and say how it went. The process ends with this.
pub fn run(args: Vec<String>) -> i32 {
    match test(args, |line| println!("{line}")) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn ends_in(p: &Path, end: &str) -> bool {
    p.extension().is_some_and(|e| e == end)
}

/// The files with an ending in a folder, by name; `deep`: also in the folders in it.
fn files_in(dir: &Path, end: &str, deep: bool) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for p in entries.flatten().map(|e| e.path()) {
        if deep && p.is_dir() {
            out.extend(files_in(&p, end, deep));
        } else if ends_in(&p, end) && p.is_file() {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn asked(args: Vec<String>, here: &Path) -> Result<Asked, String> {
    let mut a = Asked::default();
    for arg in args {
        let p = here.join(&arg);
        if is_pack(&p) && p.exists() {
            a.plugins.push(p);
        } else if p.is_dir() {
            let (plugins, tests) = (files_in(&p, "wasm", false), files_in(&p, "test", true));
            if plugins.is_empty() && tests.is_empty() {
                return Err(format!("{arg} has no plugins (.wasm) and no tests (.test) in it"));
            }
            a.plugins.extend(plugins);
            a.tests.extend(tests);
        } else if p.is_file() {
            match () {
                _ if ends_in(&p, "wasm") || is_script(&p) => a.plugins.push(p),
                _ if ends_in(&p, "test") => a.tests.push(p),
                _ => return Err(format!("{arg} is neither a plugin (.wasm, .js or .ts for a script, .zip for a data pack) nor a file of tests (.test)")),
            }
        } else if is_pack(&p) || ["wasm", "js", "ts", "test"].iter().any(|end| ends_in(&p, end)) || arg.contains(['/', '\\']) {
            return Err(format!("there is no {arg}"));
        } else {
            a.names.push(arg);
        }
    }
    if a.plugins.is_empty() {
        // The build that was made last.
        let made = |p: &PathBuf| fs::metadata(p).and_then(|m| m.modified()).ok();
        let builds = BUILT.map(|d| files_in(&here.join(d), "wasm", false));
        a.plugins = builds.into_iter().filter(|b| !b.is_empty()).max_by_key(|b| b.iter().filter_map(made).max()).unwrap_or_default();
    }
    if a.tests.is_empty() {
        // Those of a script or a pack may be in its own folder.
        let own = a.plugins.iter().filter(|p| is_script(p) || is_pack(p)).flat_map(|p| files_in(&p.with_extension("").join("tests"), "test", true));
        a.tests = own.collect();
    }
    if a.tests.is_empty() {
        a.tests = files_in(&here.join("tests"), "test", true);
    }
    if a.tests.is_empty() {
        return Err(format!(
            "no tests: write some into the folder tests, in files that end in .test, or say where they are (flint {ARG} <plugin.wasm> <tests>)"
        ));
    }
    if a.plugins.is_empty() {
        return Err(format!("no plugin to test: build it first, or say where it is (flint {ARG} <plugin.wasm> <tests>)"));
    }
    a.plugins.dedup();
    a.tests.dedup();
    Ok(a)
}

/// Where the game's data and the plugins' machine code are kept: with the server, if there is
/// one here or beside this program, or else with the user's other caches.
fn cache() -> PathBuf {
    let var = |v: &str| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute());
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("cache")));
    let here = std::env::current_dir().ok().map(|d| d.join("cache"));
    if let Some(there) = [here, beside].into_iter().flatten().find(|d| crate::vanilla::is_ready(&crate::vanilla::folder_in(d))) {
        return there;
    }
    let home = || var("HOME").or_else(|| var("USERPROFILE"));
    let own = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Caches"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| home().map(|h| h.join(".cache")))
    };
    own.map_or_else(|| PathBuf::from("cache"), |d| d.join("flint"))
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let to = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_all(&e.path(), &to)? } else { fs::copy(e.path(), to).map(|_| ())? }
    }
    Ok(())
}

/// The settings of the tests' servers: those the author has for them, with what tests need
/// where they say nothing of it.
fn settings(own: &str) -> Result<String, String> {
    let said: toml::Table = own.parse().map_err(|e| format!("the tests' flint.toml: {e}"))?;
    let land = format!("'{LAND}'");
    let needed = [
        ("level_type", "\"flat\""),
        ("generator_settings", &land),
        ("generate_structures", "false"),
        ("online_mode", "false"),
        ("spawn_protection", "0"),
        ("view_distance", "5"),
        ("simulation_distance", "4"),
    ];
    let missing: String = needed.iter().filter(|(k, _)| !said.contains_key(*k)).map(|(k, v)| format!("{k} = {v}\n")).collect();
    Ok(missing + own)
}

/// A folder of our own that goes when we do.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn called(e: Option<Edition>) -> &'static str {
    match e {
        Some(Edition::Java) => " (Java)",
        Some(Edition::Bedrock) => " (Bedrock)",
        None => "",
    }
}

/// Say whether this Flint runs these plugins, wherever they lie. The process ends with this.
pub fn check(plugins: &[PathBuf]) -> i32 {
    let scratch = Scratch(std::env::temp_dir().join(format!("flint-check-{}", std::process::id())));
    let folder = scratch.0.join("plugins");
    let put = |p: &PathBuf| put(p, &folder).map_err(|e| format!("cannot read {}: {e}", p.display()));
    if let Err(e) = fs::create_dir_all(&folder).map_err(|e| format!("cannot make {}: {e}", folder.display())).and_then(|()| plugins.iter().try_for_each(put)) {
        eprintln!("{e}");
        return 1;
    }
    let settings = crate::plugin::Settings { folder, code_folder: cache().join("plugins"), code_shared: true, ..Default::default() };
    let (lines, good) = crate::plugin::check_folder_and_packs(&settings, &scratch.0.join("world"));
    lines.iter().for_each(|l| println!("{l}"));
    !good as i32
}

/// Copies a plugin into a folder for plugins.
fn put(plugin: &Path, folder: &Path) -> std::io::Result<()> {
    let there = folder.join(plugin.file_name().unwrap_or_default());
    if plugin.is_dir() {
        return copy_all(plugin, &there);
    }
    fs::copy(plugin, there)?;
    // What a script imports, but not what it keeps, nor its settings: each test starts afresh.
    let own = plugin.with_extension("");
    if let Some(name) = own.file_name().filter(|_| is_script(plugin) && own.is_dir()) {
        let to = folder.join(name);
        copy_all(&own, &to)?;
        ["storage.json", crate::plugin::config::FILE].iter().for_each(|file| drop(fs::remove_file(to.join(file))));
    }
    Ok(())
}

/// Whether all tests passed; what there is to say of them goes to `tell`, line by line.
pub fn test(args: Vec<String>, mut tell: impl FnMut(String)) -> Result<bool, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let asked = asked(args, &here)?;
    let mut files = Vec::new();
    let mut wrong = Vec::new();
    for path in &asked.tests {
        let text = fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        match Script::read(&text) {
            Ok(script) => files.push(File { path: path.clone(), script }),
            Err(e) => wrong.push(format!("{}, {e}", shown(path, &here))),
        }
    }
    if !wrong.is_empty() {
        return Err(wrong.join("\n"));
    }
    let mut jobs = Vec::new();
    for (file, f) in files.iter().enumerate() {
        for (test, t) in f.script.tests.iter().enumerate() {
            let name = t.name.to_lowercase();
            if asked.names.is_empty() || asked.names.iter().any(|n| name.contains(&n.to_lowercase())) {
                jobs.extend(f.script.editions(test).into_iter().map(|edition| Job { file, test, edition }));
            }
        }
    }
    if jobs.is_empty() {
        return Err(match &asked.names[..] {
            [] => "there are no tests in these files".into(),
            names => format!("there is no file {0}, and no test has it in its name", names.join(", ")),
        });
    }

    // Everything the servers share is there before the first one starts.
    // (With their whole paths: each server has a folder of its own.)
    let whole = |p: PathBuf| std::path::absolute(&p).unwrap_or(p);
    let cache = whole(cache());
    let vanilla = std::env::var_os("FLINT_VANILLA_DIR").map_or_else(|| crate::vanilla::folder_in(&cache), |d| whole(d.into()));
    crate::vanilla::keep_in(vanilla.clone());
    if !crate::vanilla::is_ready(&vanilla) {
        tell("The game's data comes from Mojang, this once...".into());
    }
    crate::vanilla::ensure()?;
    // (Flint's own tests have one folder for it.)
    #[cfg(test)]
    let code = crate::plugin::runtime_tests::code_folder();
    #[cfg(not(test))]
    let code = cache.join("plugins");
    let scratch = Scratch(std::env::temp_dir().join(format!("flint-tests-{}", std::process::id())));
    let failed = |e: std::io::Error| format!("cannot make a server for the tests in {}: {e}", scratch.0.display());
    let server = scratch.0.join("server");
    fs::create_dir_all(server.join("plugins")).map_err(failed)?;
    // What the author wants there: settings, other plugins, plugins' own files.
    for dir in asked.tests.iter().filter_map(|t| t.parent()).map(|d| d.join("server")).filter(|d| d.is_dir()) {
        copy_all(&dir, &server).map_err(failed)?;
    }
    let toml = server.join("flint.toml");
    fs::write(&toml, settings(&fs::read_to_string(&toml).unwrap_or_default())?).map_err(failed)?;
    for p in &asked.plugins {
        put(p, &server.join("plugins")).map_err(failed)?;
    }
    let (lines, good) =
        crate::plugin::check_folder(&crate::plugin::Settings { folder: server.join("plugins"), code_folder: code.clone(), code_shared: true, ..Default::default() });
    if !good {
        return Err(lines.join("\n"));
    }

    let started = Instant::now();
    let (next, (done, over)) = (AtomicUsize::new(0), mpsc::channel());
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(jobs.len());
    let mut lost = 0;
    std::thread::scope(|s| {
        for _ in 0..workers {
            let (done, next, jobs, files, server, scratch, code, vanilla) = (done.clone(), &next, &jobs, &files, &server, &scratch, &code, &vanilla);
            s.spawn(move || {
                while let Some((n, job)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|n| Some((n, jobs.get(n)?))) {
                    let folder = scratch.0.join(n.to_string());
                    let started = Instant::now();
                    let (failed, ticks) = play(job, &files[job.file], server, &folder, code, vanilla)
                        .unwrap_or_else(|e| (Some(Failed { line: 0, step: String::new(), why: vec![e] }), 0));
                    let _ = fs::remove_dir_all(&folder);
                    let _ = done.send((n, Outcome { failed, ticks, took: started.elapsed() }));
                }
            });
        }
        drop(done);
        // Told in the order they stand in the files.
        let mut came: Vec<Option<Outcome>> = jobs.iter().map(|_| None).collect();
        let (mut told, mut file) = (0, usize::MAX);
        for (n, outcome) in over {
            came[n] = Some(outcome);
            while let Some(o) = came.get_mut(told).and_then(Option::take) {
                let job = &jobs[told];
                let f = &files[job.file];
                if file != job.file {
                    tell(shown(&f.path, &here));
                    file = job.file;
                }
                tell(line(&f.script.tests[job.test].name, job.edition, &o));
                lost += o.failed.is_some() as usize;
                told += 1;
            }
        }
    });
    let (all, took) = (jobs.len(), started.elapsed().as_secs_f64());
    let tests = |n: usize| if n == 1 { "1 test".to_string() } else { format!("{n} tests") };
    tell(String::new());
    tell(format!("{} in {took:.1} s", if lost == 0 { format!("{} passed", tests(all)) } else { format!("{lost} of {} failed", tests(all)) }));
    Ok(lost == 0)
}

/// A path as somebody in the folder `here` would write it.
fn shown(path: &Path, here: &Path) -> String {
    path.strip_prefix(here).unwrap_or(path).display().to_string()
}

/// What is said of a test.
fn line(name: &str, edition: Option<Edition>, o: &Outcome) -> String {
    let Some(f) = &o.failed else { return format!("  ok    {name}{} ({} ticks, {:.2} s)", called(edition), o.ticks, o.took.as_secs_f64()) };
    let mut out = format!("  FAIL  {name}{}", called(edition));
    if f.line > 0 {
        out += &format!("\n        line {}: {}", f.line, f.step);
    }
    f.why.iter().flat_map(|w| w.lines()).for_each(|l| out += &format!("\n        {l}"));
    out
}

/// This program once more, as a server that plays a test.
#[cfg(not(test))]
fn flint() -> std::io::Result<Command> {
    let mut c = Command::new(std::env::current_exe()?);
    c.arg(PLAY_ARG);
    Ok(c)
}

/// In the tests of Flint itself: their program has one that is the server.
#[cfg(test)]
fn flint() -> std::io::Result<Command> {
    let mut c = Command::new(std::env::current_exe()?);
    c.args(["--exact", "game::sim::playtest::tests::a_server_that_plays_a_test", "--nocapture"]);
    c.env(TOLD, PLAY_ARG).env("RUST_MIN_STACK", (64 << 20).to_string());
    Ok(c)
}

/// Play a test in a folder of its own.
fn play(job: &Job, f: &File, server: &Path, folder: &Path, code: &Path, vanilla: &Path) -> Result<(Option<Failed>, u32), String> {
    let wrong = |e: std::io::Error| format!("cannot start a server in {}: {e}", folder.display());
    copy_all(server, folder).map_err(wrong)?;
    let (mut ticks, mut clock) = (0, None);
    for part in 0..parts(&f.script.steps(job.test)).len() {
        let order = Order { file: f.path.clone(), test: job.test, part, bedrock: job.edition.map(|e| e == Edition::Bedrock), code: code.to_path_buf(), clock };
        fs::write(folder.join(PART), serde_json::to_string(&order).map_err(|e| e.to_string())?).map_err(wrong)?;
        let _ = fs::remove_file(folder.join(REPORT));
        let log = fs::File::create(folder.join(LOG)).map_err(wrong)?;
        let mut flint = flint().map_err(wrong)?;
        flint.current_dir(folder).env("FLINT_VANILLA_DIR", vanilla);
        let mut child = flint.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log).spawn().map_err(wrong)?;
        let ended = wait(&mut child).map_err(wrong)?;
        let report = fs::read_to_string(folder.join(REPORT)).ok().and_then(|r| serde_json::from_str::<Report>(&r).ok());
        let Some(report) = report else {
            let log = fs::read_to_string(folder.join(LOG)).unwrap_or_default();
            let last: Vec<&str> = log.lines().rev().take(15).collect();
            let what = if ended {
                "the server fell over. The end of its log:".to_string()
            } else {
                format!("the test did not end in {} s. The end of the log:", LONGEST.as_secs())
            };
            return Err(std::iter::once(what.as_str()).chain(last.into_iter().rev()).collect::<Vec<_>>().join("\n"));
        };
        ticks += report.ticks;
        clock = Some(report.clock);
        if report.failed.is_some() {
            return Ok((report.failed, ticks));
        }
    }
    Ok((None, ticks))
}

/// Whether a server ends by itself. One that does not is stopped.
fn wait(child: &mut Child) -> std::io::Result<bool> {
    let started = Instant::now();
    while started.elapsed() < LONGEST {
        if child.try_wait()?.is_some() {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    child.kill()?;
    child.wait()?;
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[&str]) -> Scratch {
        let s = Scratch(std::env::temp_dir().join(format!("flint-playtest-{}-{name}", std::process::id())));
        for f in files {
            let p = s.0.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "").unwrap();
        }
        s
    }

    /// Without a word, a plugin's project is tested with the tests in it.
    #[test]
    fn what_is_tested() {
        let s = folder(
            "asked",
            &["target/wasm32-wasip2/release/shop.wasm", "tests/a.test", "tests/more/b.test", "tests/server/flint.toml", "other/x.wasm", "empty/readme.txt"],
        );
        let ask = |args: &[&str]| asked(args.iter().map(|a| a.to_string()).collect(), &s.0);
        let at = |files: &[&str]| files.iter().map(|f| s.0.join(f)).collect::<Vec<_>>();
        let all = ask(&[]).unwrap();
        assert_eq!((all.plugins, all.tests), (at(&["target/wasm32-wasip2/release/shop.wasm"]), at(&["tests/a.test", "tests/more/b.test"])));
        let some = ask(&["other", "tests/a.test", "greets"]).unwrap();
        assert_eq!(some, Asked { plugins: at(&["other/x.wasm"]), tests: at(&["tests/a.test"]), names: vec!["greets".into()] });
        assert!(ask(&["empty"]).unwrap_err().contains("no plugins"));
        assert!(ask(&["tests/c.test"]).unwrap_err().contains("there is no tests/c.test"));
        assert!(ask(&["tests/server/flint.toml"]).unwrap_err().contains("neither"));
        let bare = folder("bare", &["tests/a.test"]);
        assert!(asked(Vec::new(), &bare.0).unwrap_err().contains("build it first"));
    }

    /// The author's settings stay; what tests need is added where they say nothing.
    #[test]
    fn settings_of_the_servers() {
        let s: toml::Table = settings("level_type = \"normal\"\n[plugins]\ntimeout_ms = 5\n").unwrap().parse().unwrap();
        assert_eq!((s["level_type"].as_str(), s["online_mode"].as_bool()), (Some("normal"), Some(false)));
        assert_eq!(s["plugins"]["timeout_ms"].as_integer(), Some(5));
        let own: toml::Table = settings("").unwrap().parse().unwrap();
        assert_eq!((own["level_type"].as_str(), own["generator_settings"].as_str()), (Some("flat"), Some(LAND)));
        assert!(settings("level_type").unwrap_err().contains("flint.toml"));
    }

    #[test]
    fn restarts_part_a_test() {
        let s = Script::read("test a\nAlex joins\nserver restarts\nAlex joins\nwait 1 tick").unwrap();
        assert_eq!(parts(&s.steps(0)).iter().map(Vec::len).collect::<Vec<_>>(), [1, 2]);
    }
}
