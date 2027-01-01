//! The game's side of the history of the world (`crate::history`): noting down who changes what,
//! `/history` to look at it and `/rollback` to take it back.
//!
//! Without `[history]` in flint.toml there is no `Sim::log`, and all of this comes down to asking
//! for it.

use super::commands::Origin;
use super::*;
use crate::command::tree::{Extra, Kind as PartKind, Parser, Part};
use crate::game::mob::Mob;
use crate::game::mob::types_gen::base;
use crate::history::log::{self, Line, Place, Plan, Wish};
use crate::history::{Note, Pen, What, Who};
use crate::nbt::Compound;
use crate::plugin::typed::word;
use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc;

type P = [i32; 3];

/// The level of those who look at the history and take things back.
const LEVEL: u8 = 3;
/// `/history` shows so many lines at a time.
const PAGE: usize = 8;
/// A rollback changes so many places in a tick.
const A_TICK: usize = 1000;
/// It waits this long for a chunk to load.
const PATIENCE: u32 = 600;
/// How long the console waits for an answer (a player gets it when it is there).
/// (Tests read what is said, however slow the disk is.)
const AT_ONCE: std::time::Duration = std::time::Duration::from_millis(if cfg!(test) { 30_000 } else { 250 });

/// Whose doing it is what happens right now.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum By {
    #[default]
    Nobody,
    Player(i32),
    Thing(&'static str),
}

/// What the game keeps for it.
pub(super) struct Scribe {
    pen: Pen,
    by: By,
    /// What it is done with, if not by hand.
    with: &'static str,
    /// Players who are told about the blocks they click instead of changing them.
    asking: HashSet<i32>,
    answers: (mpsc::Sender<Answer>, mpsc::Receiver<Answer>),
    /// A rollback was asked for, and what it takes is not worked out yet.
    planning: bool,
    /// Rollbacks on their way.
    mends: VecDeque<Mend>,
    /// What was noted in a level that ticks beside others, until they have all ticked
    /// (`apart.rs`): so it is written down in the order of the levels.
    aside: Option<Vec<Note>>,
}

enum Answer {
    Say(Option<Uuid>, Vec<Text>),
    Mend(Option<Uuid>, Result<Plan, String>),
}

struct Mend {
    who: Option<Uuid>,
    plan: Plan,
    waited: u32,
    done: usize,
    /// Places that could not be mended.
    failed: usize,
}

fn commands_of(name: &str, description: &str, forms: Vec<Vec<Part>>) -> Extra {
    Extra { name: name.into(), level: LEVEL, description: description.into(), shown: true, forms: forms.into() }
}

/// What is added to the game's command tree.
pub(super) fn commands() -> Vec<Extra> {
    let number = |name: &'static str| Part { name: name.into(), kind: PartKind::Argument(Parser::Integer(Some(1), None)), suggest: None, level: 0 };
    let text = |name: &'static str| Part { name: name.into(), kind: PartKind::Argument(Parser::Word), suggest: None, level: 0 };
    vec![
        commands_of(
            "history",
            "See who changed what",
            vec![
                vec![],
                vec![word("inspect")],
                vec![word("near")],
                vec![word("near"), number("blocks")],
                vec![word("near"), number("blocks"), number("page")],
                vec![word("player"), text("name")],
                vec![word("player"), text("name"), number("page")],
            ],
        ),
        commands_of(
            "rollback",
            "Take back what a player did, or what happened around you",
            vec![vec![], vec![word("player"), text("name"), text("time")], vec![word("player"), text("name"), text("time"), number("blocks")], vec![word("area"), number("blocks"), text("time")], vec![word("undo")]],
        ),
    ]
}

fn places(n: usize) -> String {
    if n == 1 { "1 place".into() } else { format!("{n} places") }
}

/// "1d12h30m" in seconds.
pub(super) fn span(s: &str) -> Option<u64> {
    let (mut all, mut n) = (0u64, None);
    for c in s.chars() {
        if let Some(d) = c.to_digit(10) {
            n = Some(n.unwrap_or(0u64).checked_mul(10)?.checked_add(d as u64)?);
            continue;
        }
        let unit = match c.to_ascii_lowercase() {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 86_400,
            'w' => 7 * 86_400,
            _ => return None,
        };
        all = all.checked_add(n.take()?.checked_mul(unit)?)?;
    }
    (n.is_none() && all > 0).then_some(all)
}

/// Properties that come and go while things run: a block in which nothing else has changed is
/// not worth a note.
fn only_runs(old: u16, new: u16) -> bool {
    const RUNNING: [&str; 13] = ["power", "powered", "open", "lit", "triggered", "extended", "enabled", "occupied", "moisture", "distance", "locked", "disarmed", "attached"];
    let r = registry();
    kind::block(old) == kind::block(new) && r.block_of(old).props.iter().all(|p| RUNNING.contains(&p.name) || r.prop(old, p.name) == r.prop(new, p.name))
}

