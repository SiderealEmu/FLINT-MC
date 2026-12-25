//! `/debug` (tick timer and function tracing), `/perf` (a 10-second report), `/jfr` (a
//! tick-time recording; Flint has no JVM, so it writes its own JSON summary) and
//! `/fetchprofile` (player profiles from Mojang, players and mannequins).

use super::*;
use crate::nbt::{Compound, Tag};
use std::time::Instant;

/// Output that background work (profile lookups, reports) hands back to the game loop.
pub(in crate::game::sim) enum Later {
    Ok(Source, Text),
    Fail(Source, Text),
    /// Whose a name is, as Mojang says.
    Who(String, Result<Option<(Uuid, String)>, String>),
}

/// A recording of tick times (`/perf`, `/jfr`).
struct Run {
    src: Option<Source>,
    start: Instant,
    start_tick: u64,
    /// When the recording started, as a file-name timestamp.
    stamp: String,
    /// Each tick's duration in microseconds.
    ticks: Vec<u32>,
    /// Players online at each tick.
    players: Vec<u16>,
}

impl Run {
    fn new(src: Option<Source>, tick: u64, stamp: String) -> Run {
        Run { src, start: Instant::now(), start_tick: tick, stamp, ticks: Vec::new(), players: Vec::new() }
    }

    /// Tick time statistics in milliseconds: (mean, min, max, p50, p95, p99).
    fn stats(&self) -> [f64; 6] {
        if self.ticks.is_empty() {
            return [0.0; 6];
        }
        let mut v: Vec<u32> = self.ticks.clone();
        v.sort_unstable();
        let ms = |us: u32| us as f64 / 1000.0;
        let pct = |p: f64| ms(v[((v.len() - 1) as f64 * p).round() as usize]);
        let mean = v.iter().map(|&x| x as f64).sum::<f64>() / v.len() as f64 / 1000.0;
        [mean, ms(v[0]), ms(v[v.len() - 1]), pct(0.5), pct(0.95), pct(0.99)]
    }
}

#[derive(Default)]
pub(in crate::game::sim) struct Profiling {
    /// `/debug start` waits for the next tick (vanilla `debugCommandProfilerDelayStart`).
    debug_pending: bool,
    debug: Option<(Instant, u64)>,
    /// `/perf start` begins at the next tick, reporting to this source.
    perf_pending: Option<Source>,
    perf: Option<Run>,
    perf_stop: bool,
    jfr: Option<Run>,
    later: Arc<parking_lot::Mutex<Vec<Later>>>,
    /// Background jobs whose reply has not been handed over yet.
    jobs: usize,
}

impl Profiling {
    /// Something is asked beside the game, with so many answers to come: where they go.
    pub fn asking(&mut self, answers: usize) -> Arc<parking_lot::Mutex<Vec<Later>>> {
        self.jobs += answers;
        self.later.clone()
    }

    /// Something needs the tick loop even with nobody online (Flint stops ticking then;
    /// vanilla keeps its loop, and these, running while paused).
    pub fn active(&self) -> bool {
        self.debug_pending || self.debug.is_some() || self.perf_pending.is_some() || self.perf.is_some() || self.jfr.is_some() || self.jobs > 0
    }
}

/// Vanilla `Util.getFilenameFormattedDateTime` (`yyyy-MM-dd_HH.mm.ss`), in UTC.
fn file_stamp(sep_date: &str, sep_time: &str, time_fmt_dots: bool) -> String {
    let d = super::admin::now_date(); // "yyyy-MM-dd HH:mm:ss +0000"
    let (date, rest) = d.split_at(10);
    let time = &rest[1..9];
    let time = if time_fmt_dots { time.replace(':', ".") } else { time.replace(':', "") };
    format!("{date}{sep_date}{time}{sep_time}")
}

