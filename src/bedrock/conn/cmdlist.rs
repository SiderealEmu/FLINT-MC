//! AvailableCommands: how Bedrock clients learn which commands there are, so that they can
//! complete what is typed and show what may follow. They complete everything by themselves
//! (Java clients ask the server for some of it), so the packet holds the names of items, blocks,
//! mobs and so on too; what changes while the game runs (objectives, teams...) comes in lists
//! that are updated with UpdateSoftEnum.
//!
//! The server reads Java's syntax, which knows more than these parameters say (item components,
//! block states, `@e[distance=..5]`): the last form of every such command takes any text, so
//! that no client holds back what does not fit the others.

use crate::command::live::{Lists, Live};
use crate::command::suggest;
use crate::command::tree::{Kind, Parser, ROOT, Suggest, Tree};
use crate::net::buf::Put;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Parameter types of the game, as protocol 26.70 numbers them.
mod ty {
    pub const INT: u32 = 1;
    pub const FLOAT: u32 = 3;
    /// A number that may be relative (`~5`).
    pub const VALUE: u32 = 4;
    pub const OPERATOR: u32 = 6;
    pub const COMPARE_OPERATOR: u32 = 7;
    pub const TARGET: u32 = 8;
    /// A target or `*`.
    pub const WILDCARD_TARGET: u32 = 10;
    pub const INT_RANGE: u32 = 23;
    pub const STRING: u32 = 56;
    pub const BLOCK_POSITION: u32 = 64;
    pub const POSITION: u32 = 65;
    pub const MESSAGE: u32 = 67;
    pub const RAW_TEXT: u32 = 70;
    pub const COMMAND: u32 = 87;
}

const ARG_VALID: u32 = 0x10_0000;
const ARG_ENUM: u32 = 0x20_0000;
const ARG_SOFT_ENUM: u32 = 0x400_0000;
/// Show the list's name instead of its words.
const OPTION_COLLAPSE: u8 = 1;
/// So many words of a command are shown one by one.
const SHOWN_WORDS: usize = 12;
/// A command has no more forms than this; one with more is described less deeply.
const MOST_FORMS: usize = 48;
/// The same for a command that goes on with another part of itself (`/execute`).
const MOST_CHAIN_FORMS: usize = 96;

