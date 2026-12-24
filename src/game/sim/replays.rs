//! Recordings (`crate::replay`): making them, and playing them back.
//!
//! While something is recorded, what players are told is written down as it goes out
//! (`Players::overhear`, `Player::send`), and each tick's worth of it goes to the recording's own
//! thread. While nothing is, there is one empty `Option` to be looked at.
//!
//! A recording is watched as a world of its own that nothing happens in by itself: the land lies
//! in it as files, whoever watches is a spectator there (watch.rs), and the events are sent as
//! they were then. So both editions show it as they show the game, and it can be flown through,
//! stopped, slowed down, sped up and wound back. Everyone who watches the same show sees the same
//! moment of it.

use super::commands::Origin;
use super::watch::{Gaze, What, Watching};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::form::Form;
use crate::game::time::WeatherUpdate;
use crate::plugin as pl;
use crate::replay::file::{self, Head, In};
use crate::replay::play::{self, Answer, Change, Loader, Note, Part, Script, Was, What as Told};
use crate::replay::record::{Batch, Here, Recorder, Tape};
use crate::replay::stage::{Body as Shown, Sky, Stage};
use crate::world::dim::Dim;
use crate::world::made::Made;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// The level of those who may record and watch, as for `/spectate`.
pub(super) const NEEDS: u8 = 2;
/// Who the menus belong to, among plugins' forms.
pub(super) const MENU: &str = "flint:replays";
/// So many block changes are done in a tick while a show is wound to another place.
const HASTE: usize = 4000;
/// From this speed on nobody could tell the noises apart.
const TOO_FAST: f64 = 4.0;
/// So many changes in a tick, and clients are sent the chunks again.
const MANY: usize = 1024;
/// A show nobody watches is over after this many ticks.
const DESERTED: u32 = 100;

#[derive(Default)]
pub(super) struct Replays {
    recordings: Vec<Recording>,
    /// Stopped, but not all written yet.
    closing: Vec<Recording>,
    shows: Vec<Show>,
    last_show: u32,
    /// The worlds of the shows.
    pub(super) stages: Vec<Dim>,
    pub watchers: usize,
    /// What the buttons do that somebody has on the screen.
    menus: HashMap<i32, Vec<String>>,
    /// Lists of recordings being made for somebody.
    lists: Vec<(i32, std::sync::mpsc::Receiver<Vec<Info>>)>,
    /// Automatic recording did not work: not again before somebody new joins.
    gave_up: bool,
}

struct Recording {
    name: String,
    by: Option<i32>,
    automatic: bool,
    recorder: Recorder,
    began: u64,
    /// Only these; everyone if there is nobody in it.
    of: Vec<Uuid>,
}

/// What the list says of a recording.
struct Info {
    name: String,
    ticks: u32,
    size: u64,
    began: u64,
    players: Vec<String>,
}

struct Show {
    number: u32,
    name: String,
    loader: Loader,
    script: Option<Box<Script>>,
    /// The worlds it is shown in, by the recording's numbers.
    dims: Vec<Dim>,
    stages: Vec<Stage>,
    sky: Sky,
    /// Everyone who has been seen, as they are on the list of players.
    cast: BTreeMap<i32, PlayerSnapshot>,
    /// Those who were recorded, by id.
    of: Vec<i32>,
    part: Option<(usize, Box<Part>)>,
    /// The next thing to happen of it.
    at: usize,
    next: Option<(usize, Box<Part>)>,
    asked: Option<usize>,
    /// The tick that is shown, and how much of the next has gone by.
    now: u32,
    ahead: f64,
    speed: f64,
    paused: bool,
    goal: Option<u32>,
    /// How many of the changes of blocks are done.
    done: usize,
    /// Those who watch have been told who is there.
    shown: bool,
    /// Who wants to watch as soon as there is something to see.
    waiting: Vec<i32>,
    deserted: u32,
    failed: Option<String>,
}

fn red(s: impl Into<String>) -> Text {
    Text::plain(s).color("red")
}

fn gray(s: impl Into<String>) -> Text {
    Text::plain(s).color("gray")
}

/// A command to click on (Java).
fn command(line: &str) -> Text {
    Text::plain(line).color("aqua").run_on_click(line)
}

/// 1:02:03, or 2:03.
fn clock(ticks: u32) -> String {
    let s = ticks / 20;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn bytes(n: u64) -> String {
    if n >= 1 << 20 { format!("{:.1} MB", n as f64 / (1 << 20) as f64) } else { format!("{} KB", n.div_ceil(1024)) }
}

/// A time as people write it: `90`, `1:30`, `1:02:03`, `90s`, `2m`, `1h`. In ticks.
fn time_of(s: &str) -> Option<u32> {
    let whole = |s: &str| s.parse::<u32>().ok().filter(|n| *n < 1_000_000);
    let secs = if let Some(n) = s.strip_suffix('s') {
        whole(n)?
    } else if let Some(n) = s.strip_suffix('m') {
        whole(n)? * 60
    } else if let Some(n) = s.strip_suffix('h') {
        whole(n)?.checked_mul(3600)?
    } else {
        s.split(':').try_fold(0u32, |all, part| all.checked_mul(60)?.checked_add(whole(part)?))?
    };
    secs.checked_mul(20)
}

/// A name that is a file's everywhere.
fn good_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && !n.starts_with('.') && !n.ends_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn speed_text(s: f64) -> String {
    format!("{}x", (s * 100.0).round() / 100.0)
}

/// All recordings in a folder, the newest first.
fn list(folder: &std::path::Path) -> Vec<Info> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    let info = |p: PathBuf| {
        let name = p.file_stem()?.to_str()?.to_string();
        let mut f = In::open(&p).ok()?;
        let players = f.end().map(|e| e.players).unwrap_or_default();
        Some(Info { name, ticks: f.ticks(), size: f.size, began: f.head.began, players })
    };
    let mut all: Vec<Info> = files.filter(|p| p.extension().is_some_and(|e| e == file::ENDING)).filter_map(info).collect();
    all.sort_by(|a, b| b.began.cmp(&a.began).then_with(|| a.name.cmp(&b.name)));
    all
}

/// Automatic recordings that are too old, or more than there is room for, go. (Those somebody
/// made are never deleted.)
fn tidy(folder: PathBuf, keep_days: u32, max_mb: u64) {
    let now = millis();
    let mut room = max_mb << 20;
    for r in list(&folder).into_iter().filter(|r| r.name.starts_with(AUTOMATIC)) {
        let old = keep_days > 0 && now.saturating_sub(r.began) > keep_days as u64 * 86_400_000;
        let fits = max_mb == 0 || r.size <= room;
        room = room.saturating_sub(r.size);
        if old || !fits {
            let path = folder.join(format!("{}.{}", r.name, file::ENDING));
            match std::fs::remove_file(&path) {
                Ok(()) => log::info!("Deleted the recording {} ({})", r.name, if old { "it is old" } else { "for room" }),
                Err(e) => log::warn!("The recording {} cannot be deleted: {e}", r.name),
            }
        }
    }
}

/// What the names of automatic recordings begin with.
const AUTOMATIC: &str = "auto-";
/// An automatic recording goes on in another file after this many ticks: an hour.
const LONG: u64 = 72_000;