/// A stored game profile (vanilla `ExtraCodecs.STORED_GAME_PROFILE`): id, name and
/// properties (left out when there are none).
pub(super) fn profile_tag(uuid: Uuid, name: &str, props: &[crate::java::auth::Property]) -> Tag {
    let mut c = Compound::new();
    c.insert("id", Tag::IntArray(uuid_ints(uuid).to_vec()));
    c.insert("name", Tag::String(name.to_string()));
    if !props.is_empty() {
        let list = props
            .iter()
            .map(|p| {
                let mut e = Compound::new();
                e.insert("name", Tag::String(p.name.clone()));
                e.insert("value", Tag::String(p.value.clone()));
                if let Some(s) = &p.signature {
                    e.insert("signature", Tag::String(s.clone()));
                }
                Tag::Compound(e)
            })
            .collect();
        c.insert("properties", Tag::List(10, list));
    }
    Tag::Compound(c)
}

fn uuid_ints(u: Uuid) -> [i32; 4] {
    let v = u.as_u128();
    [(v >> 96) as i32, (v >> 64) as i32, (v >> 32) as i32, v as i32]
}

/// Vanilla `FetchProfileCommand.reportResolvedProfile`: the message with its four buttons.
fn resolved_message(key: &str, arg: Text, profile: &Tag) -> Text {
    let mut profile = profile.clone();
    crate::nbt::java_map_order(&mut profile);
    let snbt = crate::command::snbt::to_snbt(&profile);
    let mut head = Compound::new();
    head.insert("player", profile);
    let head_snbt = crate::command::snbt::to_snbt(&Tag::Compound(head.clone()));
    let head = Text(Tag::Compound(head)).color("white");
    let buttons = [
        Text::key("commands.fetchprofile.copy_component").copy_on_click(&snbt),
        Text::key("commands.fetchprofile.give_item").run_on_click(&format!("give @s minecraft:player_head[profile={snbt}]")),
        Text::key("commands.fetchprofile.summon_mannequin").run_on_click(&format!("summon minecraft:mannequin ~ ~ ~ {{profile:{snbt}}}")),
        Text::tr("commands.fetchprofile.copy_text", vec![head]).copy_on_click(&head_snbt),
    ];
    let mut list = Text::empty();
    for (i, b) in buttons.into_iter().enumerate() {
        if i > 0 {
            list = list.append(Text::plain(" "));
        }
        list = list.append(Text::tr("chat.square_brackets", vec![b.color("green")]));
    }
    Text::tr(key, vec![arg, list])
}

/// Mojang's profile lookups, off the game thread.
pub(super) mod mojang {
    use crate::java::auth::Profile;
    use uuid::Uuid;

