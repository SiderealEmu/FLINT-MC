//! Tab completion: what vanilla's server answers to a client that asks how a command could go on
//! (`ServerCommandSuggestionsProvider`, and the `SuggestionProvider`s of the commands). Clients
//! complete by themselves what every world has; they ask for the rest.

use super::*;
use crate::command::args::ScoreHolder;
use crate::command::dispatch;
use crate::command::live::{Lists, Live};
use crate::command::reader::short_id;
use crate::command::suggest::{self as complete, Builder};
use crate::command::tree::{Kind, Parser, Suggest};
use crate::game::attribute;

/// No answer is longer than this.
const MOST: usize = 1000;

type Answer = (u32, Vec<(String, Option<Text>)>);

impl Sim {
    /// A client asks how to complete a command. One question is answered each tick, always the
    /// last one.
    pub(in crate::game::sim) fn suggest(&mut self, id: i32, transaction: i32, text: String) {
        self.cmd.conns.entry(id).or_default().asked = Some((transaction, text));
        self.answer_suggestion(id);
    }

    /// Answer what a player asked last, if this tick's answer is still to come.
    pub(super) fn answer_suggestion(&mut self, id: i32) {
        let Some(c) = self.cmd.conns.get_mut(&id).filter(|c| !c.answered) else { return };
        let Some((transaction, text)) = c.asked.take() else { return };
        c.answered = true;
        let line = text.strip_prefix('/').unwrap_or(&text);
        let slash = text.len() - line.len();
        let (start, list) = match self.plugin_suggestions(id, line).or_else(|| self.cross_save_suggestions(id, line)) {
            Some(answer) => answer,
            None => {
                let Some(src) = self.player_source(id) else { return };
                self.suggestions(&src, line)
            }
        };
        // Places count in UTF-16, as Java's strings do.
        let units = |c: char| c.len_utf16() as u32;
        let from: u32 = line.chars().take(start as usize).map(units).sum::<u32>() + slash as u32;
        let len = text.chars().map(units).sum::<u32>() - from;
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Suggestions { transaction, start: from, len, list });
        }
    }

    /// How a line typed on the console can go on.
    pub(in crate::game::sim) fn complete(&mut self, typed: &str) -> (usize, Vec<String>) {
        let line = typed.trim_start().trim_start_matches('/');
        let before = typed.chars().count() - line.chars().count();
        let (start, list) = match self.plugin_suggestions(CONSOLE, line).or_else(|| self.cross_save_suggestions(CONSOLE, line)) {
            Some(answer) => answer,
            None => self.suggestions(&self.server_source(Origin::Console), line),
        };
        let mut words: Vec<String> = list.into_iter().map(|(word, _)| word).collect();
        // (`upgrade::is_command`: no command of the game's.)
        if "upgrade".starts_with(line) {
            words.push("upgrade".into());
            words.sort_unstable();
        }
        (before + start as usize, words)
    }

    /// `CommandDispatcher.getCompletionSuggestions` at the end of `line`: the character the
    /// completions begin at, and the completions.
    pub(in crate::game::sim) fn suggestions(&mut self, src: &Source, line: &str) -> Answer {
        let own = self.reading_tree(src);
        let tree = own.as_deref().unwrap_or_else(|| tree());
        let ctx = ParseCtx::new(src.level).with_selectors(self.may_select(src));
        let at = dispatch::spot(tree, line, &ctx);
        let args = Args { st: &at.stage };
        let input: Vec<char> = line.chars().collect();
        let mut all = Vec::new();
        for &child in &tree.node(at.parent).children {
            let node = tree.node(child);
            if node.level > src.level || node.hidden {
                continue;
            }
            let mut b = Builder::new(&input, at.start.min(input.len()));
            match &node.kind {
                Kind::Literal => complete::literal(&mut b, &node.name),
                Kind::Argument(parser) if node.suggest == Some(Suggest::Plugin) => self.suggest_of_plugin(&mut b, &at, src, &input, parser),
                Kind::Argument(parser) => {
                    if matches!(src.origin, Origin::Console) {
                        complete::unaided(&mut b, parser);
                    }
                    if !self.suggest_own(&mut b, &args, src, &node.name, parser, node.suggest.as_ref()) && !complete::argument(&mut b, parser) {
                        self.suggest_known(&mut b, src, parser);
                    }
                }
                Kind::Root => {}
            }
            all.append(&mut b.out);
        }
        let (start, mut list) = complete::merge(&input, all);
        list.truncate(MOST);
        (start as u32, list)
    }

    /// What this world has for an argument that completes itself.
    fn suggest_known(&self, b: &mut Builder, src: &Source, parser: &Parser) {
        match parser {
            Parser::Dimension => b.ids(Dim::all().map(|d| d.key().to_string())),
            Parser::Entity { .. } | Parser::GameProfile | Parser::ScoreHolder { .. } => {
                let names: Vec<String> = self.players.online().into_iter().filter(|p| !self.out_of_reach(src, p.snap.id)).map(|p| typed(&p.snap.name)).collect();
                complete::selector(b, self.may_select(src), &names);
            }
            Parser::Objective => b.words(self.cmd.scores.objectives.iter().map(|o| &o.name)),
            Parser::Team => b.words(self.cmd.scores.sides.teams.iter().map(|t| &t.name)),
            _ => {}
        }
    }

    /// The suggestions a command has for one of its arguments (`.suggests(...)`). False: it has
    /// none, the argument completes itself.
    fn suggest_own(&mut self, b: &mut Builder, a: &Args, src: &Source, name: &str, parser: &Parser, how: Option<&Suggest>) -> bool {
        match how {
            None => return false,
            Some(Suggest::Literal(words)) => b.words(words),
            Some(Suggest::Names(list)) => {
                self.plugins.list_names();
                b.words(self.plugins.names.get(*list).into_iter().flat_map(|l| l.iter()));
            }
            Some(Suggest::Plugin) => {}
            Some(Suggest::SummonableEntities) => {
                let games = crate::game::mob::types_gen::TYPES.iter().filter(|t| t.has(crate::game::mob::MobType::SUMMON)).map(|t| format!("minecraft:{}", t.name));
                b.named_ids(games.chain(crate::plugin::content::get().into_iter().flat_map(|c| c.mobs()).map(|m| m.id.clone())), "entity");
            }
            // (Clients know them.)
            Some(Suggest::AvailableSounds) if matches!(src.origin, Origin::Console) => b.ids(crate::game::wire::sound_names().iter().map(|n| format!("minecraft:{n}"))),
            Some(Suggest::AvailableSounds | Suggest::PostEffects) => {}
            Some(Suggest::AskServer) => return self.suggest_asked(b, a, src, name, parser),
        }
        true
    }

    fn suggest_asked(&mut self, b: &mut Builder, a: &Args, src: &Source, name: &str, parser: &Parser) -> bool {
        let command = a.st.command();
        let path = a.path();
        let admin = &self.cmd.admin;
        let online = || self.players.online().into_iter().filter(|p| !self.out_of_reach(src, p.snap.id)).map(|p| (p.snap.uuid, p.snap.name.to_string()));
        match (command, name) {
            ("op", _) => b.words(online().filter(|(uuid, name)| !admin.is_op(*uuid, name)).map(|p| typed(&p.1))),
            ("deop", _) => b.words(admin.ops.iter().map(|o| typed(&o.name))),
            ("pardon", _) => b.words(admin.bans.iter().map(|x| typed(&x.target))),
            ("pardon-ip", _) => b.words(admin.ip_bans.iter().map(|x| &x.target)),
            ("whitelist", _) if path.contains(&"add") => b.words(online().filter(|(uuid, name)| !admin.whitelist.iter().any(|w| w.0 == *uuid || w.1 == *name)).map(|p| typed(&p.1))),
            ("whitelist", _) => b.words(admin.whitelist.iter().map(|w| typed(&w.1))),
            ("advancement", "criterion") => {
                let Some(id) = a.str("advancement") else { return true };
                let list = &self.cmd.adv.tree.list;
                b.words(list.iter().filter(|x| *x.id == *id).flat_map(|x| &x.criteria));
            }
            ("attribute", "id") => b.ids(self.suggested_modifiers(a, src)),
            ("bossbar", _) => b.ids(self.cmd.bars.bars.iter().map(|x| &x.id)),
            ("execute", "id") if path.contains(&"bossbar") => b.ids(self.cmd.bars.bars.iter().map(|x| &x.id)),
            ("stopwatch" | "execute", "id") => b.ids(self.cmd.stopwatches.ids()),
            ("datapack", "name") if path.contains(&"enable") => {
                let f = &self.cmd.fns;
                b.words(f.packs.iter().filter(|p| p.features.within(f.features) && !f.selected.contains(&p.id)).map(|p| quoted(&p.id)));
            }
            ("datapack", _) => b.words(self.cmd.fns.selected.iter().map(|id| quoted(id))),
            ("schedule", _) if *parser == Parser::ResourceLocation => b.ids(self.cmd.fns.scheduled()),
            (_, _) if *parser == Parser::Function => {
                b.prefixed_ids(self.cmd.fns.tag_names(), "#");
                b.ids(self.cmd.fns.names());
            }
            ("place", "template") => b.ids(crate::world::worldgen::structure::template::ids()),
            ("random", _) => b.words(self.sequences.names()),
            ("recipe", _) => b.ids(crate::game::recipe::recipes().list.iter().filter(|r| !r.kind.is_special()).map(|r| &r.key)),
            ("scoreboard", "objective") => {
                let holders = self.suggested_holders(a, src);
                let scores = &self.cmd.scores;
                let open = |o: &Objective| holders.iter().any(|h| o.scores.get(h).is_none_or(|s| s.locked));
                b.words(scores.objectives.iter().filter(|o| o.criteria == "trigger" && open(o)).map(|o| &o.name));
            }
            ("trigger", _) => {
                let Some(me) = src.entity.map(|id| self.score_name(id)) else { return true };
                let scores = &self.cmd.scores;
                let open = |o: &Objective| o.scores.get(&me).is_some_and(|s| !s.locked);
                b.words(scores.objectives.iter().filter(|o| o.criteria == "trigger" && open(o)).map(|o| &o.name));
            }
            ("tag", _) => {
                let mut tags: Vec<String> = Vec::new();
                for id in self.suggested_entities(a, "targets", src) {
                    tags.extend(self.in_ent_level(id, |s| s.ent_tags(id).into_owned()).iter().map(|t| t.to_string()));
                }
                b.words(tags);
            }
            ("test", _) => b.shown_ids(complete::registry("test_instance"), |id| short_id(id).to_string()),
            ("time", _) => {
                // The clock `/time` is about.
                let clock = match a.str("clock") {
                    Some(id) => envattr::clock_by_id(id),
                    None => crate::world::dimtype::get(src.dim).clock,
                };
                let Some(clock) = clock else { return true };
                b.ids(if name == "timemarker" { Self::time_markers(clock) } else { Self::timelines_of(clock) });
            }
            (_, "target" | "source") if *parser == Parser::ResourceLocation => b.ids(self.cmd.storage.keys()),
            _ => return false,
        }
        true
    }

    /// The names of this world a Bedrock client completes commands with (Java clients ask). With
    /// `known`, what it was told before: lists that only change with the data packs stay.
    pub(in crate::game::sim) fn command_lists(&mut self, id: i32, known: Option<&Lists>) -> Option<Arc<Lists>> {
        let p = self.players.get(&id).filter(|p| p.snap.edition == Edition::Bedrock)?;
        let (uuid, name, clock) = (p.snap.uuid, p.snap.name.clone(), crate::world::dimtype::get(p.snap.dim).clock);
        let level = self.cmd.admin.level(uuid, &name);
        let everything = level > 0 || self.plugins.own_tree(uuid, level).is_some();
        let me = self.score_name(id);
        self.plugins.list_names();
        let (c, scores) = (&self.cmd, &self.cmd.scores);
        let mut lists = Lists::with_own(self.plugins.names.clone());
        for list in Live::ALL {
            if let Some(known) = known.filter(|_| list.of_packs()) {
                lists.set(list, known.get(list).clone());
                continue;
            }
            if !everything && list != Live::OpenTriggers {
                continue;
            }
            let triggers = || scores.objectives.iter().filter(|o| o.criteria == "trigger");
            let mut names: Vec<String> = match list {
                Live::Objectives => scores.objectives.iter().map(|o| o.name.clone()).collect(),
                Live::Triggers => triggers().map(|o| o.name.clone()).collect(),
                Live::OpenTriggers => triggers().filter(|o| o.scores.get(&me).is_some_and(|s| !s.locked)).map(|o| o.name.clone()).collect(),
                Live::Teams => scores.sides.teams.iter().map(|t| t.name.clone()).collect(),
                Live::BossBars => c.bars.bars.iter().map(|x| x.id.clone()).collect(),
                Live::Stopwatches => c.stopwatches.ids().cloned().collect(),
                Live::Storage => c.storage.keys(),
                Live::Sequences => self.sequences.names(),
                Live::Whitelist => c.admin.whitelist.iter().map(|w| w.1.to_string()).collect(),
                Live::Banned => c.admin.bans.iter().map(|x| x.target.clone()).collect(),
                Live::BannedIps => c.admin.ip_bans.iter().map(|x| x.target.clone()).collect(),
                Live::Operators => c.admin.ops.iter().map(|o| o.name.to_string()).collect(),
                Live::Scheduled => c.fns.scheduled().into_iter().map(|s| s.to_string()).collect(),
                Live::PacksOn => c.fns.selected.iter().map(|id| quoted(id)).collect(),
                Live::PacksOff => {
                    let f = &c.fns;
                    f.packs.iter().filter(|p| p.features.within(f.features) && !f.selected.contains(&p.id)).map(|p| quoted(&p.id)).collect()
                }
                Live::TimeMarkers => clock.map(Self::time_markers).unwrap_or_default(),
                Live::Timelines => clock.map(Self::timelines_of).unwrap_or_default(),
                Live::Dimensions => Dim::all().map(|d| d.key().to_string()).collect(),
                Live::Functions => c.fns.names().map(String::from).chain(c.fns.tag_names().map(|t| format!("#{t}"))).collect(),
                Live::Templates => crate::world::worldgen::structure::template::ids(),
                Live::Own(_) => Vec::new(),
            };
            names.sort_unstable();
            names.dedup();
            lists.set(list, Arc::new(names));
        }
        Some(Arc::new(lists))
    }

    /// Every two seconds: tell Bedrock clients what changed in the names commands take.
    pub(super) fn refresh_command_lists(&mut self) {
        let due = |id: i32| self.tick.wrapping_add(id as u64) % 40 == 0;
        let ids: Vec<i32> = self.players.all().filter(|p| p.snap.edition == Edition::Bedrock && due(p.snap.id)).map(|p| p.snap.id).collect();
        for id in ids {
            let known = self.cmd.conns.get(&id).and_then(|c| c.lists.clone());
            let now = self.command_lists(id, known.as_deref());
            if now == known {
                continue;
            }
            self.cmd.conns.entry(id).or_default().lists = now.clone();
            if let (Some(p), Some(now)) = (self.players.get(&id), now) {
                p.send(Event::CommandLists(now));
            }
        }
    }

    /// Other data packs are in force: Bedrock clients get the whole list of commands again.
    pub(super) fn resend_command_lists(&mut self) {
        let ids: Vec<i32> = self.players.all().filter(|p| p.snap.edition == Edition::Bedrock).map(|p| p.snap.id).collect();
        for id in ids {
            self.send_commands(id);
        }
    }

    /// `EntityArgument.getSuggestedEntities`: whom an argument before this one means.
    fn suggested_entities(&mut self, a: &Args, name: &str, src: &Source) -> Vec<i32> {
        match a.get(name) {
            Some(Arg::Entity(s)) => {
                let s = s.clone();
                self.select(&s, src).unwrap_or_default()
            }
            _ => Vec::new(),
        }
    }

    /// `ScoreHolderArgument.getSuggestedNames`.
    fn suggested_holders(&mut self, a: &Args, src: &Source) -> Vec<Holder> {
        match a.get("targets") {
            Some(Arg::ScoreHolder(ScoreHolder::Selector(s))) => {
                let s = s.clone();
                self.select(&s, src).unwrap_or_default().into_iter().map(|id| self.score_name(id)).collect()
            }
            _ => self.score_holders(a, "targets", src).unwrap_or_default().into_vec(),
        }
    }

    /// The modifiers of an attribute of a living entity.
    fn suggested_modifiers(&mut self, a: &Args, src: &Source) -> Vec<String> {
        let Some(at) = a.str("attribute").and_then(super::attrcmd::attr_named) else { return Vec::new() };
        let targets = self.suggested_entities(a, "target", src);
        targets.into_iter().flat_map(|id| self.in_ent_level(id, |s| s.attr_modifiers(id, at).map(|m| m.0.to_string()).collect::<Vec<_>>())).collect()
    }
}

/// A player's name as it is typed: one with a blank (Bedrock's may have some) in quotes.
fn typed(name: &str) -> String {
    if name.contains(' ') { quoted(name) } else { name.to_string() }
}

/// `StringArgumentType.escapeIfRequired`.
pub(in crate::game::sim) fn quoted(s: &str) -> String {
    if s.chars().all(crate::command::reader::Reader::is_unquoted) { s.to_string() } else { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")) }
}