fn millis() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Whether an event is a moment's noise or sparks, which leave nothing behind.
fn passes(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Sound { .. }
            | Event::LevelSound { .. }
            | Event::MobSound { .. }
            | Event::SoundFrom { .. }
            | Event::ActorSound { .. }
            | Event::PlayerSound { .. }
            | Event::PlayerBlockSound { .. }
            | Event::LevelEvent { .. }
            | Event::BedrockLevelEvent { .. }
            | Event::Fx(_)
            | Event::Cmd(_)
            | Event::BlockBroken { .. }
            | Event::Swing { .. }
            | Event::SwingFor { .. }
    )
}

// ---------- recording ----------

impl Sim {
    fn replay_folder(&self) -> PathBuf {
        PathBuf::from(&self.s.replays.folder)
    }

    fn replay_file(&self, name: &str) -> PathBuf {
        self.replay_folder().join(format!("{name}.{}", file::ENDING))
    }

    fn start_recording(&mut self, name: &str, of: Vec<(Uuid, String)>, by: Option<i32>, automatic: bool) -> Result<(), String> {
        if self.replays.recordings.len() >= 8 {
            return Err("Eight recordings at a time are the most.".into());
        }
        let path = self.replay_file(name);
        if path.exists() {
            return Err(format!("There is a recording {name} already."));
        }
        let (blocks, entities) = play::tables();
        let head = Head { minecraft: crate::java::VERSION_NAME.into(), data_version: crate::data::generated::DATA_VERSION, began: millis(), of: of.iter().map(|o| o.1.clone()).collect(), blocks, entities };
        let recorder = Recorder::start(&path, head, self.s.replays.chunks.clamp(2, 32) as i32).map_err(|e| format!("{} cannot be written: {e}", path.display()))?;
        if self.players.tape.is_none() {
            let tape = Arc::new(Tape::default());
            self.players.all_mut().for_each(|p| p.tape = Some(tape.clone()));
            self.players.tape = Some(tape);
        }
        self.replays.recordings.push(Recording { name: name.into(), by, automatic, recorder, began: self.tick, of: of.into_iter().map(|o| o.0).collect() });
        // What everybody has in sight already.
        let back = self.dim();
        for d in Dim::all().filter(|&d| self.players.any_in(d)).collect::<Vec<_>>() {
            self.enter(d);
            self.tell_tape();
        }
        self.enter(back);
        self.players.overhear_all(&Arc::new(Event::Time(self.full_time_sync())));
        let (rain, thunder) = self.join_weather().unwrap_or((0.0, 0.0));
        self.players.overhear_all(&Arc::new(Event::Weather(WeatherUpdate { started: Some(rain > 0.0), rain: Some(rain), thunder: Some(thunder) })));
        log::info!("Recording {name}");
        Ok(())
    }

    /// Everything the active level's players see, as if they were shown it now.
    fn tell_tape(&mut self) {
        let Some(tape) = self.players.tape.clone() else { return };
        let dim = self.dim();
        let mut ids: Vec<i32> = self.players.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let tell = |ev: Event| tape.take_shown(id, dim, &Arc::new(ev));
            for of in self.players[&id].sees.clone() {
                self.body_events(of).into_iter().for_each(tell);
            }
            let seen = self.mobs.seen.get(&id).cloned().unwrap_or_default();
            let mut list: Vec<_> = seen.iter().filter_map(|m| self.mobs.list.get(m)).map(|m| mob::track::spawn(m)).collect();
            list.iter_mut().filter(|s| s.vehicle.is_some() || !s.passengers.is_empty()).for_each(|s| self.fill_riding(Some(s), None));
            let mut parts = Vec::new();
            for m in seen.iter().filter_map(|m| self.mobs.list.get(m)) {
                mob::decor::moving::show_parts(m, &mut parts);
                mob::body::show(m, m.pos, &mut parts);
            }
            list.append(&mut parts);
            tell(Event::MobsShown(list));
            let mut things: Vec<i32> = self.mobs.seen_entities.get(&id).into_iter().flatten().copied().collect();
            things.sort_unstable();
            for t in things {
                if let Some(e) = self.entities.get(&t) {
                    tell(Event::EntitySpawned(e.snapshot(t)));
                    self.stack_events(t).into_iter().for_each(tell);
                }
            }
        }
    }

    #[cfg(test)]
    pub(super) fn recorder_gate(&self) -> Arc<parking_lot::Mutex<()>> {
        self.replays.recordings[0].recorder.gate()
    }

    fn stop_recording(&mut self, i: usize) -> Text {
        let r = self.replays.recordings.remove(i);
        r.recorder.stop();
        let said = Text::plain(format!("Stopped recording {} ({}).", r.name, clock((self.tick - r.began) as u32)));
        self.replays.closing.push(r);
        if self.replays.recordings.is_empty() {
            self.players.tape = None;
            self.players.all_mut().for_each(|p| p.tape = None);
        }
        said
    }

    /// The server stops, or goes on as another process: what is recorded has to be on the disk.
    pub(super) fn recordings_end(&mut self) {
        while !self.replays.recordings.is_empty() {
            self.stop_recording(0);
        }
        for r in std::mem::take(&mut self.replays.closing) {
            r.recorder.finish();
        }
    }

    /// The tick is over: what happened in it goes to those who write it down.
    fn tick_recordings(&mut self) {
        self.replays.closing.retain(|r| !r.recorder.done());
        if self.s.replays.automatic {
            self.record_by_itself();
        }
        if self.replays.recordings.is_empty() {
            return;
        }
        let Some(told) = self.players.tape.as_ref().map(|t| t.cut()) else { return };
        let mut here: Vec<Here> = self.players.all().filter(|p| p.watching.is_none() && !self.replays.stages.contains(&p.snap.dim)).map(|p| self.recorded(p)).collect();
        here.sort_unstable_by_key(|h| h.id);
        let dims: BTreeSet<Dim> = here.iter().map(|h| h.dim).collect();
        let worlds: Vec<_> = dims.into_iter().filter_map(|d| Some((d, self.worlds.opened(d)?))).collect();
        let batch = Arc::new(Batch { told, here });
        let mut broken = Vec::new();
        for (i, r) in self.replays.recordings.iter_mut().enumerate() {
            let wanted = |h: &&Here| r.of.is_empty() || self.players.get(&h.id).is_some_and(|p| r.of.contains(&p.snap.uuid));
            let of: Vec<i32> = batch.here.iter().filter(wanted).map(|h| h.id).collect();
            r.recorder.tick((self.tick - r.began) as u32, batch.clone(), of.into(), &worlds);
            if let Some(e) = r.recorder.trouble() {
                broken.push((i, e));
            }
        }
        for (i, e) in broken.into_iter().rev() {
            let r = &self.replays.recordings[i];
            log::error!("The recording {} has ended: {e}", r.name);
            self.replays.gave_up |= r.automatic;
            let said = red(format!("The recording {} has ended: {e}", r.name));
            if let Some(by) = r.by {
                self.send_to(Origin::Player(by), said);
            }
            self.stop_recording(i);
        }
    }

    fn recorded(&self, p: &Player) -> Here {
        let body = (!p.body_gone()).then(|| Box::new(Shown { snap: p.snap.clone(), told: p.told_at(), using: p.using.as_ref().map(|u| u.hand), spins: false, bed: p.sleep.bed }));
        Here { id: p.snap.id, name: p.snap.name.clone(), dim: p.snap.dim, pos: p.feet(), body, life: p.level_place() }
    }

    /// `[replays] automatic`: everything is recorded while somebody is here, an hour a file.
    fn record_by_itself(&mut self) {
        let own = self.replays.recordings.iter().position(|r| r.automatic);
        if self.players.nobody() {
            self.replays.gave_up = false;
        }
        match own {
            Some(i) if self.players.nobody() || self.tick - self.replays.recordings[i].began >= LONG => _ = self.stop_recording(i),
            None if !self.players.nobody() && !self.replays.gave_up => {
                let (folder, s) = (self.replay_folder(), &self.s.replays);
                let (days, room) = (s.keep_days, s.max_size_mb as u64);
                if days > 0 || room > 0 {
                    let _ = std::thread::Builder::new().name("replay-tidy".into()).spawn(move || tidy(folder, days, room));
                }
                let name = self.free_name(AUTOMATIC);
                if let Err(e) = self.start_recording(&name, Vec::new(), None, true) {
                    log::error!("Automatic recording: {e}");
                    self.replays.gave_up = true;
                }
            }
            _ => {}
        }
    }

    /// A name after the time it is.
    fn free_name(&self, before: &str) -> String {
        let (day, time) = crate::watchdog::utc_now();
        let name = format!("{before}{day}_{}", time.replace(':', "-"));
        let more = (2..).map(|n| format!("{name}_{n}"));
        std::iter::once(name.clone()).chain(more).find(|n| !self.replay_file(n).exists()).expect("a free name")
    }
}