    fn agent(seconds: u64) -> ureq::Agent {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(seconds))).http_status_as_error(false).build().into()
    }

    /// The account of a name (`MinecraftServicesProfileRepository.findProfileByName`): none, when
    /// Mojang has no such player.
    pub fn account(services: &str, name: &str) -> Result<Option<(Uuid, String)>, String> {
        let lower = name.to_lowercase();
        let safe: String = lower.bytes().map(|b| if b.is_ascii_alphanumeric() || b"_-.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let ask = |url: String| -> Result<Option<(Uuid, String)>, String> {
            let mut resp = agent(5).get(&url).call().map_err(|e| e.to_string())?;
            match resp.status().as_u16() {
                200 => {}
                204 | 404 => return Ok(None),
                other => return Err(format!("the answer was {other}")),
            }
            let v: serde_json::Value = serde_json::from_str(&resp.body_mut().read_to_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let uuid = v["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()).ok_or("an answer without an account")?;
            // (Only whom was asked for: an answer about somebody else is none.)
            let real = v["name"].as_str().filter(|n| n.eq_ignore_ascii_case(name)).ok_or("an answer about another name")?;
            Ok(Some((uuid, real.to_string())))
        };
        let services = services.trim_end_matches('/');
        ask(format!("{services}/minecraft/profile/lookup/name/{safe}")).or_else(|e| {
            // Mojang's older address knows the same names, and is not always down at the same time.
            if services == "https://api.minecraftservices.com" { ask(format!("https://api.mojang.com/users/profiles/minecraft/{safe}")).map_err(|_| e) } else { Err(e) }
        })
    }

    /// The session server's signed profile for an id.
    pub fn profile(base: &str, id: Uuid) -> Option<Profile> {
        let url = format!("{}/session/minecraft/profile/{}?unsigned=false", base.trim_end_matches('/'), id.simple());
        let mut resp = agent(10).get(&url).call().ok()?;
        if resp.status().as_u16() != 200 {
            return None;
        }
        let body = resp.body_mut().read_to_string().ok()?;
        crate::java::auth::parse_profile(&body).ok().flatten()
    }
}

const SESSION_SERVER: &str = "https://sessionserver.mojang.com";

impl Sim {
    /// The start of a tick: hand over background results, start pending profilers.
    pub(in crate::game::sim) fn prof_tick_start(&mut self) {
        let later = std::mem::take(&mut *self.cmd.prof.later.lock());
        self.cmd.prof.jobs = self.cmd.prof.jobs.saturating_sub(later.len());
        for l in later {
            let origin = match &l {
                Later::Ok(src, _) | Later::Fail(src, _) => src.origin,
                Later::Who(..) => Origin::Quiet,
            };
            match l {
                Later::Who(name, answer) => {
                    self.mojang_said(name, answer);
                    continue;
                }
                Later::Ok(src, msg) => ok!(self, &src, msg, false),
                Later::Fail(src, msg) => self.fail(&src, msg),
            }
            // Between commands the console's replies go to the log; RCON has already
            // answered, so late replies are lost (as in vanilla).
            for line in std::mem::take(&mut self.cmd.out) {
                if origin == Origin::Console {
                    log::info!("{line}");
                }
            }
        }
        let p = &mut self.cmd.prof;
        if p.debug_pending {
            p.debug_pending = false;
            p.debug = Some((Instant::now(), self.tick));
        }
        if let Some(src) = p.perf_pending.take() {
            p.perf = Some(Run::new(Some(src), self.tick, file_stamp("_", "", true)));
            p.perf_stop = false;
        }
    }

    /// The end of a tick: record its time; `/perf` stops after 10 seconds.
    pub(in crate::game::sim) fn prof_tick_end(&mut self, started: Instant) {
        let p = &mut self.cmd.prof;
        if p.perf.is_none() && p.jfr.is_none() {
            return;
        }
        let us = started.elapsed().as_micros().min(u32::MAX as u128) as u32;
        let players = self.players.total().min(u16::MAX as usize) as u16;
        for run in [p.perf.as_mut(), p.jfr.as_mut()].into_iter().flatten() {
            run.ticks.push(us);
            run.players.push(players);
        }
        let done = p.perf.as_ref().is_some_and(|r| p.perf_stop || r.start.elapsed().as_secs_f64() >= 10.0);
        if done {
            self.finish_perf();
        }
    }

    /// Vanilla `PerfCommand.whenStopped` + `saveResults`: the message now, the zip later.
    fn finish_perf(&mut self) {
        let Some(run) = self.cmd.prof.perf.take() else { return };
        self.cmd.prof.perf_stop = false;
        let Some(src) = run.src.clone() else { return };
        let secs = run.start.elapsed().as_secs_f64();
        let ticks = run.ticks.len();
        ok!(self, &src, Text::tr("commands.perf.stopped", vec![t(crate::command::snbt::java_fixed(secs, 2)), t(ticks), t(crate::command::snbt::java_fixed(ticks as f64 / secs, 2))]), false);
        let level = self.world.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "world".into());
        let system = self.system_report();
        let later = self.cmd.prof.later.clone();
        self.cmd.prof.jobs += 1;
        std::thread::spawn(move || {
            let name = format!("{}-{level}-26.4.1", run.stamp);
            let dir = std::path::Path::new("debug/profiling");
            let msg = (|| -> std::io::Result<String> {
                std::fs::create_dir_all(dir)?;
                let mut file = format!("{name}.zip");
                let mut n = 1;
                while dir.join(&file).exists() {
                    file = format!("{name} ({n}).zip");
                    n += 1;
                }
                let [mean, min, max, p50, p95, p99] = run.stats();
                let secs = run.start.elapsed().as_secs_f64().max(1e-9);
                let summary = format!(
                    "---- Flint performance profile ----\nTicks: {}\nDuration: {:.2} s\nTicks per second: {:.2}\nTick time (ms): mean {mean:.3}, min {min:.3}, p50 {p50:.3}, p95 {p95:.3}, p99 {p99:.3}, max {max:.3}\n",
                    run.ticks.len(),
                    secs,
                    run.ticks.len() as f64 / secs,
                );
                let mut csv = String::from("@tick,tickTimeMs,players\n");
                for (i, (&us, &pl)) in run.ticks.iter().zip(&run.players).enumerate() {
                    csv.push_str(&format!("{},{:.3},{pl}\n", run.start_tick + i as u64 + 1, us as f64 / 1000.0));
                }
                write_zip(&dir.join(&file), &[("system.txt", system.into_bytes()), ("server/profiling.txt", summary.into_bytes()), ("server/metrics/ticking.csv", csv.into_bytes())])?;
                Ok(file)
            })();
            later.lock().push(match msg {
                Ok(file) => Later::Ok(src, Text::tr("commands.perf.reportSaved", vec![t(file)])),
                Err(e) => {
                    log::error!("Failed to create debug report: {e}");
                    Later::Fail(src, Text::key("commands.perf.reportFailed"))
                }
            });
        });
    }

    /// A loop turn with nobody online: no game tick, but the profilers and background
    /// replies keep going (vanilla's paused server).
    pub(in crate::game::sim) fn idle_tick(&mut self) {
        let started = Instant::now();
        self.prof_tick_start();
        if self.plugins.has_work() {
            self.plugin_tick();
        }
        self.prof_tick_end(started);
    }

    /// Vanilla `SystemReport` lines for the server.
    fn system_report(&self) -> String {
        let names: Vec<String> = self.players.all().map(|p| p.snap.name.to_string()).collect();
        format!(
            "-- System Details --\nDetails:\n\tMinecraft Version: 26.4.1\n\tMinecraft Version ID: 26.4.1\n\tServer Software: Flint {}\n\tOperating System: {} ({})\n\tCPUs: {}\n\tPlayer Count: {}; {:?}\n\tData Packs: {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
            names.len(),
            names,
            self.cmd.fns.selected.join(", "),
        )
    }

    /// `/debug start|stop|function` (vanilla `DebugCommand`).
    pub(super) fn cmd_debug(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        match a.path().get(1).copied() {
            Some("start") => {
                let p = &mut self.cmd.prof;
                if p.debug_pending || p.debug.is_some() {
                    return Err(CmdError::key("commands.debug.alreadyRunning"));
                }
                p.debug_pending = true;
                ok!(self, src, Text::key("commands.debug.started"), true);
                Ok(0)
            }
            Some("stop") => {
                let p = &mut self.cmd.prof;
                if !p.debug_pending && p.debug.is_none() {
                    return Err(CmdError::key("commands.debug.notRunning"));
                }
                // Stopped before the next tick started it: empty results, and the pending
                // start still happens (as in vanilla).
                let (secs, ticks) = match p.debug.take() {
                    Some((start, tick)) => (start.elapsed().as_secs_f64(), self.tick - tick),
                    None => (0.0, 0),
                };
                let tps = ticks as f64 / secs;
                let tps_text = crate::command::snbt::java_fixed(tps, 2);
                ok!(self, src, Text::tr("commands.debug.stopped", vec![t(crate::command::snbt::java_fixed(secs, 2)), t(ticks), t(tps_text)]), true);
                Ok(if tps.is_finite() { tps as i32 } else { 0 })
            }
            // (`/debug function` runs in chain.rs.)
            _ => Ok(0),
        }
    }

    /// `/perf start|stop` (vanilla `PerfCommand`).
    pub(super) fn cmd_perf(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = &mut self.cmd.prof;
        if a.path().get(1) == Some(&"start") {
            if p.perf.is_some() {
                return Err(CmdError::key("commands.perf.alreadyRunning"));
            }
            p.perf_pending = Some(src.clone());
            ok!(self, src, Text::key("commands.perf.started"), false);
        } else {
            if p.perf.is_none() {
                return Err(CmdError::key("commands.perf.notRunning"));
            }
            p.perf_stop = true;
        }
        Ok(0)
    }

    /// `/jfr start|stop` (vanilla `JfrCommand`): Flint records tick times and player counts
    /// and writes a JSON summary to `debug/server-<time>.json`.
    pub(super) fn cmd_jfr(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        if a.path().get(1) == Some(&"start") {
            if self.cmd.prof.jfr.is_some() {
                log::warn!("Profiling already in progress");
                return Err(CmdError::key("commands.jfr.start.failed"));
            }
            let stamp = file_stamp("-", "", false);
            log::info!("Started flight recorder profiling - will dump to debug/server-{stamp}.json on stop command");
            self.cmd.prof.jfr = Some(Run::new(None, self.tick, stamp));
            ok!(self, src, Text::key("commands.jfr.started"), false);
            return Ok(1);
        }
        let Some(run) = self.cmd.prof.jfr.take() else { return Err(CmdError::tr("commands.jfr.dump.failed", vec![t("Not currently profiling")])) };
        let path = format!("debug/server-{}.json", run.stamp);
        let [mean, min, max, p50, p95, p99] = run.stats();
        let secs = run.start.elapsed().as_secs_f64();
        let json = serde_json::json!({
            "startedTick": run.start_tick,
            "durationMs": (secs * 1000.0).round() as u64,
            "ticks": run.ticks.len(),
            "ticksPerSecond": if secs > 0.0 { run.ticks.len() as f64 / secs } else { 0.0 },
            "serverTick": { "meanMs": mean, "minMs": min, "p50Ms": p50, "p95Ms": p95, "p99Ms": p99, "maxMs": max },
            "players": { "max": run.players.iter().copied().max().unwrap_or(0) },
            "tickTimesMs": run.ticks.iter().map(|&us| us as f64 / 1000.0).collect::<Vec<_>>(),
        });
        let written = std::fs::create_dir_all("debug").and_then(|_| std::fs::write(&path, serde_json::to_string_pretty(&json).unwrap_or_default()));
        if let Err(e) = written {
            return Err(CmdError::tr("commands.jfr.dump.failed", vec![t(e.to_string())]));
        }
        let abs = std::fs::canonicalize(&path).map(|p| p.display().to_string()).unwrap_or_else(|_| path.clone());
        let file = Text::plain(path.clone()).underlined().copy_on_click(&abs).hover(Text::key("chat.copy.click"));
        ok!(self, src, Text::tr("commands.jfr.stopped", vec![file]), false);
        Ok(1)
    }

    /// `/fetchprofile name|id|entity` (vanilla `FetchProfileCommand`).
    pub(super) fn cmd_fetchprofile(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let later = self.cmd.prof.later.clone();
        let src2 = src.clone();
        match p.get(1).copied() {
            Some("name") => {
                let name = a.str("name").unwrap_or("").to_string();
                let cached = self.cmd.admin.cached_profile(&name).map(|k| k.0);
                let offline = !self.cmd.admin.settings.online_mode;
                let services = self.cmd.admin.settings.services_server.clone();
                let arg = Text::plain(name.clone());
                self.cmd.prof.jobs += 1;
                std::thread::spawn(move || {
                    let found = super::whois::java_name(&name)
                        .then(|| {
                            let id = cached.or_else(|| mojang::account(&services, &name).ok().flatten().map(|a| a.0)).or_else(|| offline.then(|| super::admin::offline_uuid(&name)))?;
                            mojang::profile(SESSION_SERVER, id)
                        })
                        .flatten();
                    later.lock().push(match found {
                        Some(pr) => Later::Ok(src2, resolved_message("commands.fetchprofile.name.success", arg, &profile_tag(pr.uuid, &pr.name, &pr.properties))),
                        None => Later::Fail(src2, Text::tr("commands.fetchprofile.name.failure", vec![arg])),
                    });
                });
                Ok(1)
            }
            Some("id") => {
                let Some(Arg::Uuid(id)) = a.get("id") else { return Err(CmdError::key("argument.uuid.invalid")) };
                let id = *id;
                self.cmd.prof.jobs += 1;
                std::thread::spawn(move || {
                    let arg = Text::plain(id.hyphenated().to_string());
                    later.lock().push(match mojang::profile(SESSION_SERVER, id) {
                        Some(pr) => Later::Ok(src2, resolved_message("commands.fetchprofile.id.success", arg, &profile_tag(pr.uuid, &pr.name, &pr.properties))),
                        None => Later::Fail(src2, Text::tr("commands.fetchprofile.id.failure", vec![arg])),
                    });
                });
                Ok(1)
            }
            _ => {
                let id = self.arg_entity(a, "entity", src)?;
                self.enter_ent(id);
                let msg = self.profile_message(id).map_err(|name| CmdError::tr("commands.fetchprofile.no_profile", vec![name]))?;
                ok!(self, src, msg, false);
                Ok(1)
            }
        }
    }
}

