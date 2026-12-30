//! The commands that Bedrock Edition has and Java has not (`/camerashake`, `/fog`, `/testfor`,
//! ...), for operators on Bedrock and the console. Java players, functions, command blocks and
//! RCON are refused them as vanilla does, which knows none of them: so they are no part of the
//! command tree but have one of their own. What Java does under another name is done by its
//! command. All held to Mojang's server (1.26.71; tools/bedrock_diff, script `own`).

use super::*;
use crate::command::args::BlockPredicate;
use crate::command::tree::{Extra, Kind, Parser, Part, Suggest, Tree, kept};
use crate::game::Edition;
use crate::game::command_out::{CameraWord, CmdEvent, ForBedrock, TitleKind};
use crate::game::time as wt;
use crate::nbt::{Compound, Tag};
use std::sync::OnceLock;

/// The permission level these need, as most of vanilla's do.
const NEEDS: u8 = 2;
/// Where it is saved what `/fog` laid over a player's fog, and what `/inputpermission` keeps them
/// from doing.
const FOGS: &str = "flint:fogs";
const LOCKS: &str = "flint:input_locks";

/// The presets a client is told of (`bedrock::camera`), in their order.
const PRESETS: &str = "minecraft:first_person|minecraft:fixed_boom|minecraft:follow_orbit|minecraft:free|minecraft:third_person|minecraft:third_person_front";
/// `minecraft:free` among them, and those that stand away from the player.
const FREE: u8 = 3;
const ELSEWHERE: [u8; 3] = [1, 2, FREE];
/// How a camera gathers speed and loses it, in the order of their numbers.
const EASES: &str = "linear|spring|in_quad|out_quad|in_out_quad|in_cubic|out_cubic|in_out_cubic|in_quart|out_quart|in_out_quart|in_quint|out_quint|in_out_quint|in_sine|out_sine|in_out_sine|in_expo|out_expo|in_out_expo|in_circ|out_circ|in_out_circ|in_bounce|out_bounce|in_out_bounce|in_back|out_back|in_out_back|in_elastic|out_elastic|in_out_elastic";
/// The parts of the screen, by number.
const HUD: &str = "paperdoll|armor|tooltips|touch_controls|crosshair|hotbar|health|progress_bar|hunger|air_bubbles|horse_health|status_effects|item_text";
/// The order in which Mojang's server names them when all are meant.
const HUD_ALL: [u8; 13] = [1, 4, 5, 0, 2, 3, 6, 7, 8, 9, 10, 11, 12];
/// What a player can be kept from, and its bit.
const INPUTS: [(&str, u32); 11] = [
    ("camera", 1 << 1),
    ("movement", 1 << 2),
    ("lateral_movement", 1 << 4),
    ("sneak", 1 << 5),
    ("jump", 1 << 6),
    ("mount", 1 << 7),
    ("dismount", 1 << 8),
    ("move_forward", 1 << 9),
    ("move_backward", 1 << 10),
    ("move_left", 1 << 11),
    ("move_right", 1 << 12),
];
/// How the keys move a player, by number.
const SCHEMES: &str = "locked_player_relative_strafe|camera_relative|camera_relative_strafe|player_relative|player_relative_strafe";
const ENTITY_SLOTS: &str = "slot.weapon.mainhand|slot.weapon.offhand|slot.armor.head|slot.armor.chest|slot.armor.legs|slot.armor.feet|slot.armor.body|slot.hotbar|slot.inventory|slot.enderchest|slot.saddle|slot.armor|slot.chest";
/// A day, and when it is noon.
const DAY: i64 = 24000;
const NOON: i64 = 6000;
/// As many layers of fog as a player can have.
const MOST_FOGS: usize = 16;

/// The commands: their names, what they do, and how they are written. `<name:kind>` is an argument
/// (`part`), `[name:kind]` one that may be left out with all that follow, `{ ... }` parts that may
/// be left out by themselves.
const COMMANDS: [(&str, &str, &[&str]); 23] = [
    (
        "camera",
        "Moves a player's camera, fades the screen, changes the angle of view",
        &[
            "<players:players> clear",
            "<players:players> fade { time <fadeInSeconds:float0-10> <holdSeconds:float0-10> <fadeOutSeconds:float0-10> } { color <red:int0-255> <green:int0-255> <blue:int0-255> }",
            "<players:players> set <preset:id=PRESETS> { ease <easeTime:float0-> <easeType:EASES> } { pos <position:vec3> } { rot <xRot:angle> <yRot:angle> }",
            "<players:players> set <preset:id=PRESETS> { ease <easeTime:float0-> <easeType:EASES> } { pos <position:vec3> } facing <lookAtEntity:entity>",
            "<players:players> set <preset:id=PRESETS> { ease <easeTime:float0-> <easeType:EASES> } { pos <position:vec3> } facing <lookAtPosition:vec3>",
            "<players:players> set <preset:id=PRESETS> { ease <easeTime:float0-> <easeType:EASES> } { rot <xRot:angle> <yRot:angle> } { view_offset <xViewOffset:float> <yViewOffset:float> } { entity_offset <xEntityOffset:float> <yEntityOffset:float> <zEntityOffset:float> }",
            "<players:players> set <preset:id=PRESETS> { ease <easeTime:float0-> <easeType:EASES> } default",
            "<players:players> fov_set <fov_value:float30-110> [fovEaseTime:float0-] [fovEaseType:EASES]",
            "<players:players> attach_to_entity <entity:entity>",
            "<players:players> detach_from_entity",
            "<players:players> target_entity <entity:entity> { target_center_offset <xTargetCenterOffset:float> <yTargetCenterOffset:float> <zTargetCenterOffset:float> }",
            "<players:players> remove_target",
            "<players:players> fov_clear [fovEaseTime:float0-] [fovEaseType:EASES]",
        ],
    ),
    (
        "camerashake",
        "Shakes the cameras of players",
        &["add <player:players> [intensity:float0-4] [seconds:float0-] [shakeType:positional|rotational]", "stop [player:players]"],
    ),
    ("clearspawnpoint", "Takes the spawn point of a player away", &["[player:players]"]),
    ("aimassist", "Helps players aim", &["<players:players> set [xAngle:float10-90] [yAngle:float10-90] [maxDistance:float1-16] [targetMode:angle|distance] [presetId:id=minecraft:aim_assist_default]", "<players:players> clear"]),
    ("controlscheme", "Says how the keys move a player whose camera stands elsewhere", &["<players:players> set <control_scheme:SCHEMES>", "<players:players> clear"]),
    ("daylock", "Has it stay day, or the days go on", &["[lock:bool]"]),
    ("alwaysday", "Has it stay day, or the days go on", &["[lock:bool]"]),
    ("event", "Tells mobs of something, by the names Bedrock gives it", &["entity <target:entities> <eventName:json>"]),
    ("fog", "Lays fogs over a player's, or takes them off", &["<victim:players> push <fogId:id> <userProvidedId:text>", "<victim:players> pop <userProvidedId:text>", "<victim:players> remove <userProvidedId:text>"]),
    ("hud", "Hides parts of the screen, or shows them again", &["<target:players> <visible:hide|reset> [hud_element:all|HUD]"]),
    ("inputpermission", "Says what players may do with their keys", &["query <targets:players> <permission:INPUTS> [state:enabled|disabled]", "set <targets:players> <permission:INPUTS> <state:enabled|disabled>"]),
    ("mobevent", "Has groups of mobs come, or not", &["<event:id=events_enabled|minecraft:pillager_patrols_event|minecraft:wandering_trader_event> [value:bool]"]),
    (
        "music",
        "Plays music for everybody",
        &["play <trackName:text> [volume:float0-1] [fadeSeconds:float0-10] [repeatMode:play_once|loop]", "queue <trackName:text> [volume:float0-1] [fadeSeconds:float0-10] [repeatMode:play_once|loop]", "stop [fadeSeconds:float0-10]", "volume <volume:float0-1>"],
    ),
    ("playanimation", "Has entities play an animation", &["<entity:entities> <animation:text> [next_state:text] [blend_out_time:float] [stop_expression:text] [controller:text]"]),
    (
        "replaceitem",
        "Puts an item into a slot",
        &[
            "block <position:block> slot.container <slotId:int0-> { <oldItemHandling:destroy|keep> } <itemName:item> [amount:int1-64] [data:int]",
            "entity <target:entities> <slotType:SLOTS> <slotId:int0-> { <oldItemHandling:destroy|keep> } <itemName:item> [amount:int1-64] [data:int]",
        ],
    ),
    (
        "structure",
        "Saves, places and deletes structures",
        &[
            "save <name:id> <from:block> <to:block> [saveMode:disk|memory]",
            "save <name:id> <from:block> <to:block> <includeEntities:bool> [saveMode:disk|memory] [includeBlocks:bool]",
            "load <name:id> <to:block> [rotation:0_degrees|90_degrees|180_degrees|270_degrees] [mirror:none|x|xz|z] [includeEntities:bool] [includeBlocks:bool] [waterlogged:bool] [integrity:float0-100] [seed:text]",
            "load <name:id> <to:block> <rotation:0_degrees|90_degrees|180_degrees|270_degrees> <mirror:none|x|xz|z> <animationMode:block_by_block|layer_by_layer> [animationSeconds:float0-] [includeEntities:bool] [includeBlocks:bool] [waterlogged:bool] [integrity:float0-100] [seed:text]",
            "delete <name:id>",
        ],
    ),
    ("tellraw", "", &["<target:players> <text:json>"]),
    ("testfor", "Counts who fits", &["<victim:entities>"]),
    ("testforblock", "Tells whether a block is there", &["<position:block> <tileName:state>"]),
    ("testforblocks", "Tells whether the blocks of two places are the same", &["<start:block> <end:block> <destination:block> [mode:all|masked]"]),
    (
        "tickingarea",
        "Areas that go on with nobody near",
        &[
            "add <from:block> <to:block> [name:text] [preload:bool]",
            "add circle <center:block> <radius:int> [name:text] [preload:bool]",
            "remove <name:text>",
            "remove <position:block>",
            "remove_all",
            "preload <name:text> [preload:bool]",
            "preload <position:block> [preload:bool]",
            "list",
            "list all-dimensions",
        ],
    ),
    ("titleraw", "Shows titles made of texts and names", &["<player:players> clear", "<player:players> reset", "<player:players> <titleLocation:title|subtitle|actionbar> <text:json>", "<player:players> times <fadeIn:int> <stay:int> <fadeOut:int>"]),
    ("toggledownfall", "Has it rain, or stop", &[""]),
];