// ---------- shows ----------

impl Show {
    fn first(&self) -> u32 {
        self.script.as_ref().and_then(|s| s.parts.first()).map_or(0, |p| p.0)
    }

    /// The last tick there is something of.
    fn last(&self) -> u32 {
        self.script.as_ref().map_or(0, |s| s.ticks.saturating_sub(1))
    }

    fn part_at(&self, t: u32) -> usize {
        self.script.as_ref().map_or(0, |s| s.parts.partition_point(|p| p.0 <= t).saturating_sub(1))
    }

    fn ask(&mut self, part: usize) {
        if self.asked.is_none() && self.script.as_ref().is_some_and(|s| part < s.parts.len()) {
            self.asked = Some(part);
            self.loader.ask(part);
        }
    }

    /// Wind to a place of it.
    fn go_to(&mut self, t: u32) {
        self.goal = Some(t.clamp(self.first(), self.last()));
        self.ahead = 0.0;
    }

    /// Who to look at first: the one who was recorded, or the first who is there.
    fn star(&self) -> Option<i32> {
        let there = |id: &&i32| self.stages.iter().any(|s| s.bodies.contains_key(id));
        self.of.iter().find(there).copied().or_else(|| self.stages.iter().find_map(|s| s.bodies.keys().next().copied()))
    }

    fn state(&self) -> String {
        let mark = if self.paused { "Paused".to_string() } else { speed_text(self.speed) };
        format!("{mark}  {} / {}", clock(self.now - self.first().min(self.now)), clock(self.last() - self.first()))
    }
}

/// Put a block as it is after the change, or, back in time, as it was before.
fn change(w: &World, c: &mut Change, back: bool) {
    let [x, y, z] = c.at;
    if !back {
        c.was = Some(Box::new(Was { state: w.get_block(x, y, z), data: w.block_entity(x, y, z) }));
        match &c.data {
            None => _ = w.set_block(x, y, z, c.state),
            Some(d) => w.set_block_entity(x, y, z, d.ty, (*d.nbt).clone()),
        }
    } else if let Some(was) = c.was.take() {
        if c.data.is_none() {
            w.set_block(x, y, z, was.state);
        }
        if let Some(d) = was.data {
            let ty = d.get("id").and_then(crate::nbt::Tag::as_str).map(|s| s.trim_start_matches("minecraft:").to_string());
            if let Some(ty) = ty {
                w.set_block_entity(x, y, z, &ty, d);
            }
        }
    }
}

impl Sim {
    /// The active level is one a recording is shown in: nothing happens there by itself.
    pub(super) fn on_stage(&self) -> bool {
        !self.replays.stages.is_empty() && self.replays.stages.contains(&self.dim())
    }

    /// A tick of such a level: only those who watch are in it.
    pub(super) fn tick_stage(&mut self) {
        self.settle_players();
        self.tick_cameras();
        let mut here: Vec<_> = self.players.values().map(|p| (p.level_place(), p.snap.id)).collect();
        here.sort_unstable();
        for (_, id) in here {
            if self.has_land(id) {
                self.player_in_level(id);
            }
        }
        self.track_players();
        self.tell_of_players();
    }

    /// After all levels, once in a tick.
    pub(super) fn tick_replays(&mut self) {
        if !self.replays.lists.is_empty() {
            self.lists_ready();
        }
        if !self.replays.shows.is_empty() {
            self.tick_shows();
        }
        self.tick_watchers();
        self.tick_recordings();
    }

    /// Whether the game has to go on though nobody is there.
    pub(super) fn replays_wait(&self) -> bool {
        !self.replays.shows.is_empty()
    }

    /// Nothing is shown any more. (The server goes on as another process.)
    pub(super) fn shows_end(&mut self) {
        self.end_all_watching();
        for show in std::mem::take(&mut self.replays.shows) {
            self.show_over(show);
        }
    }

    fn show(&mut self, n: u32) -> Option<&mut Show> {
        self.replays.shows.iter_mut().find(|s| s.number == n)
    }

    fn tick_shows(&mut self) {
        let back = self.dim();
        // (A place of their own while they run: what they tell goes through all of `Sim`.)
        for n in self.replays.shows.iter().map(|s| s.number).collect::<Vec<_>>() {
            let Some(i) = self.replays.shows.iter().position(|s| s.number == n) else { continue };
            let mut show = self.replays.shows.remove(i);
            self.tick_show(&mut show);
            let watched = !show.waiting.is_empty() || self.players.all().any(|p| p.watching.as_ref().is_some_and(|w| w.what == What::Show(n)));
            show.deserted = if watched { 0 } else { show.deserted + 1 };
            let over = show.failed.is_some() || show.deserted > DESERTED;
            self.replays.shows.insert(i, show);
            if over {
                self.end_show(n);
            }
        }
        // Somebody came into such a world who is no guest of the show.
        let astray: Vec<(i32, Dim)> = self.players.all().filter(|p| p.watching.is_none() && self.replays.stages.contains(&p.snap.dim)).map(|p| (p.snap.id, p.snap.dim)).collect();
        for (id, d) in astray {
            self.send_to_spawn(id, d);
        }
        self.enter(if back.there() { back } else { Dim::Overworld });
    }

