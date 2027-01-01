//! Plays the tests plugin authors write (`flint --test-plugin`, `crate::playtest`).
//!
//! The game is the one every server runs, with the plugins in it, but nobody connects and no
//! clock drives it: the test does, one line after the other and as fast as it goes. Its players
//! stand where a connection stands otherwise. What they do goes to the game as their clients
//! would say it ([`ToGame`]), what the game tells them ([`Event`]) is what they see and hear, and
//! between the two there is just enough of a client to walk, fall and keep a form open.

use super::plugins::{api_stack, strip_codes};
use super::*;
use crate::command::reader::Reader;
use crate::game::command_out::{BossOp, CmdEvent, TitleKind};
use crate::game::form::{Answer, Field, Form, Value};
use crate::game::inventory::{ReqSlot, StackAction, mode};
use crate::game::menu::{MenuKind, WorkReq};
use crate::game::player::PlayedOn;
use crate::nbt::{Compound, Tag};
use crate::playtest::script::{Act, Button, Join, Pick, Spot, State, Step, Target, What, Words};
use crate::playtest::{Failed, Part, Report};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How many ticks a test waits for something to be so.
const PATIENCE: u32 = 100;
/// How many ticks something must not be seen for.
const ABSENCE: u32 = 20;
/// How long land may take to be there, in the time of the clock on the wall.
const LAND: Duration = Duration::from_secs(30);
/// The chunks around each player that are there before anything moves.
const AROUND: i32 = 2;
/// The chunks around the middle of a flat world that are there from the start, so that a test
/// can build something before anybody joins.
const HOME: std::ops::Range<i32> = -2..2;
/// Digging that takes longer than this is no digging.
const DIG_MAX: u32 = 6000;

/// Something a player was shown, and the step it came with.
struct Seen {
    step: usize,
    spot: Spot,
    text: String,
}

/// A player of a test.
struct Guest {
    name: String,
    edition: Edition,
    /// The language of the player's game (`de_de`), if the test names one.
    language: Option<Arc<str>>,
    id: i32,
    online: bool,
    events: Option<super::super::EventRx>,
    /// How often the game put the player somewhere (`ToGame::Move::placed`).
    placed: u32,
    /// How the player falls or was pushed, in blocks a tick.
    speed: [f64; 3],
    on_ground: bool,
    seen: Vec<Seen>,
    heard: Vec<(usize, String)>,
    /// The names of particles they saw.
    sparks: Vec<(usize, String)>,
    // What is on the screen.
    bars: BTreeMap<Uuid, String>,
    /// Scoreboard objectives with their titles, the one in the sidebar, and the scores: each
    /// with what stands for its holder.
    objectives: BTreeMap<String, String>,
    sidebar: Option<String>,
    scores: BTreeMap<(String, String), (i32, String)>,
    list: Vec<String>,
    form: Option<(u32, Arc<Form>, Vec<Value>)>,
    /// The sign they may write on, and whether it is its front.
    sign: Option<([i32; 3], bool)>,
    menu: String,
    /// What a merchant has to offer, on their screen.
    offers: Arc<Vec<crate::game::trade::Offer>>,
    /// For the menu that opens next.
    menu_pictures: Vec<String>,
    /// The pages of a book in the player's hand.
    book: Vec<String>,
}

/// What a click can change that a client knows of.
#[derive(PartialEq)]
struct Clickable {
    hands: [ItemStack; 2],
    window: u8,
    form: Option<u32>,
    block: Option<u16>,
    /// Of a pet or a mount: gone, sitting, on a lead, tame, in love, and how many ride it.
    mob: Option<([bool; 5], usize)>,
}

/// What a player uses.
enum Clicked {
    Block([i32; 3]),
    Entity(i32),
}

struct Play<'a> {
    sim: &'a mut Sim,
    edition: Option<Edition>,
    guests: Vec<Guest>,
    /// Which step it is, and the last in which somebody did something.
    step: usize,
    since: usize,
    done: Option<(usize, String)>,
    /// What is in the console: with the step, and whether it is an error nobody expected.
    console: Vec<(usize, String, bool)>,
    /// What plugins warned of, with the step.
    warned: Vec<(usize, String)>,
    ticks: u32,
    requests: i32,
    flat: bool,
}

/// Play a part of a test, write down how it went, and end the server; unless the test goes on
/// after a restart, for which the game's loop stops it as ever.
pub(super) fn play(sim: &mut Sim, part: &Part) {
    // (The same dice every time.)
    fastrand::seed(1);
    sim.plugins.dialogs.as_forms = true;
    let mut play =
        Play { sim, edition: part.edition, guests: Vec::new(), step: 0, since: 0, done: None, console: Vec::new(), warned: Vec::new(), ticks: 0, requests: 0, flat: part.flat };
    if part.first {
        play.quiet_world();
    }
    play.tick();
    let mut failed = play.all(&part.steps);
    let goes_on = part.goes_on && failed.is_none();
    if goes_on {
        for i in 0..play.guests.len() {
            play.leave(i);
        }
    } else {
        play.sim.stop_plugins(&[]);
        play.read_log();
    }
    if failed.is_none() {
        failed = play.mishap(&part.steps);
    }
    let ticks = play.ticks;
    crate::playtest::write_report(&part.report, &Report { failed, ticks, clock: crate::wall::now().as_millis() as i64 });
    if !goes_on {
        std::process::exit(0);
    }
    sim.cmd.control.stop.notify_one();
}

/// A text as it is read: without the codes for colours and the like, and without icons.
fn plain(s: &str) -> String {
    strip_codes(s).chars().filter(|c| !('\u{e000}'..='\u{f8ff}').contains(c)).collect()
}

/// The same of a text that whoever reads it (`text::read_by`) has in a language of their own.
fn told(t: &Text) -> String {
    plain(&t.to_tested())
}

/// Whether a line that looks at one part of the screen, or at all of it, sees what is there. (The
/// player list holds everybody's name, and is up only while its key is held: a line has to say
/// that it means that one.)
fn looked(wanted: Option<Spot>, at: Spot) -> bool {
    wanted.map_or(at != Spot::PlayerList, |w| w == at)
}

/// An id without the game's own namespace.
fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn list(of: impl IntoIterator<Item = String>) -> String {
    of.into_iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ")
}

impl What {
    /// Whether something happens because of this line (it does not only look or wait).
    fn does(&self) -> bool {
        match self {
            What::Player(_, act) => {
                !matches!(act, Act::See(..) | Act::Hear(..) | Act::Particles(..) | Act::Drawing(..) | Act::Have(..) | Act::Hold(_) | Act::BeAt(_) | Act::Be(_))
            }
            What::Console(_) | What::Restart | What::Update | What::Clock(_) | What::Later(_) => true,
            What::Logged(..) | What::Wait(_) | What::Check(..) => false,
        }
    }
}

impl Guest {
    fn new(name: &str) -> Guest {
        Guest {
            name: name.to_string(),
            edition: Edition::Java,
            language: None,
            id: 0,
            online: false,
            events: None,
            placed: 0,
            speed: [0.0; 3],
            on_ground: true,
            seen: Vec::new(),
            heard: Vec::new(),
            sparks: Vec::new(),
            bars: BTreeMap::new(),
            objectives: BTreeMap::new(),
            sidebar: None,
            scores: BTreeMap::new(),
            list: Vec::new(),
            form: None,
            sign: None,
            menu: String::new(),
            offers: Default::default(),
            menu_pictures: Vec::new(),
            book: Vec::new(),
        }
    }

    /// What the connection would send, as a player's client shows it. True: it is over.
    fn take(&mut self, event: &Event, step: usize) -> bool {
        let _read = crate::text::read_by(self.language.as_ref());
        if event.places().is_some() {
            self.placed += 1;
            (self.speed, self.on_ground) = ([0.0; 3], false);
        }
        let mut see = |spot, text: String| {
            if !text.trim().is_empty() {
                self.seen.push(Seen { step, spot, text })
            }
        };
        match event {
            Event::Chat(s) => see(Spot::Chat, plain(s)),
            Event::Message { text, overlay } => see(if *overlay { Spot::ActionBar } else { Spot::Chat }, told(text)),
            Event::ChatLine(line) => see(Spot::Chat, told(&line.text())),
            Event::Toast { title, message, .. } => see(Spot::Toast, plain(&format!("{title}\n{message}"))),
            Event::Book { book, .. } => see(Spot::Book, plain(&pages(book).join("\n"))),
            // (Java opens the book in the player's hand.)
            Event::Inventory { slots, .. } => {
                if let Some((_, book)) = slots.iter().find(|(_, s)| s.info().name == "written_book") {
                    self.book = pages(book);
                }
            }
            Event::Fx(crate::game::blockfx::Fx::OpenBook { .. }) => see(Spot::Book, plain(&self.book.join("\n"))),
            Event::Fx(crate::game::blockfx::Fx::OpenSign { pos, front, .. }) => self.sign = Some((*pos, *front)),
            Event::YouDied { message, .. } => see(Spot::Death, told(message)),
            Event::Velocity(v) => (self.speed, self.on_ground) = (*v, false),
            Event::TabList { header, footer } => self.list = vec![told(header), told(footer)],
            Event::Form { id, form } => self.form = Some((*id, form.clone(), form.untouched())),
            Event::CloseForm => self.form = None,
            Event::MenuPictures(shown) => self.menu_pictures = crate::plugin::menu_pictures::names(shown),
            Event::MerchantOffers { offers, .. } => self.offers = offers.clone(),
            Event::OpenScreen { title, .. } => {
                self.form = None;
                self.offers = Default::default();
                self.menu = title.as_ref().map_or(String::new(), |t| told(&Text(t.clone())));
                // (Its pictures by name.)
                let pictures = std::mem::take(&mut self.menu_pictures);
                pictures.into_iter().for_each(|p| self.menu.extend(["\n", &p]));
            }
            Event::Sound { java, .. } | Event::MobSound { java, .. } | Event::SoundFrom { java, .. } => self.heard.push((step, short(java).to_string())),
            Event::Kick(why) => {
                see(Spot::Goodbye, told(why));
                return true;
            }
            Event::Cmd(e) => match &**e {
                CmdEvent::Title { kind, text } => {
                    let spot = match kind {
                        TitleKind::Title => Spot::Title,
                        TitleKind::Subtitle => Spot::Subtitle,
                        TitleKind::ActionBar => Spot::ActionBar,
                    };
                    see(spot, told(text))
                }
                CmdEvent::Sound { id, .. } | CmdEvent::SoundFrom { id, .. } => self.heard.push((step, short(id).to_string())),
                CmdEvent::Particle { particle, .. } => self.sparks.push((step, crate::game::particle::name(particle.ty).to_string())),
                CmdEvent::Burst(b) => self.sparks.push((step, b.id.clone())),
                CmdEvent::BossBar { uuid, op } => match op {
                    BossOp::Add { name, .. } | BossOp::Name(name) => _ = self.bars.insert(*uuid, told(name)),
                    BossOp::Remove => _ = self.bars.remove(uuid),
                    _ => {}
                },
                CmdEvent::Objective { name, method: 1, .. } => {
                    self.objectives.remove(name);
                    self.scores.retain(|(o, _), _| o != name);
                    self.sidebar.take_if(|s| s == name);
                }
                CmdEvent::Objective { name, display, .. } => _ = self.objectives.insert(name.clone(), told(display)),
                CmdEvent::DisplayObjective { slot: 1, name } => self.sidebar = Some(name.clone()).filter(|n| !n.is_empty()),
                CmdEvent::Score { holder, objective, value, display, .. } => {
                    let shown = display.as_ref().map_or_else(|| holder.clone(), told);
                    self.scores.insert((objective.clone(), holder.clone()), (*value, shown));
                }
                CmdEvent::ResetScore { holder, objective } => self.scores.retain(|(o, h), _| h != holder || objective.as_ref().is_some_and(|w| w != o)),
                // (Bedrock's players are sent a toast.)
                CmdEvent::Advancements { reset: false, show: true, tree, progress, .. } if self.edition == Edition::Java => {
                    for (a, times) in progress.iter().map(|(i, times)| (&tree.list[*i], times)) {
                        if let Some(d) = a.display.as_deref().filter(|d| d.show_toast && a.is_done(times)) {
                            see(Spot::Toast, format!("{}\n{}", told(&Text::key(&format!("advancements.toast.{}", d.frame.name()))), told(&d.title)));
                        }
                    }
                }
                CmdEvent::Transfer { host, port } => {
                    see(Spot::Goodbye, format!("sent to another server: {host}:{port}"));
                    return true;
                }
                _ => {}
            },
            _ => {}
        }
        false
    }