/// What a parameter takes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Takes {
    /// One of the game's own types.
    Type(u32),
    /// Data or text in a syntax Bedrock does not know: everything to the end of the line when it
    /// comes last, else one word.
    Loose,
    /// One of the command's own words.
    Words(Vec<String>),
    /// A name out of a list every world has (`names`).
    Name(&'static str),
    /// An entry of a registry.
    Entry(String),
    /// A name out of a list that changes.
    Live(Live),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Param {
    /// (Empty for words: they are named after what stands before them.)
    name: String,
    takes: Takes,
    optional: bool,
}

/// One way to write a command: its parameters.
type Form = Vec<Param>;

fn param(name: &str, takes: Takes) -> Param {
    Param { name: name.to_string(), takes, optional: false }
}

/// The parameters an argument of the tree becomes.
fn argument(path: &[&str], name: &str, parser: &Parser, how: Option<&Suggest>) -> Form {
    if let Some(list) = Live::of(path, name, parser, how) {
        return vec![param(name, Takes::Live(list))];
    }
    let one = |t: Takes| vec![param(name, t)];
    let two = |a: &str, b: &str| {
        let own = |s: &str| if name == "to" { format!("to_{s}") } else { s.to_string() };
        vec![param(&own(a), Takes::Type(ty::VALUE)), param(&own(b), Takes::Type(ty::VALUE))]
    };
    let number = matches!(parser, Parser::Integer(..) | Parser::Float(..) | Parser::Time(_));
    match how {
        Some(Suggest::Literal(words)) if !number => return one(Takes::Words(words.clone())),
        Some(Suggest::AvailableSounds) => return one(Takes::Name("sound")),
        Some(Suggest::SummonableEntities) => return one(Takes::Name("mob")),
        _ => {}
    }
    let entry = |reg: &str| one(Takes::Entry(crate::command::reader::short_id(reg).to_string()));
    match parser {
        Parser::Bool => one(Takes::Words(vec!["true".into(), "false".into()])),
        Parser::Integer(..) | Parser::Long(..) | Parser::Time(_) => one(Takes::Type(ty::INT)),
        Parser::Float(..) | Parser::Double(..) => one(Takes::Type(ty::FLOAT)),
        Parser::Angle => one(Takes::Type(ty::VALUE)),
        Parser::IntRange => one(Takes::Type(ty::INT_RANGE)),
        Parser::BlockPos => one(Takes::Type(ty::BLOCK_POSITION)),
        Parser::Vec3 { .. } => one(Takes::Type(ty::POSITION)),
        Parser::ColumnPos | Parser::Vec2 { .. } => two("x", "z"),
        Parser::Rotation => two("yaw", "pitch"),
        Parser::Entity { .. } | Parser::GameProfile => one(Takes::Type(ty::TARGET)),
        Parser::ScoreHolder { .. } => one(Takes::Type(ty::WILDCARD_TARGET)),
        Parser::Message => one(Takes::Type(ty::MESSAGE)),
        Parser::Operation => one(Takes::Type(ty::OPERATOR)),
        Parser::ItemStack | Parser::ItemPredicate => one(Takes::Name("item")),
        Parser::BlockState | Parser::BlockPredicate => one(Takes::Name("block")),
        Parser::Particle => one(Takes::Name("particle")),
        Parser::Gamemode => one(Takes::Name("gamemode")),
        Parser::ItemSlot => one(Takes::Name("slot")),
        Parser::ItemSlots | Parser::SlotSource(_) => one(Takes::Name("slots")),
        Parser::ScoreboardSlot => one(Takes::Name("display_slot")),
        Parser::ObjectiveCriteria => one(Takes::Name("criterion")),
        Parser::TeamColor => one(Takes::Name("color")),
        Parser::EntityAnchor => one(Takes::Name("anchor")),
        Parser::Heightmap => one(Takes::Name("heightmap")),
        Parser::TemplateMirror => one(Takes::Name("mirror")),
        Parser::TemplateRotation => one(Takes::Name("rotation")),
        Parser::SwingAnimation => one(Takes::Name("animation")),
        Parser::Resource(reg) | Parser::ResourceOrTag(reg) | Parser::ResourceSelector(reg) => entry(reg),
        Parser::LootTable(_) => entry("loot_table"),
        Parser::LootModifier(_) => entry("item_modifier"),
        Parser::LootPredicate(_) => entry("predicate"),
        Parser::Feature => entry("worldgen/feature"),
        Parser::Dialog => entry("dialog"),
        Parser::Swizzle | Parser::Uuid | Parser::Word | Parser::QuotedString | Parser::ResourceLocation | Parser::HexColor => one(Takes::Type(ty::STRING)),
        _ => one(Takes::Loose),
    }
}

/// The names of a registry's entries. (Clients of Java know some registries by themselves.)
fn entries(reg: &str) -> Vec<String> {
    match reg {
        "mob_effect" => crate::data::items::MOB_EFFECTS.iter().map(|n| n.to_string()).collect(),
        "recipe" => crate::game::recipe::recipes().list.iter().filter(|r| !r.kind.is_special()).map(|r| r.key.to_string()).collect(),
        _ => suggest::registry(reg),
    }
}

/// The names of a list every world has.
fn names(list: &str) -> Vec<String> {
    let content = crate::plugin::content::get();
    let words = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let of = |p: Parser| {
        let mut b = suggest::Builder::new(&[], 0);
        suggest::argument(&mut b, &p);
        b.out.into_iter().map(|s| s.text).collect::<Vec<_>>()
    };
    match list {
        "item" => {
            let own = content.into_iter().flat_map(|c| &c.items).map(|i| i.id.clone());
            crate::data::items::ITEMS.iter().map(|i| i.name.to_string()).chain(own).collect()
        }
        "block" => crate::data::blocks::registry().blocks.iter().map(|b| b.id().into_owned()).collect(),
        "mob" => {
            let game = crate::game::mob::types_gen::TYPES.iter().filter(|t| t.has(crate::game::mob::MobType::SUMMON)).map(|t| t.name.to_string());
            game.chain(content.into_iter().flat_map(|c| c.mobs()).map(|m| m.id.clone())).collect()
        }
        "particle" => (0..).map(crate::game::particle::name).take_while(|n| !n.is_empty()).map(String::from).collect(),
        "sound" => crate::bedrock::sounds::names(),
        "gamemode" => words(&crate::command::selector::GAMEMODES),
        "slot" => of(Parser::ItemSlot),
        "slots" => of(Parser::ItemSlots),
        "display_slot" => of(Parser::ScoreboardSlot),
        // (Not the thousands about each block and item.)
        "criterion" => of(Parser::ObjectiveCriteria).into_iter().filter(|c| !c.contains(':')).collect(),
        "color" => of(Parser::TeamColor),
        "anchor" => of(Parser::EntityAnchor),
        "heightmap" => of(Parser::Heightmap),
        "mirror" => of(Parser::TemplateMirror),
        "rotation" => of(Parser::TemplateRotation),
        "animation" => of(Parser::SwingAnimation),
        _ => Vec::new(),
    }
}

/// Reads the forms of commands out of the tree, as far as a permission level goes.
struct Forms<'a> {
    tree: &'a Tree,
    level: u8,
}

