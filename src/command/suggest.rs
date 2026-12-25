//! Tab completion as Brigadier and vanilla's arguments do it (`CommandDispatcher.
//! getCompletionSuggestions`, `SuggestionsBuilder`, `SuggestionContext`). What the world knows
//! (players, objectives, functions...) comes from `game::sim::commands::suggest`.

use super::args::{self, ParseCtx};
use super::reader::{Reader, short_id};
use super::tree::Parser;
use crate::text::Text;

/// One completion: the text that takes the place of the characters from `start` to the end of
/// what was typed, and a note on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub start: usize,
    pub text: String,
    pub tip: Option<Text>,
}

/// Brigadier's `SuggestionsBuilder`: completions of what was typed from `start` on.
pub struct Builder<'a> {
    input: &'a [char],
    pub start: usize,
    rest: String,
    lower: String,
    pub out: Vec<Suggestion>,
}

impl<'a> Builder<'a> {
    pub fn new(input: &'a [char], start: usize) -> Self {
        let rest: String = input[start..].iter().collect();
        Builder { input, start, lower: rest.to_lowercase(), rest, out: Vec::new() }
    }

    /// `createOffset`: completions that begin somewhere else.
    pub fn at(&self, start: usize) -> Builder<'a> {
        Builder::new(self.input, start)
    }

    pub fn add(&mut self, other: Builder) {
        self.out.extend(other.out);
    }

    pub fn suggest(&mut self, text: impl Into<String>) {
        self.tip(text, None);
    }

    /// What is typed already is not suggested.
    pub fn tip(&mut self, text: impl Into<String>, tip: Option<Text>) {
        let text = text.into();
        if text != self.rest {
            self.out.push(Suggestion { start: self.start, text, tip });
        }
    }

    /// `SuggestionContext.suggest`: those with a word that begins like what was typed.
    pub fn words<S: AsRef<str>>(&mut self, words: impl IntoIterator<Item = S>) {
        for w in words {
            if matches(&self.lower, &w.as_ref().to_lowercase()) {
                self.suggest(w.as_ref());
            }
        }
    }

    /// `SuggestionContext.suggestResource`: ids, whose namespace need not be typed.
    pub fn ids<S: AsRef<str>>(&mut self, ids: impl IntoIterator<Item = S>) {
        self.shown_ids(ids, str::to_string);
    }

    /// Ids of things that have names, which are shown beside them.
    pub fn named_ids(&mut self, ids: impl IntoIterator<Item = String>, what: &str) {
        for id in ids {
            if id_matches(&self.lower, &id) {
                let name = Text::key(&format!("{what}.{}", id.replace([':', '/'], ".")));
                self.tip(id, Some(name));
            }
        }
    }

    /// Ids that stand there in another form.
    pub fn shown_ids<S: AsRef<str>>(&mut self, ids: impl IntoIterator<Item = S>, show: impl Fn(&str) -> String) {
        for id in ids {
            if id_matches(&self.lower, id.as_ref()) {
                self.suggest(show(id.as_ref()));
            }
        }
    }

    /// Ids behind a `#` or a `!`, which may be typed in part.
    pub fn prefixed_ids<S: AsRef<str>>(&mut self, ids: impl IntoIterator<Item = S>, prefix: &str) {
        let common = self.lower.bytes().zip(prefix.bytes()).take_while(|(a, b)| a == b).count();
        if common == 0 && !self.lower.is_empty() {
            return;
        }
        let rest = self.lower[common..].to_string();
        let any = self.lower.is_empty();
        for id in ids {
            if any || id_matches(&rest, id.as_ref()) {
                self.suggest(format!("{prefix}{}", id.as_ref()));
            }
        }
    }

    /// `suggestCoordinates` and `suggestXZCoordinates`: `~` or `^` for the numbers still missing
    /// of `n`, if the argument takes the whole.
    fn coordinates(&mut self, n: usize, parser: &Parser) {
        let mark = if self.rest.starts_with('^') { "^" } else { "~" };
        // (`String.split`: nothing for the spaces at the end.)
        let mut fields: Vec<&str> = if self.rest.is_empty() { Vec::new() } else { self.rest.split(' ').collect() };
        while fields.last().is_some_and(|f| f.is_empty()) {
            fields.pop();
        }
        let typed = fields.len();
        if typed >= n || typed == 0 && !self.rest.is_empty() {
            return;
        }
        fields.resize(n, mark);
        if args::parse(parser, &mut Reader::new(&fields.join(" ")), &ParseCtx::new(4)).is_ok() {
            let list: Vec<String> = (typed + 1..=n).map(|k| fields[..k].join(" ")).collect();
            self.words(list);
        }
    }
}

