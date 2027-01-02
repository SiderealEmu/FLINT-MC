//! Cross-save (`game/links.rs`): how players link their Java and their Bedrock account, and what
//! becomes of the two saves.
//!
//! `/link` on one edition gives a code, `/link <code>` on the other shows whose it is and asks
//! which save to keep. The one that is not kept lies under the Bedrock account's own UUID, and
//! that is what it finds there after `/unlink`: nothing is ever thrown away or there twice.

use super::commands::{CONSOLE, Origin};
use super::*;
use crate::command::tree::{Extra, Tree, tree};
use crate::game::links::{Account, Link};
use crate::game::mob::Mob;
use crate::nbt::{Compound, Tag};
use std::time::Instant;

/// The level of those who run the setting, as for `/whitelist`.
const RUNS_IT: u8 = 3;
/// For how long a code is good.
const GOOD_FOR: Duration = Duration::from_secs(600);
/// So many wrong codes, and the next try is a while later: somebody else's code lets whoever
/// guesses it play as them.
const TRIES: u8 = 5;
const REST: Duration = Duration::from_secs(60);
/// No I, O, 0 or 1: they are typed from another screen.
const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

const OFF: &str = "Cross-save is turned off on this server.";

#[derive(Default)]
pub(super) struct CrossSave {
    codes: Vec<Code>,
    /// Who typed codes that are not there: how many, and when the last one.
    wrong: HashMap<Uuid, (u8, Instant)>,
    /// To be done once no command runs: it sends players away.
    due: Vec<Due>,
    /// Command trees with these commands: what each was made of, whether cross-save was on, and the
    /// edition it is for.
    trees: Vec<(Option<Arc<Tree>>, bool, Edition, Arc<Tree>)>,
}

struct Code {
    text: String,
    by: Account,
    edition: Edition,
    made: Instant,
    /// Who was told what it does, and so may use it.
    shown: Option<Uuid>,
}

enum Due {
    Link { link: Link, keep: Edition },
    Unlink(Link),
}

fn new_code() -> String {
    let random = crate::game::ids::new_uuid();
    // (Not the two bytes that say which kind of UUID it is.)
    random.as_bytes()[..6].iter().map(|b| LETTERS[(b & 31) as usize] as char).collect()
}

fn name_of(e: Edition) -> &'static str {
    match e {
        Edition::Java => "Java",
        Edition::Bedrock => "Bedrock",
    }
}

fn red(s: impl Into<String>) -> Text {
    Text::plain(s).color("red")
}

fn green(s: impl Into<String>) -> Text {
    Text::plain(s).color("green")
}

/// A command to click on (Java), or to type.
fn command(line: &str) -> Text {
    Text::plain(line).color("aqua").suggest(line)
}

/// One UUID in place of the other, and the other way round, all through a player's data: their
/// own, that of their pearls' and parrots' owner.
fn trade_uuids(t: &mut Tag, a: &Tag, b: &Tag) {
    match t {
        Tag::Compound(c) => c.0.iter_mut().for_each(|(_, t)| trade_uuids(t, a, b)),
        Tag::List(_, l) => l.iter_mut().for_each(|t| trade_uuids(t, a, b)),
        Tag::IntArray(_) if t == a => *t = b.clone(),
        Tag::IntArray(_) if t == b => *t = a.clone(),
        _ => {}
    }
}

/// Each of two files under the other's name. Either may be missing.
fn trade_files(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
    let aside = a.with_extension("linking");
    let there = |r: std::io::Result<()>| match r {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    };
    crate::backup::gate::pass();
    there(std::fs::rename(a, &aside))?;
    there(std::fs::rename(b, a))?;
    there(std::fs::rename(&aside, b))
}