impl<'a> Forms<'a> {
    fn children(&self, id: u32) -> impl Iterator<Item = u32> + use<'a> {
        let (tree, level) = (self.tree, self.level);
        tree.node(id).children.iter().copied().filter(move |&k| tree.node(k).level <= level)
    }

    /// All ways to go on after a node, `depth` arguments and words deep.
    fn after(&self, id: u32, path: &mut Vec<&'a str>, depth: usize) -> Vec<Form> {
        let node = self.tree.node(id);
        let mut out: Vec<Form> = Vec::new();
        match node.redirect {
            Some(ROOT) => out.push(vec![param("command", Takes::Type(ty::COMMAND))]),
            // `/execute as @a ...`: what it runs, or its next part.
            Some(next) => {
                let words = |run: bool| -> Vec<String> {
                    let kids = self.children(next).map(|k| self.tree.node(k)).filter(|n| n.kind == Kind::Literal);
                    kids.filter(|n| (n.redirect == Some(ROOT)) == run).map(|n| n.name.to_string()).collect()
                };
                let (run, others) = (words(true), words(false));
                if !run.is_empty() {
                    out.push(vec![param("", Takes::Words(run)), param("command", Takes::Type(ty::COMMAND))]);
                }
                out.push(vec![param("next", Takes::Words(others)), Param { optional: true, ..param("args", Takes::Loose) }]);
            }
            None => {}
        }
        if depth == 0 {
            if self.children(id).next().is_some() {
                out.push(vec![param("args", Takes::Loose)]);
            }
        } else {
            // Words after which the same follows are one parameter.
            let mut groups: Vec<(Vec<String>, Vec<Form>)> = Vec::new();
            for k in self.children(id) {
                let kid = self.tree.node(k);
                path.push(&kid.name);
                let next = self.after(k, path, depth - 1);
                path.pop();
                match &kid.kind {
                    Kind::Argument(parser) => {
                        let first = argument(path, &kid.name, parser, kid.suggest.as_ref());
                        out.extend(next.into_iter().map(|f| first.iter().cloned().chain(f).collect()));
                    }
                    _ => match groups.iter_mut().find(|g| g.1 == next && is_sign(&g.0[0]) == is_sign(&kid.name)) {
                        Some(g) => g.0.push(kid.name.to_string()),
                        None => groups.push((vec![kid.name.to_string()], next)),
                    },
                }
            }
            for (words, next) in groups {
                let takes = if is_sign(&words[0]) { Takes::Type(ty::COMPARE_OPERATOR) } else { Takes::Words(words) };
                out.extend(next.into_iter().map(|f| std::iter::once(param("", takes.clone())).chain(f).collect()));
            }
        }
        if node.executable {
            // Nothing more need follow.
            let mut told = false;
            for f in &mut out {
                if f[1..].iter().all(|p| p.optional) {
                    f[0].optional = true;
                    told = true;
                }
            }
            if !told {
                out.insert(0, Vec::new());
            }
        }
        out
    }

    /// Whether something in a command leads back to its beginning.
    fn goes_on(&self, id: u32) -> bool {
        self.children(id).any(|k| self.tree.node(k).redirect.is_some_and(|to| to != ROOT) || self.goes_on(k))
    }

    /// The forms of a command, as deep as the number of forms allows.
    fn of(&self, id: u32) -> Vec<Form> {
        let name = &self.tree.node(id).name;
        let most = if self.goes_on(id) { MOST_CHAIN_FORMS } else { MOST_FORMS };
        let mut forms = Vec::new();
        for depth in (0..=12).rev() {
            forms = self.after(id, &mut vec![name], depth);
            let mut seen = HashSet::new();
            forms.retain(|f| seen.insert(f.clone()));
            if forms.len() < most {
                break;
            }
        }
        // Any text, where one of the others may be too narrow.
        let wide = |f: &Form| f.first().is_some_and(|p| p.takes == Takes::Loose);
        if !forms.iter().any(wide) && forms.iter().flatten().any(|p| !matches!(p.takes, Takes::Words(_))) {
            forms.push(vec![param("args", Takes::Loose)]);
        }
        forms
    }
}

