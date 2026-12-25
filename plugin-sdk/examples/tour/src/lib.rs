//! A tour for people with real games: a phone, a console, a computer. No program can say whether something looks
//! right on their screen. The tour puts up one thing after the other before them, tells them what there should be to
//! see, and writes down what they say.
//!
//! - `/tour` begins one, or goes on where the player was, in a world of the tour's own. The clock in their hand, or
//!   `/tour` again, asks how it looks: right, or what is wrong with it.
//! - `/tour leave` takes them home, with the items they had. So does leaving the server.
//! - `/tour report` tells operators what was wrong so far. All that anybody said is in the file `report.txt` in the
//!   plugin's folder, a line for each answer, with the game and the device it was seen on.
//!
//! - `/tour check`, for operators too, takes them past every stop in a hurry, and tells which steps did not work.
//!
//! What there is to look at stands in text files (`stops/*.txt`, see `stops.rs`): one of what plugins add, much of it
//! from the other examples (a stop is left out where its plugin does not run), and one of the server's own. Your
//! own go into the folder `stops` in the plugin's folder: for a plugin you write, or for a map you build.

mod acts;
mod stops;

use flint_plugin::color;
use flint_plugin::prelude::*;
use flint_plugin::{stash, storage, warn};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use stops::{Only, Step, Stop, Tour};

const OWN: [(&str, &str); 2] = [("plugins", include_str!("../stops/plugins.txt")), ("server", include_str!("../stops/server.txt"))];

/// Everybody on the tour has a piece of its world for themself, so many blocks from the next one.
const APART: i32 = 512;
/// The top of the floor they stand on: it is two blocks thick, so water can lie in it.
const FLOOR: i32 = 63;
/// How far their piece reaches from where they stand: to both sides, back, ahead and up.
const SIDE: i32 = 32;
const BACK: i32 = 32;
const AHEAD: i32 = 48;
const UP: i32 = 40;
/// Of which so many layers are cleared at a time, and the floor has so many.
const LAYERS: i32 = 2;
/// The last slot of the hotbar has the clock.
const CLOCK: u8 = 8;
/// Slots of a player's items: the hotbar, the bag, the armour and the other hand.
const SLOTS: u8 = 41;
const MODES: [(GameMode, &str); 4] =
    [(GameMode::Survival, "survival"), (GameMode::Creative, "creative"), (GameMode::Adventure, "adventure"), (GameMode::Spectator, "spectator")];

/// What somebody reads and answers.
enum Page {
    /// Which tour, by their number.
    Tours,
    /// How it looks.
    Answer,
    /// What is wrong.
    Wrong,
}

struct Tourist {
    /// The number of their piece of the world.
    plot: i32,
    /// The tour's and the stop's number, once they chose.
    at: Option<(usize, usize)>,
    /// What is still to be done at this stop, and the timer that goes on with it.
    steps: VecDeque<Step>,
    timer: Option<u32>,
    page: Option<(u32, Page)>,
    /// They only see whether all of it works: how many stops they saw, and what did not.
    check: Option<(u32, Vec<String>)>,
}

struct Guide {
    tours: Vec<Tour>,
    stage: Dimension,
    /// By the players' ids.
    tourists: BTreeMap<i32, Tourist>,
    /// Looks after those who fell or went away.
    second: u32,
}

/// Where the tourists' own things are kept, by who they are.
fn home(p: &Player) -> String {
    format!("home:{}", p.uuid)
}

fn answer_key(p: &Player, tour: &Tour, stop: &Stop) -> String {
    format!("answer:{}:{}:{}", p.uuid, tour.id, stop.id())
}

/// The place where they stand at first in their piece of the world: the middle of a block, looking ahead.
fn start(stage: Dimension, plot: i32) -> Location {
    stage.at((plot * APART) as f64 + 0.5, FLOOR as f64 + 1.0, 0.5)
}