    fn end_show(&mut self, n: u32) {
        let Some(i) = self.replays.shows.iter().position(|s| s.number == n) else { return };
        let mut guests: Vec<i32> = self.players.all().filter(|p| p.watching.as_ref().is_some_and(|w| w.what == What::Show(n))).map(|p| p.snap.id).collect();
        guests.sort_unstable();
        guests.into_iter().for_each(|id| self.stop_watching(id));
        let show = self.replays.shows.remove(i);
        if let Some(e) = &show.failed {
            for &id in &show.waiting {
                self.send_to(Origin::Player(id), red(format!("{} cannot be shown: {e}", show.name)));
            }
            log::warn!("The recording {} cannot be shown: {e}", show.name);
        }
        self.show_over(show);
    }

    fn show_over(&mut self, show: Show) {
        self.replays.stages.retain(|d| !show.dims.contains(d));
        // (With the end of the tick, when nobody is in them any more.)
        self.plugins.doomed.extend(show.dims.iter().filter(|d| d.there()));
        // Land that never became a world.
        if show.dims.is_empty() {
            crate::world::made::forget(&self.worlds.overworld.dir, &play::world_of(show.number, 0));
        }
    }

    fn tick_show(&mut self, s: &mut Show) {
        while let Some(a) = s.loader.answer() {
            match a {
                Answer::Ready(script) => {
                    if let Err(e) = self.raise_stage(s, script) {
                        s.failed = Some(e);
                    }
                }
                Answer::Part(i, p) => {
                    s.asked = None;
                    s.next = Some((i, p));
                }
                Answer::Failed(e) => {
                    s.failed = Some(e);
                }
            }
            if s.failed.is_some() {
                return;
            }
        }
        if s.script.is_none() || s.dims.iter().any(|&d| self.worlds.opening(d)) {
            return;
        }
        if s.goal.is_some() {
            self.wind(s);
        }
        if s.goal.is_none() && !s.shown {
            self.settle_show(s);
        } else if s.goal.is_none() && !s.paused {
            s.ahead += s.speed;
            while s.ahead >= 1.0 && s.failed.is_none() {
                if !self.step(s) {
                    s.ahead = 0.0;
                    break;
                }
                s.ahead -= 1.0;
            }
        }
        if let Some((i, _)) = s.part
            && s.next.is_none()
            && s.goal.is_none()
        {
            s.ask(i + 1);
        }
        if s.shown {
            for id in std::mem::take(&mut s.waiting) {
                self.come_in(s, id);
            }
            // The clocks, which go as fast as the show, and how far it is.
            if self.tick % 20 == 0 {
                self.tell_guests(s, |p, s| {
                    p.send(Event::Message { text: Arc::new(Text::plain(s.state())), overlay: true });
                    if let Some(t) = s.clocks() {
                        p.send(Event::Time(t));
                    }
                });
            }
        }
    }

    /// The land is there: worlds are made of it.
    fn raise_stage(&mut self, s: &mut Show, script: Box<Script>) -> Result<(), String> {
        for (i, (_, kind)) in script.dims.iter().enumerate() {
            let kind = if kind.contains(':') { kind.clone() } else { format!("minecraft:{kind}") };
            let stem = serde_json::json!({"type": kind, "generator": {"type": "minecraft:flat", "settings": {"layers": [], "biome": "minecraft:the_void", "features": false, "lakes": false, "structure_overrides": []}}});
            let made = Made { stem, seed: self.worlds.overworld.seed(), structures: false, number: 0, copying: false };
            let d = self.worlds.make(&play::world_of(s.number, i), made, None)?;
            self.fresh_level(d);
            self.replays.stages.push(d);
            s.dims.push(d);
            s.stages.push(Stage::default());
        }
        s.script = Some(script);
        s.go_to(0);
        Ok(())
    }

    /// Go to another place in it: the part has to be read for that.
    fn wind(&mut self, s: &mut Show) {
        let Some(goal) = s.goal else { return };
        if s.shown {
            self.clear_stage(s);
        }
        let want = s.part_at(goal);
        if s.next.as_ref().is_some_and(|n| n.0 == want) {
            s.part = s.next.take();
        } else if s.part.as_ref().is_none_or(|p| p.0 != want) {
            s.next = None;
            return s.ask(want);
        }
        let Some((i, part)) = s.part.take() else { return };
        s.stages.iter_mut().for_each(|s| *s = Stage::default());
        s.sky = Sky::default();
        s.of.clone_from(&part.of);
        s.at = part.notes.partition_point(|n| n.t <= goal);
        for n in part.start.iter().chain(&part.notes[..s.at]) {
            s.take(n);
        }
        s.part = Some((i, part));
        (s.now, s.goal) = (goal, None);
    }

    /// Everyone and everything is gone from the clients of those who watch.
    fn clear_stage(&mut self, s: &mut Show) {
        s.shown = false;
        for (stage, &d) in s.stages.iter().zip(&s.dims) {
            stage.hide().into_iter().for_each(|ev| self.tell_stage(d, &Arc::new(ev)));
        }
    }

    /// The blocks catch up with where the show is, some at a time: then it is there to see.
    fn settle_show(&mut self, s: &mut Show) {
        let Some(script) = s.script.as_mut() else { return };
        let mut again: BTreeSet<(u8, i32, i32)> = BTreeSet::new();
        let mut left = HASTE;
        while left > 0 {
            let back = s.done > 0 && script.changes[s.done - 1].t > s.now;
            let next = if back { s.done - 1 } else { s.done };
            let Some(c) = script.changes.get_mut(next).filter(|c| back || c.t <= s.now) else { break };
            let w = self.worlds.get(s.dims[c.dim as usize]);
            change(&w, c, back);
            let chunk = ChunkPos::of_block(c.at[0], c.at[2]);
            // (A chunk that has to be read first takes as long as many changes.)
            left = left.saturating_sub(if again.insert((c.dim, chunk.x, chunk.z)) { 20 } else { 1 });
            s.done = if back { next } else { next + 1 };
        }
        for (i, &d) in s.dims.iter().enumerate() {
            let list: Vec<ChunkPos> = again.iter().filter(|c| c.0 as usize == i).map(|c| ChunkPos { x: c.1, z: c.2 }).collect();
            if !list.is_empty() {
                self.worlds.get(d).light_up();
                self.tell_stage(d, &Arc::new(Event::ChunksAgain(list.into())));
            }
        }
        if left == 0 {
            return;
        }
        s.shown = true;
        let guests: Vec<i32> = self.guests(s.number);
        for id in guests {
            self.set_the_scene(s, id);
        }
    }

    /// One tick of the recording. False: there is no more of it, or not yet.
    fn step(&mut self, s: &mut Show) -> bool {
        let t = s.now + 1;
        if t > s.last() {
            s.paused = true;
            self.tell_guests(s, |p, s| {
                p.send(Event::Message { text: Arc::new(gray("That was all of it. ").append(command("/replay restart")).append(gray(" or ")).append(command("/replay leave"))), overlay: false });
                p.send(Event::Cmd(Arc::new(CmdEvent::TickingState { rate: 20.0, frozen: s.paused })));
            });
            return false;
        }
        let want = s.part_at(t);
        if s.part.as_ref().is_none_or(|p| p.0 != want) {
            // (What there is at its beginning is what is there now.)
            match s.next.take() {
                Some(n) if n.0 == want => {
                    (s.part, s.at) = (Some(n), 0);
                }
                _ => {
                    s.ask(want);
                    return false;
                }
            }
        }
        s.now = t;
        self.step_blocks(s);
        let Some((i, part)) = s.part.take() else { return false };
        while let Some(n) = part.notes.get(s.at).filter(|n| n.t <= t) {
            s.at += 1;
            self.play_it(s, n);
        }
        s.part = Some((i, part));
        true
    }