/// `<`, `>=` and so on, which `/execute if score` compares with.
fn is_sign(word: &str) -> bool {
    word.chars().all(|c| "<=>".contains(c))
}

/// Long lists in the order of the alphabet.
fn sorted(mut names: Vec<String>) -> Vec<String> {
    if names.len() > SHOWN_WORDS {
        names.sort_unstable();
        names.dedup();
    }
    names
}

/// Without `minecraft:`, which need not be typed.
fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// The lists of a packet, and the words in them, each once.
#[derive(Default)]
struct Enums {
    values: Vec<String>,
    value_index: HashMap<String, u32>,
    lists: Vec<(String, Vec<u32>)>,
    by_words: HashMap<Vec<u32>, u32>,
    named: HashSet<String>,
}

impl Enums {
    /// The number of a list of these words; `name` is the name it gets if it is new.
    fn list<S: AsRef<str>>(&mut self, name: &str, words: impl IntoIterator<Item = S>) -> u32 {
        let mut index = Vec::new();
        for w in words {
            let w = short(w.as_ref());
            let i = match self.value_index.get(w) {
                Some(&i) => i,
                None => {
                    let i = self.values.len() as u32;
                    self.values.push(w.to_string());
                    self.value_index.insert(w.to_string(), i);
                    i
                }
            };
            index.push(i);
        }
        if let Some(&i) = self.by_words.get(&index) {
            return i;
        }
        let mut own = name.to_string();
        let mut n = 2;
        while !self.named.insert(own.clone()) {
            own = format!("{name}{n}");
            n += 1;
        }
        let i = self.lists.len() as u32;
        self.by_words.insert(index.clone(), i);
        self.lists.push((own, index));
        i
    }
}

/// The name of a list in the packet and of what stands in it.
fn list_name(list: Live) -> &'static str {
    match list {
        Live::Own(name) => name,
        Live::Objectives => "objective_name",
        Live::Triggers => "trigger_name",
        Live::OpenTriggers => "open_trigger_name",
        Live::Teams => "team_name",
        Live::BossBars => "boss_bar_name",
        Live::Stopwatches => "stopwatch_name",
        Live::Storage => "storage_name",
        Live::Sequences => "sequence_name",
        Live::Whitelist => "whitelisted_name",
        Live::Banned => "banned_name",
        Live::BannedIps => "banned_ip",
        Live::Operators => "operator_name",
        Live::Scheduled => "scheduled_name",
        Live::PacksOn => "enabled_pack_name",
        Live::PacksOff => "disabled_pack_name",
        Live::TimeMarkers => "time_name",
        Live::Timelines => "timeline_name",
        Live::Dimensions => "dimension_name",
        Live::Functions => "function_name",
        Live::Templates => "template_name",
    }
}