    /// The sidebar's lines, from the top down.
    fn sidebar_lines(&self) -> Vec<String> {
        let Some(name) = &self.sidebar else { return Vec::new() };
        let mut lines: Vec<_> = self.scores.iter().filter(|((o, _), _)| o == name).map(|(_, (value, shown))| (-value, shown.clone())).collect();
        lines.sort();
        let title = self.objectives.get(name).cloned();
        title.into_iter().chain(lines.into_iter().map(|(_, l)| l)).collect()
    }
}

/// A written book's pages.
fn pages(book: &ItemStack) -> Vec<String> {
    let Some(Tag::Compound(c)) = book.component("written_book_content") else { return Vec::new() };
    let page = |t: &Tag| told(&Text(t.as_compound().and_then(|c| c.get("raw")).unwrap_or(t).clone()));
    c.list("pages").map_or(Vec::new(), |l| l.iter().map(page).collect())
}

/// Where in the test something was, for people.
fn on_line(steps: &[Step], step: usize) -> String {
    match step.checked_sub(1).and_then(|i| steps.get(i)) {
        Some(s) => format!("on line {} ({})", s.line, s.text),
        None => "as the server started".into(),
    }
}

type Done = Result<(), String>;

impl Play<'_> {
    /// Nothing happens in the world that the test does not do.
    fn quiet_world(&mut self) {
        let mut lines = vec![
            "gamerule spawn_mobs false",
            "gamerule spawn_wandering_traders false",
            "gamerule advance_time false",
            "gamerule advance_weather false",
            "gamerule respawn_radius 0",
            "time set noon",
        ];
        let (from, to) = (HOME.start * 16, HOME.end * 16 - 1);
        let home = format!("forceload add {from} {from} {to} {to}");
        if self.flat {
            lines.extend(["setworldspawn 0 -60 0", &home]);
        }
        for line in lines {
            self.sim.console_command(line, false);
        }
        // (What the plugins said as they started is the first there is to see.)
        self.read_log();
    }

    fn all(&mut self, steps: &[Step]) -> Option<Failed> {
        for step in steps {
            self.step += 1;
            if step.what.does() {
                (self.since, self.done) = (self.step, Some((step.line, step.text.clone())));
            }
            if let Err(why) = self.one(&step.what) {
                self.read_log();
                let mut why = vec![why];
                why.extend(self.mishaps(steps));
                why.extend(self.warnings(steps));
                return Some(Failed { line: step.line, step: step.text.clone(), why });
            }
            if step.what.does() {
                self.tick();
            }
        }
        None
    }

    /// What went wrong without a line of the test that expected it: errors in the log, and
    /// commands of the console that failed.
    fn mishaps(&self, steps: &[Step]) -> Vec<String> {
        self.console.iter().filter(|(_, _, error)| *error).map(|(step, text, _)| format!("an error {}: {text}", on_line(steps, *step))).collect()
    }

    /// What plugins warned of in the log, which may be why: the last few.
    fn warnings(&self, steps: &[Step]) -> Vec<String> {
        const MOST: usize = 5;
        let last = &self.warned[self.warned.len().saturating_sub(MOST)..];
        last.iter().map(|(step, text)| format!("a warning {}: {text}", on_line(steps, *step))).collect()
    }

    /// Such a mistake is one of the test's, too, unless the console was to see it.
    fn mishap(&self, steps: &[Step]) -> Option<Failed> {
        let (at, _, _) = self.console.iter().find(|(_, _, error)| *error)?;
        let step = at.checked_sub(1).and_then(|i| steps.get(i));
        let mut why = self.mishaps(steps);
        why.push("(If that is to be: console sees \"...\")".into());
        Some(Failed { line: step.map_or(0, |s| s.line), step: step.map_or(String::new(), |s| s.text.clone()), why })
    }

    // ---------- time ----------

    /// What the server wrote into its log since.
    fn read_log(&mut self) {
        for (level, text) in crate::logger::taken() {
            // (`[shop] no such item`: a plugin's own words.)
            if level == log::Level::Warn && text.starts_with('[') {
                self.warned.push((self.step, plain(&text)));
            }
            self.console.push((self.step, plain(&text), level == log::Level::Error));
        }
    }

    /// Everything the game told the players.
    fn read(&mut self) {
        let mut over = Vec::new();
        let mut answers = Vec::new();
        for (i, g) in self.guests.iter_mut().enumerate() {
            let Some(mut rx) = g.events.take() else { continue };
            let mut gone = false;
            while let Ok(e) = rx.try_recv() {
                if let Event::Stamp(stamp) = *e {
                    answers.push(ToGame::Stamp { id: g.id, stamp });
                }
                gone |= g.take(&e, self.step);
            }
            g.events = Some(rx);
            if gone {
                over.push(i);
            }
        }
        for a in answers {
            self.sim.handle(a);
        }
        for i in over {
            self.leave(i);
        }
    }

    /// The player is gone, as when their connection ends.
    fn leave(&mut self, i: usize) {
        let g = &mut self.guests[i];
        if !g.online {
            return;
        }
        let seen = std::mem::take(&mut g.seen);
        let id = g.id;
        *g = Guest { seen, edition: g.edition, ..Guest::new(&g.name) };
        self.send(ToGame::Leave { id });
    }

    /// A player's client says something.
    fn send(&mut self, msg: ToGame) {
        if let Some(msg) = self.sim.hold_back(msg) {
            self.sim.handle(msg);
        }
        self.read();
    }

    /// Wait for something that other threads do.
    fn until_there(&mut self, what: &str, mut there: impl FnMut(&mut Self) -> bool) -> Done {
        let started = Instant::now();
        while !there(self) {
            if started.elapsed() > LAND {
                return Err(format!("{what} took more than {} seconds", LAND.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    /// The land around every player is there, so that a test goes the same way each time.
    fn land(&mut self) {
        let home = |s: &Self| !s.flat || s.sim.worlds.overworld.ready(HOME.flat_map(|x| HOME.map(move |z| crate::world::ChunkPos { x, z })));
        let _ = self.until_there("the land", |s| {
            home(s)
                && s.guests.iter().filter(|g| g.online).all(|g| {
                    let Some(p) = s.sim.players.get(&g.id) else { return true };
                    let Some(w) = s.sim.worlds.opened(p.snap.dim) else { return true };
                    let c = crate::world::ChunkPos::of_block(p.snap.pos.x.floor() as i32, p.snap.pos.z.floor() as i32);
                    let square = |c: crate::world::ChunkPos, r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| crate::world::ChunkPos { x: c.x + x, z: c.z + z }));
                    // (The fight for the End needs all of its island.)
                    let fight = p.snap.dim.has_dragon_fight() && c.x.abs().max(c.z.abs()) <= 12;
                    w.ready(square(c, AROUND)) && (!fight || w.ready(square(crate::world::ChunkPos { x: 0, z: 0 }, super::dragon_fight::ARENA_RADIUS)))
                })
        });
    }

    /// Whether commands may touch the land that every player is on.
    fn settled(&mut self) -> bool {
        let back = self.sim.dim();
        let there = self.guests.iter().filter(|g| g.online).map(|g| g.id).all(|id| {
            self.sim.enter_player(id);
            let Some(p) = self.sim.players.get(&id) else { return true };
            self.sim.chunk_there(crate::world::ChunkPos::of_block(p.snap.pos.x.floor() as i32, p.snap.pos.z.floor() as i32))
        });
        self.sim.enter(back);
        there
    }

    /// Plugins that somebody has just loaded again are there now.
    fn reloaded(&mut self) {
        if self.sim.plugins.reloading.is_some() {
            self.sim.plugins_made_ready_now();
            self.read();
            self.read_log();
        }
    }

    /// A tick of the game, and what the players' clients do in one.
    fn tick(&mut self) {
        self.reloaded();
        // Answers from the network and jobs take the time they take: the game goes at its
        // normal speed while a plugin waits for one.
        let (started, paced) = (Instant::now(), self.sim.plugins.waits());
        if self.ticks % 100 == 0 {
            self.sim.keep_land();
        }
        self.land();
        // (And who is saved there: a tick takes less time here than the disk.)
        self.sim.each_level(|s| {
            if let Some(store) = &s.mobs.store {
                store.wait_read();
            }
        });
        for i in 0..self.guests.len() {
            self.fall(i, [0.0; 2]);
        }
        self.pass(started, paced);
    }

    fn pass(&mut self, started: Instant, paced: bool) {
        self.ticks += 1;
        crate::plugin::next_tick();
        crate::wall::pass(50);
        self.sim.let_through();
        let there = self.sim.dim();
        self.sim.run_tick();
        self.sim.plugin_sounds();
        self.sim.enter(there);
        self.sim.near.forget();
        self.read();
        self.read_log();
        if paced {
            std::thread::sleep(Duration::from_millis(50).saturating_sub(started.elapsed()));
        }
    }

    /// Wait until something is so. None: it did not come to it.
    fn until<T>(&mut self, mut so: impl FnMut(&mut Self) -> Result<Option<T>, String>) -> Result<Option<T>, String> {
        let (started, mut ticks) = (Instant::now(), 0);
        // (A job takes as long as the machine needs for it.)
        while ticks < PATIENCE || self.sim.plugins.at_work() && started.elapsed() < LAND {
            if let Some(t) = so(self)? {
                return Ok(Some(t));
            }
            self.tick();
            ticks += 1;
        }
        so(self)
    }

    // ---------- the lines ----------

    fn one(&mut self, what: &What) -> Done {
        self.reloaded();
        // (Somebody may just have come to another place, where commands find land a tick later.)
        self.land();
        if matches!(what, What::Console(_) | What::Check(..)) && !self.settled() {
            self.tick();
        }
        match what {
            What::Player(name, act) => self.act(name, act),
            What::Console(line) => {
                let out = self.sim.console_command(line, false);
                if self.sim.cmd.failed {
                    self.console.push((self.step, plain(&out.join(" ")), true));
                } else {
                    self.console.extend(out.iter().map(|l| (self.step, plain(l), false)));
                }
                self.read();
                self.read_log();
                Ok(())
            }
            What::Logged(words, true) => {
                let found = self.until(|s| {
                    let since = s.since;
                    let at = s.console.iter().position(|(step, text, _)| *step >= since && words.within(text));
                    if let Some(at) = at {
                        s.console[at].2 = false;
                    }
                    Ok(at)
                })?;
                found.map(|_| ()).ok_or_else(|| self.not_seen("the console", self.console.iter().map(|(at, t, _)| (*at, "", t.as_str())), words))
            }
            What::Logged(words, false) => self
                .never(|s| s.console.iter().find(|(step, text, _)| *step >= s.since && words.within(text)).map(|(_, t, _)| format!("the console has \"{t}\""))),
            What::Wait(n) => {
                (0..*n).for_each(|_| self.tick());
                Ok(())
            }
            What::Clock(when) => {
                let at = when.next(crate::wall::secs(), &crate::wall::ahead).ok_or("that is over already: a test goes on from what time it is")?;
                crate::wall::count(Some(at * 1000));
                Ok(())
            }
            What::Later(seconds) => {
                crate::wall::pass(seconds * 1000);
                Ok(())
            }
            What::Check(condition, holds) => {
                let found = self.until(|s| Ok((s.count(condition)?.is_some() == *holds).then_some(())))?;
                found.ok_or_else(|| format!("it is{} so{}", if *holds { " not" } else { "" }, self.instead(condition)))
            }
            What::Restart => Ok(()),
            What::Update => self.update(),
        }
    }

    /// For a condition about a block: which one there is.
    fn instead(&self, condition: &str) -> String {
        let place: Vec<i32> = condition.strip_prefix("block ").map_or(Vec::new(), |rest| rest.split_whitespace().map_while(|w| w.parse().ok()).collect());
        let [x, y, z, ..] = place[..] else { return String::new() };
        format!(": there is {}", super::plugins::state_string(self.sim.bs([x, y, z])))
    }

    /// Something is not so now, nor for a while.
    fn never(&mut self, so: impl Fn(&Self) -> Option<String>) -> Done {
        for _ in 0..ABSENCE {
            if let Some(what) = so(self) {
                return Err(what);
            }
            self.tick();
        }
        so(self).map_or(Ok(()), Err)
    }

    /// How many things a condition of `/execute if` finds; None when it does not hold.
    fn count(&mut self, condition: &str) -> Result<Option<u32>, String> {
        let out = self.sim.console_command(&format!("execute if {condition}"), false);
        let line = out.join(" ");
        let begins = |key: &str| line.starts_with(Text::key(key).to_plain().split('%').next().unwrap_or(""));
        if begins("commands.execute.conditional.pass_count") {
            let digits = line.rsplit(|c: char| !c.is_ascii_digit()).find(|d| !d.is_empty());
            return Ok(Some(digits.and_then(|d| d.parse().ok()).unwrap_or(1)));
        }
        if begins("commands.execute.conditional.pass") {
            return Ok(Some(1));
        }
        if begins("commands.execute.conditional.fail") { Ok(None) } else { Err(out.join("\n")) }
    }

    /// Who does it. (Everybody but who joins is online.)
    fn guest(&self, name: &str) -> Result<usize, String> {
        let i = self.guests.iter().position(|g| g.name == name);
        match i {
            Some(i) if self.guests[i].online => Ok(i),
            Some(i) => Err(match self.guests[i].seen.iter().rfind(|s| s.spot == Spot::Goodbye) {
                Some(s) => format!("{name} is not online any more: \"{}\"", s.text),
                None => format!("{name} is not online any more"),
            }),
            None => Err(format!("{name} has not joined (\"{name} joins\")")),
        }
    }

    fn player(&self, i: usize) -> Result<&Player, String> {
        let g = &self.guests[i];
        self.sim.players.get(&g.id).ok_or_else(|| format!("{} is not in the game", g.name))
    }

    /// Do something as a player, with the level active that they are in.
    fn act(&mut self, name: &str, act: &Act) -> Done {
        let back = self.sim.dim();
        if let Some(g) = self.guests.iter().find(|g| g.name == name) {
            self.sim.enter_player(g.id);
        }
        let done = self.act_there(name, act);
        self.sim.enter(back);
        done
    }

    fn act_there(&mut self, name: &str, act: &Act) -> Done {
        match act {
            Act::Join(j) => return self.join(name, j),
            // (What somebody saw as they left can still be asked for.)
            Act::See(words, spot, yes) => return self.sees(name, words, *spot, *yes),
            Act::Be(state) => return self.is(name, *state),
            _ => {}
        }
        let i = self.guest(name)?;
        let id = self.guests[i].id;
        let feet = self.player(i)?.feet();
        if self.player(i)?.dead && act_needs_life(act) {
            return Err(format!("{name} is dead (\"{name} respawns\")"));
        }
        match act {
            Act::Join(_) | Act::See(..) | Act::Be(_) => {}
            Act::Leave => self.leave(i),
            Act::Say(msg) => self.send(ToGame::Chat { id, msg: msg.clone(), signed: None }),
            Act::Run(line) => self.send(ToGame::Command { id, line: line.clone(), signed: Default::default() }),
            Act::Hear(sound, true) => {
                let found = self.until(|s| Ok(s.hears(i, sound).then_some(())))?;
                found.ok_or_else(|| {
                    let heard: Vec<String> = self.guests[i].heard.iter().filter(|(at, _)| *at >= self.since).map(|(_, s)| s.clone()).collect();
                    if heard.is_empty() { format!("{name} heard nothing {}", self.since_then()) } else { format!("{name} heard only {}", heard.join(", ")) }
                })?
            }
            Act::Particles(kind, true) => {
                let found = self.until(|s| Ok(s.sees_particles(i, kind).then_some(())))?;
                found.ok_or_else(|| {
                    let mut seen: Vec<&str> = self.guests[i].sparks.iter().filter(|(at, _)| *at >= self.since).map(|(_, s)| s.as_str()).collect();
                    seen.sort_unstable();
                    seen.dedup();
                    if seen.is_empty() { format!("{name} saw no particles {}", self.since_then()) } else { format!("{name} saw only {}", seen.join(", ")) }
                })?
            }
            Act::Particles(kind, false) => self.never(|s| s.sees_particles(i, kind).then(|| format!("{name} sees {kind} particles")))?,
            Act::Drawing(drawing, true) => {
                let found = self.until(|s| Ok(s.drawn_for(i).contains(drawing).then_some(())))?;
                found.ok_or_else(|| match self.drawn_for(i) {
                    none if none.is_empty() => format!("nothing is drawn for {name}"),
                    others => format!("{name} sees only the drawings {}", list(others)),
                })?
            }
            Act::Drawing(drawing, false) => self.never(|s| s.drawn_for(i).contains(drawing).then(|| format!("{name} sees the drawing \"{drawing}\"")))?,
            Act::Hear(sound, false) => self.never(|s| s.hears(i, sound).then(|| format!("{name} hears {sound}")))?,
            Act::Have(count, item) => self.has(name, *count, item)?,
            Act::Hold(item) => {
                let item = item.as_deref();
                let found = self.until(|s| match item {
                    Some(item) => s.count(&format!("items entity {name} weapon.mainhand {item}")),
                    None => Ok(s.player(i)?.inv.held().is_empty().then_some(1)),
                })?;
                let held = self.player(i)?.inv.held().clone();
                found.ok_or_else(|| format!("{name} holds {}", self.called(&held)))?;
            }
            Act::WalkTo(place) => self.walk(i, place.spot(feet))?,
            Act::LookAt(Target::Place(p)) => {
                self.look(i, p.aim(feet));
                self.points_at(i, 0)
            }
            Act::LookAt(Target::Who(who)) => {
                let (who, at) = self.whom(i, who)?;
                self.look(i, at);
                self.points_at(i, who)
            }
            Act::Sneak(sneaking) => self.send(ToGame::Sneak { id, sneaking: *sneaking }),
            Act::Jump => {
                if self.guests[i].on_ground {
                    self.guests[i].speed[1] = 0.42;
                }
            }
            Act::Glide => {
                if self.guests[i].on_ground {
                    self.guests[i].speed[1] = 0.42;
                }
                self.until(|s| Ok((!s.player(i)?.on_ground()).then_some(())))?;
                self.send(ToGame::Glide { id, on: true });
                self.tick();
                if !self.player(i)?.fall_flying {
                    return Err(format!("{name} does not glide: nothing they wear lets them, or a plugin says no"));
                }
            }
            Act::Select(pick) => {
                let slot = match pick {
                    Pick::Slot(n) if *n < 9 => *n as u8,
                    Pick::Slot(n) => return Err(format!("the hotbar's slots are 0 to 8, not {n}")),
                    what => match self.until(|s| s.find(what, &s.player(i)?.inv.slots[..9]))? {
                        Some(n) => n as u8,
                        None => return Err(format!("{name} has only this in the hotbar: {}", self.names(&self.player(i)?.inv.slots[..9]))),
                    },
                };
                self.send(ToGame::SelectSlot { id, slot })
            }
            Act::Use(None) => self.send(ToGame::UseItem { id, hand: 0, seq: 0 }),
            Act::Use(Some((Target::Place(p), side))) => self.use_block(i, p.block(feet), *side)?,
            Act::Use(Some((Target::Who(who), _))) => self.use_entity(i, who)?,
            Act::Release => self.send(ToGame::ReleaseUse { id }),
            Act::Hit(Target::Place(p), side) => {
                let [x, y, z] = p.block(feet);
                self.reach(i, [x, y, z], *side)?;
                let dig = |action| ToGame::Dig { id, action, x, y, z, face: *side, seq: 0 };
                self.send(dig(Dig::Start));
                self.send(dig(Dig::Abort));
            }
            Act::Hit(Target::Who(who), _) => self.hit(i, who)?,
            Act::Break(p) => self.dig(i, p.block(feet))?,
            Act::Drop(all) => self.send(ToGame::DropHeld { id, all: *all }),
            Act::Press(button) => self.press(i, button)?,
            Act::Fill(field, value) => self.fill(i, field, value)?,
            Act::Send => {
                let (_, form, values) = self.form(i)?;
                if !matches!(*form, Form::Input { .. }) {
                    return Err(format!("this form has nothing to send: {}", offer(&form)));
                }
                self.answer(i, Answer::Values(values))
            }
            Act::Write(lines) => {
                use crate::game::blockfx::Act as Does;
                let open = self.until(|s| Ok(s.guests[i].sign.take()))?;
                let (pos, front) = open.ok_or_else(|| format!("no sign is open to {name}: they place one, or use one that nobody waxed"))?;
                let act = match self.guests[i].edition {
                    Edition::Java => Does::SignText { pos, front, lines: std::array::from_fn(|n| lines.get(n).cloned().unwrap_or_default()) },
                    // (Its game sends both sides, and only the open one counts.)
                    Edition::Bedrock => Does::BedrockSign { pos, front: lines.join("\n"), back: lines.join("\n") },
                };
                self.send(ToGame::Act { id, act })
            }
            Act::Close if self.guests[i].form.is_some() => self.answer(i, Answer::Closed),
            Act::Close => {
                if self.player(i)?.menu.kind == MenuKind::Inventory {
                    return Err(format!("{name} has no form and no menu open"));
                }
                self.send(ToGame::CloseScreen { id })
            }
            Act::Click(pick, button, own) => self.click(i, pick, *button, *own)?,
            Act::Buy(goods, times) => (0..*times).try_for_each(|_| self.buy(i, goods))?,
            Act::Respawn => {
                if !self.player(i)?.dead {
                    return Err(format!("{name} is not dead"));
                }
                self.send(ToGame::Respawn { id });
                self.until(|s| Ok((!s.player(i)?.dead).then_some(())))?.ok_or("nothing came of it")?;
                self.loaded(id);
            }
            Act::BeAt(place) => {
                let goal = place.block(feet);
                let at = |s: &Self| s.player(i).map(|p| p.feet().map(|v| v.floor() as i32));
                let found = self.until(|s| Ok((at(s)? == goal).then_some(())))?;
                let [x, y, z] = at(self)?;
                found.ok_or_else(|| format!("{name} is at {x} {y} {z}"))?;
            }
        }
        Ok(())
    }

    // ---------- coming and going ----------

    fn join(&mut self, name: &str, j: &Join) -> Done {
        let i = match self.guests.iter().position(|g| g.name == name) {
            Some(i) if self.guests[i].online => return Err(format!("{name} is online already")),
            Some(i) => i,
            None => {
                self.guests.push(Guest::new(name));
                self.guests.len() - 1
            }
        };
        let edition = j.edition.or(self.edition).unwrap_or(Edition::Java);
        self.guests[i].edition = edition;
        let (uuid, mut saved) = self.known(i);
        if let Some(mode) = &j.gamemode {
            let n = ["survival", "creative", "adventure", "spectator"].iter().position(|m| m == mode).unwrap_or(0);
            saved.get_or_insert_with(Compound::new).insert("playerGameType", Tag::Int(n as i32));
        }
        if let Some(place) = &j.at {
            let at = place.spot([0.5, -60.0, 0.5]);
            let c = saved.get_or_insert_with(Compound::new);
            c.insert("Pos", Tag::List(6, at.map(Tag::Double).to_vec()));
            c.insert("Rotation", Tag::List(5, vec![Tag::Float(0.0), Tag::Float(0.0)]));
            c.insert("OnGround", Tag::Byte(1));
        }
        if j.operator {
            self.sim.admin_op(uuid, name, None, None);
        }
        let language = crate::vanilla::languages::named(j.language.as_deref().unwrap_or("en_us"));
        self.guests[i].language = j.language.is_some().then(|| language.as_str().into());
        self.sim.handle(ToGame::Speaks { uuid, language });
        let game = match self.guests[i].edition {
            Edition::Java => PlayedOn { version: crate::java::VERSION_NAME.into(), brand: "vanilla".into(), ..Default::default() },
            Edition::Bedrock => PlayedOn { version: crate::bedrock::VERSION_NAME.into(), device: "Android".into(), controls: crate::plugin::Controls::Touch, ..Default::default() },
        };
        self.sim.handle(ToGame::PlaysOn { uuid, game: Arc::new(game) });
        self.enter(i, uuid, saved, None)
    }

    /// Who a player is, and what is saved of them.
    fn known(&self, i: usize) -> (Uuid, Option<Compound>) {
        let g = &self.guests[i];
        let uuid = crate::java::packets::offline_uuid(&if g.edition == Edition::Bedrock { format!("Bedrock:{}", g.name) } else { g.name.clone() });
        let dir = self.sim.worlds.overworld.dir.clone();
        (uuid, crate::game::player::read_file(&crate::game::player::data_path(&dir, &uuid)))
    }

    /// A newer version of Flint takes over: the plugins stop and start again, and whoever is online
    /// stays.
    fn update(&mut self) -> Done {
        let frozen = self.sim.freeze();
        let plugins = self.sim.plugin_settings.clone();
        self.sim.start_plugins(&plugins);
        for i in 0..self.guests.len() {
            let g = &mut self.guests[i];
            let id = g.id;
            let Some(p) = frozen.players.get(&id).filter(|_| g.online) else { continue };
            // (Their game forgets what the one before has shown it.)
            let (seen, heard, sparks) = (std::mem::take(&mut g.seen), std::mem::take(&mut g.heard), std::mem::take(&mut g.sparks));
            *g = Guest { edition: g.edition, seen, heard, sparks, ..Guest::new(&g.name) };
            let (uuid, saved) = self.known(i);
            let resume = crate::game::Resume { id, sprinting: p.sprinting, sneaking: p.sneaking, from: None, busy: p.busy, anew: false, mail: Vec::new() };
            self.enter(i, uuid, saved, Some(resume))?;
        }
        Ok(())
    }

    /// The game lets a player in.
    fn enter(&mut self, i: usize, uuid: Uuid, saved: Option<Compound>, resume: Option<crate::game::Resume>) -> Done {
        let (name, edition) = (self.guests[i].name.clone(), self.guests[i].edition);
        let bedrock = edition == Edition::Bedrock;
        let profile = || BedrockProfile { xuid: String::new(), skin: crate::bedrock::skin::SkinData::new(&[]), platform: 1, device_id: String::new(), sub: 0 };
        let (tx, rx) = crate::game::post::post();
        let (reply, mut answer) = tokio::sync::oneshot::channel();
        self.send(ToGame::Join {
            uuid,
            name: name.into(),
            edition,
            properties: Arc::new([]),
            bedrock: bedrock.then(|| Arc::new(profile())),
            skin: None,
            ip: Some(std::net::Ipv4Addr::LOCALHOST.into()),
            saved,
            resume,
            tx,
            reply,
        });
        let mut said = None;
        self.until_there("the land to join on", |s| {
            said = answer.try_recv().ok();
            if said.is_none() {
                s.sim.let_in();
                said = answer.try_recv().ok();
            }
            said.is_some()
        })?;
        let step = self.step;
        let g = &mut self.guests[i];
        match said {
            Some(Ok(info)) => (g.id, g.online, g.events) = (info.id, true, Some(rx)),
            // (Not a failure yet: that may be what the test is about.)
            Some(Err(why)) => {
                g.seen.push(Seen { step, spot: Spot::Goodbye, text: told(&why.text()) });
                return Ok(());
            }
            None => return Err("nothing came of it".into()),
        }
        let id = g.id;
        self.send(ToGame::ViewDistance { id, view: 10 });
        if !bedrock {
            self.send(ToGame::SkinLayers { id, parts: 0x7f, left_handed: false });
        }
        self.send(ToGame::HasPack { id });
        self.sim.keep_land();
        self.tick();
        self.loaded(id);
        Ok(())
    }

    /// Their game shows the world. A test does not wait the three seconds until a Bedrock player can be
    /// hurt either.
    fn loaded(&mut self, id: i32) {
        self.send(ToGame::Loaded { id });
        if let Some(p) = self.sim.players.get_mut(&id) {
            p.spawn_protection = 0;
        }
    }

    fn is(&mut self, name: &str, state: State) -> Done {
        let now = |s: &Self| -> Result<State, String> {
            Ok(match s.guests.iter().find(|g| g.name == name) {
                None => return Err(format!("{name} has not joined (\"{name} joins\")")),
                Some(g) if !g.online => State::Offline,
                Some(g) => match s.sim.players.get(&g.id) {
                    Some(p) if p.dead => State::Dead,
                    Some(p) if p.vehicle.is_some() => State::Sitting,
                    Some(p) if p.stance_shown.pose == crate::game::stance::pose::SLEEPING => State::Lying,
                    Some(p) if p.stance_shown.crawling() => State::Crawling,
                    _ => State::Standing,
                },
            })
        };
        let fits = |n: State| match state {
            State::Online => n != State::Offline,
            State::Alive => !matches!(n, State::Offline | State::Dead),
            _ => n == state,
        };
        if self.until(|s| Ok(fits(now(s)?).then_some(())))?.is_some() {
            return Ok(());
        }
        Err(match now(self)? {
            State::Offline => self.guest(name).err().unwrap_or_default(),
            State::Dead => format!("{name} is dead"),
            State::Sitting => format!("{name} is alive, and sits on something"),
            State::Lying => format!("{name} is alive, and lies down"),
            State::Crawling => format!("{name} is alive, and crawls"),
            _ => format!("{name} is online, alive and standing"),
        })
    }

    // ---------- looking ----------

    fn since_then(&self) -> String {
        self.done.as_ref().map_or("so far".to_string(), |(line, text)| format!("since line {line} ({text})"))
    }

    /// What is on a player's screen right now.
    fn screen(&self, g: &Guest) -> Vec<(Spot, String)> {
        let _read = crate::text::read_by(g.language.as_ref());
        let mut out: Vec<(Spot, String)> = Vec::new();
        out.extend(g.bars.values().map(|b| (Spot::BossBar, b.clone())));
        out.extend(g.sidebar_lines().into_iter().map(|l| (Spot::Sidebar, l)));
        out.extend(g.list.iter().map(|l| (Spot::PlayerList, l.clone())));
        if let Some((_, form, _)) = &g.form {
            out.extend(form.words().into_iter().map(|w| (Spot::Form, plain(w))));
        }
        let Some(p) = self.sim.players.get(&g.id) else { return out };
        let listed = self.sim.players.all().filter(|o| !p.cannot_see.contains(&o.snap.id));
        out.extend(listed.map(|o| (Spot::PlayerList, plain(o.snap.list_name.as_ref().unwrap_or(&o.snap.name)))));
        out.push((Spot::Button, p.touch.text.to_string()));
        let drawn = p.drawings.all.values().filter(|o| o.drawn.dim == p.snap.dim).filter_map(|o| o.drawn.words.as_ref());
        out.extend(drawn.map(|(_, words)| (Spot::World, plain(words))));
        if p.menu.kind != MenuKind::Inventory {
            out.push((Spot::Menu, g.menu.clone()));
            for s in self.in_menu(g.id).into_iter().filter(|s| !s.is_empty()) {
                let more = api_stack(&s).map_or(Vec::new(), |i| i.lore);
                out.push((Spot::Menu, self.called(&s)));
                out.extend(more.iter().map(|l| (Spot::Menu, plain(l))));
            }
            // (`20 Wheat for 1 Emerald`)
            out.extend(g.offers.iter().map(|o| (Spot::Menu, format!("{} for {}", self.counted(&[o.cost_a(), o.cost_b()]), self.counted(std::slice::from_ref(&o.sell))))));
        }
        out.retain(|(_, t)| !t.trim().is_empty());
        out
    }

    /// An item's name as the game shows it.
    fn called(&self, s: &ItemStack) -> String {
        if s.is_empty() {
            return "nothing".into();
        }
        let name = told(&self.sim.item_display(s));
        name.strip_prefix('[').and_then(|n| n.strip_suffix(']')).unwrap_or(&name).to_string()
    }

    /// `20 Wheat and 1 Stick`
    fn counted(&self, items: &[ItemStack]) -> String {
        items.iter().filter(|s| !s.is_empty()).map(|s| format!("{} {}", s.count, self.called(s))).collect::<Vec<_>>().join(" and ")
    }

    /// The names of some items, for a message.
    fn names(&self, items: &[ItemStack]) -> String {
        let names = list(items.iter().filter(|s| !s.is_empty()).map(|s| self.called(s)));
        if names.is_empty() { "nothing".into() } else { names }
    }

    /// Whether an item is the one a line of the test means.
    fn is_meant(&self, pick: &Pick, item: &ItemStack) -> Result<bool, String> {
        Ok(match pick {
            Pick::Slot(_) => false,
            Pick::Named(name) => {
                // (In the language of anybody who plays.)
                let languages = std::iter::once(None).chain(self.guests.iter().filter_map(|g| g.language.as_ref()).map(Some));
                let mut names = languages.map(|language| {
                    let _read = crate::text::read_by(language);
                    self.called(item)
                });
                !item.is_empty() && names.any(|n| n == *name)
            }
            Pick::Item(what) => commands::item_matches(&crate::command::args::item_filter(what).map_err(|e| told(&e.msg()))?, item),
        })
    }

    /// Where among these the item is that a line of the test means.
    fn find<'i>(&self, pick: &Pick, items: impl IntoIterator<Item = &'i ItemStack>) -> Result<Option<usize>, String> {
        for (n, item) in items.into_iter().enumerate() {
            if self.is_meant(pick, item)? {
                return Ok(Some(n));
            }
        }
        Ok(None)
    }

    /// The slots of the screen that is open, the player's own below the menu's, as its window
    /// numbers them. (Theirs alone when no menu is open.)
    fn window(&self, id: i32) -> Vec<(ItemStack, Option<usize>)> {
        let Some(p) = self.sim.players.get(&id) else { return Vec::new() };
        let mut cont = gather(&self.sim.containers, &self.sim.mobs.list, &p.ender, &self.sim.guest_items(id), &p.menu);
        let (mut inv, mut menu) = (p.inv.clone(), p.menu.clone());
        menu::View::new(&mut inv, &mut cont, &mut menu, false).window()
    }

    /// What is in the slots of the open menu.
    fn in_menu(&self, id: i32) -> Vec<ItemStack> {
        if self.sim.players.get(&id).is_none_or(|p| p.menu.kind == MenuKind::Inventory) {
            return Vec::new();
        }
        self.window(id).into_iter().filter(|(_, own)| own.is_none()).map(|(s, _)| s).collect()
    }

    fn sees(&mut self, name: &str, words: &Words, spot: Option<Spot>, yes: bool) -> Done {
        let i = self.guests.iter().position(|g| g.name == name).ok_or_else(|| format!("{name} has not joined (\"{name} joins\")"))?;
        let there = |s: &Self| {
            let g = &s.guests[i];
            let fits = |at: Spot, text: &str| looked(spot, at) && words.within(text);
            let shown = g.seen.iter().find(|x| x.step >= s.since && fits(x.spot, &x.text)).map(|x| (x.spot, x.text.clone()));
            shown.or_else(|| s.screen(g).into_iter().find(|(at, text)| fits(*at, text)))
        };
        if !yes {
            return self.never(|s| there(s).map(|(at, text)| format!("{name} sees it ({}): {text}", at.name())));
        }
        if self.until(|s| Ok(there(s)))?.is_some() {
            return Ok(());
        }
        let g = &self.guests[i];
        let mut screen = self.screen(g);
        screen.retain(|(at, _)| looked(spot, *at) || looked(None, *at));
        let shown = g.seen.iter().map(|s| (s.step, s.spot.name(), s.text.as_str()));
        Err(self.not_seen(name, shown.chain(screen.iter().map(|(at, t)| (usize::MAX, at.name(), t.as_str()))), words))
    }

    /// What there was to see instead.
    fn not_seen<'a>(&self, who: &str, all: impl Iterator<Item = (usize, &'a str, &'a str)>, words: &Words) -> String {
        const MOST: usize = 12;
        let (now, before): (Vec<_>, Vec<_>) = all.partition(|(step, _, _)| *step >= self.since);
        let line = |(_, spot, text): &(usize, &str, &str)| {
            let text = text.replace('\n', " / ");
            if spot.is_empty() { format!("\n  {text}") } else { format!("\n  {spot}: {text}") }
        };
        let since = self.since_then();
        let mut out = if now.is_empty() { format!("{who} saw nothing {since}") } else { format!("{who} saw {since}:") };
        if now.len() > MOST {
            out += &format!("\n  ({} more)", now.len() - MOST);
        }
        out.extend(now.iter().skip(now.len().saturating_sub(MOST)).map(line));
        if let Some(s) = before.iter().rfind(|(_, _, text)| words.within(text)) {
            out += &format!("\n{who} saw it before that, and a line looks no further back than to the last thing done:{}", line(s));
        }
        out
    }

    fn hears(&self, i: usize, sound: &str) -> bool {
        self.guests[i].heard.iter().any(|(at, s)| *at >= self.since && s == short(sound))
    }

    /// The names of what is drawn for a player where they are.
    fn drawn_for(&self, i: usize) -> Vec<String> {
        let Some(p) = self.sim.players.get(&self.guests[i].id) else { return Vec::new() };
        p.drawings.all.iter().filter(|(_, o)| o.drawn.dim == p.snap.dim).map(|((_, name), _)| name.clone()).collect()
    }

    fn sees_particles(&self, i: usize, kind: &str) -> bool {
        self.guests[i].sparks.iter().any(|(at, s)| *at >= self.since && s == short(kind))
    }

    fn has(&mut self, name: &str, count: Option<u32>, item: &str) -> Done {
        let mut had = 0;
        let found = self.until(|s| {
            had = 0;
            for part in ["container.*", "armor.*", "weapon.offhand", "player.cursor"] {
                had += s.count(&format!("items entity {name} {part} {item}"))?.unwrap_or(0);
            }
            Ok(count.map_or(had > 0, |c| had == c).then_some(()))
        })?;
        found.ok_or_else(|| if had == 0 { format!("{name} has none") } else { format!("{name} has {had}") })
    }

    // ---------- moving ----------

    /// Bedrock's games say whom the player looks at, and hear what stands on the button of a touch
    /// screen (`sim/touch.rs`).
    fn points_at(&mut self, i: usize, target: i32) {
        let g = &self.guests[i];
        if g.edition == Edition::Bedrock {
            let id = g.id;
            self.send(ToGame::LookAt { id, target });
        }
    }

    fn look(&mut self, i: usize, at: [f64; 3]) {
        let g = &self.guests[i];
        let (id, placed) = (g.id, g.placed);
        let Some(p) = self.sim.players.get(&id) else { return };
        let (eye, mut pos) = (p.eye(), p.snap.pos);
        let [dx, dy, dz] = [0, 1, 2].map(|k| at[k] - eye[k]);
        pos.yaw = (-dx).atan2(dz).to_degrees() as f32;
        pos.pitch = -dy.atan2((dx * dx + dz * dz).sqrt()).to_degrees() as f32;
        self.send(ToGame::Move { id, pos, placed, turns: true });
    }

    /// A tick of a client that is pulled down, or pushed, and walks `ahead` (in blocks).
    /// Whether it got any further that way.
    fn fall(&mut self, i: usize, ahead: [f64; 2]) -> bool {
        let back = self.sim.dim();
        self.sim.enter_player(self.guests[i].id);
        let further = self.fall_there(i, ahead);
        self.sim.enter(back);
        further
    }

    fn fall_there(&mut self, i: usize, ahead: [f64; 2]) -> bool {
        let g = &self.guests[i];
        let (id, placed, on_ground) = (g.id, g.placed, g.on_ground);
        let Some(p) = self.sim.players.get(&id).filter(|p| g.online && !p.dead && p.vehicle.is_none()) else { return false };
        let flies = p.flying || p.gamemode == 3;
        let mut pos = p.snap.pos;
        let mut v = g.speed;
        if flies {
            v = [0.0; 3];
        } else if on_ground && v[1] <= 0.0 {
            v[1] = -0.0784;
        }
        let goal = Pos { x: pos.x + v[0] + ahead[0], y: pos.y + v[1], z: pos.z + v[2] + ahead[1], ..pos };
        let Some(went) = self.sim.client_went(id, goal) else { return false };
        let further = (went.moved[0] * ahead[0] + went.moved[2] * ahead[1]) > 0.0;
        [pos.x, pos.y, pos.z] = went.to;
        pos.on_ground = !flies && went.asked[1] < 0.0 && went.moved[1] != went.asked[1];
        // (The ground slows whoever stood on it as the tick began, `travelInAir`.)
        let drag = if on_ground { 0.546 } else { 0.91 };
        let hold = |k: usize| if went.moved[k] == went.asked[k] && v[k].abs() > 0.003 { v[k] * drag } else { 0.0 };
        let y = if went.moved[1] == went.asked[1] { (v[1] - 0.08) * 0.98 } else { 0.0 };
        let g = &mut self.guests[i];
        (g.speed, g.on_ground) = ([hold(0), if flies { 0.0 } else { y }, hold(2)], pos.on_ground);
        self.send(ToGame::Move { id, pos, placed, turns: false });
        further
    }

    fn walk(&mut self, i: usize, goal: [f64; 3]) -> Done {
        let name = self.guests[i].name.clone();
        let (mut stuck, mut best, mut patience) = (0, f64::MAX, 0);
        loop {
            let i = self.guest(&name)?;
            let p = self.player(i)?;
            let at = p.feet();
            let (dx, dz) = (goal[0] - at[0], goal[2] - at[2]);
            let far = dx.hypot(dz);
            if far < 0.05 && (self.guests[i].on_ground || p.flying) {
                return Ok(());
            }
            // Nothing gets nearer for a while: something is in the way, or puts the player back.
            (best, patience) = if far < best - 0.01 { (far, 0) } else { (best, patience + 1) };
            if patience > PATIENCE || p.dead || p.vehicle.is_some() {
                let why = if p.dead {
                    "died on the way"
                } else if p.vehicle.is_some() {
                    "rides something"
                } else {
                    "cannot get there"
                };
                return Err(format!("{name} {why}, and is at {:.1} {:.1} {:.1}", at[0], at[1], at[2]));
            }
            // (A walk is 0.2158 blocks a tick at the speed players have.)
            let speed = p.attr(crate::game::mob::types_gen::attr::MOVEMENT_SPEED) * if p.env.sneaking { 0.647 } else { 2.158 };
            let step = far.min(speed);
            let ahead = if far > 0.0 { [dx / far * step, dz / far * step] } else { [0.0; 2] };
            let (started, paced) = (Instant::now(), self.sim.plugins.waits());
            self.land();
            for k in 0..self.guests.len() {
                let further = self.fall(k, if k == i { ahead } else { [0.0; 2] });
                if k == i {
                    stuck = if further { 0 } else { stuck + 1 };
                }
            }
            // A block higher: jump.
            if stuck > 0 && self.guests[i].on_ground {
                self.guests[i].speed[1] = 0.42;
            }
            self.pass(started, paced);
        }
    }

    // ---------- the mouse ----------

    /// Whom a player means: the nearest one that a selector (or a name) stands for, and its
    /// middle.
    fn whom(&mut self, i: usize, who: &str) -> Result<(i32, [f64; 3]), String> {
        let me = self.guests[i].id;
        let from = self.player(i)?.eye();
        let list = match self.guests.iter().find(|g| g.online && g.name == who) {
            Some(g) => vec![g.id],
            None => {
                let mut r = Reader::new(who);
                let sel = crate::command::selector::parse(&mut r, true).map_err(|e| told(&e.msg()))?;
                let src = self.sim.player_source(me).ok_or("nobody looks")?;
                self.sim.select(&sel, &src).map_err(|e| told(&e.msg()))?
            }
        };
        let middle = |e: super::commands::select::Ent| [e.pos[0], e.pos[1] + e.height / 2.0, e.pos[2]];
        let far = |at: &[f64; 3]| (0..3).map(|k| (at[k] - from[k]).powi(2)).sum::<f64>();
        let mut found: Vec<(i32, [f64; 3])> = list.into_iter().filter(|e| *e != me).filter_map(|e| Some((e, middle(self.sim.ent(e)?)))).collect();
        found.sort_by(|a, b| far(&a.1).total_cmp(&far(&b.1)));
        found.first().copied().ok_or_else(|| format!("there is nobody that {who} stands for"))
    }

    /// Look at somebody within reach.
    fn face(&mut self, i: usize, who: &str) -> Result<(i32, [f32; 3]), String> {
        let (target, at) = self.whom(i, who)?;
        let (p, e) = (self.player(i)?, self.sim.ent(target).ok_or("it is gone")?);
        let bb = crate::game::physics::Aabb::at(e.pos, e.width, e.height);
        if !super::melee::in_entity_reach(p, &bb, &self.sim.s.combat) {
            let away = (0..3).map(|k| (at[k] - p.eye()[k]).powi(2)).sum::<f64>().sqrt();
            return Err(format!("{who} is out of reach, {away:.1} blocks away"));
        }
        self.look(i, at);
        Ok((target, [0.0, (e.height / 2.0) as f32, 0.0]))
    }

    /// Look at the side of a block within reach. Where it is clicked, within the block.
    fn reach(&mut self, i: usize, pos: [i32; 3], side: u8) -> Result<[f32; 3], String> {
        let cursor = match side {
            0 => [0.5, 0.0, 0.5],
            1 => [0.5, 1.0, 0.5],
            2 => [0.5, 0.5, 0.0],
            3 => [0.5, 0.5, 1.0],
            4 => [0.0, 0.5, 0.5],
            _ => [1.0, 0.5, 0.5],
        };
        let at = [0, 1, 2].map(|k| pos[k] as f64 + cursor[k] as f64);
        let p = self.player(i)?;
        if !p.reaches_block(pos, 0.0) {
            let away = (0..3).map(|k| (at[k] - p.eye()[k]).powi(2)).sum::<f64>().sqrt();
            return Err(format!("{} is out of reach, {away:.1} blocks away", self.block(pos)));
        }
        self.look(i, at);
        Ok(cursor)
    }

    /// A block by its name, for a message.
    fn block(&self, pos: [i32; 3]) -> String {
        crate::data::blocks::registry().block_of(self.sim.bs(pos)).id().into_owned()
    }

    /// That, as it is now.
    fn state(&self, i: usize, on: &Clicked) -> Option<Clickable> {
        let p = self.player(i).ok()?;
        let mut out = Clickable {
            hands: [p.inv.held().clone(), p.inv.slots[inventory::OFFHAND].clone()],
            window: p.menu.window,
            form: self.guests[i].form.as_ref().map(|f| f.0),
            block: None,
            mob: None,
        };
        match *on {
            Clicked::Block(b) => out.block = Some(self.sim.bs(b)),
            Clicked::Entity(e) => {
                out.mob = self.sim.mobs.list.get(&e).map(|m| ([m.removed, m.sitting, m.leash.is_some(), m.tame(), m.in_love > 0], m.passengers.len()));
            }
        }
        Some(out)
    }

    /// The use button on a block or somebody. A Java client goes on to the item in the air, and
    /// to the other hand, as long as it does not expect anything to come of it (`startUseItem`).
    fn press_use(&mut self, i: usize, at: Clicked, on: impl Fn(u8) -> ToGame) {
        let id = self.guests[i].id;
        if self.guests[i].edition == Edition::Bedrock {
            return self.send(on(0));
        }
        let empty = |t: &Self, hand| {
            let Ok(p) = t.player(i) else { return true };
            if hand == 0 { p.inv.held().is_empty() } else { p.inv.slots[inventory::OFFHAND].is_empty() }
        };
        let before = self.state(i, &at);
        for hand in 0..2 {
            self.send(on(hand));
            if !self.guests[i].online || self.state(i, &at) != before {
                return;
            }
            if !empty(self, hand) {
                self.send(ToGame::UseItem { id, hand, seq: 0 });
                if !self.guests[i].online || self.state(i, &at) != before || self.player(i).is_ok_and(|p| p.using.is_some()) {
                    return;
                }
            }
        }
    }

    fn use_block(&mut self, i: usize, pos: [i32; 3], face: u8) -> Done {
        let cursor = self.reach(i, pos, face)?;
        let (id, sneaking, [x, y, z]) = (self.guests[i].id, self.player(i)?.env.sneaking, pos);
        self.press_use(i, Clicked::Block(pos), |hand| ToGame::UseItemOn { id, hand, x, y, z, face, cursor, sneaking, seq: 0 });
        Ok(())
    }

    fn use_entity(&mut self, i: usize, who: &str) -> Done {
        let (target, at) = self.face(i, who)?;
        let id = self.guests[i].id;
        self.press_use(i, Clicked::Entity(target), |hand| ToGame::InteractEntity { id, target, hand, at });
        Ok(())
    }

    fn hit(&mut self, i: usize, who: &str) -> Done {
        // (With all their strength, which takes a moment after the last blow.)
        for _ in 0..PATIENCE {
            let p = self.player(i)?;
            if p.attack_ticker as f64 >= 20.0 / p.attr(crate::game::mob::types_gen::attr::ATTACK_SPEED).max(0.1) {
                break;
            }
            self.tick();
        }
        let (target, _) = self.face(i, who)?;
        let id = self.guests[i].id;
        if self.guests[i].edition == Edition::Bedrock {
            self.send(ToGame::SwingFor { id, source: "attack" });
            self.send(ToGame::Attack { id, target });
        } else {
            self.send(ToGame::Attack { id, target });
            self.send(ToGame::Swing { id, reset: true });
        }
        Ok(())
    }

    fn dig(&mut self, i: usize, pos: [i32; 3]) -> Done {
        let state = self.sim.bs(pos);
        if crate::data::blocks::registry().info(state).has(crate::data::blocks::flag::AIR) {
            return Err("there is no block there".into());
        }
        self.reach(i, pos, 1)?;
        let (id, [x, y, z]) = (self.guests[i].id, pos);
        let java = self.guests[i].edition == Edition::Java;
        let say = |action| ToGame::Dig { id, action, x, y, z, face: 1, seq: 0 };
        let kind = |state| crate::data::blocks::registry().block_of(state).base;
        let progress = |s: &Self| s.player(i).map(|p| destroy_progress(&s.sim.world, p, state));
        let (creative, mut done) = (self.player(i)?.gamemode == 1, progress(self)?);
        if !creative && done <= 0.0 {
            return Err(format!("{} cannot be broken", self.block(pos)));
        }
        self.send(say(Dig::Start));
        if creative || done >= 1.0 {
            return Ok(());
        }
        // (The server digs a plugin's block for Java players.)
        let theirs = java && crate::data::blocks::registry().is_custom(state);
        if theirs {
            self.send(say(Dig::WhenDue));
        }
        for _ in 0..DIG_MAX {
            self.send(ToGame::Swing { id, reset: false });
            self.tick();
            self.guest(&self.guests[i].name)?;
            done += progress(self)?;
            // (Redstone ore lights up when it is hit, and is the same block still.)
            if kind(self.sim.bs(pos)) != kind(state) {
                return Ok(());
            }
            if done >= 1.0 {
                if theirs {
                    self.tick();
                } else {
                    self.send(say(Dig::Finish));
                }
                return Ok(());
            }
        }
        Err(format!("{} takes too long to break", self.block(pos)))
    }

    // ---------- forms and menus ----------

    fn form(&mut self, i: usize) -> Result<(u32, Arc<Form>, Vec<Value>), String> {
        self.until(|s| Ok(s.guests[i].form.clone()))?.ok_or_else(|| format!("{} has no form open", self.guests[i].name))
    }

    fn answer(&mut self, i: usize, answer: Answer) {
        let g = &mut self.guests[i];
        let Some((form, shown, _)) = g.form.take() else { return };
        let msg = ToGame::FormAnswer { id: g.id, form, answer: shown.reply(form, g.edition, &answer) };
        self.send(msg)
    }

    fn press(&mut self, i: usize, button: &str) -> Done {
        let (_, form, _) = self.form(i)?;
        // (By its first line: the second is a hint.)
        let is = |b: &String| plain(b) == button || plain(b).lines().next() == Some(button);
        let answer = match &*form {
            Form::Buttons { buttons, .. } => buttons.iter().position(is).map(|b| Answer::Button(b as u32)),
            Form::Confirm { yes, no, .. } => [yes, no].iter().position(|b| is(b)).map(|b| Answer::Confirmed(b == 0)),
            Form::Input { submit, .. } if is(submit) => return self.act(&self.guests[i].name.clone(), &Act::Send),
            Form::Input { .. } => None,
        };
        self.answer(i, answer.ok_or_else(|| format!("the form has no such button: {}", offer(&form)))?);
        Ok(())
    }

    fn fill(&mut self, i: usize, field: &str, value: &str) -> Done {
        let (_, form, _) = self.form(i)?;
        let Form::Input { fields, .. } = &*form else { return Err(format!("this form has no fields: {}", offer(&form))) };
        let at = fields.iter().position(|f| plain(f.label()) == field);
        let at = at.ok_or_else(|| format!("the form has no such field: {}", offer(&form)))?;
        let value = match &fields[at] {
            Field::Label(_) => return Err("this is a text, not a field".into()),
            Field::Text { max_len, .. } if value.chars().count() > *max_len as usize => return Err(format!("the field takes {max_len} characters")),
            Field::Text { .. } => Value::Text(value.to_string()),
            Field::Toggle { .. } => match value {
                "on" => Value::Toggle(true),
                "off" => Value::Toggle(false),
                _ => return Err("this is a switch: it is \"on\" or \"off\"".into()),
            },
            Field::Dropdown { options, .. } => {
                let n = options.iter().position(|o| plain(o) == value);
                Value::Choice(n.ok_or_else(|| format!("the choices are {}", list(options.iter().map(|o| plain(o)))))? as u32)
            }
            Field::Slider { min, max, .. } => {
                let n = value.parse::<f32>().ok().filter(|n| (*min..=*max).contains(n));
                Value::Number(n.ok_or_else(|| format!("this is a slider from {min} to {max}"))?)
            }
        };
        if let Some((_, _, values)) = &mut self.guests[i].form {
            values[at] = value;
        }
        Ok(())
    }

    /// A click on a slot of the open menu, or (`own`) on what the player has.
    fn click(&mut self, i: usize, pick: &Pick, button: Button, own: bool) -> Done {
        let (id, name) = (self.guests[i].id, self.guests[i].name.clone());
        // (A menu may come a moment after what opened it, and so may what is in it.)
        let found = self.until(|s| {
            if !own && s.player(i)?.menu.kind == MenuKind::Inventory {
                return Ok(None);
            }
            let slots = s.window(id);
            let at = match pick {
                Pick::Slot(n) if own => slots.iter().position(|(_, theirs)| *theirs == Some(*n)),
                Pick::Slot(n) => Some(*n).filter(|n| slots.get(*n).is_some_and(|(_, theirs)| theirs.is_none())),
                // (The slots of the other side are no more than empty here.)
                what => s.find(what, slots.iter().map(|(item, theirs)| if theirs.is_some() == own { item } else { &ItemStack::EMPTY }))?,
            };
            Ok(at.map(|n| (n, slots)))
        })?;
        let Some((slot, slots)) = found else {
            let there = if own { self.player(i)?.inv.slots.to_vec() } else { self.in_menu(id) };
            return Err(match pick {
                _ if !own && self.player(i)?.menu.kind == MenuKind::Inventory => format!("{name} has no menu open"),
                Pick::Slot(_) if own => "the inventory's slots are 0 to 35, the hotbar's first".into(),
                Pick::Slot(_) => format!("the menu's slots are 0 to {}", there.len().saturating_sub(1)),
                what => {
                    let theirs = !own && self.find(what, &self.player(i)?.inv.slots)?.is_some();
                    let hint = if theirs { format!(" ({name} has it: \"in the inventory\")") } else { String::new() };
                    format!("there is only {}{hint}", self.names(&there))
                }
            });
        };
        let p = self.player(i)?;
        if self.guests[i].edition == Edition::Java {
            let (mode, key) = match button {
                Button::Left => (mode::PICKUP, 0),
                Button::Right => (mode::PICKUP, 1),
                Button::Shift => (mode::QUICK_MOVE, 0),
            };
            let click = ToGame::Click { id, window: p.menu.window, state_id: p.inv.state_id, slot: slot as i16, button: key, mode };
            self.send(click);
            return Ok(());
        }
        // A Bedrock game says what its click moves, and an empty slot has nothing to move.
        let (stack, theirs) = &slots[slot];
        let made = if theirs.is_none() && !stack.is_empty() { made_in(&p.menu, slot, &slots)? } else { None };
        let place = |n: usize| slots[n].1.map_or(ReqSlot::Menu(n as u8), |own| ReqSlot::Slot(own as u8));
        let (from, held) = (place(slot), &p.inv.cursor);
        let action = match button {
            _ if stack.is_empty() && held.is_empty() => return Err("this slot is empty, and a Bedrock game does not say that it was clicked".into()),
            Button::Shift => {
                // To the other side, where there is more of it or else where nothing is.
                let other = |n: &usize| slots[*n].1.is_some() != theirs.is_some() && slots[*n].1.is_none_or(|own| own < 36);
                let fits = |n: &usize| slots[*n].0.stacks_with(stack) && slots[*n].0.count as i32 + stack.count as i32 <= stack.max_stack() as i32;
                let to = (0..slots.len()).filter(other).find(fits).or_else(|| (0..slots.len()).filter(other).find(|n| slots[*n].0.is_empty()));
                StackAction::Move { count: stack.count, from, to: place(to.ok_or("there is no room on the other side")?) }
            }
            Button::Left if stack.is_empty() || held.stacks_with(stack) => StackAction::Move { count: held.count, from: ReqSlot::Cursor, to: from },
            Button::Right if stack.is_empty() || held.stacks_with(stack) => StackAction::Move { count: 1, from: ReqSlot::Cursor, to: from },
            _ if !held.is_empty() => StackAction::Swap { a: ReqSlot::Cursor, b: from },
            Button::Left => StackAction::Move { count: stack.count, from, to: ReqSlot::Cursor },
            Button::Right => StackAction::Move { count: stack.count.div_ceil(2), from, to: ReqSlot::Cursor },
        };
        let mut actions = made.clone().unwrap_or_default();
        actions.push(match action {
            StackAction::Move { to, .. } if made.is_some() && button == Button::Shift => StackAction::Move { count: stack.count, from: ReqSlot::Created, to },
            _ if made.is_some() => StackAction::Move { count: stack.count, from: ReqSlot::Created, to: ReqSlot::Cursor },
            other => other,
        });
        self.request(id, actions);
        Ok(())
    }

    /// What a Bedrock game says that a player did with items.
    fn request(&mut self, id: i32, actions: Vec<StackAction>) {
        self.requests += 1;
        self.send(ToGame::StackRequest { id, req: -(self.requests * 2 + 1), actions });
    }

    /// One tap on what a merchant sells, and one on what lies there for it.
    fn buy(&mut self, i: usize, goods: &Pick) -> Done {
        let (id, name) = (self.guests[i].id, self.guests[i].name.clone());
        let found = self.until(|s| {
            if s.player(i)?.menu.kind != MenuKind::Merchant {
                return Ok(None);
            }
            let offers = s.guests[i].offers.clone();
            // (Of several the first that is not sold out.)
            let fitting = |all: bool| s.find(goods, offers.iter().map(|o| if all || !o.out_of_stock() { &o.sell } else { &ItemStack::EMPTY }));
            Ok(fitting(false)?.or(fitting(true)?).map(|n| (n, offers[n].clone())))
        })?;
        let Some((n, offer)) = found else {
            return Err(match self.player(i)?.menu.kind {
                MenuKind::Merchant => format!("there is only {}", self.names(&self.guests[i].offers.iter().map(|o| o.sell.clone()).collect::<Vec<_>>())),
                _ => format!("{name} does not see what a merchant sells"),
            });
        };
        if offer.out_of_stock() {
            return Err(format!("{} is sold out", self.called(&offer.sell)));
        }
        let price = [offer.cost_a(), offer.cost_b()];
        let poor = |s: &Self| format!("{name} cannot pay for it: it costs {}", s.counted(&price));
        // (One of the player's own slots: its number in the window, and theirs.)
        let own = |s: &Self, fits: &dyn Fn(&ItemStack) -> bool| {
            let slots = s.window(id);
            slots.iter().enumerate().find_map(|(at, (item, own))| own.filter(|own| *own < 36 && fits(item)).map(|own| (at, own)))
        };
        let room = |s: &Self| {
            let more = |item: &ItemStack| item.stacks_with(&offer.sell) && item.count as i32 + offer.sell.count as i32 <= item.max_stack() as i32;
            own(s, &more).or_else(|| own(s, &ItemStack::is_empty)).ok_or(format!("{name} has no room for it"))
        };
        if self.guests[i].edition == Edition::Java {
            // (The server moves the payment, and all there is of it.)
            self.send(ToGame::SelectTrade { id, item: n as i32 });
            if self.window(id)[2].0.is_empty() {
                return Err(poor(self));
            }
            let to = room(self)?.0;
            for (slot, mode) in [(2, mode::PICKUP), (to, mode::PICKUP), (0, mode::QUICK_MOVE), (1, mode::QUICK_MOVE)] {
                let p = self.player(i)?;
                let click = ToGame::Click { id, window: p.menu.window, state_id: p.inv.state_id, slot: slot as i16, button: 0, mode };
                self.send(click);
            }
            return Ok(());
        }
        let mut actions = vec![StackAction::Work(WorkReq::Trade(n as u16, 1))];
        for (slot, price) in price.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
            let there = self.window(id)[slot].0.clone();
            let mut lacking = price.count.saturating_sub(if there.is_empty() { 0 } else { there.count });
            while lacking > 0 {
                let (at, from) = own(self, &|item: &ItemStack| item.stacks_with(price)).ok_or_else(|| poor(self))?;
                let count = lacking.min(self.window(id)[at].0.count);
                self.request(id, vec![StackAction::Move { count, from: ReqSlot::Slot(from as u8), to: ReqSlot::Menu(slot as u8) }]);
                lacking -= count;
            }
            actions.push(StackAction::Consume { count: price.count, from: ReqSlot::Menu(slot as u8) });
        }
        let to = room(self)?.1;
        actions.push(StackAction::Move { count: offer.sell.count, from: ReqSlot::Created, to: ReqSlot::Slot(to as u8) });
        self.request(id, actions);
        Ok(())
    }
}

