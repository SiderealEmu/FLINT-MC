//! Plugins' commands, whoever uses them: players and the console, and behind `/execute`, in
//! functions and in command blocks, where they run like the game's own. A command whose plugin
//! says how it is written (`command-spec.forms`) is read with the game's command tree, and its
//! parts reach the plugin worked out: players who are here, points in the world, items.

use super::commands::{Args, Origin, Source};
use super::plugins::{api_dim, api_stack, snbt, state_string, strip_codes};
use super::*;
use crate::command::args::{Arg, BlockInput};
use crate::command::dispatch::Spot;
use crate::command::reader::{CResult, CmdError};
use crate::command::suggest::{Builder, id_matches};
use crate::command::tree::{Parser, Tree};
use crate::plugin::{self as pl, CommandGiven, CommandSender, CommandValue, Ev, Used};
use crate::text::Text;

/// A plugin's command while it is done.
pub(super) struct Given {
    src: Source,
    /// Why the plugin will not do it: the last thing it said in red.
    refused: Option<String>,
}

fn location(src: &Source, pos: [f64; 3]) -> pl::Location {
    let [x, y, z] = pos;
    pl::Location { dimension: api_dim(src.dim), x, y, z, yaw: src.rot[0], pitch: src.rot[1] }
}

/// A block as it was typed: its id, the properties that were named and what is to be in it.
fn typed_block(b: &BlockInput) -> String {
    let mut s = state_string(b.state);
    s.truncate(s.find('[').unwrap_or(s.len()));
    if !b.props.is_empty() {
        let props: Vec<String> = b.props.iter().map(|(k, v)| format!("{k}={v}")).collect();
        s += &format!("[{}]", props.join(","));
    }
    if let Some(nbt) = &b.nbt {
        s += &snbt(nbt.clone());
    }
    s
}

impl Sim {
    /// The tree a command is read with, by who runs it (None: vanilla's): people have the
    /// commands they are told of, a plugin's before the game's own of the same name; for data
    /// packs and command blocks, which are written for the game's, it is the other way round.
    pub(super) fn reading_tree(&mut self, src: &Source) -> Option<Arc<Tree>> {
        match src.origin {
            Origin::Player(id) => {
                let uuid = self.players.get(&id)?.snap.uuid;
                self.plugins.tree_for(uuid, src.level)
            }
            Origin::Console | Origin::Rcon => self.plugins.tree(),
            Origin::Quiet | Origin::Trace | Origin::Block => self.plugins.quiet_tree(),
        }
    }

    /// Whether `minecraft:<command>` is the game's own command for them, whatever plugins have of
    /// that name: for plugins themselves, the console and operators. Others would get round a
    /// plugin's `/msg` with it, which may know whom they are not to write to. Where no plugin runs
    /// there is no such command, as in vanilla.
    pub(super) fn may_ask_the_game(&self, src: &Source) -> bool {
        self.plugins.running()
            && match src.origin {
                Origin::Player(_) => self.plugins.busy() || src.level >= 2,
                Origin::Console | Origin::Rcon => true,
                Origin::Quiet | Origin::Trace | Origin::Block => false,
            }
    }

    /// The runner of plugins' commands (and of `/plugins` and `/perm` behind `/execute`).
    pub(super) fn cmd_of_plugin(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let typed = a.st.own.clone().ok_or_else(|| CmdError::key("command.unknown.command"))?;
        let name = a.st.command();
        if matches!(name, "plugins" | "perm") {
            // Who typed it counts, not whom it is run as. (Nobody else is told of these two.)
            let who = match src.origin {
                Origin::Player(id) => Some(id),
                Origin::Console | Origin::Rcon => None,
                _ => return Err(CmdError::key("command.unknown.command")),
            };
            return if self.try_plugin_command(who, &typed.text) { Ok(1) } else { Err(CmdError::key("command.unknown.command")) };
        }
        // (A function may be older than the plugins there are now.)
        let Some(cmd) = self.plugins.command(name) else { return Err(CmdError::key("command.unknown.command")) };
        if self.plugins.busy() {
            // From inside a plugin call: it runs once that call returns.
            self.one_more_command(&cmd).map_err(|why| CmdError::new(Text::plain(why)))?;
            self.cmd.for_plugins.push_back((a.st.clone(), src.clone()));
            self.plugins.queue.push(pl::Queued::ReadCommand);
            return Ok(1);
        }
        let values = if cmd.forms.is_empty() { Vec::new() } else { self.command_values(a, &typed.kinds, src)? };
        let words: Vec<String> = typed.text.split_whitespace().skip(1).map(String::from).collect();
        self.use_plugin_command(&cmd, src, &words, values)
    }