/// The AvailableCommands packet body for a player of this permission level, and the lists in it
/// that are updated later.
pub(super) fn available_commands(t: &Tree, level: u8, lists: &Lists) -> (Vec<u8>, Vec<Live>) {
    let mut enums = Enums::default();
    let mut live: Vec<Live> = Vec::new();
    // The numbers of the lists made already.
    let mut made: HashMap<Takes, u32> = HashMap::new();

    // Aliases: top-level nodes that only redirect to another top-level command.
    let root = t.node(ROOT);
    let mut aliases: HashMap<u32, Vec<String>> = HashMap::new();
    let alias_of = |c: u32| t.node(c).redirect.filter(|to| t.node(c).children.is_empty() && root.children.contains(to));
    for &c in &root.children {
        if let Some(target) = alias_of(c).filter(|_| t.node(c).level <= level) {
            aliases.entry(target).or_default().push(t.node(c).name.to_string());
        }
    }

    let mut commands = Vec::new();
    let mut count = 0;
    let forms = Forms { tree: t, level };
    for &c in &root.children {
        let n = t.node(c);
        if n.level > level || n.hidden || alias_of(c).is_some() {
            continue;
        }
        count += 1;
        commands.str(&n.name);
        commands.str(n.description.as_deref().unwrap_or(""));
        commands.u16_le(0); // flags
        commands.str("any"); // permission: Flint only lists what the player may use
        let alias = aliases.get(&c).map_or(u32::MAX, |names| enums.list(&format!("{}Aliases", n.name), names.iter().map(|s| &**s).chain([&*n.name])));
        commands.u32_le(alias);
        commands.uvar(0); // chained subcommand offsets
        let forms = forms.of(c);
        commands.uvar(forms.len() as u32);
        for form in &forms {
            commands.bool(false); // chaining
            commands.uvar(form.len() as u32);
            // Words are named after the word before them.
            let mut before = n.name.to_string();
            for (i, p) in form.iter().enumerate() {
                let mut option = 0;
                let mut name = p.name.clone();
                let kind = match &p.takes {
                    Takes::Type(t) => ARG_VALID | t,
                    Takes::Loose => ARG_VALID | if i + 1 == form.len() { ty::RAW_TEXT } else { ty::STRING },
                    Takes::Words(words) => {
                        let mut list = match words.as_slice() {
                            [only] => only.clone(),
                            _ if name.is_empty() => before.clone(),
                            _ => name.clone(),
                        };
                        if name.is_empty() {
                            name = list.clone();
                        }
                        if words.len() > SHOWN_WORDS {
                            option = OPTION_COLLAPSE;
                            list.push_str("_name");
                        }
                        ARG_VALID | ARG_ENUM | enums.list(&list, words)
                    }
                    Takes::Name(what) => {
                        ARG_VALID | ARG_ENUM | *made.entry(p.takes.clone()).or_insert_with(|| enums.list(&format!("{what}_name"), sorted(names(what))))
                    }
                    Takes::Entry(reg) => {
                        let what = reg.rsplit('/').next().unwrap_or(reg);
                        let index = *made.entry(p.takes.clone()).or_insert_with(|| {
                            let entries = entries(reg);
                            if entries.is_empty() { u32::MAX } else { enums.list(&format!("{what}_name"), sorted(entries)) }
                        });
                        if index == u32::MAX { ARG_VALID | ty::STRING } else { ARG_VALID | ARG_ENUM | index }
                    }
                    Takes::Live(list) => {
                        let i = live.iter().position(|l| l == list).unwrap_or_else(|| {
                            live.push(*list);
                            live.len() - 1
                        });
                        ARG_VALID | ARG_SOFT_ENUM | i as u32
                    }
                };
                if let Takes::Words(words) = &p.takes
                    && let [only] = words.as_slice()
                {
                    before = only.clone();
                }
                if name.is_empty() {
                    name = "operator".into();
                }
                commands.str(&name);
                commands.u32_le(kind);
                commands.bool(p.optional);
                commands.u8(option);
            }
        }
    }

    let mut b = Vec::with_capacity(commands.len() + 16 * enums.values.len());
    b.uvar(enums.values.len() as u32);
    for v in &enums.values {
        b.str(v);
    }
    b.uvar(0); // chained subcommand values
    b.uvar(0); // suffixes
    b.uvar(enums.lists.len() as u32);
    for (name, index) in &enums.lists {
        b.str(name);
        b.uvar(index.len() as u32);
        for &i in index {
            b.u32_le(i);
        }
    }
    b.uvar(0); // chained subcommands
    b.uvar(count);
    b.extend_from_slice(&commands);
    b.uvar(live.len() as u32);
    for &list in &live {
        b.str(list_name(list));
        put_words(&mut b, lists.get(list));
    }
    b.uvar(0); // constraints of lists
    (b, live)
}

fn put_words(b: &mut Vec<u8>, words: &[String]) {
    b.uvar(words.len() as u32);
    for w in words {
        b.str(short(w));
    }
}