    fn step_blocks(&mut self, s: &mut Show) {
        let Some(script) = s.script.as_mut() else { return };
        let from = s.done;
        while let Some(c) = script.changes.get_mut(s.done).filter(|c| c.t <= s.now) {
            change(&self.worlds.get(s.dims[c.dim as usize]), c, false);
            s.done += 1;
        }
        let done = &script.changes[from..s.done];
        if done.is_empty() {
            return;
        }
        for (i, &d) in s.dims.iter().enumerate() {
            let here = || done.iter().filter(|c| c.dim as usize == i);
            if here().next().is_none() {
                continue;
            }
            self.worlds.get(d).light_up();
            if done.len() > MANY {
                let chunks: BTreeSet<(i32, i32)> = here().map(|c| (c.at[0] >> 4, c.at[2] >> 4)).collect();
                self.tell_stage(d, &Arc::new(Event::ChunksAgain(chunks.into_iter().map(|(x, z)| ChunkPos { x, z }).collect())));
                continue;
            }
            let mut sections: Vec<SectionChange> = Vec::new();
            for c in here().filter(|c| c.data.is_none()) {
                let section = SectionChange::section_of(c.at);
                let block = (SectionChange::pack(c.at), c.state, c.layer);
                match sections.iter_mut().find(|s| s.section == section) {
                    Some(s) => {
                        s.blocks.retain(|b| b.0 != block.0);
                        s.blocks.push(block);
                    }
                    None => sections.push(SectionChange::new(section, vec![block])),
                }
            }
            for sec in sections {
                let ev = match sec.blocks[..] {
                    [(at, state, layer)] => {
                        let [x, y, z] = sec.pos(at);
                        Event::BlockChanged { x, y, z, state, layer }
                    }
                    _ => Event::BlocksChanged(sec),
                };
                self.tell_stage(d, &Arc::new(ev));
            }
            for c in here() {
                if let Some(data) = &c.data {
                    let [x, y, z] = c.at;
                    self.tell_stage(d, &Arc::new(Event::BlockEntityData { x, y, z, state: c.state, ty: data.ty, data: data.nbt.clone() }));
                }
            }
        }
    }

    fn play_it(&mut self, s: &mut Show, n: &Note) {
        let new = s.take(n);
        match (&n.what, n.dim) {
            (Told::Said(text), _) => {
                let line = Arc::new(Event::Message { text: Arc::new(Text::plain("[Replay] ").color("dark_gray").append(Text::empty().color("white").append(text.clone()))), overlay: false });
                self.tell_guests(s, |p, _| _ = p.tx.send(line.clone()));
            }
            // (The clocks are told by themselves, as fast as they go.)
            (Told::Event(ev), None) => {
                if matches!(**ev, Event::Weather(_)) {
                    self.tell_guests(s, |p, _| _ = p.tx.send(ev.clone()));
                }
            }
            (Told::Event(ev), Some(d)) => {
                let Some(&d) = s.dims.get(d as usize) else { return };
                if s.speed > TOO_FAST && passes(ev) {
                    return;
                }
                if let Some(snap) = new {
                    self.tell_guests(s, |p, _| p.send(Event::PlayerJoined(snap.clone())));
                }
                self.tell_stage(d, ev);
                if let Event::PlayerShown(p, _) = &**ev {
                    let through: Vec<i32> = self.players.all().filter(|o| o.watching.as_ref().is_some_and(|w| w.what == What::Show(s.number) && w.eyes == Some(p.id))).map(|o| o.snap.id).collect();
                    through.into_iter().for_each(|id| self.see_through(id));
                }
            }
        }
    }

    /// Tell those in one of the worlds.
    fn tell_stage(&self, d: Dim, ev: &Arc<Event>) {
        for p in self.players.all().filter(|p| p.snap.dim == d && in_earshot(p, ev)) {
            let _ = p.tx.send(ev.clone());
        }
    }

    /// Those who watch, in id order.
    fn guests(&self, n: u32) -> Vec<i32> {
        let mut all: Vec<i32> = self.players.all().filter(|p| p.watching.as_ref().is_some_and(|w| w.what == What::Show(n))).map(|p| p.snap.id).collect();
        all.sort_unstable();
        all
    }

    fn tell_guests(&self, s: &Show, tell: impl Fn(&Player, &Show)) {
        self.guests(s.number).iter().filter_map(|id| self.players.get(id)).for_each(|p| tell(p, s));
    }