    /// Whether a plugin may have one more plugin's command done: not if commands have set each other
    /// off without an end up to here (a plugin's `/pardon` that runs `pardon` runs itself).
    pub(super) fn one_more_command(&mut self, cmd: &pl::CommandInfo) -> Result<(), String> {
        if self.plugins.queue.takes_command() {
            return Ok(());
        }
        let name = cmd.own_name();
        let most = pl::Chain::COMMANDS;
        let mut why = format!(
            "/{name} of the plugin {} was not run: plugins' commands went on and on running each other (a chain may be {most} long)",
            self.plugins.owner_of(cmd)
        );
        if self.plugins.tree().is_some_and(|t| t.games_own(name).is_some()) {
            why += &format!(". The game's own command is minecraft:{name}");
        }
        self.plugins_go_on(&why);
        Err(why)
    }

    /// The next command that something a plugin did wanted from a plugin.
    pub(super) fn plugin_command_waiting(&mut self) {
        let Some((st, src)) = self.cmd.for_plugins.pop_front() else { return };
        self.enter(src.dim);
        if let Err(e) = self.cmd_of_plugin(&Args { st: &st }, &src) {
            self.fail(&src, e.into_msg());
        }
    }

    /// Hand a command to its plugin.
    pub(super) fn use_plugin_command(&mut self, cmd: &pl::CommandInfo, src: &Source, words: &[String], values: Vec<CommandGiven>) -> CResult<i32> {
        let sender = src.entity.and_then(|id| self.api_player(id)).map_or(CommandSender::Console, CommandSender::Player);
        let used = Used { sender, place: location(src, src.pos), values };
        let before = self.cmd.given.replace(Given { src: src.clone(), refused: None });
        let done = self.with_plugins(|rt, h| rt.on_command(h, cmd, used, words)).unwrap_or(true);
        let given = std::mem::replace(&mut self.cmd.given, before);
        if let Some(why) = given.and_then(|g| g.refused) {
            return Err(CmdError::new(Text::plain(why)));
        }
        if !done {
            return Err(CmdError::new(Text::plain(format!("Usage: {}", cmd.usage))));
        }
        Ok(1)
    }

    /// Answer whoever used the command being done.
    pub(super) fn plugin_reply(&mut self, msg: &str) {
        let Some(g) = self.cmd.given.as_ref().filter(|g| !g.src.silent) else { return };
        let origin = g.src.origin;
        let msg = if let Origin::Console | Origin::Rcon = origin { strip_codes(msg) } else { msg.to_string() };
        self.send_to(origin, Text::plain(msg));
    }

    pub(super) fn plugin_refuse(&mut self, why: &str) {
        let Some(g) = &mut self.cmd.given else { return };
        // What was said before goes out now, the last when the command ends.
        if let Some(earlier) = g.refused.replace(strip_codes(why)) {
            let src = g.src.clone();
            self.fail(&src, Text::plain(earlier));
        }
    }

    /// What the parts of a command were given, words included, in the order they were typed.
    fn command_values(&mut self, a: &Args, kinds: &[Option<Parser>], src: &Source) -> CResult<Vec<CommandGiven>> {
        let mut args = a.st.args.iter();
        let mut out = Vec::with_capacity(a.path().len());
        for (word, kind) in a.path().iter().zip(kinds).skip(1) {
            let arg = kind.as_ref().and_then(|kind| Some((kind, args.next()?)));
            let value = match arg {
                Some((kind, (name, arg))) => self.command_value(a, name, arg, kind, src)?,
                None => CommandValue::Text(word.to_string()),
            };
            out.push(CommandGiven { name: word.to_string(), value });
        }
        Ok(out)
    }