/// An UpdateSoftEnum packet body: these are the words of a list now.
pub(super) fn update_list(list: Live, words: &Arc<Vec<String>>) -> Vec<u8> {
    let mut b = Vec::new();
    b.str(list_name(list));
    put_words(&mut b, words);
    b.u8(2); // set
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::tree::tree;

    /// The packet as a client reads it.
    #[derive(Default)]
    struct Read {
        lists: Vec<(String, Vec<String>)>,
        live: Vec<(String, Vec<String>)>,
        /// Each command with its forms.
        commands: HashMap<String, Vec<String>>,
    }

    struct Bytes<'a>(&'a [u8]);

    impl Bytes<'_> {
        fn take(&mut self, n: usize) -> &[u8] {
            let (a, b) = self.0.split_at(n);
            self.0 = b;
            a
        }
        fn uvar(&mut self) -> usize {
            let (mut v, mut shift) = (0, 0);
            loop {
                let b = self.take(1)[0];
                v |= ((b & 0x7F) as usize) << shift;
                shift += 7;
                if b < 0x80 {
                    return v;
                }
            }
        }
        fn u32(&mut self) -> u32 {
            u32::from_le_bytes(self.take(4).try_into().unwrap())
        }
        fn str(&mut self) -> String {
            let n = self.uvar();
            String::from_utf8(self.take(n).to_vec()).unwrap()
        }
        fn strs(&mut self) -> Vec<String> {
            (0..self.uvar()).map(|_| self.str()).collect()
        }
    }

    /// `<name: type>`, and the words of short lists one by one.
    fn read(body: &[u8]) -> Read {
        let mut b = Bytes(body);
        let values = b.strs();
        assert_eq!((b.uvar(), b.uvar()), (0, 0));
        let lists: Vec<(String, Vec<String>)> = (0..b.uvar()).map(|_| (b.str(), (0..b.uvar()).map(|_| values[b.u32() as usize].clone()).collect())).collect();
        // (A client may not survive a list or a word of nothing.)
        assert!(values.iter().all(|v| !v.is_empty()) && lists.iter().all(|l| !l.0.is_empty() && !l.1.is_empty()));
        assert_eq!(b.uvar(), 0);
        let mut raw = Vec::new();
        for _ in 0..b.uvar() {
            let name = b.str();
            b.str();
            b.take(2);
            assert_eq!(b.str(), "any");
            let alias = b.u32();
            assert!(alias == u32::MAX || lists[alias as usize].1.contains(&name));
            assert_eq!(b.uvar(), 0);
            let forms: Vec<Vec<(String, u32, bool, u8)>> = (0..b.uvar())
                .map(|_| {
                    assert_eq!(b.take(1)[0], 0);
                    (0..b.uvar()).map(|_| (b.str(), b.u32(), b.take(1)[0] == 1, b.take(1)[0])).collect()
                })
                .collect();
            raw.push((name, forms));
        }
        let live: Vec<(String, Vec<String>)> = (0..b.uvar()).map(|_| (b.str(), b.strs())).collect();
        assert_eq!(b.uvar(), 0);
        assert!(b.0.is_empty());
        let show = |(name, kind, optional, option): &(String, u32, bool, u8)| {
            assert!(kind & ARG_VALID != 0 && !name.is_empty());
            let low = (kind & 0xFFFFF) as usize;
            let what = if kind & ARG_ENUM != 0 {
                let (list, words) = &lists[low];
                match words.as_slice() {
                    [only] if !optional => return only.clone(),
                    _ if words.len() <= SHOWN_WORDS && *option == 0 => words.join("|"),
                    _ => format!("{name}: {list}"),
                }
            } else if kind & ARG_SOFT_ENUM != 0 {
                format!("{name}: {}", live[low].0)
            } else {
                format!("{name}: {low}")
            };
            if *optional { format!("[{what}]") } else { format!("<{what}>") }
        };
        let mut commands = HashMap::new();
        for (name, forms) in &raw {
            for f in forms {
                // Nothing that must be there follows what may be left out.
                assert!(f.iter().skip_while(|p| !p.2).all(|p| p.2), "{name}: {f:?}");
            }
            commands.insert(name.clone(), forms.iter().map(|f| f.iter().map(show).collect::<Vec<_>>().join(" ")).collect());
        }
        Read { lists, live, commands }
    }

    #[test]
    fn commands_are_listed_by_level() {
        crate::data::blocks::registry();
        let (p0, live0) = available_commands(tree(), 0, &Lists::default());
        let (p4, live4) = available_commands(tree(), 4, &Lists::default());
        if std::env::var("SHOW").is_ok() {
            let r = read(&p4);
            println!("{} bytes, {} lists, {} for level 0", p4.len(), r.lists.len(), p0.len());
            for (name, words) in &r.lists {
                println!("  {name}: {} words, {} bytes", words.len(), words.iter().map(|w| w.len() + 1).sum::<usize>());
            }
            let mut c: Vec<_> = r.commands.iter().collect();
            c.sort();
            for (name, forms) in c {
                for f in forms {
                    println!("/{name} {f}");
                }
            }
        }
        let (r0, r4) = (read(&p0), read(&p4));
        assert!(r0.commands.contains_key("trigger") && !r0.commands.contains_key("gamerule"));
        assert!(r4.commands.contains_key("gamerule") && r4.commands.contains_key("teleport"));
        // Those without rights are told no names they could not see otherwise.
        assert_eq!(live0, [Live::OpenTriggers]);
        assert!(p0.len() < 2000 && live4.len() > 15);
        let list = |r: &Read, name: &str| r.lists.iter().find(|l| l.0 == name).unwrap_or_else(|| panic!("no list {name}")).1.clone();
        for (name, some) in [("item_name", "diamond_sword"), ("block_name", "oak_stairs"), ("mob_name", "zombie"), ("mob_effect_name", "speed"), ("sound_name", "block.anvil.land"), ("gamerule_name", "keep_inventory"), ("biome_name", "plains")] {
            assert!(list(&r4, name).contains(&some.to_string()), "{some}");
        }
        // Each list has another name, and each word is there once.
        let names: HashSet<&String> = r4.lists.iter().chain(&r4.live).map(|l| &l.0).collect();
        assert_eq!(names.len(), r4.lists.len() + r4.live.len());
    }

    #[test]
    fn the_forms_of_commands_say_what_may_follow() {
        crate::data::blocks::registry();
        let mut lists = Lists::default();
        lists.set(Live::Teams, Arc::new(vec!["red".into(), "blue".into()]));
        let (body, live) = available_commands(tree(), 4, &lists);
        let r = read(&body);
        let forms = |c: &str| r.commands[c].iter().map(|f| f.as_str()).collect::<Vec<_>>();
        assert_eq!(forms("gamemode"), ["<survival|creative|adventure|spectator> [target: 8]", "<args: 70>"]);
        assert_eq!(forms("give"), ["<targets: 8> <item: item_name> [count: 1]", "<args: 70>"]);
        assert_eq!(forms("gamerule"), ["<gamerule: gamerule_name> [true|false]", "<gamerule: gamerule_name2> [value: 1]", "<args: 70>"]);
        assert_eq!(forms("difficulty"), ["[peaceful|easy|normal|hard]"]);
        assert_eq!(forms("seed"), [""]);
        assert_eq!(forms("say"), ["<message: 67>", "<args: 70>"]);
        assert!(forms("team").contains(&"join <team: team_name> [members: 10]"));
        assert!(forms("execute").contains(&"<as|at> <targets: 8> run <command: 87>"));
        assert!(forms("execute").contains(&"<as|at> <targets: 8> <next: next_name> [args: 70]"));
        assert!(forms("scoreboard").contains(&"players operation <targets: 10> <targetObjective: objective_name> <operation: 6> <source: 10> <sourceObjective: objective_name>"));
        // Every command that takes more than its own words takes any text, too.
        for (name, f) in &r.commands {
            assert!(f.len() <= MOST_CHAIN_FORMS + 1 && (f.iter().any(|f| f.ends_with("args: 70>") || f == "[command: 70]") || !f.iter().any(|f| f.contains(": "))), "{name}: {f:?}");
        }
        assert!(live.contains(&Live::Teams));
        assert_eq!(r.live.iter().find(|l| l.0 == "team_name").unwrap().1, ["red", "blue"]);
        assert_eq!(update_list(Live::Teams, lists.get(Live::Teams)), b"\x09team_name\x02\x03red\x04blue\x02");
    }
}