/// What is made in this slot of a screen, a Bedrock game does not move out of it. It says how it is made and
/// what of, which is this, and then has it from where all that is made comes from. None: nothing is made there.
fn made_in(menu: &menu::Menu, slot: usize, slots: &[(ItemStack, Option<usize>)]) -> Result<Option<Vec<StackAction>>, String> {
    let grid = menu.kind == MenuKind::Crafting && slot == 0;
    if !grid && menu::result_slot(menu.kind) != Some(slot) {
        return Ok(None);
    }
    let how = match menu.kind {
        MenuKind::Crafting => StackAction::Craft { recipe: None, times: 1, auto: false },
        MenuKind::Anvil => StackAction::Work(WorkReq::Anvil(menu.work.name.clone())),
        MenuKind::Grindstone => StackAction::Work(WorkReq::Grindstone),
        MenuKind::Cartography => StackAction::Work(WorkReq::Cartography),
        MenuKind::Smithing => {
            let recipe = menu::smithing(&slots[0].0, &slots[1].0, &slots[2].0).map(|r| r.0);
            StackAction::Craft { recipe, times: 1, auto: false }
        }
        MenuKind::Merchant => return Err("a Bedrock game buys what a merchant sells: \"Alex buys minecraft:apple\"".into()),
        _ => return Ok(None),
    };
    let of = if grid { 1..10 } else { 0..slot };
    let used = of.filter(|&n| !slots[n].0.is_empty()).map(|n| StackAction::Consume { count: 1, from: ReqSlot::Menu(n as u8) });
    Ok(Some(std::iter::once(how).chain(used).collect()))
}