/// `SuggestionContext.matchesSubStr`: whether `name`, or a part of it behind a `.`, `_` or `/`,
/// begins like this.
fn matches(typed: &str, name: &str) -> bool {
    let mut rest = name;
    loop {
        if rest.starts_with(typed) {
            return true;
        }
        match rest.find(['.', '_', '/']) {
            Some(i) => rest = &rest[i + 1..],
            None => return false,
        }
    }
}

/// `SuggestionContext.filterResources`.
pub fn id_matches(typed: &str, id: &str) -> bool {
    if typed.contains(':') {
        return matches(typed, id);
    }
    let (space, path) = id.split_once(':').unwrap_or(("minecraft", id));
    matches(typed, space) || matches(typed, path)
}

/// `Suggestions.merge`: all in one list that takes the place of the characters from the first
/// place on, in the order of the alphabet, each once.
pub fn merge(input: &[char], all: Vec<Suggestion>) -> (usize, Vec<(String, Option<Text>)>) {
    let Some(start) = all.iter().map(|s| s.start).min() else { return (0, Vec::new()) };
    let mut out: Vec<(String, Option<Text>)> = Vec::with_capacity(all.len());
    let mut seen: std::collections::HashSet<(String, Option<String>)> = Default::default();
    for s in all {
        let text = if s.start == start { s.text } else { input[start..s.start].iter().chain(&s.text.chars().collect::<Vec<_>>()).collect() };
        if seen.insert((text.clone(), s.tip.as_ref().map(|t| format!("{t:?}")))) {
            out.push((text, s.tip));
        }
    }
    // `String.compareToIgnoreCase`.
    out.sort_by_cached_key(|(s, _)| s.chars().flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect::<String>());
    (start, out)
}

