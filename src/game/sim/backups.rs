//! Backups (`crate::backup`), as far as the game has a hand in them: it holds still for the
//! moment one shows, and has the command for them.
//!
//! `/backup now [name]`, `/backup list`, `/backup restore <number>` and `/backup delete <number>`,
//! for those who run the server (level 4) on either edition, the console and RCON.

use super::commands::Origin;
use super::*;
use crate::backup::{self, store::Why, take::{Ask, Moment}};
use crate::command::reader::Reader;
use crate::command::tree::{Extra, Kind, Parser, Part};
use crate::plugin::typed::word;
use crate::world::region::RegionStore;

/// The level of those who run the server, as for `/stop`.
const LEVEL: u8 = 4;
/// `/backup list` shows so many.
const SHOWN: usize = 10;

/// What is added to the game's command tree.
pub(super) fn commands() -> Vec<Extra> {
    let number = || Part { name: "number", kind: Kind::Argument(Parser::Integer(Some(1), None)), suggest: None, level: 0 };
    let name = Part { name: "name", kind: Kind::Argument(Parser::Greedy), suggest: None, level: 0 };
    let forms = vec![
        vec![],
        vec![word("now")],
        vec![word("now"), name],
        vec![word("list")],
        vec![word("list"), word("all")],
        vec![word("restore"), number()],
        vec![word("restore"), number(), word("confirm")],
        vec![word("delete"), number()],
    ];
    vec![Extra { name: "backup".into(), level: LEVEL, description: "Take, list, restore and delete backups of the world".into(), shown: true, forms: forms.into() }]
}

fn red(s: impl Into<String>) -> Text {
    Text::plain(s).color("red")
}

impl Sim {
    /// Hand over everything as it is right now (`ToGame::Hold`): the small files are written, as
    /// for `/save-all`, what is in memory is held, and what is on the disk stays readable as it
    /// is. The game goes on right after.
    pub(super) fn this_moment(&mut self, dirs: Vec<std::path::PathBuf>) -> Moment {
        let started = std::time::Instant::now();
        let _hurry = crate::files::hurry();
        let mut m = Moment::default();
        m.at = backup::take::seconds();
        let (done, freezing) = std::sync::mpsc::channel();
        m.freezing = Some(freezing);
        self.save_all_with(|s| {
            if s.on_stage() {
                return;
            }
            let strays = s.write_mobs(false);
            let dir = s.world.entities_dir();
            if !strays.is_empty() {
                m.strays.push((dir.clone(), strays));
            }
            if let Some(store) = &s.mobs.store {
                // (By the thread that writes in them, after all it was given just now.)
                store.freeze(done.clone());
                for dir in [dir.with_file_name("poi"), dir] {
                    m.stores.insert(dir.clone(), RegionStore::shared(&dir));
                }
            }
        });
        self.save_cmd();
        crate::files::settle(false);
        drop(done);
        // (What recordings are played in is nobody's.)
        let open: Vec<_> = self.worlds.open().into_iter().filter(|w| !self.replays.stages.contains(&w.dim)).collect();
        for w in &open {
            let held = w.hold_still();
            let (dir, store) = held.store();
            m.stores.insert(dir, store);
            m.worlds.push(held);
        }
        // Those nobody has open yet: somebody may, before the backup gets to them.
        let of_open = open.iter().flat_map(|w| [w.entities_dir(), w.entities_dir().with_file_name("poi")]);
        for dir in dirs.into_iter().chain(of_open) {
            m.stores.entry(dir).or_insert_with_key(|dir| {
                let store = RegionStore::shared(dir);
                store.lock().freeze();
                store
            });
        }
        m.shut = Some(backup::gate::shut());
        m.paused = started.elapsed();
        m
    }