/// What a form has to press or to fill in.
fn offer(form: &Form) -> String {
    match form {
        Form::Buttons { buttons, .. } => format!("its buttons are {}", list(buttons.iter().map(|b| plain(b)))),
        Form::Confirm { yes, no, .. } => format!("its buttons are \"{}\" and \"{}\"", plain(yes), plain(no)),
        Form::Input { fields, submit, .. } => {
            let labels = fields.iter().filter(|f| !matches!(f, Field::Label(_))).map(Field::label);
            format!("its fields are {}, and \"{}\" sends them", list(labels.map(plain)), plain(submit))
        }
    }
}

/// Whether only the living do this.
fn act_needs_life(act: &Act) -> bool {
    !matches!(act, Act::Leave | Act::Respawn | Act::Say(_) | Act::Run(_) | Act::Hear(..) | Act::Particles(..) | Act::Drawing(..) | Act::Have(..) | Act::Hold(_) | Act::BeAt(_))
}

#[cfg(test)]
mod tests {
    use crate::game::sim::commands::start_packs::own_process;
    use std::path::{Path, PathBuf};

    /// Not a test but what the ones below start: a server that plays a test, as `flint
    /// --play-test` is one.
    #[test]
    fn a_server_that_plays_a_test() {
        if crate::playtest::is_told() {
            crate::main();
        }
    }

