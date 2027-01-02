//! Bedrock packets for what commands do: chat feedback, titles, scoreboards and boss bars
//! (the command list: `cmdlist`).

use super::*;
use crate::bedrock::rules;
use crate::command::live::{Lists, Live};
use crate::command::tree::{Tree, tree};
use crate::game::{ClientAsk, SbRequest};
use crate::game::command_out::{BossOp, CmdEvent, TitleKind};
use crate::nbt::{Compound, Tag};
use crate::text::Text;

const SET_SPAWN_POSITION: u32 = 43;
const BOSS_EVENT: u32 = 74;
/// What a `BOSS_EVENT` does.
const BOSS_SHOW: u8 = 0;
const BOSS_HIDE: u8 = 2;
const BOSS_PROGRESS: u8 = 4;
const BOSS_TITLE: u8 = 5;
const AVAILABLE_COMMANDS: u32 = 76;
const SET_TITLE: u32 = 88;
const REMOVE_OBJECTIVE: u32 = 106;
const SET_DISPLAY_OBJECTIVE: u32 = 107;
const SET_SCORE: u32 = 108;
/// The display slot under players' names.
const BELOW_NAME: &str = "belowname";
/// The actor data that holds the text shown there.
const KEY_SCORE: u32 = 84;
const UPDATE_SOFT_ENUM: u32 = 114;
const UPDATE_PLAYER_GAME_TYPE: u32 = 151;
/// A generic level event.
const SONIC_EXPLOSION: i32 = 2039;