fn is_fire(state: u16) -> bool {
    matches!(registry().block_of(state).name, "fire" | "soul_fire")
}

fn red(s: impl Into<String>) -> Text {
    Text::plain(s).color("red")
}

/// "minecraft:oak_stairs[facing=north]" for people.
fn plain(block: &str) -> String {
    let name = block.split('[').next().unwrap_or(block);
    name.strip_prefix("minecraft:").unwrap_or(name).replace('_', " ")
}

fn tell(l: &Line) -> Text {
    let things = |list: &[(String, i64)]| list.iter().map(|(n, c)| format!("{c} {n}")).collect::<Vec<_>>().join(", ");
    let what = match l.kind {
        log::BLOCK if l.new == "minecraft:air" || plain(&l.new) == "water" && l.old.contains("waterlogged=true") => format!("removed {}", plain(&l.old)),
        log::BLOCK if l.old == "minecraft:air" => format!("placed {}", plain(&l.new)),
        log::BLOCK if plain(&l.old) == plain(&l.new) => format!("changed {}", plain(&l.new)),
        log::BLOCK => format!("made {} out of {}", plain(&l.new), plain(&l.old)),
        log::HELD => format!("changed what is in or on {}", plain(&l.old)),
        log::ITEMS => {
            let mut net: BTreeMap<String, i64> = BTreeMap::new();
            for (_, was, is) in log::slots_out(l.data.as_deref().unwrap_or_default()) {
                for (c, by) in [(was, -1), (is, 1)] {
                    let s = ItemStack::from_nbt(&c);
                    if !s.is_empty() {
                        *net.entry(plain(s.info().name)).or_default() += by * s.count as i64;
                    }
                }
            }
            let took: Vec<_> = net.iter().filter(|n| *n.1 < 0).map(|(n, c)| (n.clone(), -c)).collect();
            let put: Vec<_> = net.iter().filter(|n| *n.1 > 0).map(|(n, c)| (n.clone(), *c)).collect();
            let parts: Vec<String> = [("took", took), ("put in", put)].iter().filter(|p| !p.1.is_empty()).map(|(w, l)| format!("{w} {}", things(l))).collect();
            if parts.is_empty() { format!("moved things in {}", plain(&l.old)) } else { format!("{} ({})", parts.join(" and "), plain(&l.old)) }
        }
        log::GONE => format!("removed or killed {}", plain(&l.old)),
        _ => format!("placed {}", plain(&l.old)),
    };
    let with = if l.with.is_empty() { String::new() } else { format!(" ({})", l.with) };
    let [x, y, z] = l.pos;
    let dim = if l.dim == "minecraft:overworld" { String::new() } else { format!(" in {}", plain(&l.dim)) };
    let line = format!("{} {} {what}{with} at {x} {y} {z}{dim}", crate::backup::ago(l.at), l.who);
    // (Taken back since.)
    if l.undone { Text::plain(format!("{line}, taken back")).color("gray") } else { Text::plain(line) }
}

impl Scribe {
    /// The world is being saved: what was noted so far is to be on the disk as well.
    pub(super) fn save(&self) {
        self.pen.ask(|log| log.firm_up().unwrap_or_else(|e| ::log::error!("The history of the world: {e}")));
    }

    pub(super) fn new(pen: Pen) -> Self {
        Scribe { pen, by: By::Nobody, with: "", asking: HashSet::new(), answers: mpsc::channel(), planning: false, mends: VecDeque::new(), aside: None }
    }

    /// For a level that ticks beside others.
    pub(super) fn aside(&self) -> Self {
        Scribe { aside: Some(Vec::new()), ..Scribe::new(self.pen.clone()) }
    }

    /// What was noted aside is written down.
    pub(super) fn write_up(&mut self) {
        for n in self.aside.iter_mut().flat_map(|a| a.drain(..)) {
            self.pen.note(n);
        }
    }

    /// Whose doing it is goes on in another simulation.
    pub(super) fn changes_places(&mut self, other: &mut Scribe) {
        std::mem::swap(&mut self.by, &mut other.by);
        std::mem::swap(&mut self.with, &mut other.with);
    }

    pub(super) fn busy(&self) -> bool {
        self.planning || !self.mends.is_empty()
    }
}

impl Sim {
    /// Whose doing it is from now on; what it was before comes back, for `noted_back`.
    #[inline]
    pub(super) fn noted_as(&mut self, by: By, with: &'static str) -> (By, &'static str) {
        self.log.as_deref_mut().map_or((By::Nobody, ""), |l| (std::mem::replace(&mut l.by, by), std::mem::replace(&mut l.with, with)))
    }