    /// Run `/backup`. False when `line` is something else.
    pub(super) fn try_backup(&mut self, origin: Origin, line: &str) -> bool {
        let line = line.strip_prefix('/').unwrap_or(line).trim();
        let (name, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if name != "backup" || self.plugins.command(name).is_some() {
            return false;
        }
        let who = if let Origin::Player(id) = origin { Some(id) } else { None };
        // (To others the command is not there.)
        if who.is_some_and(|id| self.level_of(id) < LEVEL) {
            return false;
        }
        let by = who.and_then(|id| self.players.get(&id)).map(|p| (p.snap.uuid, p.snap.name.to_string()));
        for l in run(rest.trim(), by, who.is_some()) {
            self.send_to(origin, l);
        }
        true
    }
}

fn run(rest: &str, by: Option<(Uuid, String)>, player: bool) -> Vec<Text> {
    let slash = if player { "/" } else { "" };
    let (what, args) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(a, b)| (a, b.trim()));
    let who = by.as_ref().map(|b| b.0);
    let done = |r: Result<String, String>| vec![r.map_or_else(red, Text::plain)];
    match (what, args) {
        ("now", name) => {
            let mut name = name.to_string();
            // (As commands are read: quotes are not part of it.)
            if name.starts_with('"')
                && let Ok(s) = Reader::new(&name).read_string()
            {
                name = s;
            }
            let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
            let ask = Ask { name: (!name.is_empty()).then_some(name), why: Why::Asked, by: by.map(|b| b.1) };
            done(backup::begin(ask, who).map(|()| "The backup is on its way; the game goes on.".into()))
        }
        ("" | "list", "" | "all") => list(slash, args == "all", what.is_empty()),
        ("restore", n) => {
            let (n, sure) = n.split_once(char::is_whitespace).map_or((n, false), |(n, c)| (n, c.trim() == "confirm"));
            let Ok(n) = n.trim_start_matches('#').parse() else {
                return vec![red(format!("Say which one: {slash}backup restore <number>"))];
            };
            if !sure {
                return ask_first(slash, n);
            }
            done(backup::begin_restore(n, who, by.map(|b| b.1)).map(|()| "Getting everything ready; the game goes on until then.".into()))
        }
        ("delete", n) => match n.parse() {
            Ok(n) => done(backup::delete(n, who).map(|()| format!("Deleting backup {n}..."))),
            Err(_) => vec![red(format!("Say which one: {slash}backup delete <number>"))],
        },
        _ => vec![red(format!("{slash}backup now [name] | list [all] | restore <number> | delete <number>"))],
    }
}

fn ask_first(slash: &str, n: u32) -> Vec<Text> {
    match backup::list() {
        Err(e) => vec![red(e)],
        Ok((list, _)) => match list.iter().find(|h| h.number == n) {
            None => vec![red(format!("There is no backup {n}."))],
            Some(h) => vec![
                Text::plain(format!("This takes the whole world, and everybody in it, back to how it was {}. As it is now, it is backed up first.", backup::ago(h.at))).color("yellow"),
                Text::plain(format!("To do it: {slash}backup restore {n} confirm")).suggest(&format!("{slash}backup restore {n} confirm")),
            ],
        },
    }
}

fn list(slash: &str, all: bool, short: bool) -> Vec<Text> {
    let (list, room) = match backup::list() {
        Ok(l) => l,
        Err(e) => return vec![red(e)],
    };
    let every = match backup::every() {
        0 => "none are made by themselves (every_minutes in flint.toml)".to_string(),
        n => format!("one is made every {n} minutes while somebody plays"),
    };
    let mut out = vec![Text::plain(match list.len() {
        0 => format!("There are no backups yet, and {every}."),
        n => format!("{n} backup{} ({}), and {every}.", if n == 1 { "" } else { "s" }, backup::size(room)),
    })];
    let shown = match (all, short) {
        (true, _) => list.len(),
        (_, true) => 3,
        _ => SHOWN,
    };
    for h in list.iter().rev().take(shown) {
        let why = match (h.why, &h.name) {
            (_, Some(n)) => format!(" \"{n}\""),
            (Why::Restore, _) => " before a restore".into(),
            (Why::Timer, _) => String::new(),
            (Why::Asked, _) => h.by.as_ref().map_or_else(String::new, |b| format!(" by {b}")),
        };
        let line = format!("#{} {}{why}, {}", h.number, backup::ago(h.at), backup::size(h.bytes));
        out.push(Text::plain(line).suggest(&format!("{slash}backup restore {}", h.number)));
    }
    if list.len() > shown {
        out.push(Text::plain(format!("... and {} older: {slash}backup list all", list.len() - shown)).color("gray"));
    }
    if short {
        out.push(Text::plain(format!("{slash}backup now [name] | list [all] | restore <number> | delete <number>")).color("gray"));
    }
    out
}