fn chunks(stage: Dimension, plot: i32) -> Vec<ChunkPos> {
    let x = plot * APART;
    stage.chunks((x - SIDE, -BACK), (x + SIDE - 1, AHEAD - 1))
}

/// Their items go into a stash, and where they are into the storage: both last, whatever happens.
fn keep(p: &Player) -> Result<(), String> {
    if storage::get(&home(p)).is_some() {
        return Ok(());
    }
    for (slot, item) in server::inventory(p.id).iter().enumerate().take(SLOTS as usize) {
        stash::set(&p.uuid, slot as u32, item.as_ref())?;
    }
    let at = &p.location;
    let mode = MODES.iter().find(|(m, _)| *m == p.game_mode).map_or("survival", |(_, name)| name);
    storage::set(&home(p), format!("{} {} {} {} {} {} {mode}", at.dimension.id(), at.x, at.y, at.z, at.yaw, at.pitch))
}

/// Where they came from, and how they played there.
fn kept(p: &Player) -> Option<(Location, GameMode)> {
    let line = storage::get(&home(p))?;
    let words: Vec<&str> = line.split(' ').collect();
    let n = |i: usize| words.get(i)?.parse::<f64>().ok();
    let at = Location::in_dimension(Dimension::named(words[0])?, n(1)?, n(2)?, n(3)?);
    let mode = MODES.iter().find(|(_, name)| Some(name) == words.get(6)).map_or(GameMode::Survival, |(m, _)| *m);
    Some((Location { yaw: n(4)? as f32, pitch: n(5)? as f32, ..at }, mode))
}

/// They have their items back, and are where they were (if `there`).
fn give_back(p: &Player, there: bool) {
    let Some((at, mode)) = kept(p) else { return };
    let items = stash::items(&p.uuid).unwrap_or_default();
    for slot in 0..SLOTS {
        let item = items.iter().find(|i| i.slot == slot as u32).map(|i| &i.item);
        if let Err(e) = server::set_slot(p.id, slot, item) {
            warn!("{} does not get back slot {slot}: {e}", p.name);
        }
    }
    p.set_game_mode(mode);
    if there {
        p.teleport(at);
    }
    storage::delete(&home(p));
    if let Err(e) = stash::remove(&p.uuid) {
        warn!("{e}");
    }
}

fn clock() -> ItemStack {
    ItemStack::new("minecraft:clock", 1).named("§bHow does it look?").lore("§7Use it when you have looked.").components("{\"minecraft:custom_data\":{tour:1b}}")
}

fn is_clock(item: &ItemStack) -> bool {
    item.id == "minecraft:clock" && item.components.as_ref().is_some_and(|c| c.contains("tour"))
}

/// What they play with, for the report: `Bedrock 1.26.71, Xbox, gamepad`.
fn game(p: &Player) -> String {
    let edition = if p.edition == Edition::Java { "Java" } else { "Bedrock" };
    let Some(c) = p.client() else { return edition.to_string() };
    let mut words = vec![format!("{edition} {}", c.version)];
    words.extend([c.device, format!("{:?}", c.controls).to_lowercase()].into_iter().filter(|w| !w.is_empty()));
    words.join(", ")
}