    fn command_value(&mut self, a: &Args, name: &str, arg: &Arg, kind: &Parser, src: &Source) -> CResult<CommandValue> {
        Ok(match (arg, kind) {
            (Arg::Entity(_), Parser::Entity { single: true, players: true }) => {
                let id = self.arg_player(a, name, src)?;
                CommandValue::Player(self.api_player(id).ok_or_else(|| CmdError::key("argument.entity.notfound.player"))?)
            }
            (Arg::Entity(_), Parser::Entity { players: true, .. }) => {
                let ids = self.arg_players(a, name, src)?;
                CommandValue::Players(ids.into_iter().filter_map(|id| self.api_player(id)).collect())
            }
            (Arg::Entity(_), Parser::Entity { single, .. }) => {
                let ids = if *single { vec![self.arg_entity(a, name, src)?] } else { self.arg_entities(a, name, src)? };
                let back = self.dim();
                let mut found: Vec<pl::Entity> = ids.into_iter().filter_map(|id| if self.plug_find(id) { self.api_entity(id) } else { None }).collect();
                self.enter(back);
                if found.is_empty() {
                    return Err(CmdError::key("argument.entity.notfound.entity"));
                }
                if *single { CommandValue::Entity(found.swap_remove(0)) } else { CommandValue::Entities(found) }
            }
            (Arg::Pos(_), Parser::BlockPos) => {
                let [x, y, z] = self.arg_block_pos(a, name, src)?;
                CommandValue::BlockPosition(pl::BlockPos { dimension: api_dim(src.dim), x, y, z })
            }
            (Arg::Pos(c), _) => CommandValue::Position(location(src, self.resolve_pos(c, src))),
            (Arg::Item(i), _) => {
                let stack = api_stack(&i.stack(1)?);
                CommandValue::Item(stack.ok_or_else(|| CmdError::new(Text::plain("Air is no item to name here")))?)
            }
            (Arg::Block(b), _) => CommandValue::Block(typed_block(b)),
            (Arg::Bool(b), _) => CommandValue::YesNo(*b),
            (Arg::Int(n) | Arg::Time(n), _) => CommandValue::Whole(*n),
            (Arg::Double(n), _) => CommandValue::Number(*n),
            (Arg::Id(id), Parser::Dimension) => {
                let dim = Dim::from_key(id).ok_or_else(|| CmdError::tr("argument.dimension.invalid", vec![Text::plain(id.to_string())]))?;
                CommandValue::Dimension(api_dim(dim))
            }
            (Arg::Str(s), _) => CommandValue::Text(s.clone()),
            (Arg::Id(s), _) => CommandValue::Text(s.to_string()),
            _ => return Err(CmdError::key("command.unknown.argument")),
        })
    }

    /// How a word of a plugin's command goes on, as its plugin says.
    pub(super) fn suggest_of_plugin(&mut self, b: &mut Builder, at: &Spot, src: &Source, input: &[char], parser: &Parser) {
        let start = at.start;
        let Some(cmd) = self.plugins.command(at.stage.command()) else { return };
        if !self.plugins.wants(Ev::Complete) || self.plugins.busy() {
            return;
        }
        let Some(sender) = src.entity.and_then(|id| self.api_player(id)) else { return };
        let text: String = input[at.from.min(input.len())..].iter().collect();
        let mut words: Vec<String> = text.split(' ').skip(1).filter(|w| !w.is_empty()).map(String::from).collect();
        if text.ends_with(' ') {
            words.push(String::new());
        }
        let last = words.last().cloned().unwrap_or_default();
        let list = self.with_plugins(|rt, h| rt.on_complete(h, &cmd, CommandSender::Player(sender), &words)).unwrap_or_default();
        // The rest of a line goes on word by word.
        let from = if *parser == Parser::Greedy { input.len() - last.chars().count() } else { start.min(input.len()) };
        let typed: String = input[from..].iter().collect();
        let low = typed.trim_start_matches('"').to_lowercase();
        let mut more = b.at(from);
        for s in list {
            // (`sadd` finds `minecraft:saddle`, as it does in the game's own commands.)
            if s.starts_with(typed.trim_start_matches('"')) || s.contains(':') && id_matches(&low, &s) {
                more.suggest(if *parser == Parser::Greedy { s } else { super::commands::quoted(&s) });
            }
        }
        b.add(more);
    }
}