    #[inline]
    pub(super) fn noted_back(&mut self, was: (By, &'static str)) {
        if let Some(l) = self.log.as_deref_mut() {
            (l.by, l.with) = was;
        }
    }

    /// A mob does it.
    #[inline]
    pub(super) fn noted_as_mob(&mut self, id: i32) -> (By, &'static str) {
        let by = self.mobs.list.get(&id).filter(|_| self.log.is_some()).map_or(By::Nobody, |m| By::Thing(m.t.name));
        self.noted_as(by, "")
    }

    /// An explosion: whose it is, if anybody's, and what blew up.
    pub(super) fn blast_noted(&mut self, source: Option<i32>, by: Option<i32>, tnt: bool) -> (By, &'static str) {
        let Some(l) = self.log.as_deref() else { return (By::Nobody, "") };
        let what = match source.and_then(|id| self.mobs.list.get(&id)) {
            Some(m) => m.t.name,
            None if tnt => "tnt",
            None => "explosion",
        };
        let who = match (by.filter(|&b| self.uuid_and_name(b).is_some()), l.by) {
            (Some(p), _) => By::Player(p),
            (None, By::Player(p)) => By::Player(p),
            _ => By::Thing(what),
        };
        self.noted_as(who, if who == By::Thing(what) { "" } else { what })
    }

    fn note_down(&mut self, by: By, pos: P, what: What, back: u32) {
        let dim = self.dim();
        let who = match by {
            By::Nobody => return,
            By::Thing(t) => Who::Thing(t),
            By::Player(id) => match self.uuid_and_name(id) {
                Some((uuid, name)) => Who::Player(uuid, name),
                None => return,
            },
        };
        if let Some(l) = &mut self.log {
            let n = Note { who, with: l.with, dim, pos, what, back };
            match &mut l.aside {
                Some(a) => a.push(n),
                None => l.pen.note(n),
            }
        }
    }

    /// A block is about to be `new`: what it holds, if that is to be noted at all.
    #[inline]
    pub(super) fn before_change(&mut self, p: P, new: u16) -> Option<Option<Compound>> {
        let l = self.log.as_deref()?;
        if l.by == By::Nobody || self.helper.is_some() {
            return None;
        }
        let old = self.bs(p);
        if old == new || only_runs(old, new) || is_fire(old) && registry().info(new).has(flag::AIR) || registry().info(old).has(flag::AIR) && is_fire(new) && matches!(l.by, By::Thing(_)) {
            return None;
        }
        Some(if registry().info(old).has(flag::BLOCK_ENTITY) { self.block_entity_data(p) } else { None })
    }

    /// Changes of blocks are noted now.
    pub(super) fn keeps_history(&self) -> bool {
        self.log.as_deref().is_some_and(|l| l.by != By::Nobody)
    }

    /// A block has become `new`, one that holds nothing in the place of another such.
    #[inline]
    pub(super) fn noted_as_changed(&mut self, p: P, old: u16, new: u16) {
        if self.keeps_history() && !only_runs(old, new) {
            self.changed(p, old, new, None);
        }
    }

    /// It is.
    pub(super) fn changed(&mut self, p: P, old: u16, new: u16, held: Option<Compound>) {
        if let Some(by) = self.log.as_deref().map(|l| l.by) {
            self.note_down(by, p, What::Block { old, new, held }, 0);
        }
    }

    /// A player's message, with a look at what it does that no block tells of: things taken out
    /// of chests, signs, paintings and the like. (Only while the history is kept.)
    pub(super) fn take_noted(&mut self, id: i32, msg: ToGame) {
        self.enter_player(id);
        if self.log.as_deref().is_some_and(|l| l.asking.contains(&id)) && self.asked_by_click(id, &msg) {
            return;
        }
        let was = match &msg {
            ToGame::Command { .. } => Some(self.noted_as(By::Player(id), "command")),
            _ => None,
        };
        match msg {
            ToGame::Move { .. } | ToGame::Turn { .. } | ToGame::Swing { .. } | ToGame::Stepped { .. } | ToGame::Input { .. } => self.take(msg),
            ToGame::UseItemOn { x, y, z, .. } => {
                let p = [x, y, z];
                let from = self.next_id;
                let state = self.world.loaded_block(x, y, z).unwrap_or(0);
                let holds = registry().info(state).has(flag::BLOCK_ENTITY);
                let held = if holds { self.block_entity_data(p) } else { None };
                self.take(msg);
                if let Some(held) = held
                    && self.world.loaded_block(x, y, z) == Some(state)
                    && self.block_entity_data(p).is_some_and(|now| now != held)
                {
                    self.note_down(By::Player(id), p, What::Held { state, held }, 0);
                }
                self.came_since(id, from);
            }
            ToGame::UseItem { .. } => {
                let from = self.next_id;
                self.take(msg);
                self.came_since(id, from);
            }
            ToGame::Attack { target, .. } | ToGame::InteractEntity { target, .. } => {
                // (Those that live and die are noted when they do: `died_noted`.)
                let before = self.mobs.list.get(&target).filter(|m| !m.t.is_a(base::MOB) && kept(m)).map(|m| (m.uuid, m.t.name, m.pos.map(|v| v.floor() as i32), is_shown(m)));
                let data = before.and_then(|_| self.mob_nbt(target));
                self.take(msg);
                let (Some((uuid, kind, pos, shown)), Some(data)) = (before, data) else { return };
                let there = self.mobs.list.get(&target).is_some_and(|m| m.alive());
                let now = if there && shown { self.mob_nbt(target).filter(|n| looks(n) != looks(&data)) } else { None };
                if !there || now.is_some() {
                    self.note_down(By::Player(id), pos, What::Entity { came: false, uuid, kind: kind.into(), data: at_rest(data) }, 0);
                }
                if let Some(now) = now {
                    self.note_down(By::Player(id), pos, What::Entity { came: true, uuid, kind: kind.into(), data: at_rest(now) }, 0);
                }
            }
            _ => {
                let blocks: Vec<(P, Vec<ItemStack>)> = self.open_blocks(id).into_iter().filter_map(|p| Some((p, self.containers.get(&p)?.items.clone()))).collect();
                self.take(msg);
                for (p, was) in blocks {
                    let Some(c) = self.containers.get(&p) else { continue };
                    let slots = changed_slots(&was, &c.items);
                    if !slots.is_empty() {
                        let state = self.bs(p);
                        self.note_down(By::Player(id), p, What::Items { state, slots }, 0);
                    }
                }
            }
        }
        if let Some(was) = was {
            self.noted_back(was);
        }
    }

    /// The blocks whose things a player's screen shows.
    fn open_blocks(&self, id: i32) -> Vec<P> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        p.menu.sources.iter().filter_map(|s| if let Store::Block(p) = s { Some(*p) } else { None }).collect()
    }