impl Guide {
    /// Those of the plugin, and those in its folder.
    fn read() -> Vec<Tour> {
        let mut files: Vec<(String, String)> = OWN.map(|(id, text)| (id.to_string(), text.to_string())).to_vec();
        let mut own = Vec::new();
        for entry in std::fs::read_dir("/stops").into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let (Some(id), Ok(text)) = (name.strip_suffix(".txt"), std::fs::read_to_string(entry.path())) {
                own.push((id.to_string(), text));
            }
        }
        own.sort();
        files.extend(own);
        let mut tours = Vec::new();
        for (id, text) in files {
            match stops::read(&id, &text) {
                Ok(tour) => tours.push(tour),
                Err(why) => warn!("stops/{id}.txt is left out: {why}"),
            }
        }
        tours
    }

    /// Whether a stop is one for them: of their edition, and with the plugins it needs.
    fn fits(p: &Player, stop: &Stop, running: &[String]) -> bool {
        let edition = match stop.only {
            Some(Only::Java) => p.edition == Edition::Java,
            Some(Only::Bedrock) => p.edition == Edition::Bedrock,
            None => true,
        };
        edition && stop.needs.iter().all(|n| running.contains(n))
    }

    /// The numbers of a tour's stops that are for them.
    fn list(&self, p: &Player, tour: usize) -> Vec<usize> {
        let running: Vec<String> = server::plugins().into_iter().map(|i| i.id).collect();
        let stops = &self.tours[tour].stops;
        (0..stops.len()).filter(|&i| Self::fits(p, &stops[i], &running)).collect()
    }

    fn answered(&self, p: &Player, tour: usize, stop: usize) -> bool {
        let tour = &self.tours[tour];
        storage::get(&answer_key(p, tour, &tour.stops[stop])).is_some()
    }

    fn ask(&mut self, p: &Player, form: Form, page: Page) -> Result<(), String> {
        let number = p.show_form(&form)?;
        if let Some(t) = self.tourists.get_mut(&p.id) {
            t.page = Some((number, page));
        }
        Ok(())
    }

    /// `/tour`: they come to the tour's world, or say how it looks.
    fn come(&mut self, p: &Player, check: bool) -> Result<(), String> {
        if let Some(t) = self.tourists.get(&p.id) {
            return if t.at.is_some() { self.how(p) } else { self.which(p) };
        }
        let plot = (0..).find(|n| self.tourists.values().all(|t| t.plot != *n)).unwrap_or(0);
        // (`on_chunks_ready` goes on.)
        server::hold_chunks(&chunks(self.stage, plot)).map_err(|_| "Too many are on the tour: come again later")?;
        self.tourists.insert(p.id, Tourist { plot, at: None, steps: VecDeque::new(), timer: None, page: None, check: check.then(Default::default) });
        Ok(())
    }

    /// Which tour?
    fn which(&mut self, p: &Player) -> Result<(), String> {
        let mut body =
            "You will see one thing after the other, and read what it should look like. Then say how it looks to you: nobody else can see your screen.\n"
                .to_string();
        for (n, tour) in self.tours.iter().enumerate() {
            let list = self.list(p, n);
            let done = list.iter().filter(|&&s| self.answered(p, n, s)).count();
            body += &format!("\n{}: {done} of {} answered", tour.title, list.len());
        }
        let form = self.tours.iter().fold(Form::menu("The tour", &body), |form, tour| form.button(&tour.title));
        self.ask(p, form.button("Home"), Page::Tours)
    }

    /// How does it look?
    fn how(&mut self, p: &Player) -> Result<(), String> {
        let Some((tour, stop)) = self.tourists.get(&p.id).and_then(|t| t.at) else { return self.which(p) };
        let stop = &self.tours[tour].stops[stop];
        let body = stop.see.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n");
        let form = Form::menu(&stop.title, &body)
            .button("It looks right")
            .button("Something is wrong")
            .button("Show it again")
            .button("Not now: the next one")
            .button("The one before")
            .button("Other tours, or home");
        self.ask(p, form, Page::Answer)
    }

    fn wrong(&mut self, p: &Player) -> Result<(), String> {
        let form = Form::input("Something is wrong").long_text("What is wrong?", "It is dark", "").submit("Write it down");
        self.ask(p, form, Page::Wrong)
    }

    /// Write down what they say.
    fn note(&self, p: &Player, words: &str) -> Result<(), String> {
        let Some((tour, stop)) = self.tourists.get(&p.id).and_then(|t| t.at) else { return Ok(()) };
        let (tour, stop) = (&self.tours[tour], &self.tours[tour].stops[stop]);
        storage::set(&answer_key(p, tour, stop), words)?;
        let line = format!(
            "{} | {} | {} | Flint {} | {} | {} | {words}\n",
            ClockTime::now(),
            p.name,
            game(p),
            server::get_server_info().version,
            tour.title,
            stop.title
        );
        let file = std::fs::OpenOptions::new().create(true).append(true).open("/report.txt");
        file.and_then(|mut f| f.write_all(line.as_bytes())).map_err(|e| format!("report.txt: {e}"))
    }

    /// Everything of a stop is gone, and the floor is whole.
    fn clear(&mut self, p: &Player) {
        let Some(t) = self.tourists.get_mut(&p.id) else { return };
        t.steps.clear();
        t.timer.take().into_iter().for_each(server::cancel_task);
        let (x, after) = (t.plot * APART, t.at.map(|(tour, stop)| self.tours[tour].stops[stop].after.clone()));
        let flew = t.at.is_some_and(|(tour, stop)| self.tours[tour].stops[stop].land);
        let from = start(self.stage, t.plot);
        for step in after.into_iter().flatten() {
            self.step(p, &from, step);
        }
        acts::undo(p);
        p.close_form();
        p.close_menu();
        if flew {
            p.set_flight(Flight { allowed: false, flying: false, speed: 1.0 });
        }
        // (Some layers at a time: there is a limit to what is filled at once. From above, so that nothing loses
        // what it stands on and drops.)
        for y in (FLOOR - 1..FLOOR + UP).step_by(LAYERS as usize).rev() {
            let (a, b) = (self.stage.block(x - SIDE, y, -BACK), self.stage.block(x + SIDE - 1, y + LAYERS - 1, AHEAD - 1));
            if let Err(e) = server::fill_blocks(a, b, if y < FLOOR { "minecraft:smooth_stone" } else { "minecraft:air" }) {
                warn!("the tour's floor: {e}");
            }
        }
        for e in server::entities_near(from.offset(0.0, 0.0, 8.0), 96.0) {
            if e.kind != "minecraft:player" {
                server::remove_entity(e.id);
            }
        }
    }

    /// One thing of a stop is done. How many ticks to wait then?
    fn step(&mut self, p: &Player, from: &Location, step: Step) -> Option<u32> {
        let mut wrong = None;
        match step {
            Step::Command(line) => {
                // (Quietly, or operators on the tour could not read what they are to look at.)
                let there = format!("in {} as {} positioned {} {} {} rotated 0 0", from.dimension.id(), p.uuid, from.x, from.y, from.z);
                wrong = server::run_quietly(&format!("execute {there} run {line}")).err().map(|why| format!("/{line}: {why}"));
            }
            Step::Types(line) => server::run_command_as(p.id, &line),
            Step::Shows(what) => {
                wrong = acts::show(p, from, &what).err().map(|e| format!("shows {what}: {e}"));
            }
            Step::Waits(ticks) => return Some(ticks),
            Step::Next => {}
        }
        if let Some(wrong) = wrong {
            warn!("a step of the tour did not work: {wrong}");
            if let Some((_, all)) = self.tourists.get_mut(&p.id).and_then(|t| t.check.as_mut()) {
                all.push(wrong);
            }
        }
        None
    }

    /// Go on with what there is to do at the stop where they are.
    fn go_on(&mut self, id: i32) {
        let Some(p) = server::get_player(id) else { return };
        while let Some(t) = self.tourists.get_mut(&id) {
            t.timer = None;
            if let (true, Some((tour, stop))) = (t.steps.is_empty(), t.at) {
                let stop = &self.tours[tour].stops[stop];
                t.steps.extend(stop.repeats.into_iter().flat_map(|from| stop.steps[from..].iter().cloned()));
            }
            let Some(step) = t.steps.pop_front() else { return };
            let from = start(self.stage, t.plot);
            if let (Step::Next, Some((tour, _))) = (&step, t.at) {
                if let Err(e) = self.next(&p, tour, 1) {
                    warn!("the tour: {e}");
                }
                return;
            }
            if let Some(ticks) = self.step(&p, &from, step) {
                if let Some(t) = self.tourists.get_mut(&id) {
                    t.timer = Some(server::schedule(ticks, 0));
                }
                return;
            }
        }
    }

    /// They come to a stop of a tour.
    fn go(&mut self, p: &Player, tour: usize, stop: usize) -> Result<(), String> {
        self.clear(p);
        let t = self.tourists.get_mut(&p.id).ok_or("They are not on the tour")?;
        t.at = Some((tour, stop));
        let what = &self.tours[tour].stops[stop];
        t.steps = what.steps.clone().into();
        if let Some((seen, _)) = &mut t.check {
            *seen += 1;
            // Two seconds of each wait are enough.
            t.steps.iter_mut().for_each(|s| {
                if let Step::Waits(ticks) = s {
                    *ticks = (*ticks).min(40)
                }
            });
            t.steps.extend([Step::Waits(20), Step::Next]);
        }
        let from = start(self.stage, t.plot);
        keep(p)?;
        match kept(p).filter(|_| what.land) {
            Some((home, _)) => {
                // They fly, and can break nothing there.
                let (x, y, z) = if home.dimension == Dimension::Overworld { (home.x, home.y, home.z) } else { (0.0, 64.0, 0.0) };
                p.set_game_mode(GameMode::Adventure);
                p.teleport(Dimension::Overworld.at(x, (y + 60.0).clamp(130.0, 300.0), z));
                p.set_flight(Flight { allowed: true, flying: true, speed: 1.0 });
            }
            None => {
                p.set_game_mode(GameMode::Creative);
                p.teleport(from);
            }
        }
        for slot in 0..SLOTS {
            server::set_slot(p.id, slot, (slot == CLOCK).then(clock).as_ref())?;
        }
        let list = self.list(p, tour);
        let number = list.iter().position(|&s| s == stop).map_or(0, |i| i + 1);
        p.send_message(&format!("\n§b§l{number} of {}: {}", list.len(), what.title));
        what.see.iter().for_each(|line| p.send_message(&format!("§b- §r{line}")));
        p.send_message("§7Look at it, then use the clock in your last slot, or type /tour.");
        self.go_on(p.id);
        Ok(())
    }

    /// To the first stop of a tour that they said nothing of yet, or to the one after or before the one where
    /// they are.
    fn next(&mut self, p: &Player, tour: usize, way: i32) -> Result<(), String> {
        let list = self.list(p, tour);
        let at = self.tourists.get(&p.id).and_then(|t| t.at).filter(|(t, _)| *t == tour);
        let check = self.tourists.get(&p.id).is_some_and(|t| t.check.is_some());
        let next = match at.and_then(|(_, stop)| list.iter().position(|&s| s == stop)) {
            Some(n) if way < 0 => list.get(n.saturating_sub(1)),
            Some(n) => list.get(n + 1),
            None => list.iter().find(|&&s| check || !self.answered(p, tour, s)).or(list.first()),
        };
        if let Some(&stop) = next {
            return self.go(p, tour, stop);
        }
        if check && tour + 1 < self.tours.len() {
            return self.next(p, tour + 1, 1);
        }
        if let Some((seen, wrong)) = self.tourists.get_mut(&p.id).and_then(|t| t.check.take()) {
            self.leave(p, true);
            p.send_message(&format!("{seen} stops, {} steps that did not work", wrong.len()));
            wrong.iter().for_each(|w| p.send_message(&format!("{}{w}", color::RED)));
            return Ok(());
        }
        let wrong = list.iter().filter(|&&s| storage::get(&answer_key(p, &self.tours[tour], &self.tours[tour].stops[s])).is_some_and(|a| a != "right")).count();
        p.send_message(&format!("§b§lThat was all of \"{}\". Thank you!", self.tours[tour].title));
        p.send_message(&format!("§b{wrong} of {} looked wrong to you.", list.len()));
        self.clear(p);
        if let Some(t) = self.tourists.get_mut(&p.id) {
            t.at = None;
        }
        self.which(p)
    }

    /// They are off the tour, and at home (if `there`).
    fn leave(&mut self, p: &Player, there: bool) {
        self.clear(p);
        if let Some(t) = self.tourists.remove(&p.id) {
            server::release_chunks(&chunks(self.stage, t.plot));
        }
        give_back(p, there);
    }

    fn answer(&mut self, p: &Player, page: Page, response: FormResponse) -> Result<(), String> {
        let at = self.tourists.get(&p.id).and_then(|t| t.at);
        match (page, response) {
            (Page::Tours, FormResponse::Button(n)) if (n as usize) < self.tours.len() => {
                if self.list(p, n as usize).is_empty() {
                    p.send_message("There is nothing to see on this one: the plugins it is about do not run here.");
                    return self.which(p);
                }
                self.next(p, n as usize, 1)
            }
            (Page::Tours, FormResponse::Button(_)) => {
                self.leave(p, true);
                Ok(())
            }
            // Who only came to look at the list and closes it is at home still.
            (Page::Tours, _) if at.is_none() => {
                self.leave(p, true);
                Ok(())
            }
            (Page::Answer, FormResponse::Button(button)) => {
                let Some((tour, stop)) = at else { return Ok(()) };
                match button {
                    0 => {
                        self.note(p, "right")?;
                        self.next(p, tour, 1)
                    }
                    1 => self.wrong(p),
                    2 => self.go(p, tour, stop),
                    3 => self.next(p, tour, 1),
                    4 => self.next(p, tour, -1),
                    _ => self.which(p),
                }
            }
            (Page::Wrong, FormResponse::Values(values)) => {
                let Some((tour, _)) = at else { return Ok(()) };
                let words = values.into_iter().find_map(|v| if let FormValue::Text(t) = v { Some(t) } else { None }).unwrap_or_default();
                self.note(p, &format!("wrong: {}", if words.trim().is_empty() { "(no words)" } else { words.trim() }))?;
                self.next(p, tour, 1)
            }
            _ => Ok(()),
        }
    }

    /// What was wrong so far, by what the file says, the newest last.
    fn report() -> String {
        let text = std::fs::read_to_string("/report.txt").unwrap_or_default();
        let wrong: Vec<&str> = text.lines().filter(|l| l.contains(" | wrong: ")).collect();
        let all = text.lines().count();
        let mut lines = vec![format!("{all} answers, {} of them say that something is wrong (all are in plugins/tour/report.txt)", wrong.len())];
        lines.extend(wrong.iter().skip(wrong.len().saturating_sub(15)).map(|l| l.to_string()));
        lines.join("\n")
    }
}