impl Sim {
    /// The profile of a player or mannequin with its buttons, or the name of what has none.
    fn profile_message(&mut self, id: i32) -> Result<Text, Text> {
        let name = self.display_name(id);
        let profile = if let Some(pl) = self.players.get(&id) {
            profile_tag(pl.snap.uuid, &pl.snap.name, &pl.snap.properties)
        } else if self.ent(id).is_some_and(|e| e.ty == "minecraft:mannequin") {
            // A mannequin's profile as stored (an empty one shows an unknown head).
            self.ent_nbt(id).and_then(|n| n.get("profile").cloned()).unwrap_or_else(|| Tag::Compound(Compound::new()))
        } else {
            return Err(name);
        };
        Ok(resolved_message("commands.fetchprofile.entity.success", name, &profile))
    }

    /// `FetchProfileCommand.printForAvatar`: `target`'s profile in player `id`'s chat, if it
    /// has one.
    pub(in crate::game::sim) fn show_profile(&mut self, id: i32, target: i32) {
        if let Ok(msg) = self.profile_message(target)
            && let Some(p) = self.players.get(&id)
        {
            p.send(Event::Message { text: Arc::new(msg), overlay: false });
        }
    }
}

/// A zip file of stored (uncompressed) entries.
fn write_zip(path: &std::path::Path, files: &[(&str, Vec<u8>)]) -> std::io::Result<()> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let d = super::admin::now_date();
    let num = |s: &str| s.parse::<u16>().unwrap_or(0);
    let (y, mo, da) = (num(&d[0..4]), num(&d[5..7]), num(&d[8..10]));
    let rem = secs.rem_euclid(86400);
    let time = ((rem / 3600) as u16) << 11 | (((rem / 60) % 60) as u16) << 5 | ((rem % 60) / 2) as u16;
    let date = (y.saturating_sub(1980)) << 9 | mo << 5 | da;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let crc = crc.sum();
        let offset = out.len() as u32;
        let header = |sig: u32, central_entry: bool| {
            let mut h = Vec::new();
            h.extend_from_slice(&sig.to_le_bytes());
            if central_entry {
                h.extend_from_slice(&20u16.to_le_bytes());
            }
            h.extend_from_slice(&20u16.to_le_bytes());
            h.extend_from_slice(&0x0800u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&time.to_le_bytes());
            h.extend_from_slice(&date.to_le_bytes());
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            if central_entry {
                // Comment length, disk, internal and external attributes.
                h.extend_from_slice(&[0; 10]);
                h.extend_from_slice(&offset.to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        out.extend(header(0x0403_4b50, false));
        out.extend_from_slice(data);
        central.extend(header(0x0201_4b50, true));
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(path, out)
}

/// Vanilla `DebugCommand.Tracer`: writes what `/debug function` sees, with the same
/// indentation and quirks (an error line is not ended before the next command).
#[derive(Default)]
pub(in crate::game::sim) struct Tracer {
    pub out: String,
    path: std::path::PathBuf,
    last_indent: i32,
    waiting: bool,
}

impl Tracer {
    fn indent_and_save(&mut self, v: i32) {
        self.print_indent(v);
        self.last_indent = v;
    }
    fn print_indent(&mut self, v: i32) {
        for _ in 0..v + 1 {
            self.out.push_str("    ");
        }
    }
    fn new_line(&mut self) {
        if self.waiting {
            self.out.push('\n');
            self.waiting = false;
        }
    }
    pub fn on_command(&mut self, depth: i32, cmd: &str) {
        self.new_line();
        self.indent_and_save(depth);
        self.out.push_str("[C] ");
        self.out.push_str(cmd);
        self.waiting = true;
    }
    pub fn on_return(&mut self, depth: i32, cmd: &str, result: i32) {
        if self.waiting {
            self.out.push_str(&format!(" -> {result}\n"));
            self.waiting = false;
        } else {
            self.indent_and_save(depth);
            self.out.push_str(&format!("[R = {result}] {cmd}\n"));
        }
    }
    pub fn on_call(&mut self, depth: i32, id: &str, size: usize) {
        self.new_line();
        self.indent_and_save(depth);
        self.out.push_str(&format!("[F] {id} size={size}\n"));
    }
    pub fn on_error(&mut self, msg: &str) {
        self.new_line();
        self.indent_and_save(self.last_indent + 1);
        self.out.push_str("[E] ");
        self.out.push_str(msg);
    }
    pub fn message(&mut self, msg: &str) {
        self.new_line();
        self.print_indent(self.last_indent + 1);
        self.out.push_str("[M] ");
        self.out.push_str(msg);
        self.out.push('\n');
    }
}

impl Sim {
    /// `/debug function <name>` (vanilla `DebugCommand.TraceCustomExecutor`).
    pub(super) fn debug_function(&mut self, frame: &Arc<chain::Frame>, a: &Args, src: &Source, returning: bool) -> CResult<()> {
        if returning {
            return Err(CmdError::key("commands.debug.function.noReturnRun"));
        }
        if self.cmd.trace.is_some() {
            return Err(CmdError::key("commands.debug.function.noRecursion"));
        }
        let (_, list) = self.function_arg(a, "name")?;
        let file = format!("debug-trace-{}.txt", file_stamp("_", "", true));
        let mut bodies = functions::Called::with_capacity(list.len());
        let path = std::path::Path::new("debug").join(&file);
        if let Err(e) = std::fs::create_dir_all("debug").and_then(|_| std::fs::write(&path, "")) {
            log::warn!("Tracing failed: {e}");
            self.fail(src, Text::key("commands.debug.function.traceFailed"));
        } else {
            self.cmd.trace = Some(Box::new(Tracer { path, ..Tracer::default() }));
            for f in &list {
                match self.instantiate(f, None) {
                    Ok(body) => bodies.push(body),
                    Err(e) => self.fail(src, e),
                }
            }
        }
        let total: usize = bodies.iter().map(|b| b.len()).sum();
        let msg = if bodies.len() == 1 {
            Text::tr("commands.debug.function.success.single", vec![t(total), t(&bodies[0].id), t(&file)])
        } else {
            Text::tr("commands.debug.function.success.multiple", vec![t(total), t(bodies.len()), t(&file)])
        };
        let by = Source { origin: Origin::Trace, level: src.level.max(2), ..src.clone() };
        self.chain_traced(frame, bodies, by, (src.clone(), msg));
        Ok(())
    }

    /// The chain ended, and with it the trace.
    pub(super) fn trace_end(&mut self) {
        let Some(tr) = self.cmd.trace.take() else { return };
        if let Err(e) = std::fs::write(&tr.path, &tr.out) {
            log::warn!("Tracing failed: {e}");
        }
    }

    /// A command failed while `/debug function` traces.
    pub(super) fn trace_error(&mut self, msg: &Text) {
        if let Some(tr) = self.cmd.trace.as_mut() {
            tr.on_error(&msg.to_plain());
        }
    }
}