    /// Paintings, frames, stands, boats and carts a player has just put there.
    fn came_since(&mut self, id: i32, from: i32) {
        if self.next_id == from {
            return;
        }
        let new: Vec<_> = (from..self.next_id).filter_map(|i| self.mobs.list.get(&i)).filter(|m| !m.t.is_a(base::MOB) && kept(m)).map(|m| (m.id, m.uuid, m.t.name, m.pos.map(|v| v.floor() as i32))).collect();
        for (i, uuid, kind, pos) in new {
            if let Some(data) = self.mob_nbt(i) {
                self.note_down(By::Player(id), pos, What::Entity { came: true, uuid, kind: kind.into(), data: at_rest(data) }, 0);
            }
        }
    }

    /// An animal, villager or golem died: by whom, if by anyone.
    pub(super) fn died_noted(&mut self, id: i32, killer: Option<i32>) {
        let Some(by) = self.log.as_deref().map(|l| killer.map_or(l.by, By::Player)) else { return };
        let Some(m) = self.mobs.list.get(&id).filter(|m| by != By::Nobody && !m.t.is_a(base::ENEMY)) else { return };
        let (uuid, kind, pos) = (m.uuid, m.t.name, m.pos.map(|v| v.floor() as i32));
        if let Some(data) = self.mob_nbt(id) {
            self.note_down(by, pos, What::Entity { came: false, uuid, kind: kind.into(), data: at_rest(data) }, 0);
        }
    }

    /// A sign has another text now.
    pub(super) fn sign_noted(&mut self, id: i32, p: P, held: Option<Compound>) {
        if self.log.is_some() && let Some(held) = held {
            let state = self.bs(p);
            self.note_down(By::Player(id), p, What::Held { state, held }, 0);
        }
    }

    /// Whoever inspects blocks clicks one: it stays as it is, and they are told about it.
    fn asked_by_click(&mut self, id: i32, msg: &ToGame) -> bool {
        let (p, seq) = match *msg {
            ToGame::Dig { x, y, z, seq, action, .. } => {
                self.resend_block(id, [x, y, z]);
                if action != Dig::Start {
                    self.ack(id, seq);
                    return true;
                }
                ([x, y, z], seq)
            }
            ToGame::UseItemOn { x, y, z, face, seq, hand, .. } => {
                let next = commands::face_step([x, y, z], face);
                self.resend_block(id, [x, y, z]);
                self.resend_block(id, next);
                self.resync(id);
                if hand != 0 {
                    self.ack(id, seq);
                    return true;
                }
                // (With a block in the hand: the place it would go to.)
                let holds = self.players.get(&id).is_some_and(|p| registry().block(p.inv.held().info().name).is_some());
                (if holds { next } else { [x, y, z] }, seq)
            }
            _ => return false,
        };
        self.ack(id, seq);
        let who = self.players.get(&id).map(|p| p.snap.uuid);
        let wish = Wish { area: Some((self.dim(), p, p)), ..Wish::default() };
        self.look_up(who, None, wish, 1, format!("What happened at {} {} {}:", p[0], p[1], p[2]), "Nobody has changed anything here.".into());
        true
    }