/// An argument by its kind.
fn part(name: &'static str, kind: &str) -> Part {
    let words = |list: &str| -> Vec<String> {
        let long = |w: &str| match w {
            "PRESETS" => PRESETS.to_string(),
            "EASES" => EASES.to_string(),
            "HUD" => HUD.to_string(),
            "SLOTS" => ENTITY_SLOTS.to_string(),
            "SCHEMES" => SCHEMES.to_string(),
            "INPUTS" => INPUTS.map(|i| i.0).join("|"),
            w => w.to_string(),
        };
        list.split('|').flat_map(|w| long(w).split('|').map(String::from).collect::<Vec<_>>()).collect()
    };
    // `0-10`, or `0-` without an end.
    let ends = |s: &str| s.split_once('-').map_or((None, None), |(a, b)| (a.parse::<f32>().ok(), b.parse::<f32>().ok()));
    let (parser, suggest) = match kind {
        "players" => (Parser::Entity { single: false, players: true }, None),
        "entities" => (Parser::Entity { single: false, players: false }, None),
        "entity" => (Parser::Entity { single: true, players: false }, None),
        "vec3" => (Parser::Vec3 { center: false }, None),
        "block" => (Parser::BlockPos, None),
        "state" => (Parser::BlockPredicate, None),
        "item" => (Parser::ItemStack, None),
        "text" => (Parser::QuotedString, None),
        "json" => (Parser::Greedy, None),
        "bool" => (Parser::Bool, None),
        "angle" => (Parser::Angle, None),
        "id" => (Parser::ResourceLocation, None),
        k => {
            if let Some(list) = k.strip_prefix("id=") {
                (Parser::ResourceLocation, Some(Suggest::Literal(words(list))))
            } else if let Some(r) = k.strip_prefix("float") {
                let (lo, hi) = ends(r);
                (Parser::Float(lo, hi), None)
            } else if let Some(r) = k.strip_prefix("int") {
                let (lo, hi) = ends(r);
                (Parser::Integer(lo.map(|v| v as i32), hi.map(|v| v as i32)), None)
            } else {
                let list = words(k);
                (Parser::Choice(list.clone().into()), Some(Suggest::Literal(list)))
            }
        }
    };
    Part { name, kind: Kind::Argument(parser), suggest, level: 0 }
}

/// Every way to write what a line of `COMMANDS` says.
fn forms(line: &'static str) -> Vec<Vec<Part>> {
    let mut all: Vec<Vec<Part>> = vec![Vec::new()];
    let mut done = Vec::new();
    let mut group: Option<Vec<Part>> = None;
    for w in line.split_whitespace() {
        let argument = |s: &'static str| {
            let (name, kind) = s[1..s.len() - 1].split_once(':').expect("an argument has a kind");
            part(kept(name), kind)
        };
        let p = match w.as_bytes()[0] {
            b'{' => {
                group = Some(Vec::new());
                continue;
            }
            b'}' => {
                let g = group.take().unwrap_or_default();
                let with: Vec<_> = all.iter().map(|f| [&f[..], &g[..]].concat()).collect();
                all.extend(with);
                continue;
            }
            b'[' => {
                done.extend(all.iter().cloned());
                argument(w)
            }
            b'<' => argument(w),
            _ => Part { name: kept(w), kind: Kind::Literal, suggest: None, level: 0 },
        };
        match &mut group {
            Some(g) => g.push(p),
            None => all.iter_mut().for_each(|f| f.push(p.clone())),
        }
    }
    done.extend(all);
    done
}

/// The commands as an operator on Bedrock is told of them (`tellraw` is Java's own there).
fn extras() -> &'static [Extra] {
    static E: OnceLock<Vec<Extra>> = OnceLock::new();
    E.get_or_init(|| {
        let extra = |(name, what, lines): &(&str, &str, &'static [&'static str])| Extra {
            name: name.to_string(),
            level: NEEDS,
            description: what.to_string(),
            shown: true,
            forms: lines.iter().flat_map(|l| forms(l)).collect(),
        };
        COMMANDS.iter().map(extra).collect()
    })
}