/// What can follow where an entity selector was read up to (`EntitySelectorParser.suggestions`).
/// The selector parser only keeps it when `Reader.hint` asks for it.
#[derive(Clone, Debug, Default)]
pub enum Hint {
    #[default]
    Nothing,
    /// A name, or a selector if the source may use them.
    NameOrSelector(bool),
    /// A name that began here.
    Name(usize),
    Selector,
    /// `[`
    Open,
    /// These options.
    Keys(Vec<&'static str>),
    /// `,` or `]`
    NextOrClose,
    Sort,
    GameMode {
        plain: bool,
        negated: bool,
    },
    Type {
        plain: bool,
        negated: bool,
        /// The tags that were named already.
        tags: Vec<String>,
    },
}

const SELECTORS: [(&str, &str); 6] = [("@p", "nearestPlayer"), ("@a", "allPlayers"), ("@r", "randomPlayer"), ("@s", "self"), ("@e", "allEntities"), ("@n", "nearestEntity")];

fn selectors(b: &mut Builder) {
    for (s, what) in SELECTORS {
        b.tip(s, Some(Text::key(&format!("argument.entity.selector.{what}"))));
    }
}

/// Completions of a selector or a name (`EntitySelectorParser.fillSuggestions`).
pub fn selector<S: AsRef<str>>(b: &mut Builder, allowed: bool, names: &[S]) {
    let mut r = Reader { s: b.input.into(), pos: b.start, hint: Some(Hint::Nothing), parts: 0 };
    let _ = super::selector::parse(&mut r, allowed);
    let mut b2 = b.at(r.pos);
    match r.hint.unwrap_or_default() {
        Hint::Nothing => {}
        Hint::NameOrSelector(selectors_too) => {
            b2.words(names);
            if selectors_too {
                selectors(&mut b2);
            }
        }
        Hint::Name(start) => {
            b2 = b.at(start);
            b2.words(names);
        }
        Hint::Selector => {
            b2 = b.at(r.pos - 1);
            selectors(&mut b2);
        }
        Hint::Open => b2.suggest("["),
        Hint::Keys(keys) => {
            for k in keys {
                if k.starts_with(&b2.lower) {
                    b2.tip(format!("{k}="), Some(Text::key(&format!("argument.entity.options.{k}.description"))));
                }
            }
        }
        Hint::NextOrClose => {
            b2.suggest(",");
            b2.suggest("]");
        }
        Hint::Sort => b2.words(["nearest", "furthest", "random", "arbitrary"]),
        Hint::GameMode { plain, negated } => {
            let (typed, not) = match b2.lower.strip_prefix('!') {
                Some(rest) => (rest.to_string(), true),
                None => (b2.lower.clone(), false),
            };
            for mode in super::selector::GAMEMODES.iter().filter(|m| m.starts_with(&typed)) {
                if negated && (not || typed.is_empty()) {
                    b2.suggest(format!("!{mode}"));
                }
                if plain && !not {
                    b2.suggest(*mode);
                }
            }
        }
        Hint::Type { plain, negated, tags } => {
            let types = registry("entity_type");
            if negated {
                b2.prefixed_ids(&types, "!");
            }
            if plain {
                b2.ids(&types);
            }
            if negated {
                let open: Vec<String> = registry_tags("entity_type").into_iter().filter(|t| !tags.contains(t)).collect();
                b2.prefixed_ids(&open, "#");
                b2.prefixed_ids(&open, "!#");
            }
        }
    }
    b.add(b2);
}

/// The ids of a registry's entries (without `minecraft:` in the registry's name). Empty for
/// those clients know by themselves and no argument asks the server for.
pub fn registry(reg: &str) -> Vec<String> {
    let full = |n: &str| format!("minecraft:{n}");
    match reg {
        "entity_type" => crate::data::items::ENTITY_TYPES.iter().map(|n| full(n)).chain(crate::plugin::content::get().into_iter().flat_map(|c| c.mobs()).map(|m| m.id.clone())).collect(),
        "attribute" => crate::game::mob::types_gen::attr::INFO.iter().map(|i| full(i.0)).collect(),
        "point_of_interest_type" => args::POI_TYPES.iter().map(|n| full(n)).collect(),
        "advancement" => crate::game::advancement::ids().read().iter().map(|id| id.to_string()).collect(),
        "recipe" => crate::game::recipe::recipes().list.iter().map(|r| r.key.to_string()).collect(),
        "loot_table" | "item_modifier" | "predicate" => crate::game::loot::ids(reg),
        _ => {
            let prefix = format!("{reg}/");
            let mut out: Vec<String> = crate::data::items::datapack_list(&prefix).filter_map(|p| p.strip_prefix(&prefix)).map(|n| if n.contains(':') { n.to_string() } else { full(n) }).collect();
            out.extend(crate::game::predicate::pack_ids(reg));
            out
        }
    }
}

/// The ids of a registry's tags.
pub fn registry_tags(reg: &str) -> Vec<String> {
    crate::data::items::tag_ids(reg)
}

/// What a player's game completes by itself, for whoever types on the console.
pub fn unaided(b: &mut Builder, parser: &Parser) {
    let full = |n: &&str| format!("minecraft:{n}");
    let tags = |b: &mut Builder, reg: &str| b.prefixed_ids(registry_tags(reg), "#");
    match parser {
        Parser::ItemStack | Parser::ItemPredicate => {
            if matches!(parser, Parser::ItemPredicate) {
                tags(b, "item");
            }
            b.ids(crate::data::generated::ITEM_NAMES.iter().map(full));
        }
        Parser::BlockState | Parser::BlockPredicate => {
            if matches!(parser, Parser::BlockPredicate) {
                tags(b, "block");
            }
            b.ids(crate::data::blocks::registry().blocks.iter().filter(|x| !x.name.contains(':')).map(|x| x.id()));
        }
        Parser::Particle => b.ids(crate::game::particle::NAMES.iter().map(full)),
        _ => {}
    }
}

/// Every slot name of vanilla's `SlotRanges`; `single`: those of one slot.
fn slot_names(single: bool) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (row, n) in [("container", 54), ("hotbar", 9), ("inventory", 27), ("enderchest", 27), ("mob.inventory", 8), ("horse", 15), ("player.crafting", 4)] {
        names.extend((0..n).map(|i| format!("{row}.{i}")));
        names.push(format!("{row}.*"));
    }
    names.extend(["contents", "weapon", "weapon.mainhand", "weapon.offhand", "weapon.*", "armor.head", "armor.chest", "armor.legs", "armor.feet", "armor.body", "armor.*", "saddle", "horse.chest", "player.cursor"].map(String::from));
    names.retain(|n| args::slot_range(n).is_some_and(|v| !single || v.len() == 1));
    names
}