    /// Somebody who waited for it to begin comes in.
    fn come_in(&mut self, s: &mut Show, id: i32) {
        if !self.players.contains_key(&id) {
            return;
        }
        if let Some(Watching { what: What::Show(n), .. }) = self.watching(id) {
            if n == s.number {
                return;
            }
            self.leave_show(id, n);
        }
        if let Err(e) = self.begin_watching(id, What::Show(s.number)) {
            return self.send_to(Origin::Player(id), red(e));
        }
        // Behind the one it is about, a little above, looking at them.
        let star = s.star();
        let place = star.and_then(|of| s.stages.iter().position(|t| t.bodies.contains_key(&of)).map(|d| (d, s.stages[d].bodies[&of].snap.pos)));
        let (d, at) = place.unwrap_or((0, Pos { x: 0.5, y: 100.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }));
        let turn = (at.yaw as f64).to_radians();
        let mut pos = Pos { x: at.x + turn.sin() * 4.0, y: at.y + 2.5, z: at.z - turn.cos() * 4.0, yaw: at.yaw, pitch: 25.0, on_ground: false };
        // (Not inside a hill.)
        let w = self.worlds.get(s.dims[d]);
        let state = w.get_block(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
        if !registry().info(state).has(flag::AIR) {
            (pos.x, pos.y, pos.z) = (at.x, at.y + 0.5, at.z);
        }
        self.change_dimension(id, s.dims[d], pos, false);
        for snap in s.cast.values() {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::PlayerJoined(snap.clone()));
            }
        }
        self.set_the_scene(s, id);
        let hint = Text::plain(format!("You watch {}. ", s.name)).append(command("/replay")).append(Text::plain(" has what you can do, ")).append(command("/replay leave")).append(Text::plain(" takes you back."));
        self.send_to(Origin::Player(id), hint);
    }

    /// Somebody has come into another world of the show they watch.
    pub(super) fn arrive_in_show(&mut self, id: i32, n: u32) {
        let Some(i) = self.replays.shows.iter().position(|s| s.number == n) else { return };
        let mut s = self.replays.shows.remove(i);
        self.set_the_scene(&mut s, id);
        self.replays.shows.insert(i, s);
    }

    /// Their client is told all there is.
    fn set_the_scene(&mut self, s: &mut Show, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        p.send(Event::Cmd(Arc::new(CmdEvent::TickingState { rate: 20.0, frozen: s.paused })));
        if let Some(t) = s.clocks() {
            p.send(Event::Time(t));
        }
        p.send(Event::Weather(s.sky.weather()));
        if !s.shown {
            return;
        }
        if let Some(i) = s.dims.iter().position(|d| *d == p.snap.dim) {
            s.stages[i].show().into_iter().for_each(|ev| p.send(ev));
        }
        self.see_through(id);
    }

    /// A Bedrock client gets a body back that was in the way of its camera.
    pub(super) fn show_again(&mut self, id: i32, n: u32, of: i32) {
        let Some(s) = self.replays.shows.iter().find(|s| s.number == n && s.shown) else { return };
        let Some(p) = self.players.get(&id) else { return };
        let Some(i) = s.dims.iter().position(|d| *d == p.snap.dim) else { return };
        let mut alone = Stage::default();
        if let Some(b) = s.stages[i].bodies.get(&of) {
            alone.bodies.insert(of, b.clone());
        }
        alone.show().into_iter().for_each(|ev| p.send(ev));
    }

    /// The eyes of somebody in a show.
    pub(super) fn gaze_in_show(&self, n: u32, of: i32) -> Option<Gaze> {
        let s = self.replays.shows.iter().find(|s| s.number == n && s.shown)?;
        let i = s.stages.iter().position(|t| t.bodies.contains_key(&of))?;
        let b = &s.stages[i].bodies[&of];
        Some(Gaze { dim: s.dims[i], feet: b.snap.pos, eye: crate::game::stance::eye_height(b.snap.look.stance.pose) })
    }

    /// Somebody watches it no more: their client forgets who was in it.
    pub(super) fn leave_show(&mut self, id: i32, n: u32) {
        self.close_eyes(id);
        let Some(p) = self.players.get(&id) else { return };
        let Some(s) = self.replays.shows.iter().find(|s| s.number == n) else { return };
        if let Some(i) = s.dims.iter().position(|d| *d == p.snap.dim) {
            s.stages[i].hide().into_iter().for_each(|ev| p.send(ev));
        }
        for c in s.cast.values() {
            p.send(Event::PlayerLeft { id: c.id, uuid: c.uuid });
        }
    }

    /// A spectator clicked on somebody in a show, or on somebody in the game they watch.
    pub(super) fn watcher_clicks(&mut self, id: i32, on: i32) -> bool {
        let Some(w) = self.watching(id) else { return false };
        let good = match w.what {
            What::Show(n) => self.gaze_in_show(n, on).is_some(),
            What::Player(_) => on != id && self.players.contains_key(&on),
        };
        if good {
            if let (What::Player(_), Some(w)) = (w.what, self.players.get_mut(&id).and_then(|p| p.watching.as_mut())) {
                w.what = What::Player(on);
            }
            self.open_eyes(id, on);
        }
        good || matches!(w.what, What::Show(_))
    }
}

impl Show {
    /// Something happens. Whoever is in it for the first time is returned: they are to be put
    /// on the list of players.
    fn take(&mut self, n: &Note) -> Option<PlayerSnapshot> {
        let Told::Event(ev) = &n.what else { return None };
        let Some(d) = n.dim else {
            self.sky.take(n.t, ev);
            return None;
        };
        self.stages.get_mut(d as usize)?.take(ev);
        let Event::PlayerShown(p, _) = &**ev else { return None };
        self.cast.insert(p.id, p.clone()).is_none().then(|| p.clone())
    }

    /// The time in it, with clocks that go as fast as it does.
    fn clocks(&self) -> Option<crate::game::time::TimeSync> {
        let mut t = self.sky.time_at(self.now)?;
        let speed = if self.paused { 0.0 } else { self.speed as f32 };
        t.clocks.iter_mut().for_each(|(_, c)| c.rate *= speed);
        Some(t)
    }
}

// ---------- commands ----------

/// What can be done with `/replay`, for the lists clients show.
const WORDS: [&str; 17] = ["back", "delete", "follow", "free", "join", "jump", "leave", "list", "menu", "pause", "play", "restart", "resume", "skip", "speed", "start", "stop"];

impl Sim {
    /// Run `/replay` or `/watch`. False when `line` is neither.
    pub(super) fn try_replays(&mut self, origin: Origin, line: &str) -> bool {
        let line = line.strip_prefix('/').unwrap_or(line);
        let mut words = line.split_whitespace();
        let Some(name @ ("replay" | "watch")) = words.next() else { return false };
        // (A plugin has a command of that name.)
        if self.plugins.command(name).is_some() {
            return false;
        }
        let args: Vec<&str> = words.collect();
        let who = if let Origin::Player(id) = origin { Some(id) } else { None };
        let answer = match who {
            Some(id) if self.level_of(id) < NEEDS && !(self.watching(id).is_some() && matches!(args[..], ["leave" | "stop"])) => vec![red("Only operators can do that.")],
            Some(id) if name == "watch" => self.cmd_watch(id, &args),
            None if name == "watch" => vec![red("Only players can watch.")],
            _ => self.cmd_replay(origin, who, &args),
        };
        for l in answer {
            self.send_to(origin, l);
        }
        true
    }