    fn example(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/examples").join(name)
    }

    /// Example plugins that do nothing without others, or that have more to show with them.
    const BESIDE: [(&str, &[&str]); 2] = [
        ("bakery", &["bank"]),
        ("tour", &["afk", "claims", "duel", "gallery", "gems", "lounge", "market", "masks", "menus", "parlour", "party", "rigging", "runes", "vats", "wagon", "wardrobe", "js/examples/lamps.js", "packs/frostfall.zip"]),
    ];

    /// Test a plugin as its author does: whether all went well, and what was said.
    fn tested(plugin: &str, tests: &Path) -> Option<(bool, Vec<String>)> {
        let wasm = crate::plugin::runtime_tests::built(plugin)?;
        // Those in other languages than Rust are built with tools that not everybody has.
        let must = match plugin {
            "fortune" | "ground-js" => "FLINT_REQUIRE_JS_PLUGIN",
            "quiz" | "ground-python" => "FLINT_REQUIRE_PYTHON_PLUGIN",
            "contest" | "homes" | "hello-java" | "hello-kotlin" | "ground" => "FLINT_REQUIRE_JAVA_PLUGIN",
            "course" | "hello-go" | "strain" => "FLINT_REQUIRE_GO_PLUGIN",
            "auction" | "hello-csharp" | "strain-csharp" => "FLINT_REQUIRE_CSHARP_PLUGIN",
            _ => "FLINT_REQUIRE_PLUGIN_TESTS",
        };
        if !wasm.exists() && std::env::var_os(must).is_none() {
            eprintln!("{plugin} is not built, so it is not tested");
            return None;
        }
        let beside = BESIDE.iter().filter(|b| b.0 == plugin).flat_map(|b| b.1).filter_map(|b| match b.contains('.') {
            true => crate::plugin::scripts_run_here().then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk").join(b)),
            false => crate::plugin::runtime_tests::built(b),
        });
        let args = [wasm, tests.to_path_buf()].into_iter().chain(beside).map(|p| p.to_string_lossy().into_owned()).collect();
        let mut said = Vec::new();
        let good = crate::playtest::test(args, |line| said.push(line)).unwrap_or_else(|e| panic!("{plugin}: {e}"));
        Some((good, said))
    }