    /// Have something looked up. `more`: the command for the next page, without its number.
    fn look_up(&mut self, who: Option<Uuid>, more: Option<String>, wish: Wish, page: usize, title: String, nothing: String) {
        let Some(l) = &self.log else { return };
        let to = l.answers.0.clone();
        l.pen.ask(move |log| {
            let said = match (&wish.who, log.look(&wish, (page - 1) * PAGE, PAGE)) {
                (Some(w), _) if !log.knows(w) => vec![red(format!("Nothing is known of \"{w}\"."))],
                (_, Err(e)) => vec![red(format!("The history cannot be read: {e}"))],
                (_, Ok((lines, _))) if lines.is_empty() => vec![Text::plain(nothing).color("gray")],
                (_, Ok((lines, further))) => {
                    let mut out = vec![Text::plain(title).color("yellow")];
                    out.extend(lines.iter().map(tell));
                    if let Some(c) = more.filter(|_| further) {
                        let c = format!("{c} {}", page + 1);
                        out.push(Text::plain(format!("... and more: {c}")).color("gray").suggest(&c));
                    }
                    out
                }
            };
            let _ = to.send(Answer::Say(who, said));
        });
    }

    /// Run `/history` or `/rollback`. False when `line` is something else.
    pub(super) fn try_history(&mut self, origin: Origin, line: &str) -> bool {
        if self.log.is_none() {
            return false;
        }
        let line = line.strip_prefix('/').unwrap_or(line).trim();
        let mut words = line.split_whitespace();
        let name = words.next().unwrap_or("");
        if !matches!(name, "history" | "rollback") || self.plugins.command(name).is_some() {
            return false;
        }
        let player = if let Origin::Player(id) = origin { Some(id) } else { None };
        if player.is_some_and(|id| self.level_of(id) < LEVEL) {
            return false;
        }
        let args: Vec<&str> = words.collect();
        if name != "history" && let Some(j) = crate::journal::here() {
            j.close("a rollback takes what it puts back from the history, which is not in it");
        }
        let said = if name == "history" { self.cmd_history(player, &args) } else { self.cmd_rollback(player, &args) };
        let waits = matches!(said, Ok(None));
        match said {
            Ok(Some(t)) => self.send_to(origin, t),
            Ok(None) => {}
            Err(e) => self.send_to(origin, red(e)),
        }
        if player.is_none() {
            // Whoever asks from outside the game gets the answer right here, if it is quick.
            if waits {
                match self.log.as_deref().and_then(|l| l.answers.1.recv_timeout(AT_ONCE).ok()) {
                    Some(a) => self.answered(a, Some(origin)),
                    None => self.send_to(origin, Text::plain("Still looking: the answer goes to the server's log.")),
                }
            }
        }
        true
    }