impl Sim {
    /// Run `/link`, `/unlink` or `/crosssave`. False when `line` is none of them.
    pub(super) fn try_cross_save(&mut self, origin: Origin, line: &str) -> bool {
        let line = line.strip_prefix('/').unwrap_or(line);
        let mut words = line.split_whitespace();
        let Some(name) = words.next() else { return false };
        let args: Vec<&str> = words.collect();
        // (A plugin's own `/link` with parts is read like the game's commands.)
        if self.plugins.command(name).is_some_and(|c| !c.forms.is_empty()) {
            return false;
        }
        let who = if let Origin::Player(id) = origin { Some(id) } else { None };
        // `/crosssave link` and `/crosssave unlink` are there for servers where a plugin has
        // commands of those names.
        let (name, args) = match (name, &args[..]) {
            ("link" | "unlink", a) => (name, a),
            ("crosssave", ["link", a @ ..]) => ("link", a),
            ("crosssave", ["unlink"]) => ("unlink", &[][..]),
            ("crosssave", ["unlink", "confirm"]) => ("unlink", &["confirm"][..]),
            ("crosssave", a) => ("crosssave", a),
            _ => return false,
        };
        let runs_it = who.is_none_or(|id| self.level_of(id) >= RUNS_IT);
        let answer = match (name, who) {
            ("crosssave", _) => self.cmd_cross_save(origin, runs_it, args),
            (_, None) => vec![red("Only players link their accounts.")],
            ("link", Some(id)) => self.cmd_link(id, args),
            (_, Some(id)) => self.cmd_unlink(id, args),
        };
        for l in answer {
            self.send_to(origin, l);
        }
        true
    }

    fn cmd_cross_save(&mut self, origin: Origin, runs_it: bool, args: &[&str]) -> Vec<Text> {
        let links = &self.cmd.control.links;
        let on = links.on();
        match args {
            [] => {
                let mut out = vec![Text::plain(if on { "Cross-save is on: whoever links their Java and Bedrock accounts has one save on both." } else { OFF })];
                if on {
                    out.push(Text::plain("Type ").append(command("/link")).append(" to link yours."));
                }
                if runs_it {
                    out.push(Text::plain(format!("Linked players: {}. /crosssave on|off|list|unlink <player>", links.all().len())));
                }
                out
            }
            _ if !runs_it => vec![red("Only operators can do that.")],
            [word @ ("on" | "off")] => {
                let now = *word == "on";
                if now == on {
                    return vec![red(format!("Cross-save is already {word}."))];
                }
                links.set_on(now);
                crate::config::save_setting("cross_save", &now.to_string());
                self.cross_save.codes.clear();
                for id in self.players.all_ids().copied().collect::<Vec<_>>() {
                    self.send_commands(id);
                }
                let src = match origin {
                    Origin::Player(id) => self.player_source(id),
                    _ => Some(self.server_source(origin)),
                };
                if let Some(src) = src {
                    let more = if now { "" } else { " Linked players who join on Bedrock have their own save there until it is on again." };
                    self.ok(&src, Text::plain(format!("Cross-save is now {word}.{more}")), true);
                }
                Vec::new()
            }
            ["list"] => {
                let all = links.all();
                if all.is_empty() {
                    return vec![Text::plain("Nobody has linked their accounts.")];
                }
                let mut out = vec![Text::plain(format!("Linked players ({}):", all.len()))];
                out.extend(all.iter().map(|l| Text::plain(format!("- {} (Java) = {} (Bedrock)", l.java.name, l.bedrock.name))));
                out
            }
            ["unlink", name @ ..] => {
                // (Names on Bedrock may have spaces.)
                let name = name.join(" ");
                let is = |a: &Account| a.name.eq_ignore_ascii_case(&name) || a.uuid.to_string() == name;
                let Some(link) = links.all().into_iter().find(|l| is(&l.java)).or_else(|| links.all().into_iter().find(|l| is(&l.bedrock))) else {
                    return vec![red(format!("No linked player is called {name}."))];
                };
                let told = green(format!("{} (Java) and {} (Bedrock) have a save each again.", link.java.name, link.bedrock.name));
                self.cross_save.due.push(Due::Unlink(link));
                vec![told]
            }
            _ => vec![red("Usage: /crosssave [on|off|list|unlink <player>]")],
        }
    }