impl Plugin for Guide {
    fn content() -> Content {
        acts::content()
    }

    fn enable() -> Result<Self, String> {
        Command::new("tour").description("Look at one thing after the other, and say how it looks").usage("/tour [leave|report|check]").register()?;
        // (Nothing falls from the sky in the biome that an empty world has.)
        let stage = NewWorld::empty("stage").biome("minecraft:plains").open()?;
        let mut guide = Guide { tours: Guide::read(), stage, tourists: BTreeMap::new(), second: server::schedule(20, 20) };
        // Who was on it when the plugin stopped goes on: they are in the tour's world still.
        for p in server::online_players() {
            guide.on_join(p);
        }
        Ok(guide)
    }

    fn disable(&mut self) {
        for id in self.tourists.keys().copied().collect::<Vec<_>>() {
            if let Some(p) = server::get_player(id) {
                self.leave(&p, true);
            }
        }
    }

    fn on_join(&mut self, p: Player) -> Outcome {
        // The server ended while they were on the tour.
        if !self.tourists.contains_key(&p.id) {
            give_back(&p, true);
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, p: Player) -> Outcome {
        if self.tourists.contains_key(&p.id) {
            self.leave(&p, true);
        }
        Outcome::Allow
    }

    fn on_chunks_ready(&mut self, chunks: Vec<ChunkPos>) -> Outcome {
        let Some(plot) = chunks.first().map(|c| (c.x * 16 + SIDE).div_euclid(APART)) else { return Outcome::Allow };
        let Some(id) = self.tourists.iter().find(|(_, t)| t.plot == plot && t.at.is_none()).map(|(id, _)| *id) else { return Outcome::Allow };
        let check = self.tourists[&id].check.is_some();
        if let Some(Err(e)) = server::get_player(id).map(|p| if check { self.next(&p, 0, 1) } else { self.which(&p) }) {
            warn!("the tour: {e}");
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        if task != self.second {
            if let Some(id) = self.tourists.iter().find(|(_, t)| t.timer == Some(task)).map(|(id, _)| *id) {
                self.go_on(id);
            }
            return Outcome::Allow;
        }
        let there = |t: &Tourist| t.at.is_some_and(|(tour, stop)| !self.tours[tour].stops[stop].land);
        for (id, plot) in self.tourists.iter().filter(|(_, t)| there(t)).map(|(id, t)| (*id, t.plot)).collect::<Vec<_>>() {
            let Some(p) = server::get_player(id) else { continue };
            let from = start(self.stage, plot);
            if p.location.dimension != self.stage {
                // Something else took them away.
                self.leave(&p, false);
            } else if p.location.y < FLOOR as f64 - 16.0 || (p.location.x - from.x).abs() > (SIDE * 2) as f64 {
                p.teleport(from);
            }
        }
        Outcome::Allow
    }

    fn on_form_response(&mut self, p: Player, form: u32, response: FormResponse) -> Outcome {
        let page = self.tourists.get_mut(&p.id).and_then(|t| if t.page.as_ref().is_some_and(|(n, _)| *n == form) { t.page.take() } else { None });
        if let Some((_, page)) = page {
            if let Err(why) = self.answer(&p, page, response) {
                p.send_message(&format!("{}{why}", color::RED));
            }
        }
        Outcome::Allow
    }

    fn on_interact(&mut self, p: Player, _hand: Hand, item: Option<ItemStack>, _block: Option<BlockPos>) -> Outcome {
        if !self.tourists.contains_key(&p.id) || !item.as_ref().is_some_and(is_clock) {
            return Outcome::Allow;
        }
        if let Err(why) = self.how(&p) {
            p.send_message(&format!("{}{why}", color::RED));
        }
        Outcome::Cancel
    }

    /// (The land of a tour goes with it: nobody comes back to a bed there.)
    fn on_set_spawn(&mut self, p: Player, _at: BlockPos) -> Outcome {
        if self.tourists.contains_key(&p.id) { Outcome::Cancel } else { Outcome::Allow }
    }

    fn on_drop_item(&mut self, p: Player, item: ItemStack) -> Outcome {
        if self.tourists.contains_key(&p.id) && is_clock(&item) { Outcome::Cancel } else { Outcome::Allow }
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let done = match (args.first().map(String::as_str), sender.player()) {
            (Some("report"), _) if sender.is_op(2) => {
                Guide::report().lines().for_each(server::reply);
                Ok(())
            }
            (Some("report"), _) => Err("Only operators can read it".to_string()),
            (_, None) => Err("Only players can go on a tour".to_string()),
            (None, Some(p)) => self.come(p, false),
            (Some("check"), Some(p)) if sender.is_op(2) && !self.tourists.contains_key(&p.id) => self.come(p, true),
            (Some("check"), _) => Err("Only operators can check it, before they go on the tour".to_string()),
            (Some("leave"), Some(p)) if self.tourists.contains_key(&p.id) => {
                self.leave(p, true);
                Ok(())
            }
            (Some("leave"), _) => Err("You are not on the tour".to_string()),
            _ => Err("/tour, /tour leave or /tour report".to_string()),
        };
        if let Err(why) = done {
            server::refuse(&why);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Guide);