    /// The area around a player.
    fn area_near(&self, player: Option<i32>, blocks: i32) -> Result<(Dim, P, P), String> {
        let p = player.and_then(|id| self.players.get(&id)).ok_or("Only a player is somewhere: use this in the game.")?;
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z].map(|v| v.floor() as i32);
        let r = blocks.min(1000);
        Ok((self.dim(), [at[0] - r, at[1] - r, at[2] - r], [at[0] + r, at[1] + r, at[2] + r]))
    }

    fn cmd_history(&mut self, player: Option<i32>, args: &[&str]) -> Result<Option<Text>, String> {
        const HOW: &str = "history inspect (then click a block) | near [blocks] [page] | player <name> [page]";
        let int = |s: Option<&&str>, or: i32| s.map_or(Ok(or), |s| s.parse::<i32>().ok().filter(|n| *n > 0).ok_or(HOW.to_string()));
        let uuid = player.and_then(|id| self.players.get(&id)).map(|p| p.snap.uuid);
        let slash = if player.is_some() { "/" } else { "" };
        match args {
            ["inspect"] => {
                let id = player.ok_or("Only players click blocks.")?;
                let l = self.log.as_deref_mut().ok_or("")?;
                let on = l.asking.insert(id);
                if !on {
                    l.asking.remove(&id);
                }
                Ok(Some(Text::plain(if on { "Click a block to see what happened to it. /history inspect again to stop." } else { "You can change blocks again." }).color("yellow")))
            }
            ["near", rest @ ..] if rest.len() <= 2 => {
                let (blocks, page) = (int(rest.first(), 10)?, int(rest.get(1), 1)?);
                let area = self.area_near(player, blocks)?;
                self.look_up(uuid, Some(format!("{slash}history near {blocks}")), Wish { area: Some(area), ..Wish::default() }, page as usize, format!("What happened within {blocks} blocks:"), "Nobody has changed anything near here.".into());
                Ok(None)
            }
            ["player", name, rest @ ..] if rest.len() <= 1 => {
                let page = int(rest.first(), 1)?;
                self.look_up(uuid, Some(format!("{slash}history player {name}")), Wish { who: Some(name.to_string()), ..Wish::default() }, page as usize, format!("What {name} did:"), format!("{name} has not changed anything."));
                Ok(None)
            }
            _ => Err(format!("{slash}{HOW}")),
        }
    }

    fn cmd_rollback(&mut self, player: Option<i32>, args: &[&str]) -> Result<Option<Text>, String> {
        const HOW: &str = "rollback player <name> <time> [blocks around you] | area <blocks around you> <time> | undo (a time is 30m, 2h, 1d12h)";
        let me = player.and_then(|id| self.players.get(&id)).map(|p| (p.snap.uuid, p.snap.name.to_string()));
        let since = |s: &str| span(s).map(|s| crate::history::now().saturating_sub(s)).ok_or(format!("\"{s}\" is no time: write 30m, 2h or 1d12h."));
        let blocks = |s: &str| s.parse::<i32>().ok().filter(|n| *n > 0).ok_or(HOW.to_string());
        let wish = match args {
            ["player", name, time] => Some(Wish { who: Some(name.to_string()), area: None, since: since(time)? }),
            ["player", name, time, r] => Some(Wish { who: Some(name.to_string()), area: Some(self.area_near(player, blocks(r)?)?), since: since(time)? }),
            ["area", r, time] => Some(Wish { who: None, area: Some(self.area_near(player, blocks(r)?)?), since: since(time)? }),
            ["undo"] => None,
            _ => return Err(format!("{}{HOW}", if player.is_some() { "/" } else { "" })),
        };
        let l = self.log.as_deref_mut().ok_or("")?;
        if l.busy() {
            return Err("Another rollback is on its way. Try again in a moment.".into());
        }
        l.planning = true;
        let to = l.answers.0.clone();
        let (who, by) = me.unzip();
        l.pen.ask(move |log| {
            let plan = match &wish {
                Some(w) if w.who.as_ref().is_some_and(|n| !log.knows(n)) => Err(format!("Nothing is known of \"{}\".", w.who.as_deref().unwrap_or_default())),
                Some(w) => match log.plan(w, by.as_deref().unwrap_or("the console")) {
                    Ok(Some(p)) if p.places == 0 && p.later == 0 => Err("There is nothing to take back.".into()),
                    Ok(Some(p)) => Ok(p),
                    Ok(None) => Err(format!("That is more than {} changes: take a shorter time or fewer blocks.", log::MOST)),
                    Err(e) => Err(format!("The history cannot be read: {e}")),
                },
                None => match log.plan_undo() {
                    Ok(Some(p)) => Ok(p),
                    Ok(None) => Err("There is no rollback to undo.".into()),
                    Err(e) => Err(format!("The history cannot be read: {e}")),
                },
            };
            let _ = to.send(Answer::Mend(who, plan));
        });
        Ok(None)
    }

    fn answered(&mut self, a: Answer, here: Option<Origin>) {
        match a {
            Answer::Say(who, lines) => {
                for l in lines {
                    self.say_to(who, here, l);
                }
            }
            Answer::Mend(who, plan) => {
                if let Some(l) = self.log.as_deref_mut() {
                    l.planning = false;
                }
                match plan {
                    Ok(plan) => {
                        self.say_to(who, here, Text::plain(format!("Taking back what happened at {}...", places(plan.places))).color("gray"));
                        if let Some(l) = self.log.as_deref_mut() {
                            l.mends.push_back(Mend { who, plan, waited: 0, done: 0, failed: 0 });
                        }
                    }
                    Err(e) => self.say_to(who, here, red(e)),
                }
            }
        }
    }

    fn say_to(&mut self, who: Option<Uuid>, here: Option<Origin>, t: Text) {
        match (who, here) {
            (Some(w), _) => {
                if let Some(p) = self.players.all().find(|p| p.snap.uuid == w) {
                    p.send(Event::Message { text: Arc::new(t), overlay: false });
                }
            }
            (None, Some(o)) => self.send_to(o, t),
            (None, None) => ::log::info!("{}", t.to_plain()),
        }
    }

    /// Whether a rollback is on its way.
    pub(super) fn taking_back(&self) -> bool {
        self.log.as_deref().is_some_and(Scribe::busy)
    }

    /// The server stops or hands over: rollbacks on their way are finished first.
    pub(super) fn finish_taking_back(&mut self) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while self.taking_back() && std::time::Instant::now() < end {
            self.tick_history();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        if self.taking_back() {
            ::log::warn!("A rollback was not finished: use /rollback undo, and then the same rollback again");
        }
    }

    /// The next server process has the history from here on: what was noted is written.
    pub(super) fn history_rests(&mut self) {
        if let Some(l) = self.log.as_deref() {
            let (done, wait) = mpsc::channel();
            l.pen.ask(move |_| _ = done.send(()));
            let _ = wait.recv_timeout(std::time::Duration::from_secs(5));
        }
    }

    /// Once a tick: answers go out, and rollbacks go on.
    pub(super) fn tick_history(&mut self) {
        let Some(l) = self.log.as_deref_mut() else { return };
        let answers: Vec<Answer> = l.answers.1.try_iter().collect();
        for a in answers {
            self.answered(a, None);
        }
        // (While the log is out of its place, what is done here is noted by nobody else.)
        let Some(mut l) = self.log.take_if(|l| !l.mends.is_empty()) else { return };
        let mut m = l.mends.pop_front().expect("there is one");
        let mut left = A_TICK;
        let was = self.dim();
        while left > 0
            && let Some(mut e) = m.plan.chunks.first_entry()
        {
            let (dim, x, z) = e.key().clone();
            let c = ChunkPos { x, z };
            let Some(d) = Dim::from_key(&dim).filter(|d| d.there()) else {
                m.failed += e.get().len();
                e.remove();
                continue;
            };
            self.enter(d);
            self.place_ticket(commands::Ticket::EnderPearl, [x * 16, 0, z * 16]);
            if !self.world.is_loaded(c) || !self.entities_loaded((x, z)) {
                m.waited += 1;
                if m.waited > PATIENCE {
                    m.failed += e.get().len();
                    e.remove();
                    m.waited = 0;
                    continue;
                }
                break;
            }
            m.waited = 0;
            let places = e.get_mut();
            let now = places.split_off(places.len().saturating_sub(left));
            if places.is_empty() {
                e.remove();
            }
            left -= now.len();
            for p in now {
                m.done += self.mend(p, m.plan.number, &l.pen) as usize;
            }
            self.send_block_changes();
        }
        self.enter(was);
        if m.plan.chunks.is_empty() {
            let mut s = format!("Taken back: what happened at {}.", places(m.done));
            match m.plan.later {
                0 => {}
                1 => s += " 1 more was left alone, because somebody else has changed it since.",
                n => s += &format!(" {n} more were left alone, because others have changed them since."),
            }
            if m.failed > 0 {
                s += &format!(" {} could not be reached.", m.failed);
            }
            if m.plan.number != 0 {
                s += " /rollback undo puts it all back.";
            }
            self.say_to(m.who, None, Text::plain(s).color("green"));
        } else {
            l.mends.push_front(m);
        }
        self.log = Some(l);
    }

    /// Make a place as it was. `back`: the rollback's number, for its own notes (0: none).
    fn mend(&mut self, place: Place, back: u32, pen: &Pen) -> bool {
        let (p, dim) = (place.pos, self.dim());
        let mut notes = Vec::new();
        let mut good = true;
        if let Some((state, held)) = place.block {
            match super::plugins::block_input(&state) {
                Err(e) => {
                    ::log::warn!("{p:?} cannot be as it was: {e}");
                    good = false;
                }
                Ok(mut b) => {
                    let old = self.bs(p);
                    // (Who has it open sees it close.)
                    let was = if registry().info(old).has(flag::BLOCK_ENTITY) { self.take_block_entity(p).and_then(|_| self.block_entity_data(p)) } else { None };
                    if let (Some(h), None) = (&was, &held)
                        && old == b.state
                    {
                        b.nbt = Some(h.clone());
                    } else {
                        b.nbt = held;
                    }
                    self.place_input(&b, p, true);
                    let new = self.bs(p);
                    self.fluids_wake(p);
                    if old == new {
                        if let Some(held) = was {
                            notes.push(What::Held { state: old, held });
                        }
                    } else {
                        notes.push(What::Block { old, new, held: was });
                    }
                }
            }
        }
        if !place.items.is_empty() && crate::data::block_entities::of(registry().block_index(self.bs(p))).is_some() {
            self.load_container(p);
            let state = self.bs(p);
            if let Some(c) = self.containers.get_mut(&p) {
                let was = c.items.clone();
                for (slot, before, after) in &place.items {
                    give_back(&mut c.items, *slot as usize, &ItemStack::from_nbt(before), &ItemStack::from_nbt(after));
                }
                let slots = changed_slots(&was, &c.items);
                if !slots.is_empty() {
                    c.version = c.version.wrapping_add(1);
                    notes.push(What::Items { state, slots });
                    self.update_neighbour_for_output_signal(p, kind::block(state));
                }
            }
        }
        for (comes, uuid, data) in place.entities {
            let kind = data.str("id").unwrap_or_default().to_string();
            if comes {
                if self.load_with_passengers(&data).is_some() {
                    notes.push(What::Entity { came: true, uuid, kind, data });
                }
            } else if let Some(id) = self.mobs.list.by_uuid(uuid)
                && let Some(now) = self.mob_nbt(id)
            {
                self.remove_with_passengers(id);
                notes.push(What::Entity { came: false, uuid, kind, data: at_rest(now) });
            }
        }
        if back != 0 {
            notes.into_iter().for_each(|what| pen.note(Note { who: Who::Thing("rollback"), with: "", dim, pos: p, what, back }));
        }
        good
    }

    /// Water and lava around a place flow, or dry up.
    fn fluids_wake(&mut self, p: P) {
        for q in [p, [p[0] + 1, p[1], p[2]], [p[0] - 1, p[1], p[2]], [p[0], p[1] + 1, p[2]], [p[0], p[1] - 1, p[2]], [p[0], p[1], p[2] + 1], [p[0], p[1], p[2] - 1]] {
            let Some(s) = self.world.loaded_block(q[0], q[1], q[2]) else { continue };
            let k = super::fluid::of(s).kind;
            if k == crate::data::behavior::WATER || k == crate::data::behavior::LAVA {
                self.schedule_fluid(q, k, 5);
            }
        }
    }
}