    /// The example plugins do what their own tests say, for Java and for Bedrock. (A quarter of them
    /// in each test, side by side.)
    #[test]
    fn the_examples_pass_their_tests_1() {
        examples("the_examples_pass_their_tests_1", 0);
    }

    #[test]
    fn the_examples_pass_their_tests_2() {
        examples("the_examples_pass_their_tests_2", 1);
    }

    #[test]
    fn the_examples_pass_their_tests_3() {
        examples("the_examples_pass_their_tests_3", 2);
    }

    #[test]
    fn the_examples_pass_their_tests_4() {
        examples("the_examples_pass_their_tests_4", 3);
    }

    fn examples(test: &str, quarter: usize) {
        let Some(_) = own_process(module_path!(), test) else { return };
        let mut names: Vec<String> = std::fs::read_dir(example("")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        // (`misbehave` is for Flint's own tests, and `flood` only for land that is made anew.)
        names.retain(|n| !["misbehave", "flood"].contains(&n.as_str()));
        names.sort();
        assert!(names.iter().all(|n| example(n).join("tests").is_dir()), "an example has no tests: {names:?}");
        // What `tasks` of the Rust SDK can do.
        names.push("../tests/errands".into());
        // One in JavaScript, one in Python, and those in Java, Kotlin, Go and C#.
        names.extend(["../js/examples/fortune", "../python/examples/quiz"].map(String::from));
        names.extend(["examples/contest", "examples/homes", "examples/hello-java", "examples/hello-kotlin", "tests/ground"].map(|n| format!("../java/{n}")));
        names.extend(["examples/course", "examples/hello-go", "tests/strain"].map(|n| format!("../go/{n}")));
        names.extend(["examples/auction", "examples/hello-csharp", "tests/strain-csharp"].map(|n| format!("../csharp/{n}")));
        names.extend(["../js/test/ground-js", "../python/tests/ground-python"].map(String::from));
        let mut wrong = Vec::new();
        for name in names.iter().skip(quarter).step_by(4) {
            let plugin = name.rsplit('/').next().unwrap();
            let Some((good, said)) = tested(plugin, &example(name).join("tests")) else { continue };
            if !good {
                wrong.push(format!("{name}:\n{}", said.join("\n")));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Plugins that are a file of JavaScript or TypeScript: examples, and one with what is hard on them. And a data pack with a
    /// resource pack, which the same runs.
    #[test]
    fn scripts_pass_their_tests() {
        let Some(_) = own_process(module_path!(), "scripts_pass_their_tests") else { return };
        if !crate::plugin::scripts_run_here() {
            return;
        }
        for script in [
            "examples/visits.js",
            "examples/museum.js",
            "examples/dragon.js",
            "examples/lamps.js",
            "examples/quests.ts",
            "examples/signs.js",
            "test/scripts/every.js",
            "../packs/frostfall.zip",
        ] {
            let mut said = Vec::new();
            let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/js").join(script).to_string_lossy().into_owned();
            let good = crate::playtest::test(vec![file], |line| said.push(line)).unwrap_or_else(|e| panic!("{script}: {e}"));
            assert!(good, "{script}:\n{}", said.join("\n"));
        }
    }

    /// Who takes something out of the slot where it is made pays for it, on both editions.
    #[test]
    fn what_is_made_is_paid_for() {
        let Some(dir) = own_process(module_path!(), "what_is_made_is_paid_for") else { return };
        let file = dir.join("made.test");
        let text = "test planks
Alex joins
console runs /setblock 1 -60 1 minecraft:crafting_table
console runs /give Alex minecraft:oak_log 2
Alex uses 1 -60 1
Alex clicks minecraft:oak_log in the inventory
Alex clicks slot 5
Alex clicks slot 0
Alex has 4 minecraft:oak_planks
Alex clicks slot 0
Alex closes
Alex has 8 minecraft:oak_planks
Alex has no minecraft:oak_log

test a mended sword
Alex joins
console runs /setblock 1 -60 1 minecraft:anvil
console runs /xp add Alex 30 levels
console runs /give Alex minecraft:iron_sword[damage=200]
console runs /give Alex minecraft:iron_ingot
Alex uses 1 -60 1
Alex clicks minecraft:iron_sword in the inventory
Alex clicks slot 0
Alex clicks minecraft:iron_ingot in the inventory
Alex clicks slot 1
Alex clicks slot 2
Alex closes
Alex has 1 minecraft:iron_sword
Alex has no minecraft:iron_ingot
check entity @a[name=Alex,level=..29]
";
        std::fs::write(&file, text).unwrap();
        let Some((good, said)) = tested("hello", &file) else { return };
        assert!(good, "{said:?}");
    }

    /// A test that fails says on which line, and what there was instead.
    #[test]
    fn what_went_wrong_is_told() {
        let Some(dir) = own_process(module_path!(), "what_went_wrong_is_told") else { return };
        let file = dir.join("wrong.test");
        let tests = [
            ("Alex joins on java\nAlex sees \"Good evening\" in chat", "line 3: Alex sees \"Good evening\" in chat", "chat: Welcome, Alex!"),
            ("Alex joins on java\nAlex does not see \"Welcome\"", "line 6: Alex does not see", "Alex sees it (chat): Welcome, Alex!"),
            ("console runs /setblock 0 -60 0 minecraft:nothing", "line 8: console runs /setblock", "Unknown block type 'minecraft:nothing'"),
            ("console runs /setblock 0 -60 0 minecraft:stone\ncheck block 0 -60 0 minecraft:dirt", "line 11: check block", "there is minecraft:stone"),
            ("Alex runs /hello", "line 13: Alex runs /hello", "Alex has not joined"),
            ("Alex joins on bedrock\nAlex presses \"OK\"", "line 16: Alex presses", "Alex has no form open"),
        ];
        let text: String = tests.iter().enumerate().map(|(n, (steps, ..))| format!("test number {n}\n{steps}\n")).collect();
        std::fs::write(&file, text + "test the last one goes well\nAlex joins on java\n").unwrap();
        let Some((good, said)) = tested("hello", &file) else { return };
        assert!(!good, "{said:?}");
        for (n, (_, line, why)) in tests.iter().enumerate() {
            let of = &said[n + 1];
            assert!(of.contains(&format!("FAIL  number {n}")) && of.contains(line) && of.contains(why), "{of}");
        }
        assert!(said[tests.len() + 1].starts_with("  ok    the last one goes well"), "{said:?}");
        assert!(said.last().unwrap().starts_with("6 of 7 tests failed in "), "{said:?}");
        // What the plugin warned of in the log may be why.
        let settings = dir.join("bank/server/plugins/bank");
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::write(settings.join("config.toml"), "webhook = \"https://example.com/paid\"\n").unwrap();
        let file = dir.join("bank/bank.test");
        std::fs::write(&file, "test payments are told of\nAlex joins on java\nAlex sees \"Paid\"\n").unwrap();
        let Some((good, said)) = tested("bank", &file) else { return };
        assert!(!good && said[1].contains("a warning as the server started: [bank] the server's owner has not allowed this plugin"), "{said:?}");
    }
}