/// What an argument completes by itself, from what every world has. What depends on the world is
/// left to the caller (`false`).
pub fn argument(b: &mut Builder, parser: &Parser) -> bool {
    match parser {
        Parser::Bool => {
            for v in ["true", "false"] {
                if v.starts_with(&b.lower) {
                    b.suggest(v);
                }
            }
        }
        Parser::BlockPos | Parser::Vec3 { .. } => b.coordinates(3, parser),
        Parser::ColumnPos | Parser::Vec2 { .. } => b.coordinates(2, parser),
        Parser::TeamColor => b.words(&args::TEAM_COLORS[..16]),
        Parser::HexColor => b.words(["F00", "FF0000"]),
        Parser::Operation => b.words(["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"]),
        Parser::ScoreboardSlot => {
            b.words(["list", "sidebar", "below_name"]);
            b.words(args::TEAM_COLORS[..16].iter().map(|c| format!("sidebar.team.{c}")));
        }
        Parser::EntityAnchor => b.words(["feet", "eyes"]),
        Parser::ItemSlot => b.words(slot_names(true)),
        Parser::ItemSlots => b.words(slot_names(false)),
        Parser::Gamemode => b.words(super::selector::GAMEMODES),
        Parser::Heightmap => b.words(args::HEIGHTMAPS),
        Parser::TemplateMirror => b.words(args::MIRRORS),
        Parser::TemplateRotation => b.words(args::ROTATIONS),
        Parser::SwingAnimation => b.words(args::SWINGS),
        Parser::Time(_) => {
            let mut r = Reader { s: b.input.into(), pos: b.start, hint: None, parts: 0 };
            if r.read_float().is_ok() {
                let mut units = b.at(r.pos);
                units.words(["d", "s", "t", ""]);
                b.add(units);
            }
        }
        Parser::ObjectiveCriteria => {
            b.words(crate::game::stats::SIMPLE_CRITERIA);
            b.words(args::TEAM_COLORS[..16].iter().flat_map(|c| [format!("teamkill.{c}"), format!("killedByTeam.{c}")]));
            b.words(crate::game::stats::every().filter_map(|s| s.criterion()));
        }
        Parser::Resource(reg) => b.ids(registry(short_id(reg))),
        Parser::ResourceSelector(reg) => b.ids(registry(short_id(reg))),
        Parser::ResourceOrTag(reg) => {
            b.prefixed_ids(registry_tags(short_id(reg)), "#");
            b.ids(registry(short_id(reg)));
        }
        Parser::LootTable(_) => b.ids(registry("loot_table")),
        Parser::LootModifier(_) => b.ids(registry("item_modifier")),
        Parser::LootPredicate(_) => b.ids(registry("predicate")),
        Parser::ContextIntProvider(_) => b.ids(registry("context_int_provider")),
        Parser::ContextFloatProvider(_) => b.ids(registry("context_float_provider")),
        Parser::Feature => b.ids(registry("worldgen/feature")),
        Parser::Dialog => b.ids(registry("dialog")),
        Parser::SlotSource(_) => {
            b.words(slot_names(false));
            b.ids(registry("slot_source"));
        }
        Parser::Dimension | Parser::Entity { .. } | Parser::GameProfile | Parser::ScoreHolder { .. } | Parser::Objective | Parser::Team | Parser::Function => return false,
        // Clients complete the game's items and blocks by themselves.
        Parser::ItemStack | Parser::ItemPredicate => {
            for i in crate::plugin::content::get().into_iter().flat_map(|c| &c.items) {
                if id_matches(&b.lower, &i.id) {
                    b.tip(i.id.clone(), Some(Text::plain(i.display.clone())));
                }
            }
        }
        Parser::BlockState | Parser::BlockPredicate => b.ids(crate::plugin::content::get().into_iter().flat_map(|c| &c.blocks).map(|x| &x.id)),
        // Written-out data and particles too.
        _ => {}
    }
    true
}

/// A literal, however its letters were typed.
pub fn literal(b: &mut Builder, name: &str) {
    if name.to_lowercase().starts_with(&b.lower) {
        b.suggest(name);
    }
}