/// What of the entities that do not live is worth a note: what players put up, and ride in.
fn kept(m: &Mob) -> bool {
    !m.unsaved && (m.t.is_a(base::HANGINGENTITY) || m.t.is_a(base::VEHICLEENTITY) || m.t.name == "armor_stand")
}

/// Frames and stands show things, which can be taken and turned.
fn is_shown(m: &Mob) -> bool {
    matches!(m.t.name, "item_frame" | "glow_item_frame" | "armor_stand")
}

/// What there is to see of one of those.
fn looks(c: &Compound) -> [Option<&crate::nbt::Tag>; 3] {
    ["Item", "ItemRotation", "equipment"].map(|k| c.get(k))
}

/// An entity's data without what was only so at that moment.
fn at_rest(mut c: Compound) -> Compound {
    for k in ["Health", "DeathTime", "HurtTime", "HurtByTimestamp", "Fire", "Motion", "fall_distance", "Passengers"] {
        c.remove(k);
    }
    c
}

/// The slots that differ: before, after.
fn changed_slots(was: &[ItemStack], is: &[ItemStack]) -> Vec<(u16, Compound, Compound)> {
    let of = |s: &ItemStack| if s.is_empty() { Compound::new() } else { s.to_nbt() };
    was.iter().zip(is).enumerate().filter(|(_, (a, b))| a.count != b.count || !a.is_empty() && !a.stacks_with(b)).map(|(i, (a, b))| (i as u16, of(a), of(b))).collect()
}