    fn cmd_replay(&mut self, origin: Origin, who: Option<i32>, args: &[&str]) -> Vec<Text> {
        let show = who.and_then(|id| self.watching(id)).and_then(|w| if let What::Show(n) = w.what { Some(n) } else { None });
        match (args, who) {
            ([] | ["menu"], Some(id)) => {
                match show {
                    Some(n) => self.show_controls(id, n),
                    None => self.ask_for_list(id),
                }
                Vec::new()
            }
            ([] | ["list"], _) => self.told_list(origin),
            (["start", rest @ ..], _) => self.cmd_record(who, rest),
            (["stop", rest @ ..], _) => match (rest, self.replays.recordings.len()) {
                (_, 0) => vec![red("Nothing is being recorded.")],
                ([], 1) => vec![self.stop_recording(0)],
                ([], _) => vec![red(format!("Which one? {}", self.replays.recordings.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ")))],
                (name, _) => match self.replays.recordings.iter().position(|r| r.name == name.join(" ")) {
                    Some(i) => vec![self.stop_recording(i)],
                    None => vec![red(format!("{} is not being recorded.", name.join(" ")))],
                },
            },
            (["delete", name], _) => self.cmd_delete(name),
            (["choose", name], Some(id)) if good_name(name) => {
                let rows = vec![("Watch it".into(), format!("replay play {name}")), ("Delete it".into(), format!("replay delete? {name}")), ("Back to the list".into(), "replay menu".into())];
                self.show_buttons(id, name, "", rows);
                Vec::new()
            }
            (["delete?", name], Some(id)) if good_name(name) => {
                let rows = vec![("Delete it for good".into(), format!("replay delete {name}")), ("Keep it".into(), format!("replay choose {name}"))];
                self.show_buttons(id, name, "Nobody can watch it any more once it is deleted.", rows);
                Vec::new()
            }
            (_, None) => vec![red("Usage: /replay start [name] [players]|stop [name]|list|delete <name> (only players can watch)")],
            (["play", name], Some(id)) => self.cmd_play(id, name),
            (["join"], Some(id)) => match self.replays.shows.last_mut() {
                Some(s) => {
                    s.waiting.push(id);
                    Vec::new()
                }
                None => vec![red("Nobody is watching a recording.")],
            },
            (["join", name @ ..], Some(id)) => {
                let name = name.join(" ");
                let with = self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(&name)).and_then(|p| p.watching.as_ref()).map(|w| w.what);
                match with {
                    Some(What::Show(n)) => {
                        if let Some(s) = self.show(n) {
                            s.waiting.push(id);
                        }
                        Vec::new()
                    }
                    _ => vec![red(format!("{name} is not watching a recording."))],
                }
            }
            (rest, Some(id)) => match show {
                Some(n) => self.cmd_show(id, n, rest),
                None if WORDS.contains(&rest[0]) => vec![red("You are not watching a recording. ").append(command("/replay list"))],
                None => vec![red(format!("Usage: /replay {}", WORDS.join("|")))],
            },
        }
    }

    /// `/replay start [name] [players...]`
    fn cmd_record(&mut self, who: Option<i32>, args: &[&str]) -> Vec<Text> {
        let name = match args.first() {
            Some(n) if !good_name(n) => return vec![red("A recording's name has letters, digits, - _ and . only.")],
            Some(n) => n.to_string(),
            None => self.free_name(""),
        };
        let mut of = Vec::new();
        for n in args.iter().skip(1) {
            let n = n.trim_end_matches(',');
            match self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(n)) {
                Some(p) => of.push((p.snap.uuid, p.snap.name.to_string())),
                None => return vec![red(format!("{n} is not here."))],
            }
        }
        let whom = if of.is_empty() { "everyone".to_string() } else { of.iter().map(|o| o.1.as_str()).collect::<Vec<_>>().join(", ") };
        match self.start_recording(&name, of, who, false) {
            Ok(()) => vec![Text::plain(format!("Recording {whom} as {name}. ")).append(command("/replay stop")).append(Text::plain(" ends it."))],
            Err(e) => vec![red(e)],
        }
    }

    fn cmd_delete(&mut self, name: &str) -> Vec<Text> {
        let busy = self.replays.recordings.iter().chain(&self.replays.closing).any(|r| r.name == name) || self.replays.shows.iter().any(|s| s.name == name);
        if busy {
            return vec![red(format!("{name} is being recorded or watched."))];
        }
        if !good_name(name) || !self.replay_file(name).is_file() {
            return vec![red(format!("There is no recording {name}."))];
        }
        match std::fs::remove_file(self.replay_file(name)) {
            Ok(()) => {
                log::info!("Deleted the recording {name}");
                vec![Text::plain(format!("Deleted {name}."))]
            }
            Err(e) => vec![red(format!("{name} cannot be deleted: {e}"))],
        }
    }

    fn cmd_play(&mut self, id: i32, name: &str) -> Vec<Text> {
        if !good_name(name) || !self.replay_file(name).is_file() {
            return vec![red(format!("There is no recording {name}. ")).append(command("/replay list"))];
        }
        if self.replays.shows.len() >= 8 {
            return vec![red("Eight recordings at a time are the most that can be watched. ").append(command("/replay join"))];
        }
        self.replays.last_show += 1;
        let number = self.replays.last_show;
        let loader = match Loader::start(self.replay_file(name), self.worlds.overworld.dir.clone(), number) {
            Ok(l) => l,
            Err(e) => return vec![red(format!("{name} cannot be shown: {e}"))],
        };
        self.replays.shows.push(Show {
            number,
            name: name.into(),
            loader,
            script: None,
            dims: Vec::new(),
            stages: Vec::new(),
            sky: Sky::default(),
            cast: BTreeMap::new(),
            of: Vec::new(),
            part: None,
            at: 0,
            next: None,
            asked: None,
            now: 0,
            ahead: 0.0,
            speed: 1.0,
            paused: false,
            goal: None,
            done: 0,
            shown: false,
            waiting: vec![id],
            deserted: 0,
            failed: None,
        });
        vec![gray(format!("Opening {name}..."))]
    }

    /// What those who watch can do.
    fn cmd_show(&mut self, id: i32, n: u32, args: &[&str]) -> Vec<Text> {
        if let ["leave" | "stop"] = args {
            self.stop_watching(id);
            return vec![Text::plain("You are back where you were.")];
        }
        if let ["free"] = args {
            self.close_eyes(id);
            return Vec::new();
        }
        if let ["follow", rest @ ..] = args {
            return self.cmd_follow(id, n, &rest.join(" "));
        }
        let Some(s) = self.show(n) else { return Vec::new() };
        let (now, first, last) = (s.goal.unwrap_or(s.now), s.first(), s.last());
        let mut told = Vec::new();
        match args {
            ["pause"] => s.paused = !s.paused,
            ["resume"] => s.paused = false,
            ["restart"] => {
                s.paused = false;
                s.go_to(first);
            }
            ["speed", x] => match x.trim_end_matches('x').parse::<f64>() {
                Ok(x) if (0.1..=20.0).contains(&x) => {
                    s.speed = x;
                    s.paused = false;
                }
                _ => return vec![red("The speed is a number from 0.1 to 20.")],
            },
            [word @ ("jump" | "back" | "skip"), t] => match time_of(t) {
                Some(t) => s.go_to(match *word {
                    "jump" => first.saturating_add(t),
                    "back" => now.saturating_sub(t),
                    _ => now.saturating_add(t),
                }),
                None => return vec![red("A time is written as 90, 1:30 or 2m.")],
            },
            ["back"] => s.go_to(now.saturating_sub(200)),
            ["skip"] => s.go_to(now.saturating_add(200)),
            _ => return vec![red(format!("Usage: /replay {}", WORDS.join("|")))],
        }
        if s.paused && now >= last && s.goal.is_none() {
            told.push(gray("That was all of it. ").append(command("/replay restart")));
        }
        let (paused, state, clocks) = (s.paused, s.state(), s.clocks());
        for id in self.guests(n) {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Cmd(Arc::new(CmdEvent::TickingState { rate: 20.0, frozen: paused })));
                p.send(Event::Message { text: Arc::new(Text::plain(state.clone())), overlay: true });
                if let Some(t) = &clocks {
                    p.send(Event::Time(t.clone()));
                }
            }
        }
        told
    }

    fn cmd_follow(&mut self, id: i32, n: u32, name: &str) -> Vec<Text> {
        let Some(s) = self.show(n) else { return Vec::new() };
        let there: Vec<(i32, String)> = s.stages.iter().flat_map(|t| t.bodies.values()).map(|b| (b.snap.id, b.snap.name.to_string())).collect();
        if name.is_empty() {
            let star = s.star();
            return match there.len() {
                0 => vec![red("Nobody is there right now.")],
                1 => {
                    self.open_eyes(id, star.unwrap_or(there[0].0));
                    Vec::new()
                }
                _ => {
                    let rows = there.into_iter().take(30).map(|(_, n)| (n.clone(), format!("replay follow {n}"))).collect();
                    self.show_buttons(id, "Follow a player", "You see what they saw. Sneak to fly about again.", rows);
                    Vec::new()
                }
            };
        }
        match there.iter().find(|t| t.1.eq_ignore_ascii_case(name)) {
            Some(t) => {
                self.open_eyes(id, t.0);
                Vec::new()
            }
            None => vec![red(format!("{name} is not there right now."))],
        }
    }

    // ---------- lists and menus ----------

    fn told_list(&mut self, origin: Origin) -> Vec<Text> {
        if let Origin::Player(id) = origin {
            self.ask_for_list(id);
            return Vec::new();
        }
        let all = list(&self.replay_folder());
        if all.is_empty() {
            return vec![Text::plain("There are no recordings.")];
        }
        let mut out = vec![Text::plain(format!("Recordings ({}):", all.len()))];
        out.extend(all.iter().map(|r| Text::plain(format!("- {} {}", r.name, self.about(r)))));
        out
    }

    fn about(&self, r: &Info) -> String {
        let live = self.replays.recordings.iter().any(|l| l.name == r.name);
        let who = match r.players.len() {
            0 => String::new(),
            1..=3 => format!(", {}", r.players.join(", ")),
            n => format!(", {n} players"),
        };
        format!("({}, {}{who}{})", clock(r.ticks), bytes(r.size), if live { ", being recorded" } else { "" })
    }

    /// (Many large files may have to be opened for it: not in the middle of the game.)
    fn ask_for_list(&mut self, id: i32) {
        let folder = self.replay_folder();
        let (tx, rx) = std::sync::mpsc::channel();
        let asked = std::thread::Builder::new().name("replay-list".into()).spawn(move || drop(tx.send(list(&folder))));
        if asked.is_ok() {
            self.replays.lists.push((id, rx));
        }
    }

    fn lists_ready(&mut self) {
        for (id, rx) in std::mem::take(&mut self.replays.lists) {
            match rx.try_recv() {
                Ok(all) => self.show_list(id, &all),
                Err(std::sync::mpsc::TryRecvError::Empty) => self.replays.lists.push((id, rx)),
                Err(_) => {}
            }
        }
    }

    fn show_list(&mut self, id: i32, all: &[Info]) {
        let mut rows: Vec<(String, String)> = Vec::new();
        for r in &self.replays.recordings {
            rows.push((format!("Stop recording {}", r.name), format!("replay stop {}", r.name)));
        }
        if rows.is_empty() {
            rows.push(("Start recording".into(), "replay start".into()));
        }
        if !self.replays.shows.is_empty() {
            rows.push(("Join those who are watching".into(), "replay join".into()));
        }
        rows.push(("Watch a player live".into(), "watch".into()));
        for r in all.iter().take(40) {
            rows.push((format!("{} {}", r.name, self.about(r)), format!("replay choose {}", r.name)));
        }
        let said = match all.len() {
            0 => "There are no recordings yet.".to_string(),
            n if n > 40 => format!("The newest 40 of {n} recordings. /replay play <name> opens any of them."),
            _ => "Choose a recording to watch it.".to_string(),
        };
        self.show_buttons(id, "Recordings", &said, rows);
    }

    fn show_controls(&mut self, id: i32, n: u32) {
        let eyes = self.watching(id).is_some_and(|w| w.eyes.is_some());
        let Some(s) = self.show(n) else { return };
        let (faster, slower) = ((s.speed * 2.0).min(20.0), (s.speed / 2.0).max(0.1));
        let row = |label: &str, line: String| (label.to_string(), format!("replay {line}"));
        let mut rows = vec![
            if s.paused { row("Go on", "resume".into()) } else { row("Pause", "pause".into()) },
            row("Back 10 seconds", "back 10".into()),
            row("Skip 10 seconds", "skip 10".into()),
            row("Skip a minute", "skip 1:00".into()),
            row(&format!("Slower ({})", speed_text(slower)), format!("speed {slower}")),
            row(&format!("Faster ({})", speed_text(faster)), format!("speed {faster}")),
        ];
        if s.speed != 1.0 {
            rows.push(row("Normal speed", "speed 1".into()));
        }
        rows.push(if eyes { row("Fly about", "free".into()) } else { row("See through a player's eyes", "follow".into()) });
        rows.push(row("From the beginning", "restart".into()));
        rows.push(row("Leave", "leave".into()));
        let (name, state) = (s.name.clone(), s.state());
        self.show_buttons(id, &name, &state, rows);
    }

    /// Buttons on a player's screen that run commands. (On both editions.)
    pub(super) fn show_buttons(&mut self, id: i32, title: &str, body: &str, rows: Vec<(String, String)>) {
        let (buttons, lines): (Vec<String>, Vec<String>) = rows.into_iter().unzip();
        let form = Arc::new(Form::Buttons { title: title.into(), body: body.into(), buttons, pictures: Vec::new() });
        if form.check().is_err() {
            return;
        }
        self.replays.menus.insert(id, lines);
        self.open_form(MENU, id, form);
    }

    /// One of them was pressed, or the menu was closed.
    pub(super) fn button_pressed(&mut self, id: i32, answer: &pl::FormResponse) {
        let Some(lines) = self.replays.menus.remove(&id) else { return };
        if let pl::FormResponse::Button(i) = answer
            && let Some(line) = lines.get(*i as usize)
        {
            self.try_replays(Origin::Player(id), line);
        }
    }

    /// Java tab completion inside these commands (as `cross_save_suggestions`).
    pub(super) fn replay_suggestions(&self, id: i32, line: &str) -> Option<Vec<String>> {
        let (name, rest) = line.split_once(' ')?;
        if self.plugins.command(name).is_some() {
            return None;
        }
        let before: Vec<&str> = rest[..rest.rfind(' ').map_or(0, |i| i + 1)].split_whitespace().collect();
        let players = || self.players.online().into_iter().filter(|p| p.snap.id != id).map(|p| p.snap.name.to_string());
        let files = || {
            let names = std::fs::read_dir(self.replay_folder()).into_iter().flatten().flatten().map(|f| f.path());
            let mut all: Vec<String> = names.filter(|p| p.extension().is_some_and(|e| e == file::ENDING)).filter_map(|p| Some(p.file_stem()?.to_str()?.to_string())).collect();
            all.sort_unstable();
            all
        };
        let texts = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Some(match (name, &before[..]) {
            ("replay" | "watch", _) if self.level_of(id) < NEEDS => Vec::new(),
            ("watch", []) => players().chain(["stop".to_string()]).collect(),
            ("replay", []) => texts(&WORDS),
            ("replay", ["play" | "delete"]) => files(),
            ("replay", ["stop"]) => self.replays.recordings.iter().map(|r| r.name.clone()).collect(),
            ("replay", ["start", _, ..] | ["join"]) => players().collect(),
            ("replay", ["speed"]) => texts(&["0.25", "0.5", "1", "2", "4", "8"]),
            ("replay", ["jump" | "back" | "skip"]) => texts(&["10", "1:00", "5:00"]),
            ("replay", ["follow"]) => {
                let n = self.watching(id).and_then(|w| if let What::Show(n) = w.what { Some(n) } else { None });
                let s = n.and_then(|n| self.replays.shows.iter().find(|s| s.number == n));
                s.into_iter().flat_map(|s| &s.stages).flat_map(|t| t.bodies.values()).map(|b| b.snap.name.to_string()).collect()
            }
            ("replay" | "watch", _) => Vec::new(),
            _ => return None,
        })
    }
}