/// A normal random number (mean 0, deviation 1), like Java's `nextGaussian`.
fn gaussian() -> f32 {
    let (u, v) = (fastrand::f32().max(f32::MIN_POSITIVE), fastrand::f32());
    (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
}

/// A colour for a particle's formulas, as Mojang's server writes what a script sets with
/// `MolangVariableMap.setColorRGBA` (BDS 1.26.71).
fn molang_colour(variable: &str, [r, g, b]: [f32; 3]) -> String {
    let parts = [(".r", r), (".g", g), (".b", b), (".a", 1.0)].map(|(name, v)| serde_json::json!({ "name": name, "value": { "type": "float", "value": v } }));
    let all = serde_json::json!([{ "name": format!("variable.{variable}"), "value": { "type": "member_array", "value": parts } }]);
    format!("{all}\n")
}

/// Bedrock's "rebecca purple", the wither's; Java has no bar of that colour, so the view keeps
/// it as a number of its own.
const WITHER_PURPLE: u8 = 0x80;

/// Java boss bar colours (white is 6) to Bedrock's (white is 7, 6 is rebecca purple).
fn boss_color(c: u8) -> u8 {
    match c {
        WITHER_PURPLE => 6,
        6 => 7,
        c => c.min(7),
    }
}

/// What to send a client that shows the bar `old` so that it shows `new`.
fn bar_events(old: Option<&(Uuid, Bar)>, new: Option<&(Uuid, Bar)>) -> Vec<(u8, Bar)> {
    let look = |b: &Bar| (b.color, b.style);
    // (That a client reads a raid's title in its own words is known of `BOSS_SHOW` alone, the
    // only one Mojang's server sends for it.)
    let another_title = |o: &Bar, n: &Bar| o.name != n.name && (n.name == "raid.name" || n.name.starts_with("%raid."));
    match (old, new) {
        (Some((u, o)), Some((v, n))) if u == v && look(o) == look(n) && !another_title(o, n) => {
            let mut out = Vec::new();
            if o.name != n.name {
                out.push((BOSS_TITLE, n.clone()));
            }
            if o.progress != n.progress {
                out.push((BOSS_PROGRESS, n.clone()));
            }
            out
        }
        _ => old.map(|_| (BOSS_HIDE, Bar::default())).into_iter().chain(new.map(|(_, n)| (BOSS_SHOW, n.clone()))).collect(),
    }
}

#[derive(Default)]
pub(super) struct CmdView {
    /// Set by a kick: the connection closes once the disconnect packet is out.
    pub kicked: bool,
    /// Objectives the client knows: name to display name.
    objectives: HashMap<String, String>,
    /// Bedrock display slot to the objective shown there.
    slots: HashMap<&'static str, String>,
    /// (objective, holder) to the score.
    scores: HashMap<(String, String), Entry>,
    /// The players in the client's player list, by name (scores name their holders).
    players: HashMap<String, i32>,
    next_entry: i64,
    /// Boss bars in the order they were added; Bedrock shows one, the newest.
    bars: Vec<(Uuid, Bar)>,
    shown_bar: Option<(Uuid, Bar)>,
    /// The player's operator level (0 to 4), as the game last told it.
    op_level: u8,
    /// The names of this world that commands take, and those lists the client was told of.
    lists: Arc<Lists>,
    listed: Vec<Live>,
}

/// A score: its line in the places its objective is shown.
struct Entry {
    id: i64,
    value: i32,
    text: String,
    /// What the client has been told: the score, and the player the line stands for (or none:
    /// it is just the text).
    sent: Option<(i32, Option<i32>)>,
}

impl CmdView {
    /// What Bedrock is told about the player's rights: the player permission level, the
    /// command permission level and the abilities on top of the game mode's. Operators
    /// who may use cheats and command blocks (level 2 and up) are "operator" there, with
    /// operator commands; everyone else is a "member" with normal commands.
    pub fn permissions(&self) -> (u8, u8, u32) {
        rank(self.op_level >= 2)
    }
}

/// The levels an operator's or a member's abilities carry, and what an operator may do besides.
pub fn rank(op: bool) -> (u8, u8, u32) {
    if op { (2, 1, ABILITY_OPERATOR) } else { (1, 0, 0) }
}

#[derive(Clone, Default)]
struct Bar {
    name: String,
    progress: f32,
    color: u8,
    style: u8,
}

/// A boss bar's title: a raid's and an unnamed boss's in the game's own words, which each
/// client reads in its own language, any other as text.
fn bar_title(name: &Text) -> String {
    let boss = || match name.0.as_compound()?.str("translate")? {
        "entity.minecraft.wither" => Some("entity.wither.name".to_string()),
        "entity.minecraft.ender_dragon" => Some("entity.ender_dragon.name".to_string()),
        _ => None,
    };
    raid_title(name).or_else(boss).unwrap_or_else(|| name.to_bedrock())
}

/// A raid's title as Mojang's server writes it, which each client reads in its own
/// language: the raid alone, with the raiders left, or how it ended.
fn raid_title(name: &Text) -> Option<String> {
    let c = name.0.as_compound()?;
    let end = match c.str("translate")? {
        "event.minecraft.raid" => {
            let left = c.list("extra").unwrap_or_default().iter().find_map(|t| {
                let t = t.as_compound()?;
                t.list("with").filter(|_| t.str("translate") == Some("event.minecraft.raid.raiders_remaining"))?.first()?.as_i64()
            });
            match left {
                Some(n) => format!("progress {n}"),
                None => return Some("raid.name".into()),
            }
        }
        "event.minecraft.raid.victory.full" => "victory".into(),
        "event.minecraft.raid.defeat.full" => "defeat".into(),
        _ => return None,
    };
    Some(format!("%raid.name - %raid.{end}"))
}

/// `TextPacket`'s types: chat as it is, and the popup of tips.
pub(super) const TEXT_RAW: u8 = 0;
const TEXT_TIP: u8 = 5;
/// How many bytes a message has at most.
const LONGEST_TEXT: usize = 65_536;

/// As much of a message as the game takes. (An empty one it refuses.)
fn taken(msg: &str) -> &str {
    if msg.is_empty() { " " } else { &msg[..msg.floor_char_boundary(LONGEST_TEXT)] }
}

impl Conn {
    pub(super) fn message_event(&mut self, text: &Text, overlay: bool) {
        let mut msg = text.to_bedrock();
        if msg.is_empty() {
            msg.push(' '); // the client refuses an empty message
        }
        // The look's pack takes the tip's place on the screen for the attack indicator; Java
        // shows both kinds of text over the hotbar anyway.
        if overlay && self.java_look {
            self.title(4, &msg, [-1; 3]);
            return;
        }
        self.typed_text(if overlay { TEXT_TIP } else { TEXT_RAW }, &msg);
    }

    /// Java's attack indicator, drawn by the look's pack out of a tip text.
    pub(super) fn attack_meter(&mut self, meter: crate::game::combat::Meter) {
        let hotbar = self.sword_place.is_beside_hotbar(self.no_crosshair, self.hotbar_side_taken);
        self.typed_text(TEXT_TIP, &crate::looks::bedrock::sword_text(meter, hotbar));
    }

    /// Tell the game that this client draws pictures.
    pub(super) fn tell_pictures(&mut self) {
        if self.titles.on {
            self.game.send(ToGame::HasPack { id: self.id });
        }
    }

    /// Tell the game that this client has Java's look.
    pub(super) fn tell_look(&mut self) {
        if self.java_look {
            self.game.send(ToGame::HasLook { id: self.id });
        }
    }

    pub(super) fn typed_text(&mut self, kind: u8, msg: &str) {
        self.send(TEXT, |b| {
            b.bool(false);
            b.u8(0); // category: message only
            b.u8(kind);
            b.str(taken(msg));
            b.str(""); // xuid
            b.str(""); // platform chat id
            b.bool(false); // filtered message
        });
    }

    pub(super) fn rule_changed(&mut self, name: &str, value: rules::Rule) {
        self.send(GAME_RULES_CHANGED, |b| rules::put(b, &[(name, value)]));
    }

    /// Somebody became an operator or is none any more (or stays what they are, as the answer to
    /// an ask that was refused).
    fn ranked(&mut self, id: i32, op: bool) {
        if id == self.id {
            return self.send_abilities();
        }
        let Some(p) = self.others.get_mut(&id) else { return };
        p.op = op;
        let values = ability_values(p.gamemode);
        let (player, command, extra) = rank(op);
        self.send(UPDATE_ABILITIES, |b| {
            b.i64_le(id as i64);
            b.u8(player);
            b.u8(command);
            b.uvar(1);
            b.u16_le(1); // base layer
            b.u32_le(ABILITY_ALL);
            b.u32_le(values | extra);
            b.f32_le(0.05);
            b.f32_le(1.0);
            b.f32_le(0.1);
        });
    }

    /// The settings screen and the list of players in the pause menu, where an operator changes
    /// game rules, the difficulty, game modes and who else is an operator. (For others the
    /// screen is greyed out; whoever asks all the same hears how things are.)
    pub(super) fn settings_screen(&mut self, packet: u32, r: &mut Reader) -> DResult<()> {
        let ask = match packet {
            SETTINGS_COMMAND => {
                let line = r.str(32767)?.trim().trim_start_matches('/');
                if self.view.op_level < 2 {
                    return Ok(());
                }
                let mut words = line.split_ascii_whitespace();
                let (Some("gamerule"), Some(name), Some(wish)) = (words.next(), words.next(), words.next()) else {
                    if !line.is_empty() {
                        self.game.send(ToGame::Command { id: self.id, line: line.to_string(), signed: None });
                    }
                    return Ok(());
                };
                let Some(rule) = rules::asked(name, wish) else {
                    // The switch goes back.
                    if let Some((name, value)) = rules::fixed(name) {
                        self.rule_changed(name, value);
                    }
                    return Ok(());
                };
                ClientAsk::SetRules(vec![rule])
            }
            SET_DIFFICULTY => match r.uvar()? {
                d @ 0..=3 => ClientAsk::Difficulty(d as u8),
                _ => return Ok(()),
            },
            SET_DEFAULT_GAME_TYPE => match self.java_mode(r.zz32()?) {
                Some(g) => ClientAsk::DefaultGameMode(g),
                None => return Ok(()),
            },
            SET_PLAYER_GAME_TYPE => match self.java_mode(r.zz32()?) {
                Some(g) => ClientAsk::GameMode(g),
                None => return Ok(()),
            },
            // Of the ranks Java only knows the operator; visitors stay members.
            _ => {
                let who = r.i64_le()?;
                ClientAsk::Operator { who: who as i32, op: r.zz32()? == 2 }
            }
        };
        self.game.send(ToGame::Ask { id: self.id, ask });
        Ok(())
    }

    /// A game mode of Bedrock's as Java's.
    fn java_mode(&self, bedrock: i32) -> Option<u8> {
        match bedrock {
            0..=2 => Some(bedrock as u8),
            5 => Some(self.default_gamemode),
            6 => Some(3),
            _ => None,
        }
    }

    pub(super) fn commands_event(&mut self, level: u8, t: Option<&Tree>, lists: Option<&Arc<Lists>>) {
        let lists = lists.cloned().unwrap_or_default();
        let (body, listed) = super::cmdlist::available_commands(t.unwrap_or_else(|| tree()), level, &lists);
        self.send(AVAILABLE_COMMANDS, |b| b.bytes(&body));
        (self.view.lists, self.view.listed) = (lists, listed);
        // `/op` and `/deop` change what the client may do (the command block screen, the
        // operator entries of its menus): its abilities carry the permission levels.
        let before = self.view.permissions();
        self.view.op_level = level;
        if self.view.permissions() != before && matches!(self.stage, Stage::Spawning | Stage::Playing) {
            self.send_abilities();
        }
    }

    /// Some of the names commands take are others now: tell the client those lists again.
    pub(super) fn command_lists(&mut self, lists: &Arc<Lists>) {
        let old = std::mem::replace(&mut self.view.lists, lists.clone());
        for list in self.view.listed.clone() {
            if old.get(list) != lists.get(list) {
                let body = super::cmdlist::update_list(list, lists.get(list));
                self.send(UPDATE_SOFT_ENUM, |b| b.bytes(&body));
            }
        }
    }

    pub(super) fn kick_event(&mut self, reason: &Text) {
        let msg = reason.to_bedrock();
        self.send(DISCONNECT, |b| {
            b.zz32(0);
            b.uvar(0); // the message follows
            b.str(&msg);
            b.str("");
        });
        self.link.unthrottle();
        self.view.kicked = true;
    }

    /// What a live update must take off the client again: the objectives on display and
    /// whether a boss bar shows.
    pub(super) fn shown_by_commands(&self) -> (Vec<String>, bool) {
        let mut objectives: Vec<String> = self.view.slots.values().cloned().collect();
        objectives.sort();
        objectives.dedup();
        (objectives, self.view.shown_bar.is_some())
    }

    /// Take those off a client that carried on from another server process.
    pub(super) fn forget_commands(&mut self, objectives: &[String], boss: bool) {
        for name in objectives {
            self.send(REMOVE_OBJECTIVE, |b| b.str(name));
        }
        if boss {
            self.view.shown_bar = Some((Uuid::nil(), Bar::default()));
            self.show_bar();
        }
    }

    /// Runs after every turn of the connection's loop: a picture that is due goes out, as a
    /// title only the pictures' pack understands.
    pub(super) fn pictures_turn(&mut self) {
        let now = Instant::now();
        if self.pictures_deadline().is_none_or(|due| due > now) {
            return;
        }
        // (A picture may be a hundred kilobytes, and another may be shown ten times a second.)
        if !self.room_for_picture() {
            return self.titles.hold(now + Duration::from_millis(50));
        }
        if let Some((subtitle, title)) = self.titles.next(now) {
            if let Some(times) = self.titles.picture() {
                self.title(5, "", times);
            }
            if let Some(subtitle) = subtitle {
                self.title(3, &subtitle, [-1; 3]);
            }
            self.title(2, &title, [-1; 3]);
        }
    }

    /// When the next one is due.
    pub(super) fn pictures_deadline(&self) -> Option<Instant> {
        self.titles.deadline().filter(|_| self.stage == Stage::Playing)
    }

    /// A real title or subtitle comes next, of `/title` or `/titleraw` (without a text here): its
    /// times go ahead of it, and what plugins show makes room. False when it stands beside that
    /// instead, and is not to be sent.
    pub(super) fn before_title(&mut self, kind: &TitleKind, text: Option<&str>) -> bool {
        let before = self.titles.before(kind, text, Instant::now());
        if let Some(times) = before.times {
            self.title(5, "", times);
        }
        if let Some(subtitle) = before.subtitle {
            self.title(3, &subtitle, [-1; 3]);
        }
        !before.kept
    }

    /// `times`: fade in, stay and fade out in ticks (-1: left as they are).
    pub(super) fn title(&mut self, action: i32, text: &str, times: [i32; 3]) {
        self.send(SET_TITLE, |b| {
            b.zz32(action);
            b.str(text);
            for t in times {
                b.zz32(t);
            }
            b.str(""); // xuid
            b.str(""); // platform online id
            b.str(""); // filtered message
        });
    }

    fn display_objective(&mut self, slot: &'static str, name: &str) {
        let display = self.view.objectives.get(name).cloned().unwrap_or_else(|| name.to_string());
        self.send(SET_DISPLAY_OBJECTIVE, |b| {
            b.str(slot);
            b.str(name);
            b.str(&display);
            b.str("dummy");
            b.zz32(1); // descending, like Java's sidebar
        });
        self.sync_scores(name, None);
        if slot == BELOW_NAME {
            self.below_names(name);
        }
    }

    /// The player a line stands for on the client, which then shows the player's own name. In
    /// the player list a score is found by its player, not by its text; elsewhere a text of
    /// its own (`/scoreboard players display name`) wins.
    fn score_player(&self, objective: &str, holder: &str, text: &str) -> Option<i32> {
        let listed = self.view.slots.get("list").is_some_and(|o| o == objective);
        self.view.players.get(holder).copied().filter(|_| listed || text == holder)
    }

    /// Tells the client what it does not know yet of an objective's scores (or of one
    /// holder's). A line keeps the player or text it came with, so one that stands for
    /// something else now is a new line and the old one is removed.
    fn sync_scores(&mut self, objective: &str, holder: Option<&str>) {
        if !self.is_displayed(objective) {
            return;
        }
        let mut keys: Vec<(String, String)> = match holder {
            Some(h) => vec![(objective.to_string(), h.to_string())],
            None => self.view.scores.keys().filter(|(o, _)| o == objective).cloned().collect(),
        };
        keys.sort_unstable();
        let (mut gone, mut new) = (Vec::new(), Vec::new());
        for key in keys {
            let Some(e) = self.view.scores.get(&key) else { continue };
            let player = self.score_player(objective, &key.1, &e.text);
            let now = Some((e.value, player));
            if e.sent == now {
                continue;
            }
            let moved = e.sent.is_some_and(|(_, p)| p != player);
            if moved {
                gone.push(e.id);
                self.view.next_entry += 1;
            }
            let next = self.view.next_entry;
            let Some(e) = self.view.scores.get_mut(&key) else { continue };
            if moved {
                e.id = next;
            }
            e.sent = now;
            new.push((e.id, e.value, player, e.text.clone()));
        }
        self.remove_scores(&gone);
        self.set_scores(objective, &new);
    }

    fn set_scores(&mut self, objective: &str, entries: &[(i64, i32, Option<i32>, String)]) {
        if entries.is_empty() {
            return;
        }
        self.send(SET_SCORE, |b| {
            b.uvar(entries.len() as u32);
            for (id, value, player, text) in entries {
                let kind = if player.is_some() { (1, "changeplayer") } else { (3, "changefakeplayer") };
                b.uvar(kind.0);
                b.str(kind.1);
                b.zz64(*id);
                b.str(objective);
                b.i32_le(*value);
                match player {
                    Some(p) => b.zz64(*p as i64),
                    None => b.str(text),
                }
            }
        });
    }

    /// A player came into the client's player list: scores in its name now stand for it.
    pub(super) fn score_holder_joined(&mut self, name: &str, id: i32) {
        if self.view.players.insert(name.to_string(), id) != Some(id) {
            self.sync_holder(name);
        }
    }

    pub(super) fn score_holder_left(&mut self, id: i32) {
        let names: Vec<String> = self.view.players.iter().filter(|(_, p)| **p == id).map(|(n, _)| n.clone()).collect();
        for name in names {
            self.view.players.remove(&name);
            self.sync_holder(&name);
        }
    }

    fn sync_holder(&mut self, name: &str) {
        let mut shown: Vec<String> = self.view.slots.values().cloned().collect();
        shown.sort_unstable();
        shown.dedup();
        for o in shown {
            self.sync_scores(&o, Some(name));
        }
    }

    /// What stands under a player's name: the score of the objective shown there. Bedrock's
    /// client reads it from the player's body, not from the objective.
    fn below_name(&self, name: &str) -> String {
        let Some(o) = self.view.slots.get(BELOW_NAME) else { return String::new() };
        let Some(e) = self.view.scores.get(&(o.clone(), name.to_string())) else { return String::new() };
        format!("{} {}", e.value, self.view.objectives.get(o).map_or(o.as_str(), |d| d.as_str()))
    }

    /// Writes it on the body of the player of this name, if the client has it. `new`: the body
    /// just came and has nothing there yet.
    pub(super) fn tell_below_name(&mut self, name: &str, new: bool) {
        let Some(&id) = self.view.players.get(name) else { return };
        let text = self.below_name(name);
        if self.stage != Stage::Playing || !(id == self.id || self.others.contains_key(&id)) || (new && text.is_empty()) {
            return;
        }
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(1);
            meta(b, KEY_SCORE, META_T_STRING);
            b.str(&text);
            b.uvar(0); // entity properties: ints
            b.uvar(0); // floats
            b.uvar64(0); // tick
        });
    }

    /// The same for everyone with a score in this objective.
    fn below_names(&mut self, objective: &str) {
        let mut holders: Vec<String> = self.view.scores.keys().filter(|(o, _)| o == objective).map(|(_, h)| h.clone()).collect();
        holders.sort_unstable();
        for h in holders {
            self.tell_below_name(&h, false);
        }
    }

    fn is_below_name(&self, objective: &str) -> bool {
        self.view.slots.get(BELOW_NAME).is_some_and(|o| o == objective)
    }

    fn remove_scores(&mut self, ids: &[i64]) {
        if ids.is_empty() {
            return;
        }
        self.send(SET_SCORE, |b| {
            b.uvar(ids.len() as u32);
            for id in ids {
                b.uvar(0);
                b.str("remove");
                b.zz64(*id);
                b.bool(false); // no objective name
            }
        });
    }

    fn is_displayed(&self, objective: &str) -> bool {
        self.view.slots.values().any(|o| o == objective)
    }

    /// Takes an objective off the client and puts it back in the slots it still holds.
    fn redisplay(&mut self, objective: &str) {
        self.send(REMOVE_OBJECTIVE, |b| b.str(objective));
        for (_, e) in self.view.scores.iter_mut().filter(|((o, _), _)| o == objective) {
            e.sent = None;
        }
        let slots: Vec<&'static str> = self.view.slots.iter().filter(|(_, o)| *o == objective).map(|(s, _)| *s).collect();
        for s in slots {
            self.display_objective(s, objective);
        }
    }

    /// Bedrock has room for one bar, the newest. The game takes no second `BOSS_SHOW` while a
    /// bar is up: that one is told what changed, or goes before another comes.
    fn show_bar(&mut self) {
        let old = self.view.shown_bar.take();
        let new = self.view.bars.last().cloned();
        for (event, bar) in bar_events(old.as_ref(), new.as_ref()) {
            let id = self.id as i64;
            self.send(BOSS_EVENT, |b| {
                b.zz64(id);
                b.u8(event);
                b.str(&bar.name);
                b.str("");
                b.f32_le(bar.progress);
                b.u8(boss_color(bar.color));
                b.u8(bar.style);
            });
        }
        self.view.shown_bar = new;
    }

    /// Show the command block editor: Bedrock fills it from the block's actor data, then
    /// opens it as a container of type 16 at the block. Only the player who may edit the
    /// block is told its command (chunks carry no command block actors).
    fn open_command_block(&mut self, pos: [i32; 3], state: u16, data: &Compound) {
        if !self.loaded.contains(&ChunkPos::of_block(pos[0], pos[2])) {
            return;
        }
        let actor = command_block_actor(pos, state, data);
        self.send(BLOCK_ACTOR_DATA, |b| {
            b.block_pos(pos[0], pos[1], pos[2]);
            crate::nbt::write_bedrock_network(&actor, b);
        });
        self.send(CONTAINER_OPEN, |b| {
            b.u8(COMMAND_BLOCK_WINDOW);
            b.u8(CONTAINER_COMMAND_BLOCK);
            b.block_pos(pos[0], pos[1], pos[2]);
            b.zz64(-1);
        });
    }

    /// Show the structure block (container type 14) or jigsaw (32) editor: Bedrock fills it
    /// from the block actor every client already has.
    fn open_structure_editor(&mut self, pos: [i32; 3], jigsaw: bool) {
        if !self.loaded.contains(&ChunkPos::of_block(pos[0], pos[2])) {
            return;
        }
        self.send(CONTAINER_OPEN, |b| {
            b.u8(COMMAND_BLOCK_WINDOW);
            b.u8(if jigsaw { CONTAINER_JIGSAW_EDITOR } else { CONTAINER_STRUCTURE_EDITOR });
            b.block_pos(pos[0], pos[1], pos[2]);
            b.zz64(-1);
        });
    }

    /// `StructureTemplateDataRequest`: the structure block screen asks for a structure: the
    /// one saved under a name (3; its Load button needs the answer), or to write a file, what
    /// is in the box now (1, from the Save mode) or the saved one (2, from the Load mode; 4 is
    /// asked as a file is imported).
    /// Operators only: everyone else's screen never opens.
    pub(super) fn structure_template_request(&mut self, r: &mut Reader) -> DResult<()> {
        let name = r.str(32767)?.to_string();
        let pos = [r.zz32()?, r.zz32()?, r.zz32()?];
        let (ignore_entities, size, offset, ..) = structure_settings(r)?;
        let kind = r.u8()?;
        if kind == 1 {
            self.game.send(ToGame::ExportStructure { id: self.id, pos, name, offset, size, entities: !ignore_entities });
            return Ok(());
        }
        let found = if self.view.op_level >= 2 { crate::world::worldgen::structure::template::find(&name) } else { None };
        // (Where it was saved is not kept: Java's structures do not say.)
        self.structure_answer(&name, found.map(|t| (t, [0; 3])), [1, 1, 1, 2, 3][kind.min(4) as usize]);
        Ok(())
    }

    /// `StructureTemplateDataResponse`: the structure and its lowest corner, or that there is
    /// none; `kind` 1 answers an export, 2 the question for a saved one.
    fn structure_answer(&mut self, name: &str, found: Option<(std::sync::Arc<crate::world::worldgen::structure::template::Template>, [i32; 3])>, kind: u8) {
        self.send(STRUCTURE_TEMPLATE_DATA_RESPONSE, |b| {
            b.str(name);
            b.bool(found.is_some());
            if let Some((t, origin)) = &found {
                crate::nbt::write_bedrock_network(&crate::bedrock::structure::structure(t, *origin), b);
            }
            b.u8(kind);
        });
    }

    /// A particle effect named by its id.
    pub(super) fn spark(&mut self, name: &str, at: [f32; 3]) {
        self.spark_told(name, at, None);
    }

    /// The same with variables for its formulas (`molang_colour`).
    fn spark_told(&mut self, name: &str, at: [f32; 3], variables: Option<&str>) {
        let dim = self.dim.bedrock_id();
        self.send(SPAWN_PARTICLE_EFFECT, |b| {
            b.u8(dim as u8);
            b.zz64(-1);
            for v in at {
                b.f32_le(v);
            }
            b.str(name);
            b.bool(variables.is_some());
            if let Some(said) = variables {
                b.str(said);
            }
        });
    }

    /// The sound the pack with Java's look has for this one of Java's.
    pub(super) fn blow_sound(&self, java: &str) -> Option<String> {
        if self.java_look && self.look_parts.sounds { crate::looks::bedrock::sounds::sound(java) } else { None }
    }

    pub(super) fn cmd_event(&mut self, ev: &CmdEvent) {
        match ev {
            CmdEvent::Title { kind, text } => {
                let action = match kind {
                    TitleKind::Title => 2,
                    TitleKind::Subtitle => 3,
                    TitleKind::ActionBar => 4,
                };
                let text = text.to_bedrock();
                if self.before_title(kind, Some(&text)) {
                    self.title(action, &text, [-1; 3]);
                }
            }
            CmdEvent::TitleTimes { fade_in, stay, fade_out } => {
                let times = self.titles.times([*fade_in, *stay, *fade_out]);
                self.title(5, "", times);
            }
            CmdEvent::ClearTitle { reset } => {
                self.titles.clear(*reset, Instant::now());
                self.title(if *reset { 1 } else { 0 }, "", [-1; 3]);
            }
            CmdEvent::ForBedrock(what) => self.own_command(what),
            CmdEvent::Pictures(list) => {
                // (For good: the indicator does not jump about with every sign that comes and goes.)
                self.hotbar_side_taken |= list.iter().any(|p| matches!(p.corner, crate::plugin::ScreenCorner::BesideHotbar));
                self.titles.show(list, Instant::now());
            }
            CmdEvent::FullPicture(p) => self.titles.show_full(p.as_deref(), Instant::now()),
            CmdEvent::Scene(told) => self.scene(told),
            CmdEvent::Fade(f) => self.fade(f),
            // A sound named by its Java id (`/playsound`, plugins), under Bedrock's name for
            // it. Bedrock has no sound categories.
            CmdEvent::Sound { id, pos, volume, pitch, .. } | CmdEvent::SoundFrom { id, pos, volume, pitch, .. } => {
                if let Some(name) = self.blow_sound(id) {
                    return self.play_sound(&name, pos.map(|v| v as f32), *volume, *pitch);
                }
                let (name, pitch_by, volume_by) = crate::bedrock::sounds::bedrock(id);
                self.play_sound(name, pos.map(|v| v as f32), *volume * volume_by, *pitch * pitch_by);
            }
            CmdEvent::StopSound { id, .. } => {
                let name = id.as_deref().map(|s| self.blow_sound(s).unwrap_or_else(|| crate::bedrock::sounds::bedrock(s).0.to_string()));
                self.stop_sound(name.as_deref());
            }
            CmdEvent::PlayerGameMode { id, gamemode, .. } => {
                if *id != self.id {
                    let gm = game_type(*gamemode);
                    self.send(UPDATE_PLAYER_GAME_TYPE, |b| {
                        b.zz32(gm);
                        b.zz64(*id as i64);
                        b.uvar64(0);
                    });
                }
            }
            CmdEvent::Transfer { host, port } => self.transfer(host, *port as u16),
            CmdEvent::GameRule { rule, value } => {
                // (How the day runs comes with the time: `Event::Time`.)
                if let Some((name, value)) = rules::changed(rule, *value).filter(|r| r.0 != rules::DAY) {
                    self.rule_changed(name, value);
                }
            }
            CmdEvent::DefaultGameMode(g) => {
                self.default_gamemode = *g;
                self.send(SET_DEFAULT_GAME_TYPE, |b| b.zz32(game_type(*g)));
            }
            CmdEvent::Rank { id, op } => self.ranked(*id, *op),
            CmdEvent::Difficulty { difficulty, .. } => self.send(SET_DIFFICULTY, |b| b.uvar(*difficulty as u32)),
            // (Only Java clients ask, or have a warning for it.)
            CmdEvent::RuleValues(_) | CmdEvent::QueriedData { .. } | CmdEvent::LowDiskSpace => {}
            CmdEvent::NoRespawnBlock => self.message_event(&Text::key("block.minecraft.spawn.not_valid"), false),
            CmdEvent::TickingState { .. } | CmdEvent::TickingStep(_) | CmdEvent::Camera(_) | CmdEvent::TestHighlight { .. } | CmdEvent::TestInstanceStatus { .. } | CmdEvent::Advancements { .. } | CmdEvent::AdvancementTab(_) => {}
            CmdEvent::CommandBlock { pos, state, data } => self.open_command_block(*pos, *state, data),
            CmdEvent::StructureEditor { pos, jigsaw } => self.open_structure_editor(*pos, *jigsaw),
            CmdEvent::StructureExport { name, made } => self.structure_answer(name, made.clone(), 1),
            // Java dialogs have no Bedrock screen yet.
            // Bedrock has no dialogs or post-processing shaders.
            // (Dialogs come as forms: game/sim/dialogs.rs.)
            CmdEvent::ShowDialog(_) | CmdEvent::ClearDialog | CmdEvent::PostEffects(_) => {}
            CmdEvent::Waypoints { batch, picks } => self.waypoints(batch, picks),
            // Bedrock's Animate only has the plain arm swing.
            CmdEvent::SwingArm { id, hand, .. } => {
                if *id == self.id || self.others.contains_key(id) || self.mobs.contains_key(id) {
                    let (id, hand) = (*id, *hand);
                    self.send(ANIMATE, |b| {
                        b.u8(1); // swing arm
                        b.uvar64(id as u64);
                        b.f32_le(0.0);
                        b.bool(false); // no swing source
                        b.u8(hand);
                    });
                }
            }
            // Bedrock has no biome-only packet: the chunk is sent again.
            CmdEvent::ChunkBiomes(list) => {
                let mine: Vec<crate::world::ChunkPos> = list.iter().map(|(p, _)| *p).filter(|p| self.loaded.contains(p) || self.keep.is_coming(p)).collect();
                if !mine.is_empty() {
                    // (Those that are not ready yet follow, as chunks the client lacks.)
                    mine.iter().for_each(|p| _ = self.chunk_again(p));
                    self.send_chunks(&mine);
                }
            }
            // Bedrock has no spectator camera: the player is moved along instead.
            CmdEvent::ViewPos(pos) => {
                self.pos = *pos;
                self.put_again(*pos);
                self.update_chunks();
            }
            CmdEvent::Particle { particle, force, pos, delta, speed, count } => {
                let own = if self.java_look { crate::looks::bedrock::particle(particle.ty) } else { None };
                let name = own.unwrap_or(particle.bedrock);
                if name.is_empty() {
                    return;
                }
                // BDS 1.26.71 sends a warden's sonic boom as level events.
                if particle.bedrock == "minecraft:sonic_explosion" {
                    let mut at = Compound::new();
                    for (k, v) in ["x", "y", "z"].into_iter().zip(pos) {
                        at.insert(k, Tag::Float(*v as f32));
                    }
                    let mut nbt = Vec::new();
                    crate::nbt::write_bedrock_network(&at, &mut nbt);
                    self.send(LEVEL_EVENT_GENERIC, |b| {
                        b.zz32(SONIC_EXPLOSION);
                        // The compound's entries without its own header.
                        b.bytes(&nbt[2..]);
                    });
                    return;
                }
                // Bedrock spawns one effect per packet: spread them here, at most 64 (fewer
                // on a device that is tuned down, unless the command forces them).
                let n = (*count).clamp(1, 64);
                let n = if *force { n } else { self.tune.tuner.particle_count(n) };
                // A crumb of an item is particle 14 with its id above; a splinter of a block
                // flies off the top of one that is hit, half a block over its middle.
                let crumbs = if name == crate::game::particle::CRUMBS { particle.crumbs_of() } else { None };
                let crumb = crumbs.map(|of| match of {
                    crate::game::particle::Of::Item(id) => (2009, 14 | (super::super::item::ids(&ItemStack::new(id, 1)).0 as i32) << 16, 0.0),
                    crate::game::particle::Of::Block(state) => (LEVEL_EVENT_PARTICLE_PUNCH_BLOCK_DOWN + 1, data::java_to_bedrock().get(state as usize).copied().unwrap_or(0) as i32, 0.5),
                });
                for _ in 0..n {
                    let mut p = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
                    if *count > 0 {
                        for (a, d) in p.iter_mut().zip(delta) {
                            *a += gaussian() * d;
                        }
                    }
                    let Some((event, data, below)) = crumb else {
                        let along_x = speed * if *count == 0 { delta[0] } else { gaussian() };
                        match particle.coloured(along_x) {
                            Some(c) => self.spark_told(c.bedrock, p, Some(&molang_colour(c.variable, c.rgb))),
                            None => self.spark(name, p),
                        }
                        continue;
                    };
                    self.send(LEVEL_EVENT, |b| {
                        b.zz32(event);
                        b.vec3(p[0], p[1] - below, p[2]);
                        b.zz32(data);
                    });
                }
            }
            CmdEvent::Burst(burst) => {
                // (A plugin's own: the pack's formulas do the rest.)
                let n = burst.count.clamp(1, crate::plugin::sparks::MOST);
                let n = if burst.force { n } else { self.tune.tuner.particle_count(n) };
                let dim = self.dim.bedrock_id();
                self.send(SPAWN_PARTICLE_EFFECT, |b| {
                    b.u8(dim as u8);
                    b.zz64(-1);
                    burst.pos.iter().for_each(|v| b.f32_le(*v as f32));
                    b.str(&burst.id);
                    b.bool(true);
                    b.str(&burst.for_bedrock(n));
                });
            }
            CmdEvent::Drifting { count: ..=1, .. } => {}
            CmdEvent::Drifting { particle, pos, spread, count, .. } => {
                self.cmd_event(&CmdEvent::Particle { particle: particle.clone(), force: false, pos: *pos, delta: *spread, speed: 0.0, count: *count });
            }
            CmdEvent::Compass(to) => {
                self.own_compass = *to;
                self.cmd_event(&CmdEvent::WorldSpawn(self.world.spawn_point()));
            }
            CmdEvent::WorldSpawn(at) => {
                let crate::world::SpawnPoint { pos, dim, .. } = self.own_compass.unwrap_or(*at);
                self.send(SET_SPAWN_POSITION, |b| {
                    b.zz32(1); // world spawn
                    b.zz32(pos[0]);
                    b.zz32(pos[1]);
                    b.zz32(pos[2]);
                    b.zz32(dim.bedrock_id());
                    b.zz32(pos[0]);
                    b.zz32(pos[1]);
                    b.zz32(pos[2]);
                });
            }
            CmdEvent::Objective { name, method, display, .. } => {
                if *method == 1 {
                    let below = self.is_below_name(name);
                    self.view.objectives.remove(name);
                    self.view.slots.retain(|_, o| o != name);
                    if below {
                        self.below_names(name);
                    }
                    self.view.scores.retain(|(o, _), _| o != name);
                    self.send(REMOVE_OBJECTIVE, |b| b.str(name));
                } else {
                    let old = self.view.objectives.insert(name.clone(), display.to_bedrock());
                    if old.is_some() && self.is_displayed(name) {
                        self.redisplay(name);
                    }
                }
            }
            CmdEvent::DisplayObjective { slot, name } => {
                let bslot = match slot {
                    0 => "list",
                    1 => "sidebar",
                    2 => BELOW_NAME,
                    _ => return, // Bedrock has no team-coloured sidebars
                };
                if let Some(old) = self.view.slots.remove(bslot) {
                    if old == *name {
                        self.view.slots.insert(bslot, old);
                        return;
                    }
                    self.redisplay(&old);
                    if bslot == BELOW_NAME {
                        self.below_names(&old);
                    }
                }
                if !name.is_empty() {
                    self.view.slots.insert(bslot, name.clone());
                    self.display_objective(bslot, name);
                }
            }
            CmdEvent::Score { holder, objective, value, display, .. } => {
                let key = (objective.clone(), holder.clone());
                let mut shown = display.as_ref().map_or_else(|| holder.clone(), |d| d.to_bedrock());
                // Entries that read the same, or read nothing, are told apart by a reset
                // code nobody sees, so that the client cannot take two lines for one.
                while shown.is_empty() || self.view.scores.iter().any(|((o, h), e)| o == objective && h != holder && e.text == shown) {
                    shown.push_str("\u{a7}r");
                }
                // The text of an entry is remembered for when its objective is put on
                // display later. A Bedrock client keeps the text an entry came with, so
                // a line whose text changed is a new entry and the old one is removed.
                let next = self.view.next_entry + 1;
                match self.view.scores.get_mut(&key) {
                    Some(e) if e.text == shown => e.value = *value,
                    e => {
                        let gone = e.filter(|e| e.sent.is_some()).map(|e| e.id);
                        self.view.next_entry = next;
                        self.view.scores.insert(key, Entry { id: next, value: *value, text: shown, sent: None });
                        self.remove_scores(gone.as_slice());
                    }
                }
                self.sync_scores(objective, Some(holder));
                if self.is_below_name(objective) {
                    self.tell_below_name(holder, false);
                }
            }
            CmdEvent::ResetScore { holder, objective } => {
                let mut ids = Vec::new();
                self.view.scores.retain(|(o, h), e| {
                    let hit = h == holder && objective.as_ref().is_none_or(|ob| ob == o);
                    if hit && e.sent.is_some() {
                        ids.push(e.id);
                    }
                    !hit
                });
                self.remove_scores(&ids);
                if self.view.slots.get(BELOW_NAME).is_some_and(|b| objective.as_ref().is_none_or(|o| o == b)) {
                    self.tell_below_name(holder, false);
                }
            }
            // Bedrock has no teams (names keep their plain look).
            CmdEvent::Team { .. } => {}
            CmdEvent::Border(op) => self.border_event(op),
            CmdEvent::BossBar { uuid, op } => {
                match op {
                    BossOp::Add { name, progress, color, style, flags } => {
                        self.view.bars.retain(|(u, _)| u != uuid);
                        // Bedrock's raid bar has no notches.
                        let style = if raid_title(name).is_some() { 0 } else { *style };
                        // The purple that darkens the sky is a wither's, which Bedrock has a
                        // purple of its own for.
                        let color = if *color == 5 && flags & 1 != 0 { WITHER_PURPLE } else { *color };
                        self.view.bars.push((*uuid, Bar { name: bar_title(name), progress: *progress, color, style }));
                    }
                    BossOp::Remove => self.view.bars.retain(|(u, _)| u != uuid),
                    BossOp::Progress(p) => {
                        if let Some((_, b)) = self.view.bars.iter_mut().find(|(u, _)| u == uuid) {
                            b.progress = *p;
                        }
                    }
                    BossOp::Name(n) => {
                        if let Some((_, b)) = self.view.bars.iter_mut().find(|(u, _)| u == uuid) {
                            b.name = bar_title(n);
                        }
                    }
                    BossOp::Style { color, style } => {
                        if let Some((_, b)) = self.view.bars.iter_mut().find(|(u, _)| u == uuid) {
                            b.color = *color;
                            b.style = *style;
                        }
                    }
                    BossOp::Flags(_) => return,
                }
                let top = self.view.bars.last().map(|(u, _)| *u);
                if top == Some(*uuid) || self.view.shown_bar.as_ref().is_some_and(|(u, _)| u == uuid) {
                    self.show_bar();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_neither_empty_nor_too_long() {
        assert_eq!((taken(""), taken("hi")), (" ", "hi"));
        assert_eq!(taken(&"日".repeat(30_000)).len(), 65_535);
    }

    #[test]
    fn a_particles_colour_is_said_as_mojangs_server_does() {
        let said = r#"[{"name":"variable.color","value":{"type":"member_array","value":[{"name":".r","value":{"type":"float","value":1.0}},{"name":".g","value":{"type":"float","value":0.5}},{"name":".b","value":{"type":"float","value":0.25}},{"name":".a","value":{"type":"float","value":1.0}}]}}]"#;
        assert_eq!(molang_colour("color", [1.0, 0.5, 0.25]), format!("{said}\n"));
    }

    #[test]
    fn a_bar_that_is_up_is_never_shown_again() {
        let bar = |id: u128, name: &str, progress: f32, color: u8| (Uuid::from_u128(id), Bar { name: name.into(), progress, color, style: 0 });
        let sent = |old: Option<&(Uuid, Bar)>, new: Option<&(Uuid, Bar)>| bar_events(old, new).into_iter().map(|(e, b)| (e, b.name)).collect::<Vec<_>>();
        let stone = bar(1, "Stone", 0.0, 3);
        assert_eq!(sent(None, Some(&stone)), [(BOSS_SHOW, "Stone".to_string())]);
        assert_eq!(sent(Some(&stone), Some(&stone)), []);
        assert_eq!(sent(Some(&stone), Some(&bar(1, "Dirt", 0.0, 3))), [(BOSS_TITLE, "Dirt".to_string())]);
        assert_eq!(sent(Some(&stone), Some(&bar(1, "Wheat", 0.5, 3))), [(BOSS_TITLE, "Wheat".to_string()), (BOSS_PROGRESS, "Wheat".to_string())]);
        // Another color, or another bar.
        for new in [bar(1, "Cow", 0.0, 2), bar(2, "Wither", 1.0, 3)] {
            assert_eq!(sent(Some(&stone), Some(&new)), [(BOSS_HIDE, String::new()), (BOSS_SHOW, new.1.name.clone())]);
        }
        // A raid's words, which the client has to translate.
        let raid = [("raid.name", 1.0), ("raid.name", 0.4), ("%raid.name - %raid.progress 2", 0.2), ("%raid.name - %raid.victory", 0.0)].map(|(n, p)| bar(3, n, p, 2));
        assert_eq!(sent(Some(&raid[0]), Some(&raid[1])), [(BOSS_PROGRESS, "raid.name".to_string())]);
        for [old, new] in [[1, 2], [2, 3], [2, 0]] {
            assert_eq!(sent(Some(&raid[old]), Some(&raid[new])), [(BOSS_HIDE, String::new()), (BOSS_SHOW, raid[new].1.name.clone())]);
        }
        assert_eq!(sent(Some(&stone), None), [(BOSS_HIDE, String::new())]);
        assert_eq!(sent(None, None), []);
    }

    #[test]
    fn a_raids_bar_is_titled_in_bedrocks_own_words() {
        let raid = || Text::key("event.minecraft.raid");
        assert_eq!(bar_title(&raid()), "raid.name");
        let left = Text::tr_raw("event.minecraft.raid.raiders_remaining", vec![Tag::Int(2)]);
        assert_eq!(bar_title(&raid().append(Text::plain(" - ")).append(left)), "%raid.name - %raid.progress 2");
        assert_eq!(bar_title(&Text::key("event.minecraft.raid.victory.full")), "%raid.name - %raid.victory");
        assert_eq!(bar_title(&Text::key("event.minecraft.raid.defeat.full")), "%raid.name - %raid.defeat");
        assert_eq!(bar_title(&Text::key("entity.minecraft.wither")), "entity.wither.name");
        assert_eq!(bar_title(&Text::plain("Ender Dragon")), "Ender Dragon");
    }

}

/// The window id of the command block editor (the game's own screens use 1 to 99).
const COMMAND_BLOCK_WINDOW: u8 = 100;
/// Bedrock's container type of the command block editor.
const CONTAINER_COMMAND_BLOCK: u8 = 16;
const CONTAINER_STRUCTURE_EDITOR: u8 = 14;
const CONTAINER_JIGSAW_EDITOR: u8 = 32;

/// Bedrock's `CommandBlock` block actor from a Java command block's saved data
/// (`LPCommandMode`: 0 impulse, 1 repeating, 2 chain; Bedrock's tick delay does not exist
/// in Java, so it is always 0).
pub(in crate::bedrock) fn command_block_actor(pos: [i32; 3], state: u16, data: &Compound) -> Compound {
    let r = crate::data::blocks::registry();
    let flag = |k: &str, default: bool| Tag::Byte(data.bool(k).unwrap_or(default) as i8);
    let plain = |k: &str| Tag::String(data.get(k).map(|t| Text(t.clone()).to_bedrock_plain()).unwrap_or_default());
    let mode = match r.block_of(state).name {
        "repeating_command_block" => 1,
        "chain_command_block" => 2,
        _ => 0,
    };
    let conditional = Tag::Byte((r.prop(state, "conditional") == Some("true")) as i8);
    let auto = data.flag("auto");
    let mut a = Compound::new();
    a.insert("id", Tag::String("CommandBlock".into()));
    a.insert("x", Tag::Int(pos[0]));
    a.insert("y", Tag::Int(pos[1]));
    a.insert("z", Tag::Int(pos[2]));
    a.insert("isMovable", Tag::Byte(1));
    a.insert("Command", Tag::String(data.str("Command").unwrap_or("").to_string()));
    a.insert("CustomName", plain("CustomName"));
    a.insert("LastOutput", plain("LastOutput"));
    a.insert("LastOutputParams", Tag::List(8, Vec::new()));
    a.insert("SuccessCount", Tag::Int(data.int("SuccessCount").unwrap_or(0) as i32));
    a.insert("TrackOutput", flag("TrackOutput", true));
    a.insert("auto", Tag::Byte(auto as i8));
    a.insert("powered", flag("powered", false));
    a.insert("conditionMet", flag("conditionMet", false));
    a.insert("conditionalMode", conditional.clone());
    a.insert("LPCommandMode", Tag::Int(mode));
    a.insert("LPCondionalMode", conditional);
    a.insert("LPRedstoneMode", Tag::Byte(!auto as i8));
    a.insert("TickDelay", Tag::Int(0));
    a.insert("ExecuteOnFirstTick", Tag::Byte(1));
    a.insert("LastExecution", Tag::Long(data.long("LastExecution").unwrap_or(0).max(0)));
    a.insert("Version", Tag::Int(38));
    a
}

/// `StructureSettings` as the structure block packets carry them: (ignore entities, size,
/// offset, rotation in quarter turns, mirror, integrity in percent, seed).
fn structure_settings(r: &mut Reader) -> DResult<(bool, [i32; 3], [i32; 3], u8, u8, f32, u32)> {
    r.str(32767)?; // the palette's name
    let ignore_entities = r.bool()?;
    r.bool()?; // ignore blocks
    r.bool()?; // allow chunks that do not tick
    let size = [r.zz32()?, r.zz32()?, r.zz32()?];
    let offset = [r.zz32()?, r.zz32()?, r.zz32()?];
    r.zz64()?; // who edited it last
    let rotation = r.u8()?;
    let mirror = r.u8()?;
    r.u8()?; // animation mode
    r.f32_le()?; // and its length
    let integrity = r.f32_le()?;
    let seed = r.u32_le()?;
    r.skip(12)?; // the pivot
    Ok((ignore_entities, size, offset, rotation, mirror, integrity, seed))
}

/// `StructureBlockUpdate`: the structure block screen's settings, as the request the game
/// handles for both editions, and whether the screen is in its 3D Export mode. Bedrock
/// numbers the modes data, save, load, corner (and 5, 3D export, which only the client knows:
/// a save block to the game); it mirrors by axis, where both axes are half a turn; its Save and
/// Load buttons arrive as "should trigger".
pub(super) fn structure_block_update(id: i32, r: &mut Reader) -> DResult<(ToGame, bool)> {
    let pos = [r.zz32()?, r.zz32()?, r.zz32()?];
    let name = r.str(32767)?.to_string();
    if r.bool()? {
        r.str(32767)?; // the name, filtered
    }
    let data = r.str(32767)?.chars().take(128).collect();
    r.bool()?; // include players
    let show_bb = r.bool()?;
    let kind = r.zz32()?;
    let mode = match kind {
        1 | 5 => 0,
        2 => 1,
        3 => 2,
        _ => 3,
    };
    let (ignore_entities, size, offset, rotation, mirror, integrity, seed) = structure_settings(r)?;
    r.u8()?; // whether redstone saves to memory or to disk
    let trigger = r.bool()?;
    // Then whether the structure is waterlogged and keeps its structure voids.
    let (mirror, half_turn) = match mirror {
        1 => (2, 0),
        2 => (1, 0),
        3 => (0, 2),
        _ => (0, 0),
    };
    let update = match (trigger, mode) {
        (true, 0) => 1,
        (true, 1) => 4,
        _ => 0,
    };
    let request = SbRequest {
        update,
        mode,
        name,
        offset: offset.map(|v| v.clamp(-48, 48)),
        size: size.map(|v| v.clamp(0, 48)),
        mirror,
        rotation: (rotation & 3).wrapping_add(half_turn) & 3,
        data,
        ignore_entities,
        strict: false,
        show_air: false,
        show_bb,
        integrity: if integrity.is_nan() { 1.0 } else { (integrity / 100.0).clamp(0.0, 1.0) },
        seed: seed as i64,
    };
    Ok((ToGame::SetStructureBlock { id, pos, request: Box::new(request) }, kind == 5))
}

/// `CommandBlockUpdate`: the editor's settings for a command block or a command block
/// minecart, as the request the game handles for both editions. Bedrock numbers the
/// modes impulse, repeating, chain.
pub(super) fn command_block_update(id: i32, r: &mut Reader) -> DResult<Option<ToGame>> {
    if !r.bool()? {
        // A command block minecart's screen: its runtime id, the command, then the last
        // output, two names and whether to track output.
        let entity = r.uvar64()? as i32;
        let command = r.str(32767)?.to_string();
        for _ in 0..3 {
            r.str(32767)?;
        }
        let track_output = r.bool()?;
        return Ok(Some(ToGame::CartCommand { id, entity, command, track_output }));
    }
    let pos = [r.zz32()?, r.zz32()?, r.zz32()?];
    let mode = match r.uvar()? {
        1 => 1,
        2 => 0,
        _ => 2,
    };
    let needs_redstone = r.bool()?;
    let conditional = r.bool()?;
    let command = r.str(32767)?.to_string();
    // The last output, the hover name and its filtered form: the server keeps its own.
    for _ in 0..3 {
        r.str(32767)?;
    }
    let track_output = r.bool()?;
    Ok(Some(ToGame::SetCommandBlock { id, pos, command, mode, track_output, conditional, automatic: !needs_redstone }))
}

#[cfg(test)]
mod command_block_tests {
    use super::*;
    use crate::bedrock::packets::BedrockPut;

    #[test]
    fn the_editor_packet_becomes_the_game_request() {
        let mut b: Vec<u8> = Vec::new();
        b.bool(true);
        b.block_pos(3, -60, -7);
        b.uvar(2); // chain
        b.bool(false); // always active
        b.bool(true); // conditional
        for s in ["say hi", "old output", "Name", ""] {
            b.uvar(s.len() as u32);
            b.extend_from_slice(s.as_bytes());
        }
        b.bool(true); // track output
        b.extend_from_slice(&0u32.to_le_bytes()); // tick delay
        b.bool(true);
        b.bool(false);
        let got = command_block_update(9, &mut Reader::new(&b)).unwrap();
        let Some(ToGame::SetCommandBlock { id, pos, command, mode, track_output, conditional, automatic }) = got else { panic!("a request") };
        assert_eq!((id, pos, command.as_str(), mode), (9, [3, -60, -7], "say hi", 0));
        assert!(track_output && conditional && automatic);
        // A command block minecart's screen names the cart by its runtime id.
        let mut b: Vec<u8> = vec![0, 41];
        for s in ["say cart", "", "", ""] {
            b.uvar(s.len() as u32);
            b.extend_from_slice(s.as_bytes());
        }
        b.bool(false);
        let got = command_block_update(9, &mut Reader::new(&b)).unwrap();
        let Some(ToGame::CartCommand { id, entity, command, track_output }) = got else { panic!("a cart request") };
        assert_eq!((id, entity, command.as_str(), track_output), (9, 41, "say cart", false));
    }

    /// `StructureBlockUpdate` as gophertunnel lays it out for 1.26.70.
    #[test]
    fn the_structure_block_screen_is_read() {
        let mut b: Vec<u8> = Vec::new();
        let zz = |b: &mut Vec<u8>, v: i32| b.uvar(((v << 1) ^ (v >> 31)) as u32);
        let text = |b: &mut Vec<u8>, s: &str| {
            b.uvar(s.len() as u32);
            b.extend_from_slice(s.as_bytes());
        };
        for v in [3, -60, -7] {
            zz(&mut b, v);
        }
        text(&mut b, "bot:house");
        b.bool(true); // a filtered name follows
        text(&mut b, "bot:house");
        text(&mut b, "note");
        b.bool(false); // include players
        b.bool(true); // show the bounding box
        zz(&mut b, 2); // load
        text(&mut b, "default");
        b.bool(false); // ignore entities
        b.bool(false);
        b.bool(false);
        for v in [4, 5, 6, 0, -1, 2] {
            zz(&mut b, v);
        }
        b.uvar(0); // last editing player
        b.push(1); // a quarter turn
        b.push(3); // mirrored on both axes: another half turn
        b.push(0);
        b.extend_from_slice(&0f32.to_le_bytes());
        b.extend_from_slice(&75f32.to_le_bytes());
        b.extend_from_slice(&1234u32.to_le_bytes());
        b.extend_from_slice(&[0; 12]);
        b.push(0); // redstone saves to memory
        b.bool(true); // the Load button
        b.bool(false);
        b.bool(false);
        let (got, exports) = structure_block_update(9, &mut Reader::new(&b)).unwrap();
        assert!(!exports);
        let ToGame::SetStructureBlock { id, pos, request } = got else { panic!("a request") };
        assert_eq!((id, pos), (9, [3, -60, -7]));
        assert_eq!((request.update, request.mode, request.name.as_str(), request.data.as_str()), (4, 1, "bot:house", "note"));
        assert_eq!((request.size, request.offset, request.rotation, request.mirror), ([4, 5, 6], [0, -1, 2], 3, 0));
        assert_eq!((request.integrity, request.seed, request.ignore_entities, request.show_bb), (0.75, 1234, false, true));
    }

    #[test]
    fn structure_blocks_and_jigsaws_have_bedrock_actors() {
        let r = crate::data::blocks::registry();
        let state = r.state("structure_block", |k| (k == "mode").then_some("save")).unwrap();
        let mut data = Compound::new();
        data.insert("name", Tag::String("bot:house".into()));
        data.insert("mode", Tag::String("SAVE".into()));
        data.insert("sizeX", Tag::Int(3));
        data.insert("posY", Tag::Int(2));
        data.insert("mirror", Tag::String("LEFT_RIGHT".into()));
        data.insert("integrity", Tag::Float(0.25));
        let a = crate::game::bedrock_structure_actor(1, 2, 3, state, Some(&data)).unwrap();
        assert_eq!((a.str("id"), a.str("structureName"), a.int("data")), (Some("StructureBlock"), Some("bot:house"), Some(1)));
        assert_eq!((a.int("xStructureSize"), a.int("yStructureOffset"), a.int("mirror"), a.float("integrity")), (Some(3), Some(2), Some(2), Some(25.0)));
        // A block with no data yet shows its own mode.
        let fresh = crate::game::bedrock_structure_actor(1, 2, 3, state, None).unwrap();
        assert_eq!((fresh.int("data"), fresh.int("showBoundingBox"), fresh.float("integrity")), (Some(1), Some(1), Some(100.0)));
        let jigsaw = r.state("jigsaw", |k| (k == "orientation").then_some("east_up")).unwrap();
        let mut data = Compound::new();
        data.insert("pool", Tag::String("minecraft:village/plains/houses".into()));
        let a = crate::game::bedrock_structure_actor(1, 2, 3, jigsaw, Some(&data)).unwrap();
        assert_eq!((a.str("id"), a.str("target_pool"), a.str("name"), a.str("joint")), (Some("JigsawBlock"), Some("minecraft:village/plains/houses"), Some("minecraft:empty"), Some("aligned")));
    }

    #[test]
    fn the_editor_is_filled_from_the_java_data() {
        let state = crate::data::blocks::registry().state("repeating_command_block", |k| (k == "conditional").then_some("true")).unwrap();
        let mut data = Compound::new();
        data.insert("Command", Tag::String("say hi".into()));
        data.insert("auto", Tag::Byte(1));
        data.insert("SuccessCount", Tag::Int(3));
        data.insert("LastOutput", Text::plain("[12:00:00] ").append(Text::plain("done")).0);
        let a = command_block_actor([1, 2, 3], state, &data);
        assert_eq!(a.str("id"), Some("CommandBlock"));
        assert_eq!(a.str("Command"), Some("say hi"));
        assert_eq!(a.str("LastOutput"), Some("[12:00:00] done"));
        assert_eq!((a.int("LPCommandMode"), a.int("LPRedstoneMode"), a.int("LPCondionalMode")), (Some(1), Some(0), Some(1)));
        assert_eq!((a.int("SuccessCount"), a.int("TrackOutput"), a.int("auto")), (Some(3), Some(1), Some(1)));
    }
}