/// A slot had `before` and then `after`: what went goes back into it, or beside it, and what
/// came goes, as far as it is still there.
fn give_back(items: &mut [ItemStack], slot: usize, before: &ItemStack, after: &ItemStack) {
    let same = !before.is_empty() && before.stacks_with(after);
    let (mut gone, mut came) = (before.count as i32, after.count as i32);
    if same {
        (gone, came) = ((gone - came).max(0), (came - gone).max(0));
    }
    let order: Vec<usize> = std::iter::once(slot).chain((0..items.len()).filter(|i| *i != slot)).filter(|i| *i < items.len()).collect();
    for &i in &order {
        if came > 0 && items[i].stacks_with(after) {
            let n = came.min(items[i].count as i32);
            items[i].count -= n as u8;
            came -= n;
            if items[i].count == 0 {
                items[i] = ItemStack::EMPTY;
            }
        }
    }
    // (Onto what is there, then into empty slots; but its own slot first of all.)
    let own = order.first().copied().filter(|&i| i == slot && items[i].is_empty());
    let more: Vec<usize> = order.iter().copied().filter(|&i| items[i].stacks_with(before)).chain(order.iter().copied().filter(|&i| items[i].is_empty())).collect();
    for i in own.into_iter().chain(more) {
        if gone <= 0 {
            break;
        }
        let has = if items[i].is_empty() { 0 } else { items[i].count as i32 };
        let n = gone.min(before.max_stack() as i32 - has);
        if n > 0 {
            items[i] = before.clone();
            items[i].count = (has + n) as u8;
            gone -= n;
        }
    }
}