/// What Bedrock players are told of, but for the commands `there` already.
pub(in crate::game::sim) fn told(there: &Tree) -> impl Iterator<Item = Extra> {
    extras().iter().filter(|e| there.command(&e.name).is_none()).cloned()
}

fn own_tree() -> &'static Tree {
    static T: OnceLock<Tree> = OnceLock::new();
    T.get_or_init(|| Tree::of(extras()))
}

/// The parts of a line, each selector, name in quotes and list in brackets in one piece.
fn pieces(line: &str) -> Vec<&str> {
    let (mut out, mut from, mut deep, mut quoted) = (Vec::new(), 0, 0i32, false);
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '[' | '{' if !quoted => deep += 1,
            ']' | '}' if !quoted => deep -= 1,
            ' ' if !quoted && deep <= 0 => {
                out.push(&line[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&line[from..]);
    out.retain(|w| !w.is_empty());
    out
}

pub(super) fn fail<T>(why: impl Into<String>) -> CResult<T> {
    Err(CmdError::new(Text::plain(why)))
}

/// Java's name of a Bedrock slot.
fn java_slot(kind: &str, n: i32) -> Option<String> {
    let kind = kind.strip_prefix("slot.").unwrap_or(kind);
    Some(match kind {
        "weapon.mainhand" | "weapon.offhand" | "armor.head" | "armor.chest" | "armor.legs" | "armor.feet" | "armor.body" | "saddle" if n == 0 => kind.to_string(),
        "armor" if n == 0 => "armor.body".to_string(),
        "hotbar" | "inventory" | "enderchest" | "container" => format!("{kind}.{n}"),
        "chest" => format!("horse.{n}"),
        _ => return None,
    })
}

/// A raw text (`{"rawtext":[...]}`) as one of Java's.
fn java_text(raw: &serde_json::Value) -> serde_json::Value {
    use serde_json::{Value, json};
    let Some(list) = raw.get("rawtext").and_then(Value::as_array) else { return raw.clone() };
    let one = |v: &Value| {
        let Value::Object(m) = v else { return v.clone() };
        if v.get("rawtext").is_some() {
            return java_text(v);
        }
        let mut m = m.clone();
        // (Bedrock writes its places for words with one % more, so that the command does not
        // take them for its own.)
        if let Some(Value::String(key)) = m.get_mut("translate") {
            *key = key.replace("%%", "%");
        }
        if let Some(with) = m.get_mut("with") {
            let words = match &*with {
                Value::Object(o) => o.get("rawtext").and_then(Value::as_array).cloned().unwrap_or_default(),
                Value::Array(l) => l.clone(),
                _ => Vec::new(),
            };
            *with = Value::Array(words.iter().map(java_text).collect());
        }
        Value::Object(m)
    };
    let mut all = vec![json!("")];
    all.extend(list.iter().map(one));
    Value::Array(all)
}

impl Sim {
    /// Run one of these commands. False when `line` is none, or not from somebody who has them.
    pub(super) fn try_own_of_bedrock(&mut self, origin: Origin, line: &str) -> bool {
        let line = line.strip_prefix('/').unwrap_or(line).trim_end();
        let name = line.split_whitespace().next().unwrap_or("");
        let has = match origin {
            Origin::Player(id) => self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock) && self.level_of(id) >= NEEDS,
            Origin::Console => true,
            _ => false,
        };
        // (`/tellraw` is Java's too, with Java's texts.)
        if !has || !COMMANDS.iter().any(|c| c.0 == name) || name == "tellraw" && !line.contains("rawtext") {
            return false;
        }
        // (A plugin has a command of that name.)
        if self.plugins.command(name).is_some() {
            return false;
        }
        let src = match origin {
            Origin::Player(id) => self.player_source(id),
            o => Some(self.server_source(o)),
        };
        let Some(src) = src else { return true };
        self.settle_tickets();
        let ctx = ParseCtx::new(src.level).with_selectors(self.may_select(&src));
        match dispatch::parse(own_tree(), line, &ctx) {
            Err(e) => dispatch::error_lines(&e, line).into_iter().for_each(|l| self.fail(&src, l)),
            Ok(stages) => {
                let Some(st) = stages.last() else { return true };
                if let Err(e) = self.own_of_bedrock(&Args { st }, &pieces(line), &src) {
                    self.fail(&src, e.into_msg());
                }
            }
        }
        true
    }

    /// How such a line can go on, for the console.
    pub(in crate::game::sim) fn own_of_bedrock_suggestions(&self, line: &str) -> Option<(u32, Vec<(String, Option<Text>)>)> {
        let last = line.rsplit(' ').next().unwrap_or(line);
        let before = pieces(&line[..line.len() - last.len()]);
        let (tree, mut at) = (own_tree(), vec![own_tree().command(before.first()?)?]);
        for w in &before[1..] {
            // (Every way to read it so far, but for places and turns, which take several words.)
            let next = at.iter().flat_map(|&n| tree.node(n).children.iter().copied()).filter(|&c| {
                let n = tree.node(c);
                match (&n.kind, &n.suggest) {
                    (Kind::Literal, _) => n.name == *w,
                    (_, Some(Suggest::Literal(list))) => list.iter().any(|l| l == w),
                    _ => true,
                }
            });
            at = next.collect();
        }
        let mut words = Vec::new();
        for &c in at.iter().flat_map(|&n| &tree.node(n).children) {
            let n = tree.node(c);
            match (&n.kind, &n.suggest) {
                (Kind::Literal, _) => words.push(n.name.to_string()),
                (_, Some(Suggest::Literal(list))) => words.extend(list.iter().cloned()),
                (Kind::Argument(Parser::Bool), _) => words.extend(["false".into(), "true".into()]),
                (Kind::Argument(Parser::Entity { .. }), _) => words.extend(self.players.all().map(|p| p.snap.name.to_string()).chain(["@a", "@e", "@p", "@r", "@s"].map(String::from))),
                _ => {}
            }
        }
        words.sort_unstable();
        words.dedup();
        let start = (line.chars().count() - last.chars().count()) as u32;
        Some((start, words.into_iter().filter(|w| w.starts_with(last)).map(|w| (w, None)).collect()))
    }

    fn own_of_bedrock(&mut self, a: &Args, words: &[&str], src: &Source) -> CResult<i32> {
        match a.path().first().copied().unwrap_or("") {
            "camera" => self.cmd_camera(a, src),
            "camerashake" => self.cmd_camerashake(a, src),
            "clearspawnpoint" => self.cmd_clearspawnpoint(a, src),
            "aimassist" => self.cmd_aimassist(a, src),
            "controlscheme" => self.cmd_controlscheme(a, src),
            "structure" => self.cmd_structure(a, words, src),
            "tickingarea" => self.cmd_tickingarea(a, src),
            "daylock" | "alwaysday" => self.cmd_daylock(a, src),
            "event" => self.cmd_event(a, src),
            "fog" => self.cmd_fog(a, words, src),
            "hud" => self.cmd_hud(a, src),
            "inputpermission" => self.cmd_inputpermission(a, src),
            "mobevent" => self.cmd_mobevent(a, src),
            "music" => self.cmd_music(a, src),
            "playanimation" => self.cmd_playanimation(a, src),
            "replaceitem" => self.cmd_replaceitem(a, words, src),
            "tellraw" | "titleraw" => self.cmd_raw(a, words, src),
            "testfor" => {
                let found = self.arg_entities(a, "victim", src)?;
                let names = self.names_of(&found);
                ok!(self, src, Text::plain(format!("Found {names}")), false);
                Ok(found.len() as i32)
            }
            "testforblock" => {
                let pos = self.arg_loaded_pos(a, "position", src)?;
                let Some(Arg::BlockPred(want)) = a.get("tileName") else { return Ok(0) };
                self.cmd_testforblock(pos, want, src)
            }
            "testforblocks" => {
                let how = a.str("mode").unwrap_or("all");
                let Some(n) = self.condition(a, &["blocks", how], src)? else {
                    return fail("The blocks there are not the same");
                };
                ok!(self, src, Text::plain(format!("The same: {n} blocks")), false);
                Ok(n)
            }
            "toggledownfall" => {
                let rains = !self.time.weather.raining;
                if rains {
                    self.set_weather(0, wt::sample(wt::RAIN_DURATION), true, false);
                } else {
                    self.set_weather(wt::sample(wt::RAIN_DELAY), 0, false, false);
                }
                ok!(self, src, Text::plain(if rains { "It starts to rain" } else { "It stops raining" }), true);
                Ok(1)
            }
            _ => Err(CmdError::key("command.unknown.command")),
        }
    }

    fn names_of(&self, ids: &[i32]) -> String {
        ids.iter().map(|&id| self.display_name(id).to_plain()).collect::<Vec<_>>().join(", ")
    }

    /// Those among the players of an argument whose game understands these commands: it is an
    /// error if none does.
    fn arg_bedrock_players(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Vec<i32>> {
        let mut ids = if a.has(name) { self.arg_players(a, name, src)? } else { vec![self.source_player(src)?] };
        ids.retain(|id| self.players.get(id).is_some_and(|p| p.snap.edition == Edition::Bedrock));
        if ids.is_empty() { fail("Only players on Bedrock Edition can be shown this") } else { Ok(ids) }
    }

    fn tell_bedrock(&self, ids: &[i32], what: ForBedrock) {
        let ev = Arc::new(Event::Cmd(Arc::new(CmdEvent::ForBedrock(what))));
        for id in ids {
            if let Some(p) = self.players.get(id) {
                p.send_shared(ev.clone());
            }
        }
    }

    fn cmd_camera(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let ids = self.arg_bedrock_players(a, "players", src)?;
        let number = |name: &str| a.float(name).unwrap_or(0.0);
        let place = |name: &str| a.str(name).and_then(|e| EASES.split('|').position(|x| x == e)).unwrap_or(0) as u8;
        let word = match a.path().get(2).copied().unwrap_or("") {
            "clear" => CameraWord::Clear,
            "fade" => CameraWord::Fade {
                times: a.has("time").then(|| [number("fadeInSeconds"), number("holdSeconds"), number("fadeOutSeconds")]),
                color: a.has("color").then(|| ["red", "green", "blue"].map(|c| a.int(c).unwrap_or(0) as u8)),
            },
            "attach_to_entity" => CameraWord::Tie(Some(self.arg_entities(a, "entity", src)?[0])),
            "detach_from_entity" => CameraWord::Tie(None),
            "target_entity" => {
                let id = self.arg_entities(a, "entity", src)?[0];
                if !ids.iter().all(|id| self.cmd.conns.get(id).is_some_and(|c| c.camera == Some(FREE))) {
                    return fail("Only the camera minecraft:free can look at an entity");
                }
                CameraWord::Target(Some((id, a.has("target_center_offset").then(|| [number("xTargetCenterOffset"), number("yTargetCenterOffset"), number("zTargetCenterOffset")]))))
            }
            "remove_target" => CameraWord::Target(None),
            "fov_set" => CameraWord::Angle { degrees: Some(number("fov_value")), seconds: number("fovEaseTime"), ease: place("fovEaseType") },
            "fov_clear" => CameraWord::Angle { degrees: None, seconds: number("fovEaseTime"), ease: place("fovEaseType") },
            _ => {
                let name = a.str("preset").unwrap_or("");
                let Some(preset) = PRESETS.split('|').position(|p| p == name) else { return fail(format!("There is no camera preset {name}")) };
                let turn = |name: &str, base: f32| match a.get(name) {
                    Some(Arg::Angle(v)) => v.resolve(base as f64) as f32,
                    _ => 0.0,
                };
                let facing = if a.has("lookAtEntity") {
                    let id = self.arg_entities(a, "lookAtEntity", src)?[0];
                    // The middle of its body.
                    self.ent_anywhere(id).map(|e| [e.pos[0], e.pos[1] + e.height * 0.5, e.pos[2]])
                } else if a.has("lookAtPosition") {
                    Some(self.arg_pos(a, "lookAtPosition", src)?)
                } else {
                    None
                };
                CameraWord::Set {
                    preset: preset as u8,
                    ease: a.has("ease").then(|| (place("easeType"), number("easeTime"))),
                    pos: if a.has("position") { Some(self.arg_pos(a, "position", src)?) } else { None },
                    rot: a.has("rot").then(|| [turn("xRot", src.rot[1]), turn("yRot", src.rot[0])]),
                    facing,
                    view: a.has("view_offset").then(|| [number("xViewOffset"), number("yViewOffset")]),
                    entity: a.has("entity_offset").then(|| [number("xEntityOffset"), number("yEntityOffset"), number("zEntityOffset")]),
                    default: a.has("default"),
                }
            }
        };
        let camera = match word {
            CameraWord::Set { preset, .. } => Some(Some(preset)),
            CameraWord::Clear => Some(None),
            _ => None,
        };
        self.tell_bedrock(&ids, ForBedrock::Camera(word));
        if let Some(camera) = camera {
            for &id in &ids {
                let c = self.cmd.conns.entry(id).or_default();
                c.camera = camera;
                // The player's own cameras know but one way to move.
                if !camera.is_some_and(|c| ELSEWHERE.contains(&c)) && std::mem::take(&mut c.scheme) != 0 {
                    self.tell_bedrock(&[id], ForBedrock::Scheme(0));
                }
            }
        }
        let names = self.names_of(&ids);
        ok!(self, src, Text::plain(format!("Told the camera of {names}")), true);
        Ok(ids.len() as i32)
    }

    /// Refused while the player sees through their own eyes.
    fn cmd_controlscheme(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let mut ids = self.arg_bedrock_players(a, "players", src)?;
        let scheme = a.str("control_scheme").and_then(|n| SCHEMES.split('|').position(|s| s == n));
        if scheme.is_some() {
            ids.retain(|id| self.cmd.conns.get(id).is_some_and(|c| c.camera.is_some()));
        }
        if ids.is_empty() {
            return fail("The keys can only move a player otherwise with a camera set by /camera");
        }
        let scheme = scheme.unwrap_or(0) as u8;
        ids.iter().for_each(|&id| self.cmd.conns.entry(id).or_default().scheme = scheme);
        self.tell_bedrock(&ids, ForBedrock::Scheme(scheme));
        let names = self.names_of(&ids);
        ok!(self, src, Text::plain(format!("Changed how the keys move {names}")), true);
        Ok(ids.len() as i32)
    }

    /// None of the game's cameras has it, so that Mojang's server refuses it with each of them.
    fn cmd_aimassist(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let ids = self.arg_bedrock_players(a, "players", src)?;
        if a.path().get(2) == Some(&"set") {
            return match a.str("presetId") {
                Some(p) if p != "minecraft:aim_assist_default" => fail(format!("There is no aim assist {p}")),
                _ => fail("The camera of these players has no aim assist"),
            };
        }
        self.tell_bedrock(&ids, ForBedrock::NoAimAssist);
        let names = self.names_of(&ids);
        ok!(self, src, Text::plain(format!("{names} aim by themselves")), true);
        Ok(ids.len() as i32)
    }

    fn cmd_camerashake(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let stop = a.path().get(1) == Some(&"stop");
        let ids = if stop && !a.has("player") {
            let mut all: Vec<i32> = self.players.all().filter(|p| p.snap.edition == Edition::Bedrock).map(|p| p.snap.id).collect();
            all.sort_unstable();
            all
        } else {
            self.arg_bedrock_players(a, "player", src)?
        };
        let shake = if stop {
            ForBedrock::Shake { stop, intensity: 0.0, seconds: 0.0, turning: false }
        } else {
            ForBedrock::Shake { stop, intensity: a.float("intensity").unwrap_or(0.5), seconds: a.float("seconds").unwrap_or(1.0), turning: a.str("shakeType") == Some("rotational") }
        };
        self.tell_bedrock(&ids, shake);
        let names = self.names_of(&ids);
        ok!(self, src, Text::plain(if stop { format!("The camera of {names} is still again") } else { format!("Shook the camera of {names}") }), true);
        Ok(ids.len() as i32)
    }

    fn cmd_clearspawnpoint(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let ids = if a.has("player") { self.arg_players(a, "player", src)? } else { vec![self.source_player(src)?] };
        let had: Vec<i32> = ids.into_iter().filter(|id| self.players.get(id).is_some_and(|p| p.extra.get("respawn").is_some())).collect();
        if had.is_empty() {
            return fail("Nobody there has a spawn point of their own");
        }
        had.iter().for_each(|&id| self.set_respawn(id, None, false));
        let names = self.names_of(&had);
        ok!(self, src, Text::plain(format!("Took the spawn point of {names} away")), true);
        Ok(had.len() as i32)
    }

    fn cmd_daylock(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let lock = a.bool("lock").unwrap_or(true);
        if lock {
            // It turns noon with it, the next one: days never run backwards.
            let total = self.clock_ticks(wt::OVERWORLD);
            self.set_clock(wt::OVERWORLD, total + (NOON - total.rem_euclid(DAY)).rem_euclid(DAY));
        }
        if (self.rules.server("advance_time") != 0) == lock && !self.set_rule("advance_time", !lock as i32) {
            return Err(CmdError::new(Text::plain("A plugin keeps advance_time as it is")));
        }
        ok!(self, src, Text::plain(if lock { "It stays day now" } else { "Days and nights go on" }), true);
        Ok(1)
    }

    /// The fogs that `/fog` laid over a player's: each and what it goes by, the lowest first.
    fn fogs_of(&self, id: i32) -> Vec<(String, String)> {
        let Some(list) = self.players.get(&id).and_then(|p| p.extra.list(FOGS)) else { return Vec::new() };
        list.iter().filter_map(Tag::as_compound).filter_map(|c| Some((c.str("fog")?.to_string(), c.str("id")?.to_string()))).collect()
    }

    fn cmd_fog(&mut self, a: &Args, words: &[&str], src: &Source) -> CResult<i32> {
        let ids = self.arg_bedrock_players(a, "victim", src)?;
        let (how, by) = (a.path().get(2).copied().unwrap_or(""), a.str("userProvidedId").unwrap_or("").to_string());
        if how == "push" && !words.get(3).is_some_and(|w| w.contains(':')) {
            return fail("The name of a fog begins with its namespace, as minecraft:fog_hell");
        }
        let mut done = Vec::new();
        for id in ids {
            let mut fogs = self.fogs_of(id);
            let had = fogs.len();
            match how {
                "push" if had < MOST_FOGS => fogs.push((a.str("fogId").unwrap_or("").to_string(), by.clone())),
                "pop" => {
                    if let Some(i) = fogs.iter().rposition(|f| f.1 == by) {
                        fogs.remove(i);
                    }
                }
                "remove" => fogs.retain(|f| f.1 != by),
                _ => {}
            }
            if fogs.len() == had {
                continue;
            }
            let Some(p) = self.players.get_mut(&id) else { continue };
            if fogs.is_empty() {
                p.extra.remove(FOGS);
            } else {
                let one = |(fog, by): &(String, String)| Tag::Compound(Compound::of(vec![("fog".into(), Tag::String(fog.clone())), ("id".into(), Tag::String(by.clone()))]));
                p.extra.insert(FOGS, Tag::List(10, fogs.iter().map(one).collect()));
            }
            self.tell_bedrock(&[id], ForBedrock::Fogs(fogs.into_iter().map(|f| f.0).collect()));
            done.push(id);
        }
        if done.is_empty() {
            return fail(if how == "push" { "There are too many fogs already".to_string() } else { format!("Nobody there has a fog that goes by {by}") });
        }
        let names = self.names_of(&done);
        ok!(self, src, Text::plain(if how == "push" { format!("Laid the fog {by} over that of {names}") } else { format!("Took the fog {by} off that of {names}") }), true);
        Ok(done.len() as i32)
    }

    fn cmd_hud(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let ids = self.arg_bedrock_players(a, "target", src)?;
        let shown = a.str("visible") == Some("reset");
        let named = a.str("hud_element").and_then(|e| HUD.split('|').position(|h| h == e));
        self.tell_bedrock(&ids, ForBedrock::Hud { parts: named.map_or(HUD_ALL.to_vec(), |n| vec![n as u8]), shown });
        let names = self.names_of(&ids);
        ok!(self, src, Text::plain(format!("{} parts of the screen of {names}", if shown { "Showed" } else { "Hid" })), true);
        Ok(ids.len() as i32)
    }

    fn cmd_inputpermission(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let ids = self.arg_players(a, "targets", src)?;
        let name = a.str("permission").unwrap_or("");
        let bit = INPUTS.iter().find(|i| i.0 == name).map_or(0, |i| i.1);
        let locks = |s: &Sim, id: i32| s.players.get(&id).and_then(|p| p.extra.int(LOCKS)).unwrap_or(0) as u32;
        let off = a.str("state") == Some("disabled");
        if a.path().get(1) == Some(&"query") {
            let forbidden = ids.iter().filter(|&&id| locks(self, id) & bit != 0).count();
            let allowed = ids.len() - forbidden;
            let (line, n) = match a.str("state") {
                Some("disabled") => (format!("{name}: {forbidden} disabled"), forbidden),
                Some(_) => (format!("{name}: {allowed} enabled"), allowed),
                None => (format!("{name}: {allowed} enabled, {forbidden} disabled"), ids.len()),
            };
            ok!(self, src, Text::plain(line), false);
            return Ok(n as i32);
        }
        let ids = self.arg_bedrock_players(a, "targets", src)?;
        for &id in &ids {
            let was = locks(self, id);
            let now = if off { was | bit } else { was & !bit };
            if now == was {
                continue;
            }
            let Some(p) = self.players.get_mut(&id) else { continue };
            if now == 0 {
                p.extra.remove(LOCKS);
            } else {
                p.extra.insert(LOCKS, Tag::Int(now as i32));
            }
            self.tell_bedrock(&[id], ForBedrock::Locks(now));
        }
        let names = self.names_of(&ids);
        ok!(self, src, Text::plain(format!("{names} {} {name}", if off { "can no longer use" } else { "can use" })), true);
        Ok(ids.len() as i32)
    }

    fn cmd_mobevent(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let rules: &[&str] = match a.str("event").unwrap_or("") {
            "minecraft:events_enabled" => &["spawn_patrols", "spawn_wandering_traders"],
            "minecraft:pillager_patrols_event" => &["spawn_patrols"],
            "minecraft:wandering_trader_event" => &["spawn_wandering_traders"],
            other => return fail(format!("There is no event {other}")),
        };
        let event = a.str("event").unwrap_or("").trim_start_matches("minecraft:").to_string();
        let Some(on) = a.bool("value") else {
            let on = rules.iter().any(|r| self.rules.server(r) != 0);
            ok!(self, src, Text::plain(format!("{event} is {}", if on { "on" } else { "off" })), false);
            return Ok(on as i32);
        };
        for r in rules.iter().filter(|r| (self.rules.server(r) != 0) != on).collect::<Vec<_>>() {
            if !self.set_rule(r, on as i32) {
                return Err(CmdError::new(Text::plain(format!("A plugin keeps {r} as it is"))));
            }
        }
        ok!(self, src, Text::plain(format!("{event} is {} now", if on { "on" } else { "off" })), true);
        Ok(1)
    }

    fn cmd_music(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let how = a.path().get(1).copied().unwrap_or("");
        let (volume, fade, track) = (a.float("volume"), a.float("fadeSeconds").unwrap_or(0.0), a.str("trackName").unwrap_or("").to_string());
        let mut c = Compound::new();
        if how != "volume" {
            c.insert("fadeSeconds", Tag::Float(fade));
        }
        let (event, line) = match how {
            "play" | "queue" => {
                c.insert("repeatMode", Tag::Byte((a.str("repeatMode") == Some("loop")) as i8));
                c.insert("trackName", Tag::String(track.clone()));
                (if how == "play" { 1901 } else { 1900 }, format!("{} {track}", if how == "play" { "Playing" } else { "Next comes" }))
            }
            "stop" => (1902, "The music stops".to_string()),
            _ => (1903, format!("The music's volume is {}", volume.unwrap_or(1.0))),
        };
        if how != "stop" {
            c.insert("volume", Tag::Float(volume.unwrap_or(1.0)));
        }
        let body = super::super::gameevent::bedrock_nbt_body(&c);
        self.broadcast_all(Event::Cmd(Arc::new(CmdEvent::ForBedrock(ForBedrock::Music { event, body }))));
        ok!(self, src, Text::plain(line), true);
        Ok(1)
    }

    fn cmd_playanimation(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let ids = self.arg_entities(a, "entity", src)?;
        let text = |name: &str, usual: &str| a.str(name).unwrap_or(usual).to_string();
        let what = ForBedrock::Animation {
            ids: ids.clone(),
            name: text("animation", ""),
            next: text("next_state", "default"),
            until: text("stop_expression", "query.any_animation_finished"),
            controller: text("controller", "__runtime_controller"),
            blend: a.float("blend_out_time").unwrap_or(0.0),
        };
        self.broadcast_all(Event::Cmd(Arc::new(CmdEvent::ForBedrock(what))));
        ok!(self, src, Text::plain(format!("Playing {}", text("animation", ""))), true);
        Ok(ids.len() as i32)
    }

    /// Java's `/item replace` does it, once it is known where there is room (`keep`).
    fn cmd_replaceitem(&mut self, a: &Args, words: &[&str], src: &Source) -> CResult<i32> {
        let block = a.path().get(1) == Some(&"block");
        let n = a.int("slotId").unwrap_or(0);
        let kind = if block { "slot.container" } else { a.str("slotType").unwrap_or("") };
        let Some(slot) = java_slot(kind, n) else { return fail(format!("{kind} has no slot {n}")) };
        let Some(&[number]) = crate::command::args::slot_range(&slot).as_deref() else { return fail(format!("{kind} has no slot {n}")) };
        let keep = a.str("oldItemHandling") == Some("keep");
        // The words after the slot's number and what becomes of the old item: the item, how many.
        let at = if block { 7 } else { 5 } + a.has("oldItemHandling") as usize;
        let item = words.get(at).copied().unwrap_or("air");
        let with = format!("with {item} {}", a.int("amount").unwrap_or(1));
        let targets: Vec<String> = if block {
            let pos = self.arg_loaded_pos(a, "position", src)?;
            if keep && self.containers.get(&pos).is_some_and(|c| c.items.get(n as usize).is_some_and(|i| !i.is_empty())) {
                return fail("Something is in that slot already");
            }
            vec![format!("block {} {} {}", pos[0], pos[1], pos[2])]
        } else if keep {
            let ids = self.arg_entities(a, "target", src)?;
            let free = ids.iter().filter(|&&id| self.in_ent_level(id, |s| s.entity_slot(id, number).is_some_and(|i| i.is_empty()))).copied().collect::<Vec<_>>();
            if free.is_empty() {
                return fail("Something is in that slot already");
            }
            free.iter().filter_map(|&id| self.ent_anywhere(id)).map(|e| format!("entity {}", e.uuid)).collect()
        } else {
            vec![format!("entity {}", words.get(2).copied().unwrap_or("@s"))]
        };
        for t in &targets {
            self.own_chain(|s| s.run_command(src.clone(), &format!("item replace {t} {slot} {with}")));
        }
        Ok(targets.len() as i32)
    }

    /// `/titleraw`, and `/tellraw` with a text of Bedrock's: its clients translate for themselves,
    /// Java's get one of their own texts.
    fn cmd_raw(&mut self, a: &Args, words: &[&str], src: &Source) -> CResult<i32> {
        let place = if a.path()[0] == "tellraw" { None } else { Some(a.str("titleLocation").unwrap_or(a.path().get(2).copied().unwrap_or(""))) };
        let kind = match place {
            None => None,
            Some("title") => Some(TitleKind::Title),
            Some("subtitle") => Some(TitleKind::Subtitle),
            Some("actionbar") => Some(TitleKind::ActionBar),
            // The rest is as Java's `/title`.
            Some(_) => {
                let line = format!("title {}", words[1..].join(" "));
                self.own_chain(|s| s.run_command(src.clone(), &line));
                return Ok(1);
            }
        };
        let targets = self.arg_players(a, if place.is_some() { "player" } else { "target" }, src)?;
        let raw: serde_json::Value = match serde_json::from_str(a.str("text").unwrap_or("")) {
            Ok(v) => v,
            Err(e) => return fail(format!("That is no raw text: {e}")),
        };
        if raw.get("rawtext").and_then(|l| l.as_array()).is_none() {
            return fail("A raw text is written {\"rawtext\":[...]}");
        }
        let read = |v: &serde_json::Value| crate::game::component_format::text(&crate::game::predicate::json_tag(v)).result().map(Text);
        let whole = match read(&java_text(&raw)) {
            Ok(t) => t,
            Err(e) => return fail(format!("That is no raw text: {e}")),
        };
        for &id in &targets {
            let bedrock = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock);
            let ev = if bedrock {
                Event::Cmd(Arc::new(CmdEvent::ForBedrock(ForBedrock::Raw { kind, json: format!("{}\n", self.raw_for(&raw, src, id)?) })))
            } else {
                let text = self.resolve_text(&whole, src, Some(id), 0)?;
                match kind {
                    Some(kind) => Event::Cmd(Arc::new(CmdEvent::Title { kind, text })),
                    None => Event::Message { text: Arc::new(text), overlay: false },
                }
            };
            if let Some(p) = self.players.get(&id) {
                p.send(ev);
            }
        }
        if place.is_some() {
            let names = self.names_of(&targets);
            ok!(self, src, Text::plain(format!("Showed it to {names}")), true);
        }
        Ok(targets.len() as i32)
    }

    /// A raw text as a player's client gets it: with names and scores in place of who is meant.
    fn raw_for(&mut self, raw: &serde_json::Value, src: &Source, id: i32) -> CResult<serde_json::Value> {
        use serde_json::{Value, json};
        let mut out = Vec::new();
        for v in raw.get("rawtext").and_then(Value::as_array).into_iter().flatten() {
            if v.get("rawtext").is_some() {
                let inner = self.raw_for(v, src, id)?;
                out.extend(inner["rawtext"].as_array().cloned().unwrap_or_default());
            } else if let Some(key) = v.get("translate").and_then(Value::as_str) {
                let with = match v.get("with") {
                    Some(w @ Value::Object(_)) => Some(w.clone()),
                    // Plain words: Mojang's server makes texts of them.
                    Some(Value::Array(l)) => Some(json!({ "rawtext": l.iter().map(|w| if w.is_string() { json!({ "text": w }) } else { w.clone() }).collect::<Vec<_>>() })),
                    _ => None,
                };
                out.push(match with {
                    Some(w) => json!({ "translate": key, "with": self.raw_for(&w, src, id)? }),
                    None => json!({ "translate": key }),
                });
            } else if let Some(text) = v.get("text").and_then(Value::as_str) {
                out.push(json!({ "text": text }));
            } else {
                let tag = crate::game::predicate::json_tag(v);
                let Ok(text) = crate::game::component_format::text(&tag).result() else { continue };
                let text = self.resolve_text(&Text(text), src, Some(id), 0)?;
                out.push(json!({ "text": text.to_bedrock() }));
            }
        }
        Ok(json!({ "rawtext": out }))
    }

    fn cmd_testforblock(&mut self, pos: [i32; 3], want: &BlockPredicate, src: &Source) -> CResult<i32> {
        let [x, y, z] = pos;
        if !self.block_matches(want, pos) {
            let there = crate::data::blocks::registry().block_of(self.bs(pos)).name;
            return fail(format!("The block at {x}, {y}, {z} is {there}"));
        }
        ok!(self, src, Text::plain(format!("Found the block at {x}, {y}, {z}")), false);
        Ok(1)
    }

    /// What of these commands still holds for a player who comes back.
    pub(in crate::game::sim) fn tell_own_of_bedrock(&self, id: i32) {
        let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Bedrock) else { return };
        // Its own body: effects that last from the time before, swirls, flames.
        p.send(Event::Look { id, look: p.snap.look.clone() });
        let locks = p.extra.int(LOCKS).unwrap_or(0) as u32;
        if locks != 0 {
            self.tell_bedrock(&[id], ForBedrock::Locks(locks));
        }
        let fogs = self.fogs_of(id);
        if !fogs.is_empty() {
            self.tell_bedrock(&[id], ForBedrock::Fogs(fogs.into_iter().map(|f| f.0).collect()));
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::interact_tests::drain;
    use crate::game::sim::redstone_tests::sim;

    type Ears = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

    /// What somebody is told by a line they type: the lines, and what else commands do.
    fn typed(s: &mut Sim, id: i32, rx: &mut Ears, line: &str) -> (Vec<String>, Vec<String>) {
        drain(rx);
        s.player_command(id, line);
        let (mut lines, mut cmds) = (Vec::new(), Vec::new());
        for e in drain(rx) {
            match &*e {
                Event::Message { text, .. } => lines.push(text.to_plain()),
                Event::Cmd(c) => cmds.push(format!("{c:?}")),
                _ => {}
            }
        }
        (lines, cmds)
    }

    fn operator(s: &mut Sim, at: [f64; 3], edition: Edition) -> (i32, Ears) {
        let (id, rx) = join(s, at);
        s.players.get_mut(&id).unwrap().snap.edition = edition;
        let name = s.players[&id].snap.name.to_string();
        s.console_command(&format!("op {name}"), false);
        (id, rx)
    }

    #[test]
    fn every_line_is_read() {
        let tree = own_tree();
        let ctx = ParseCtx::new(2);
        for (name, ..) in COMMANDS {
            assert!(tree.command(name).is_some(), "{name}");
        }
        for line in [
            "camera @s set minecraft:free ease 1 linear pos ~2 ~5 ~ facing @s",
            "camera @s set minecraft:free pos ~ ~5 ~ rot 30 90",
            "camera @s set minecraft:follow_orbit view_offset 1 2 entity_offset 0 1 0",
            "camera @s set minecraft:free default",
            "camera @s fade",
            "camera @s fade color 255 0 0",
            "event entity @e[type=cow] minecraft:ageable_grow_up",
            "event entity @s wololo",
            "camerashake add @a",
            "camerashake add @a 4 2.5 positional",
            "clearspawnpoint",
            "music play music.game 0.5 1 loop",
            "replaceitem block ~ ~ ~ slot.container 3 keep stone 4 0",
            "replaceitem entity @e[type=pig] slot.armor 0 stone",
            "testforblocks 0 0 0 1 1 1 2 2 2 masked",
            "toggledownfall",
            "tickingarea add circle ~ ~ ~ 2 round true",
            "tickingarea remove here",
            "tickingarea remove ~ ~ ~",
            "tickingarea list all-dimensions",
            "structure save my:box ~ ~ ~ ~1 ~1 ~1 false memory",
            "structure load box ~ ~ ~ 90_degrees xz layer_by_layer 2 true true false 50 seed",
            "camera @s target_entity @s target_center_offset 0 1 0",
            "aimassist @s set 50 50 8 distance minecraft:aim_assist_default",
        ] {
            assert!(dispatch::parse(tree, line, &ctx).is_ok(), "{line}");
        }
        for line in ["camerashake add @a 5", "camera @s set minecraft:free pos ~ ~5", "hud @s hide nose", "music", "fog @s push minecraft:fog_hell"] {
            assert!(dispatch::parse(tree, line, &ctx).is_err(), "{line}");
        }
        assert_eq!(pieces("a @e[type=pig, limit=1] \"b c\" {\"x\": 1}"), ["a", "@e[type=pig, limit=1]", "\"b c\"", "{\"x\": 1}"]);
    }

    /// Java's players and whoever is no operator are answered as vanilla does; so are RCON and
    /// functions.
    #[test]
    fn only_bedrock_operators_and_the_console_have_them() {
        let mut s = sim("own-who");
        let (java, mut rj) = operator(&mut s, [0.5, -60.0, 0.5], Edition::Java);
        let (guest, mut rg) = join(&mut s, [2.5, -60.0, 0.5]);
        s.players.get_mut(&guest).unwrap().snap.edition = Edition::Bedrock;
        for (id, rx) in [(java, &mut rj), (guest, &mut rg)] {
            let (lines, _) = typed(&mut s, id, rx, "toggledownfall");
            assert!(lines[0].starts_with("Unknown or incomplete command"), "{lines:?}");
        }
        assert!(s.console_command("toggledownfall", true)[0].starts_with("Unknown or incomplete command"));
        assert!(!s.time.weather.raining);
        assert_eq!(s.console_command("toggledownfall", false), ["It starts to rain"]);
        assert!(s.time.weather.raining);
        s.console_command("toggledownfall", false);
        assert!(!s.time.weather.raining);
        let (_, words) = s.complete("camerashake add @a 1 1 ");
        assert_eq!(words, ["positional", "rotational"]);
        let tree = s.with_cross_save(None, Edition::Bedrock).unwrap();
        assert!(tree.command("camerashake").is_some());
        assert!(s.with_cross_save(None, Edition::Java).unwrap().command("camerashake").is_none());
    }

    #[test]
    fn they_do_what_they_do_on_bedrock() {
        let mut s = sim("own-deeds");
        let (id, mut rx) = operator(&mut s, [0.5, -60.0, 0.5], Edition::Bedrock);
        let mut say = |s: &mut Sim, line: &str| typed(s, id, &mut rx, line);
        assert_eq!(say(&mut s, "camerashake add @s 0.5 1.5 rotational").1, ["ForBedrock(Shake { stop: false, intensity: 0.5, seconds: 1.5, turning: true })"]);
        // Fogs, by who laid them; they are kept.
        assert_eq!(say(&mut s, "fog @s push fog_hell mine").1.len(), 0);
        say(&mut s, "fog @s push minecraft:fog_hell mine");
        assert_eq!(say(&mut s, "fog @s push minecraft:fog_ocean two").1, [r#"ForBedrock(Fogs(["minecraft:fog_hell", "minecraft:fog_ocean"]))"#]);
        assert_eq!(say(&mut s, "fog @s remove nothing").1.len(), 0);
        assert_eq!(say(&mut s, "fog @s pop two").1, [r#"ForBedrock(Fogs(["minecraft:fog_hell"]))"#]);
        assert_eq!(s.fogs_of(id).len(), 1);
        // Keys.
        say(&mut s, "inputpermission set @s jump disabled");
        assert_eq!(say(&mut s, "inputpermission set @s camera disabled").1, ["ForBedrock(Locks(66))"]);
        assert_eq!(say(&mut s, "inputpermission query @s jump").0, ["jump: 0 enabled, 1 disabled"]);
        s.tell_own_of_bedrock(id);
        assert_eq!(say(&mut s, "inputpermission set @s jump enabled").1, ["ForBedrock(Locks(2))"]);
        // How keys move them, which depends on the camera.
        assert_eq!(say(&mut s, "controlscheme @s set player_relative").1.len(), 0);
        assert_eq!(say(&mut s, "camera @s target_entity @s").1.len(), 0);
        say(&mut s, "camera @s set minecraft:free");
        assert_eq!(say(&mut s, "controlscheme @s set player_relative").1, ["ForBedrock(Scheme(3))"]);
        assert_eq!(say(&mut s, "camera @s target_entity @s").1, [format!("ForBedrock(Camera(Target(Some(({id}, None)))))")]);
        assert_eq!(say(&mut s, "camera @s clear").1, ["ForBedrock(Camera(Clear))", "ForBedrock(Scheme(0))"]);
        // Tests.
        say(&mut s, "setblock 3 -60 0 stone");
        assert_eq!(say(&mut s, "testforblock 3 -60 0 stone").0, ["Found the block at 3, -60, 0"]);
        assert_eq!(say(&mut s, "testforblock 3 -60 0 dirt").0, ["The block at 3, -60, 0 is stone"]);
        assert_eq!(say(&mut s, "testforblocks 3 -60 0 3 -60 0 4 -60 0").0, ["The blocks there are not the same"]);
        say(&mut s, "setblock 4 -60 0 stone");
        assert_eq!(say(&mut s, "testforblocks 3 -60 0 3 -60 0 4 -60 0").0, ["The same: 1 blocks"]);
        // Items.
        say(&mut s, "replaceitem entity @s slot.hotbar 2 apple 3");
        assert_eq!(say(&mut s, "replaceitem entity @s slot.hotbar 2 keep stick 1").0, ["Something is in that slot already"]);
        let there = s.entity_slot(id, 2).unwrap();
        assert_eq!((there.info().name, there.count), ("apple", 3));
        say(&mut s, "replaceitem entity @s slot.armor.head 0 keep iron_helmet");
        assert_eq!(s.entity_slot(id, 103).unwrap().info().name, "iron_helmet");
        say(&mut s, "setblock 3 -60 0 chest");
        say(&mut s, "replaceitem block 3 -60 0 slot.container 5 apple 2");
        assert_eq!(s.containers[&[3, -60, 0]].items[5].count, 2);
        // Texts.
        let name = s.players[&id].snap.name.to_string();
        let (_, cmds) = say(&mut s, r#"titleraw @s title {"rawtext":[{"text":"Hello "},{"selector":"@s"},{"translate":"%%s!","with":["a"]}]}"#);
        let want = ForBedrock::Raw {
            kind: Some(TitleKind::Title),
            json: format!("{{\"rawtext\":[{{\"text\":\"Hello \"}},{{\"text\":\"{name}\"}},{{\"translate\":\"%%s!\",\"with\":{{\"rawtext\":[{{\"text\":\"a\"}}]}}}}]}}\n"),
        };
        assert_eq!(cmds, [format!("ForBedrock({want:?})")]);
        assert!(say(&mut s, "titleraw @s times 5 20 5").1[0].starts_with("TitleTimes"));
        // Days, spawn points, events.
        say(&mut s, "daylock");
        assert!(!s.rules.bool("advance_time") && s.clock_ticks(wt::OVERWORLD).rem_euclid(DAY) == NOON);
        say(&mut s, "daylock false");
        assert!(s.rules.bool("advance_time"));
        say(&mut s, "spawnpoint @s ~ ~ ~");
        assert!(s.players[&id].extra.get("respawn").is_some());
        say(&mut s, "clearspawnpoint");
        assert!(s.players[&id].extra.get("respawn").is_none());
        say(&mut s, "mobevent minecraft:pillager_patrols_event false");
        assert!(!s.rules.bool("spawn_patrols"));
    }

    /// A Java player reads a raw text of Bedrock's as one of Java's.
    #[test]
    fn raw_texts_are_read_on_java() {
        let mut s = sim("own-raw");
        let (id, _rx) = operator(&mut s, [0.5, -60.0, 0.5], Edition::Bedrock);
        let (_, mut rj) = join(&mut s, [2.5, -60.0, 0.5]);
        drain(&mut rj);
        s.player_command(id, r#"tellraw @a {"rawtext":[{"text":"one "},{"translate":"%%s and %%s","with":["two",{"rawtext":[{"text":"three"}]}]}]}"#);
        let lines: Vec<String> = drain(&mut rj).iter().filter_map(|e| if let Event::Message { text, .. } = &**e { Some(text.to_plain()) } else { None }).collect();
        assert_eq!(lines, ["one two and three"]);
    }
}