    fn cmd_link(&mut self, id: i32, args: &[&str]) -> Vec<Text> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        let (me, edition) = (Account { uuid: p.snap.uuid, name: p.snap.name.clone() }, p.snap.edition);
        let guest = edition == Edition::Bedrock && self.cmd.admin.settings.online_mode && p.snap.bedrock.as_ref().is_none_or(|b| b.xuid.is_empty());
        if !self.cmd.control.links.on() {
            return vec![red(OFF)];
        }
        if let Some(l) = self.cmd.control.links.of(me.uuid) {
            let said = format!("Your accounts are linked: {} (Java) and {} (Bedrock) have one save. ", l.java.name, l.bedrock.name);
            return vec![Text::plain(said).append(command("/unlink")).append(" separates them.")];
        }
        if guest {
            return vec![red("Guests can't link accounts: sign in to your own Microsoft account first.")];
        }
        self.cross_save.codes.retain(|c| crate::journal::instant().saturating_duration_since(c.made) < GOOD_FOR);
        let other = if edition == Edition::Java { Edition::Bedrock } else { Edition::Java };
        let Some(typed) = args.first().map(|c| c.to_ascii_uppercase()) else {
            let text = new_code();
            self.cross_save.codes.retain(|c| c.by.uuid != me.uuid);
            self.cross_save.codes.push(Code { text: text.clone(), by: me, edition, made: crate::journal::instant(), shown: None });
            return vec![
                Text::plain("Your code is ").append(Text::plain(text.clone()).color("yellow").bold().copy_on_click(&text)),
                Text::plain(format!("Join this server on {} within 10 minutes and type /link {text} there. You may leave this game.", name_of(other))),
                Text::plain("Give the code to nobody: whoever has it can play as you.").color("gray"),
            ];
        };
        self.cross_save.wrong.retain(|_, (_, last)| crate::journal::instant().saturating_duration_since(*last) < REST);
        if self.cross_save.wrong.get(&me.uuid).is_some_and(|(n, _)| *n >= TRIES) {
            return vec![red("Too many wrong codes. Wait a minute and try again.")];
        }
        let Some(at) = self.cross_save.codes.iter().position(|c| c.text == typed) else {
            let wrong = self.cross_save.wrong.entry(me.uuid).or_insert((0, crate::journal::instant()));
            *wrong = (wrong.0 + 1, crate::journal::instant());
            return vec![red(format!("There is no code {typed}. Codes are good for 10 minutes: type /link on {} for a new one.", name_of(other)))];
        };
        let code = &mut self.cross_save.codes[at];
        if code.edition == edition {
            return vec![red(format!("That code was made on {0}, and you are on {0}. Type it on {1}.", name_of(edition), name_of(other)))];
        }
        let keep = match args.get(1).map(|w| w.to_ascii_lowercase()).as_deref() {
            Some("java") => Some(Edition::Java),
            Some("bedrock") => Some(Edition::Bedrock),
            _ => None,
        };
        let Some(keep) = keep.filter(|_| code.shown == Some(me.uuid)) else {
            code.shown = Some(me.uuid);
            let choice = |e: Edition| {
                let line = format!("/link {typed} {}", name_of(e).to_lowercase());
                command(&line).append(Text::plain(format!(" keeps the {} save", name_of(e))).color("white"))
            };
            return vec![
                Text::plain(format!("This links you with {} on {}.", code.by.name, name_of(code.edition))).color("yellow"),
                red(format!("Go on only if that is you too: whoever plays as {} will have your things and rights here.", code.by.name)),
                Text::plain("You will have one save on both editions, under your Java name. Which one?"),
                choice(Edition::Java),
                choice(Edition::Bedrock),
                Text::plain("The other is put away, and comes back if you unlink.").color("gray"),
            ];
        };
        let code = self.cross_save.codes.remove(at);
        let (java, bedrock) = if edition == Edition::Java { (me, code.by) } else { (code.by, me) };
        self.cross_save.due.push(Due::Link { link: Link { java, bedrock }, keep });
        Vec::new()
    }

    fn cmd_unlink(&mut self, id: i32, args: &[&str]) -> Vec<Text> {
        let Some(link) = self.players.get(&id).and_then(|p| self.cmd.control.links.of(p.snap.uuid)) else {
            return vec![red("Your accounts are not linked.")];
        };
        if args != ["confirm"] {
            return vec![
                Text::plain(format!("{} (Java) keeps the save you share. {} (Bedrock) goes back to the one that was put away when you linked them.", link.java.name, link.bedrock.name)),
                Text::plain("Type ").append(command("/unlink confirm")).append(" to do it."),
            ];
        }
        self.cross_save.due.push(Due::Unlink(link));
        Vec::new()
    }

    /// Link and unlink those who asked for it.
    pub(super) fn tick_cross_save(&mut self) {
        for due in std::mem::take(&mut self.cross_save.due) {
            match due {
                Due::Link { link, keep } => self.link_accounts(link, keep),
                Due::Unlink(link) => self.unlink_accounts(link),
            }
        }
    }

    fn link_accounts(&mut self, link: Link, keep: Edition) {
        let links = &self.cmd.control.links;
        let (java, bedrock) = (link.java.uuid, link.bedrock.uuid);
        // (Two who linked themselves with the same account in one tick.)
        if links.of(java).is_some() || links.of(bedrock).is_some() {
            return;
        }
        let names = format!("{} (Java) and {} (Bedrock)", link.java.name, link.bedrock.name);
        if let Err(e) = links.add(link) {
            log::error!("Could not link {names}: {e}");
            return self.tell_both(java, bedrock, red("The accounts could not be linked: the server can't save it."));
        }
        // Whose save is not where they will find it next has to leave first.
        let done = "Your accounts are linked! Join again to play with your shared save.";
        self.send_off(|p| p.snap.uuid == bedrock || p.snap.uuid == java && keep == Edition::Bedrock, done);
        if keep == Edition::Bedrock
            && let Err(e) = self.trade_saves(java, bedrock)
        {
            log::error!("Could not link {names}: {e}");
            if let Err(e) = self.cmd.control.links.remove(bedrock) {
                log::error!("Could not take the link back: {e}");
            }
            return;
        }
        // Their pets know the player they are now. (Those that are not here: `owned_by_player`.)
        self.each_level(|s| {
            for m in s.mobs.list.values_mut().filter(|m| m.owner == Some(bedrock)) {
                m.set_owner(Some(java));
            }
        });
        log::info!("Linked {names}; the {} save is kept", name_of(keep));
        self.tell_both(java, bedrock, green(format!("Your accounts are linked! {names} have one save now.")));
    }

    fn unlink_accounts(&mut self, link: Link) {
        let (java, bedrock) = (link.java.uuid, link.bedrock.uuid);
        if let Err(e) = self.cmd.control.links.remove(bedrock) {
            log::error!("Could not unlink {}: {e}", link.java.name);
            return self.tell_both(java, bedrock, red("The accounts could not be separated: the server can't save it."));
        }
        self.send_off(|p| p.snap.uuid == java && p.snap.edition == Edition::Bedrock, "Your accounts are separate again. Join again to play with your Bedrock save.");
        log::info!("Unlinked {} (Java) and {} (Bedrock)", link.java.name, link.bedrock.name);
        self.tell_both(java, bedrock, green("Your accounts are separate again. This save stays with your Java account."));
    }

    fn tell_both(&mut self, java: Uuid, bedrock: Uuid, what: Text) {
        let ids: Vec<i32> = self.players.all().filter(|p| p.snap.uuid == java || p.snap.uuid == bedrock).map(|p| p.snap.id).collect();
        ids.into_iter().for_each(|id| self.send_to(Origin::Player(id), what.clone()));
    }

    /// Have players leave, with all that is kept of them on the disk when this returns.
    fn send_off(&mut self, whom: impl Fn(&Player) -> bool, why: &str) {
        let back = self.dim();
        self.send_away(whom, &Text::plain(why));
        self.enter(back);
        self.write_aways(true);
    }

    /// Two players who are away get each other's save: the file, statistics and advancements.
    fn trade_saves(&mut self, a: Uuid, b: Uuid) -> std::io::Result<()> {
        self.close_away(a);
        self.close_away(b);
        let dir = self.world.dir.clone();
        let paths = [player::data_path(&dir, &a), player::data_path(&dir, &b)];
        let read = |path: &std::path::Path| player::read_file(path).ok_or_else(|| std::io::Error::other(format!("{} can't be read", path.display())));
        let (of_a, of_b) = (read(&paths[0])?, read(&paths[1])?);
        let (tag_a, tag_b) = (crate::game::mob::save::uuid_tag(a), crate::game::mob::save::uuid_tag(b));
        let traded = |c: &Compound| {
            let mut t = Tag::Compound(c.clone());
            trade_uuids(&mut t, &tag_a, &tag_b);
            if let Tag::Compound(c) = t { c } else { Compound::new() }
        };
        let (for_a, for_b) = (traded(&of_b), traded(&of_a));
        player::write_file(&paths[0], &for_a)?;
        if let Err(e) = player::write_file(&paths[1], &for_b) {
            player::write_file(&paths[0], &of_a)?;
            return Err(e);
        }
        // Whoever joins at this moment may have read the file as it was.
        self.away_from_now(a, Arc::new(for_a));
        self.away_from_now(b, Arc::new(for_b));
        crate::files::settle(true);
        for path in [crate::game::stats::path, super::commands::advcmd::path] {
            if let Err(e) = trade_files(&path(&dir, &a), &path(&dir, &b)) {
                log::warn!("Statistics or advancements of linked accounts stayed apart: {e}");
            }
        }
        Ok(())
    }

    /// The owner of a pet that comes into the world may have linked their accounts since.
    pub(super) fn owned_by_player(&self, m: &mut Mob) {
        if let Some(java) = m.owner.and_then(|o| self.cmd.control.links.plays_as(o)) {
            m.set_owner(Some(java.uuid));
        }
    }

    /// The command tree a player gets, with the commands of cross-save and `/source`, and those only
    /// Bedrock has.
    pub(super) fn with_cross_save(&mut self, base: Option<Arc<Tree>>, edition: Edition) -> Option<Arc<Tree>> {
        let on = self.cmd.control.links.on();
        let same = |t: &Option<Arc<Tree>>| match (t, &base) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if let Some((.., t)) = self.cross_save.trees.iter().find(|(of, was_on, whose, _)| *was_on == on && *whose == edition && same(of)) {
            return Some(t.clone());
        }
        let from = base.as_deref().unwrap_or_else(|| tree());
        let extra = |name: &str, level: u8, description: &str| Extra { name: name.into(), level, description: description.into(), shown: true, forms: Default::default() };
        let mut all = Vec::new();
        if on {
            all.push(extra("link", 0, "Have one save on Java and Bedrock"));
            all.push(extra("unlink", 0, "Have a save of each edition's own again"));
        }
        // A plugin's commands go before these.
        let wanted = all.len();
        all.retain(|e| from.command(&e.name).is_none());
        let everyone = all.len() < wanted;
        if from.command("crosssave").is_none() {
            all.push(extra("crosssave", if everyone { 0 } else { RUNS_IT }, "One save for linked Java and Bedrock accounts: on, off, list, unlink"));
        }
        for (name, description) in [("replay", "Record the game and watch it again"), ("watch", "See what another player sees")] {
            if from.command(name).is_none() {
                all.push(extra(name, super::replays::NEEDS, description));
            }
        }
        all.extend(super::backups::commands().into_iter().filter(|e| from.command(&e.name).is_none()));
        if from.command("source").is_none() {
            all.push(source::extra());
        }
        all.extend(super::live_stats::extra(&self.s.live_stats, |name| from.command(name).is_some()));
        if self.log.is_some() {
            all.extend(super::history::commands().into_iter().filter(|e| from.command(&e.name).is_none()));
        }
        if edition == Edition::Bedrock {
            all.extend(super::commands::bedrock_own::told(from));
            all.extend(super::progress_screens::told(from));
        }
        let t = Arc::new(from.with_extra(&all));
        if self.cross_save.trees.len() >= 16 {
            self.cross_save.trees.clear();
        }
        self.cross_save.trees.push((base, on, edition, t.clone()));
        Some(t)
    }

    /// Java tab completion inside these commands (as `plugin_suggestions`).
    pub(super) fn cross_save_suggestions(&self, id: i32, line: &str) -> Option<(u32, Vec<(String, Option<Text>)>)> {
        let (name, rest) = line.split_once(' ')?;
        let last = rest.rsplit(' ').next().unwrap_or(rest);
        let before: Vec<&str> = rest[..rest.len() - last.len()].split_whitespace().collect();
        let runs_it = self.level_of(id) >= RUNS_IT;
        let words: Vec<String> = match (name, &before[..]) {
            ("link", [_]) | ("crosssave", ["link", _]) => vec!["bedrock".into(), "java".into()],
            ("unlink", []) => vec!["confirm".into()],
            ("crosssave", []) if runs_it => ["link", "list", "off", "on", "unlink"].map(String::from).to_vec(),
            ("crosssave", []) => vec!["link".into(), "unlink".into()],
            ("crosssave", ["unlink"]) if runs_it => self.cmd.control.links.all().iter().map(|l| l.java.name.to_string()).collect(),
            ("link" | "unlink" | "crosssave", _) => Vec::new(),
            _ if id == CONSOLE && name != "replay" && name != "watch" => return self.own_of_bedrock_suggestions(line),
            _ => self.replay_suggestions(id, line)?,
        };
        let typed = last.to_lowercase();
        let start = (line.chars().count() - last.chars().count()) as u32;
        Some((start, words.into_iter().filter(|w| w.to_lowercase().starts_with(&typed)).map(|w| (w, None)).collect()))
    }
}
