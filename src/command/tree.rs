//! Vanilla's command tree (the dedicated server's Brigadier dispatcher, from the data
//! generator's command report), and the Java `commands` packet built from it.

use crate::net::buf::Put;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

static TREE_Z: &[u8] = include_bytes!("../assets/commands.json.z");

/// How an argument node parses its text (vanilla `SerializableArgument` types).
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Parser {
    Angle,
    BlockPos,
    BlockPredicate,
    BlockState,
    Bool,
    /// One of these words (plugin commands: clients are told of a word and its completions).
    Choice(std::sync::Arc<[String]>),
    ColumnPos,
    Component,
    ContextFloatProvider(u32),
    ContextIntProvider(u32),
    Dialog,
    Dimension,
    Double(Option<f64>, Option<f64>),
    Entity { single: bool, players: bool },
    EntityAnchor,
    Feature,
    Float(Option<f32>, Option<f32>),
    FloatRange,
    Function,
    GameProfile,
    Gamemode,
    Greedy,
    Heightmap,
    HexColor,
    IntRange,
    Integer(Option<i32>, Option<i32>),
    ItemPredicate,
    ItemSlot,
    ItemSlots,
    ItemStack,
    Long(Option<i64>, Option<i64>),
    LootModifier(u32),
    LootPredicate(u32),
    LootTable(u32),
    Message,
    NbtCompound,
    NbtPath,
    NbtTag,
    Objective,
    ObjectiveCriteria,
    Operation,
    Particle,
    QuotedString,
    Resource(String),
    ResourceLocation,
    ResourceOrTag(String),
    ResourceSelector(String),
    Rotation,
    ScoreHolder { multiple: bool },
    ScoreboardSlot,
    SlotSource(u32),
    Style,
    SwingAnimation,
    Swizzle,
    Team,
    TeamColor,
    TemplateMirror,
    TemplateRotation,
    Time(Option<i32>),
    Uuid,
    Vec2 { center: bool },
    Vec3 { center: bool },
    Word,
}

/// Custom suggestions of an argument (vanilla `SerializableCustomSuggestion`).
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Suggest {
    AskServer,
    AvailableSounds,
    SummonableEntities,
    PostEffects,
    Literal(Vec<String>),
    /// The names in a list some plugin keeps (`gems:warps`).
    Names(#[serde(deserialize_with = "kept_name")] crate::replay::pack::Known),
    /// The plugin whose command it is says how a word goes on.
    Plugin,
}

#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Root,
    Literal,
    Argument(Parser),
}

/// A node's name, for as long as the server runs: there are few, and each is kept once.
pub fn kept(name: &str) -> &'static str {
    static NAMES: parking_lot::Mutex<std::collections::BTreeSet<&'static str>> = parking_lot::Mutex::new(std::collections::BTreeSet::new());
    let mut names = NAMES.lock();
    if let Some(n) = names.get(name) {
        return n;
    }
    let n: &'static str = Box::leak(name.into());
    names.insert(n);
    n
}

fn kept_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<crate::replay::pack::Known, D::Error> {
    <String as serde::Deserialize>::deserialize(d).map(|n| kept(&n))
}

#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Node {
    #[serde(deserialize_with = "kept_name")]
    pub name: crate::replay::pack::Known,
    pub kind: Kind,
    /// Literal children first, then arguments, each sorted by name (Brigadier's order).
    pub children: Vec<u32>,
    pub redirect: Option<u32>,
    pub executable: bool,
    /// Permission level needed to use the node (0: everyone).
    pub level: u8,
    pub suggest: Option<Suggest>,
    /// What the command does (plugin commands; Bedrock shows it in its command list).
    pub description: Option<Box<str>>,
    /// Works, but clients are not told of it (`/gems:find` where `/find` is the same).
    pub hidden: bool,
}

impl Node {
    /// The name of a plugin's command (or of `/plugins` and `/perm`).
    pub fn of_plugin(&self) -> bool {
        self.description.is_some()
    }
}

/// One part of a way to write a plugin's command.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: crate::replay::pack::Known,
    pub kind: Kind,
    pub suggest: Option<Suggest>,
    /// Permission level needed from here on, if it is more than the command's.
    pub level: u8,
}

/// A top-level command added to vanilla's (a plugin command).
#[derive(Clone, Debug)]
pub struct Extra {
    pub name: String,
    /// Permission level needed.
    pub level: u8,
    pub description: String,
    /// Clients are told of it.
    pub shown: bool,
    /// The ways to write it; none: it takes any text.
    pub forms: std::sync::Arc<[Vec<Part>]>,
}

pub struct Tree {
    pub nodes: Vec<Node>,
    /// Literal children of each node by name.
    literal_index: Vec<rustc_hash::FxHashMap<&'static str, u32>>,
    /// Argument children of each node.
    arg_children: Vec<Vec<u32>>,
    /// The game's own top-level commands, where others were added (`with_extra`).
    games: rustc_hash::FxHashMap<&'static str, u32>,
}

/// What a tree is made of, as it is written for another machine.
#[derive(serde::Serialize, serde::Deserialize)]
struct Written<'a> {
    nodes: std::borrow::Cow<'a, [Node]>,
    games: Vec<(String, u32)>,
}

impl serde::Serialize for Tree {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut games: Vec<_> = self.games.iter().map(|(name, n)| (name.to_string(), *n)).collect();
        games.sort();
        Written { nodes: (&*self.nodes).into(), games }.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Tree {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Tree, D::Error> {
        let w = Written::deserialize(d)?;
        if w.nodes.iter().flat_map(|n| n.children.iter().chain(&n.redirect)).chain(w.games.iter().map(|g| &g.1)).any(|&n| n as usize >= w.nodes.len()) {
            return Err(serde::de::Error::custom("a command goes on where there is nothing"));
        }
        let mut t = Tree { nodes: w.nodes.into_owned(), literal_index: Vec::new(), arg_children: Vec::new(), games: w.games.into_iter().map(|(name, n)| (kept(&name), n)).collect() };
        t.index();
        Ok(t)
    }
}

impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tree({} nodes)", self.nodes.len())
    }
}

pub const ROOT: u32 = 0;

/// The vanilla command tree of the running world (its experiments add commands; see
/// `game::features`).
pub fn tree() -> &'static Tree {
    use crate::game::features::{Flag, world};
    if world().has(Flag::MinecartImprovements) {
        static T: OnceLock<Tree> = OnceLock::new();
        T.get_or_init(|| vanilla_tree().with_minecart_rule())
    } else {
        vanilla_tree()
    }
}

/// The command tree of a world without experiments.
pub fn vanilla_tree() -> &'static Tree {
    static T: OnceLock<Tree> = OnceLock::new();
    T.get_or_init(|| {
        use std::io::Read;
        let mut s = String::new();
        flate2::read::ZlibDecoder::new(TREE_Z).read_to_string(&mut s).expect("command tree");
        Tree::from_json(&serde_json::from_str(&s).expect("command tree json"))
    })
}

fn level_of(perm: Option<&Value>) -> u8 {
    let Some(p) = perm else { return 0 };
    if p.get("type").and_then(Value::as_str) != Some("minecraft:require") {
        return 0;
    }
    match p.pointer("/permission/level").and_then(Value::as_str) {
        Some("moderators") => 1,
        Some("gamemasters") => 2,
        Some("admins") => 3,
        Some("owners") => 4,
        _ => 0,
    }
}

fn context_id(v: &Value) -> u32 {
    let name = v.get("context").and_then(Value::as_str).unwrap_or("");
    crate::game::loot_context::id(name).unwrap_or_else(|| panic!("unknown context key set {name}"))
}

fn parser_of(a: &Value) -> Parser {
    let ty = a.get("type").and_then(Value::as_str).unwrap_or("").trim_start_matches("minecraft:");
    let f64v = |k: &str| a.get(k).and_then(Value::as_f64);
    let i64v = |k: &str| a.get(k).and_then(Value::as_i64);
    let b = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
    let reg = || a.get("registry").and_then(Value::as_str).unwrap_or("").to_string();
    match ty {
        "angle" => Parser::Angle,
        "block_pos" => Parser::BlockPos,
        "block_predicate" => Parser::BlockPredicate,
        "block_state" => Parser::BlockState,
        "bool" => Parser::Bool,
        "column_pos" => Parser::ColumnPos,
        "component" => Parser::Component,
        "context_float_provider" => Parser::ContextFloatProvider(context_id(a)),
        "context_int_provider" => Parser::ContextIntProvider(context_id(a)),
        "dialog" => Parser::Dialog,
        "dimension" => Parser::Dimension,
        "double" => Parser::Double(f64v("min"), f64v("max")),
        "entity" => Parser::Entity { single: b("single_result"), players: b("players_only") },
        "entity_anchor" => Parser::EntityAnchor,
        "feature" => Parser::Feature,
        "float" => Parser::Float(f64v("min").map(|v| v as f32), f64v("max").map(|v| v as f32)),
        "float_range" => Parser::FloatRange,
        "function" => Parser::Function,
        "game_profile" => Parser::GameProfile,
        "gamemode" => Parser::Gamemode,
        "greedy_string" => Parser::Greedy,
        "heightmap" => Parser::Heightmap,
        "hex_color" => Parser::HexColor,
        "int_range" => Parser::IntRange,
        "integer" => Parser::Integer(i64v("min").map(|v| v as i32), i64v("max").map(|v| v as i32)),
        "item_predicate" => Parser::ItemPredicate,
        "item_slot" => Parser::ItemSlot,
        "item_slots" => Parser::ItemSlots,
        "item_stack" => Parser::ItemStack,
        "long" => Parser::Long(i64v("min"), i64v("max")),
        "loot_modifier" => Parser::LootModifier(context_id(a)),
        "loot_predicate" => Parser::LootPredicate(context_id(a)),
        "loot_table" => Parser::LootTable(context_id(a)),
        "message" => Parser::Message,
        "nbt_compound_tag" => Parser::NbtCompound,
        "nbt_path" => Parser::NbtPath,
        "nbt_tag" => Parser::NbtTag,
        "objective" => Parser::Objective,
        "objective_criteria" => Parser::ObjectiveCriteria,
        "operation" => Parser::Operation,
        "particle" => Parser::Particle,
        "quoted_string" => Parser::QuotedString,
        "resource" => Parser::Resource(reg()),
        "resource_location" => Parser::ResourceLocation,
        "resource_or_tag" => Parser::ResourceOrTag(reg()),
        "resource_selector" => Parser::ResourceSelector(reg()),
        "rotation" => Parser::Rotation,
        "score_holder" => Parser::ScoreHolder { multiple: b("multiple") },
        "scoreboard_slot" => Parser::ScoreboardSlot,
        "slot_source" => Parser::SlotSource(context_id(a)),
        "style" => Parser::Style,
        "swing_animation" => Parser::SwingAnimation,
        "swizzle" => Parser::Swizzle,
        "team" => Parser::Team,
        "team_color" => Parser::TeamColor,
        "template_mirror" => Parser::TemplateMirror,
        "template_rotation" => Parser::TemplateRotation,
        "time" => Parser::Time(i64v("min").map(|v| v as i32)),
        "uuid" => Parser::Uuid,
        "vec2" => Parser::Vec2 { center: b("auto_center") },
        "vec3" => Parser::Vec3 { center: b("auto_center") },
        "word" => Parser::Word,
        other => panic!("unknown argument type {other}"),
    }
}

impl Parser {
    /// Registry id of the type (`command_argument_type`) for the Java packet.
    pub fn java_id(&self) -> u32 {
        match self {
            Parser::Angle => 0,
            Parser::BlockPos => 1,
            Parser::BlockPredicate => 2,
            Parser::BlockState => 3,
            Parser::Bool => 4,
            Parser::ColumnPos => 5,
            Parser::Component => 6,
            Parser::ContextFloatProvider(_) => 7,
            Parser::ContextIntProvider(_) => 8,
            Parser::Dialog => 9,
            Parser::Dimension => 10,
            Parser::Double(..) => 11,
            Parser::Entity { .. } => 12,
            Parser::EntityAnchor => 13,
            Parser::Feature => 14,
            Parser::Float(..) => 15,
            Parser::FloatRange => 16,
            Parser::Function => 17,
            Parser::GameProfile => 18,
            Parser::Gamemode => 19,
            Parser::Greedy => 20,
            Parser::Heightmap => 21,
            Parser::HexColor => 22,
            Parser::IntRange => 23,
            Parser::Integer(..) => 24,
            Parser::ItemPredicate => 25,
            Parser::ItemSlot => 26,
            Parser::ItemSlots => 27,
            Parser::ItemStack => 28,
            Parser::Long(..) => 29,
            Parser::LootModifier(_) => 30,
            Parser::LootPredicate(_) => 31,
            Parser::LootTable(_) => 32,
            Parser::Message => 33,
            Parser::NbtCompound => 34,
            Parser::NbtPath => 35,
            Parser::NbtTag => 36,
            Parser::Objective => 37,
            Parser::ObjectiveCriteria => 38,
            Parser::Operation => 39,
            Parser::Particle => 40,
            Parser::QuotedString => 42,
            Parser::Resource(_) => 43,
            Parser::ResourceLocation => 44,
            Parser::ResourceOrTag(_) => 45,
            Parser::ResourceSelector(_) => 46,
            Parser::Rotation => 47,
            Parser::ScoreHolder { .. } => 48,
            Parser::ScoreboardSlot => 49,
            Parser::SlotSource(_) => 50,
            Parser::Style => 51,
            Parser::SwingAnimation => 52,
            Parser::Swizzle => 53,
            Parser::Team => 54,
            Parser::TeamColor => 55,
            Parser::TemplateMirror => 56,
            Parser::TemplateRotation => 57,
            Parser::Time(_) => 58,
            Parser::Uuid => 59,
            Parser::Vec2 { .. } => 60,
            Parser::Vec3 { .. } => 61,
            Parser::Word | Parser::Choice(_) => 62,
        }
    }

    /// The type's properties as the Java packet carries them.
    fn write_props(&self, b: &mut Vec<u8>) {
        fn bounds<T: Copy>(b: &mut Vec<u8>, min: Option<T>, max: Option<T>, put: impl Fn(&mut Vec<u8>, T)) {
            b.u8(min.is_some() as u8 | (max.is_some() as u8) << 1);
            if let Some(v) = min {
                put(b, v);
            }
            if let Some(v) = max {
                put(b, v);
            }
        }
        match self {
            Parser::Integer(lo, hi) => bounds(b, *lo, *hi, |b, v| b.i32_be(v)),
            Parser::Long(lo, hi) => bounds(b, *lo, *hi, |b, v| b.i64_be(v)),
            Parser::Float(lo, hi) => bounds(b, *lo, *hi, |b, v| b.f32_be(v)),
            Parser::Double(lo, hi) => bounds(b, *lo, *hi, |b, v| b.f64_be(v)),
            Parser::Time(lo) => bounds(b, *lo, None, |b, v| b.i32_be(v)),
            Parser::Entity { single, players } => b.u8(*single as u8 | (*players as u8) << 1),
            Parser::ScoreHolder { multiple } => b.bool(*multiple),
            Parser::Vec2 { center } | Parser::Vec3 { center } => b.bool(*center),
            Parser::Resource(r) | Parser::ResourceOrTag(r) | Parser::ResourceSelector(r) => b.str(r),
            Parser::ContextFloatProvider(c) | Parser::ContextIntProvider(c) | Parser::LootModifier(c) | Parser::LootPredicate(c) | Parser::LootTable(c) | Parser::SlotSource(c) => b.uvar(*c),
            _ => {}
        }
    }
}

/// Whether plugins added mobs, which clients cannot list by themselves.
fn has_own_mobs() -> bool {
    crate::plugin::content::get().is_some_and(|c| !c.mobs().is_empty())
}

/// What stands beside an argument in the tree Java clients are sent: they read and complete items
/// and blocks by themselves and know of no plugin's, so those are an id the server completes.
fn beside(node: &Node) -> Option<&'static str> {
    let own = crate::plugin::content::get()?;
    match &node.kind {
        Kind::Argument(Parser::ItemStack | Parser::ItemPredicate) if node.suggest.is_none() && !own.items.is_empty() => Some("plugin_item"),
        Kind::Argument(Parser::BlockState | Parser::BlockPredicate) if node.suggest.is_none() && !own.blocks.is_empty() => Some("plugin_block"),
        _ => None,
    }
}

impl Tree {
    fn from_json(root: &Value) -> Tree {
        let mut nodes: Vec<Node> = Vec::with_capacity(2600);
        let mut redirects: Vec<(u32, Vec<String>)> = Vec::new();
        fn add(v: &Value, name: &str, nodes: &mut Vec<Node>, redirects: &mut Vec<(u32, Vec<String>)>) -> u32 {
            let id = nodes.len() as u32;
            let kind = match v.get("type").and_then(Value::as_str) {
                Some("literal") => Kind::Literal,
                Some("argument") => Kind::Argument(parser_of(&v["argument"])),
                _ => Kind::Root,
            };
            let suggest = v.get("custom_suggestion").map(|s| match s.get("type").and_then(Value::as_str).unwrap_or("") {
                "minecraft:ask_server" => Suggest::AskServer,
                "minecraft:available_sounds" => Suggest::AvailableSounds,
                "minecraft:summonable_entities" => Suggest::SummonableEntities,
                "minecraft:post_effects" => Suggest::PostEffects,
                _ => Suggest::Literal(s.get("values").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()),
            });
            nodes.push(Node {
                name: kept(name),
                kind,
                children: Vec::new(),
                redirect: None,
                executable: v.get("executable").and_then(Value::as_bool).unwrap_or(false),
                level: level_of(v.get("permissions")),
                suggest,
                description: None,
                hidden: false,
            });
            if let Some(r) = v.get("redirect").and_then(Value::as_array) {
                redirects.push((id, r.iter().filter_map(|x| x.as_str().map(String::from)).collect()));
            }
            // Children in Brigadier's order (registration order), as [name, node] pairs.
            if let Some(ch) = v.get("children").and_then(Value::as_array) {
                let mut kids = Vec::with_capacity(ch.len());
                for pair in ch {
                    let name = pair[0].as_str().unwrap_or("");
                    kids.push(add(&pair[1], name, nodes, redirects));
                }
                nodes[id as usize].children = kids;
            }
            id
        }
        add(root, "", &mut nodes, &mut redirects);
        nodes.shrink_to_fit();
        let mut tree = Tree { nodes, literal_index: Vec::new(), arg_children: Vec::new(), games: Default::default() };
        for (id, path) in redirects {
            let mut at = ROOT;
            for p in &path {
                at = tree.nodes[at as usize].children.iter().copied().find(|&c| &*tree.nodes[c as usize].name == p.as_str()).expect("redirect target");
            }
            tree.nodes[id as usize].redirect = Some(at);
        }
        tree.index();
        tree
    }

    /// Fill in the literal and argument lookup tables from the nodes.
    fn index(&mut self) {
        self.literal_index.clear();
        self.arg_children.clear();
        for n in &self.nodes {
            let mut lit = rustc_hash::FxHashMap::default();
            let mut args = Vec::new();
            for &c in &n.children {
                match self.nodes[c as usize].kind {
                    Kind::Literal => {
                        lit.insert(self.nodes[c as usize].name, c);
                    }
                    _ => args.push(c),
                }
            }
            self.literal_index.push(lit);
            self.arg_children.push(args);
        }
    }

    /// A tree of these commands alone.
    pub fn of(commands: &[Extra]) -> Tree {
        let root = Node { name: "", kind: Kind::Root, children: Vec::new(), redirect: None, executable: false, level: 0, suggest: None, description: None, hidden: false };
        let mut t = Tree { nodes: vec![root], literal_index: Vec::new(), arg_children: Vec::new(), games: Default::default() };
        t.index();
        t.with_extra(commands)
    }

    /// This tree with more top-level commands (plugin commands): each is written in one of its
    /// forms, or takes any text after its name, which Java clients ask the server to complete.
    /// A vanilla command of the same name is replaced.
    pub fn with_extra(&self, extra: &[Extra]) -> Tree {
        let mut nodes = Vec::with_capacity(self.nodes.len() + 2 * extra.len());
        nodes.extend_from_slice(&self.nodes);
        let mut root = nodes[ROOT as usize].children.clone();
        for e in extra {
            root.retain(|&c| nodes[c as usize].name != e.name);
            let new = |name, kind, suggest| Node { name, kind, children: Vec::new(), redirect: None, executable: false, level: e.level, suggest, description: None, hidden: false };
            let lit = nodes.len();
            nodes.push(Node { executable: e.forms.is_empty(), description: Some(e.description.as_str().into()), hidden: !e.shown, ..new(kept(&e.name), Kind::Literal, None) });
            if e.forms.is_empty() {
                nodes[lit].children.push(lit as u32 + 1);
                nodes.push(Node { executable: true, ..new("args", Kind::Argument(Parser::Greedy), Some(Suggest::Plugin)) });
            }
            for form in e.forms.iter() {
                // Forms that begin alike share the nodes of what they have in common.
                let mut at = lit;
                for p in form {
                    let same = |&c: &u32| {
                        let n = &nodes[c as usize];
                        n.name == p.name && n.kind == p.kind && n.suggest == p.suggest && n.level == e.level.max(p.level)
                    };
                    let next = nodes[at].children.iter().copied().find(same).unwrap_or_else(|| {
                        let id = nodes.len() as u32;
                        nodes.push(Node { level: e.level.max(p.level), ..new(p.name, p.kind.clone(), p.suggest.clone()) });
                        // Words before what is not one.
                        let kids = nodes[at].children.clone();
                        let words = kids.iter().filter(|&&c| nodes[c as usize].kind == Kind::Literal).count();
                        let place = if p.kind == Kind::Literal { words } else { kids.len() };
                        nodes[at].children.insert(place, id);
                        id
                    });
                    at = next as usize;
                }
                nodes[at].executable = true;
            }
            root.push(lit as u32);
        }
        nodes[ROOT as usize].children = root;
        let games = if self.games.is_empty() { self.literal_index[ROOT as usize].clone() } else { self.games.clone() };
        let mut t = Tree { nodes, literal_index: Vec::new(), arg_children: Vec::new(), games };
        t.index();
        t
    }

    /// This tree with the `max_minecart_speed` game rule (an integer, 1 to 1000), which only
    /// worlds with the `minecart_improvements` experiment have.
    pub fn with_minecart_rule(&self) -> Tree {
        let mut nodes = self.nodes.clone();
        let Some(gamerule) = self.command("gamerule") else { return Tree { nodes, literal_index: self.literal_index.clone(), arg_children: self.arg_children.clone(), games: self.games.clone() } };
        let level = nodes[gamerule as usize].level;
        for name in ["max_minecart_speed", "minecraft:max_minecart_speed"] {
            let value = nodes.len() as u32;
            nodes.push(Node { name: "value", kind: Kind::Argument(Parser::Integer(Some(1), Some(1000))), children: Vec::new(), redirect: None, executable: true, level, suggest: None, description: None, hidden: false });
            let lit = nodes.len() as u32;
            nodes.push(Node { name, kind: Kind::Literal, children: vec![value], redirect: None, executable: true, level, suggest: None, description: None, hidden: false });
            nodes[gamerule as usize].children.push(lit);
        }
        let mut t = Tree { nodes, literal_index: Vec::new(), arg_children: Vec::new(), games: self.games.clone() };
        t.index();
        t
    }

    /// This tree with some top-level commands at another permission level (a player whose
    /// permissions give or take vanilla commands; see `plugin::perms`).
    pub fn with_levels(&self, levels: &[(String, u8)]) -> Tree {
        let mut nodes = self.nodes.clone();
        for (name, level) in levels {
            if let Some(c) = self.command(name) {
                nodes[c as usize].level = *level;
            }
        }
        Tree { nodes, literal_index: self.literal_index.clone(), arg_children: self.arg_children.clone(), games: self.games.clone() }
    }

    pub fn node(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }

    /// A top-level command by name.
    pub fn command(&self, name: &str) -> Option<u32> {
        self.literal_index[ROOT as usize].get(name).copied()
    }

    /// The game's own command of this name, also where a plugin has one of that name.
    pub fn games_own(&self, name: &str) -> Option<u32> {
        self.games.get(name).copied()
    }

    pub fn literal_child(&self, id: u32, name: &str) -> Option<u32> {
        self.literal_index[id as usize].get(name).copied()
    }

    pub fn has_literals(&self, id: u32) -> bool {
        !self.literal_index[id as usize].is_empty()
    }

    pub fn arg_children(&self, id: u32) -> &[u32] {
        &self.arg_children[id as usize]
    }

    /// The Java `commands` packet body for a player of this permission level: the nodes they
    /// may use, numbered breadth-first like vanilla's `ClientboundCommandsPacket`.
    pub fn java_packet(&self, level: u8) -> Vec<u8> {
        let visible = |n: u32| self.nodes[n as usize].level <= level && !self.nodes[n as usize].hidden;
        let mut ids: HashMap<u32, u32> = HashMap::new();
        let mut order: Vec<u32> = Vec::new();
        let mut queue = std::collections::VecDeque::from([ROOT]);
        while let Some(n) = queue.pop_front() {
            if ids.contains_key(&n) {
                continue;
            }
            ids.insert(n, order.len() as u32);
            order.push(n);
            let node = &self.nodes[n as usize];
            queue.extend(node.children.iter().copied().filter(|&c| visible(c)));
            if let Some(r) = node.redirect.filter(|&r| visible(r)) {
                queue.push_back(r);
            }
        }
        // The nodes that are there a second time, for what plugins added.
        let second: Vec<(u32, &'static str)> = order.iter().filter_map(|&n| Some((n, beside(&self.nodes[n as usize])?))).collect();
        let seconds: HashMap<u32, u32> = second.iter().zip(order.len() as u32..).map(|(&(n, _), id)| (n, id)).collect();
        let mut b = Vec::with_capacity(36 * 1024);
        b.uvar((order.len() + second.len()) as u32);
        for (n, own) in order.iter().map(|&n| (n, None)).chain(second.iter().map(|&(n, name)| (n, Some(name)))) {
            let node = &self.nodes[n as usize];
            let redirect = node.redirect.and_then(|r| ids.get(&r).copied());
            let mut flags = match node.kind {
                Kind::Root => 0u8,
                Kind::Literal => 1,
                Kind::Argument(_) => 2,
            };
            if node.executable {
                flags |= 4;
            }
            if redirect.is_some() {
                flags |= 8;
            }
            if node.suggest.is_some() || own.is_some() {
                flags |= 16;
            }
            if node.level > 0 {
                flags |= 32;
            }
            b.u8(flags);
            let kids: Vec<u32> = node.children.iter().flat_map(|c| [ids.get(c), seconds.get(c)]).flatten().copied().collect();
            b.uvar(kids.len() as u32);
            for k in kids {
                b.uvar(k);
            }
            if let Some(r) = redirect {
                b.uvar(r);
            }
            if let Some(name) = own {
                b.str(name);
                b.uvar(Parser::ResourceLocation.java_id());
                b.uvar(0);
                continue;
            }
            match &node.kind {
                Kind::Root => {}
                Kind::Literal => b.str(&node.name),
                Kind::Argument(p) => {
                    b.str(&node.name);
                    b.uvar(p.java_id());
                    p.write_props(&mut b);
                    if let Some(s) = &node.suggest {
                        match s {
                            Suggest::AskServer | Suggest::Names(_) | Suggest::Plugin => b.uvar(0),
                            Suggest::AvailableSounds => b.uvar(1),
                            // (The client knows of no plugin's mobs: then the server is asked.)
                            Suggest::SummonableEntities if has_own_mobs() => b.uvar(0),
                            Suggest::SummonableEntities => b.uvar(2),
                            Suggest::PostEffects => b.uvar(3),
                            Suggest::Literal(v) => {
                                b.uvar(4);
                                b.uvar(v.len() as u32);
                                for s in v {
                                    b.str(s);
                                }
                            }
                        }
                    }
                }
            }
        }
        b.uvar(ids[&ROOT]);
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn java_packet_matches_vanilla() {
        let t = tree();
        for (lvl, want) in [(0u8, &include_bytes!("../test_data/commands_level0.bin")[..]), (4, &include_bytes!("../test_data/commands_level4.bin")[..])] {
            let got = t.java_packet(lvl);
            if let Some(i) = got.iter().zip(want.iter()).position(|(a, b)| a != b) {
                panic!("level {lvl}: first difference at byte {i} of {}/{}: got {:?} want {:?}", got.len(), want.len(), &got[i.saturating_sub(20)..(i + 40).min(got.len())], &want[i.saturating_sub(20)..(i + 40).min(want.len())]);
            }
        }
        assert_eq!(t.java_packet(0), include_bytes!("../test_data/commands_level0.bin"));
        assert_eq!(t.java_packet(2), include_bytes!("../test_data/commands_level2.bin"));
        assert_eq!(t.java_packet(4), include_bytes!("../test_data/commands_level4.bin"));
    }

    /// With items and blocks of plugins, an id stands beside each item and block of a command:
    /// it leads where they lead, and the server completes it.
    #[test]
    fn java_clients_ask_for_the_items_of_plugins() {
        let plain = tree().java_packet(4);
        let _content = crate::plugin::content::tests::with_test_blocks();
        let more = tree().java_packet(4);
        let count = |b: &[u8], name: &str| b.windows(name.len() + 1).filter(|w| w[0] as usize == name.len() && &w[1..] == name.as_bytes()).count();
        let of = |kinds: fn(&Parser) -> bool| {
            let mut seen = std::collections::BTreeSet::new();
            let mut queue = vec![ROOT];
            while let Some(n) = queue.pop() {
                if seen.insert(n) {
                    queue.extend(tree().node(n).children.iter().chain(&tree().node(n).redirect));
                }
            }
            seen.into_iter().filter(|&n| matches!(&tree().node(n).kind, Kind::Argument(p) if kinds(p))).count()
        };
        let items = of(|p| matches!(p, Parser::ItemStack | Parser::ItemPredicate));
        let blocks = of(|p| matches!(p, Parser::BlockState | Parser::BlockPredicate));
        assert!(items > 5 && blocks > 5);
        assert_eq!([count(&plain, "plugin_item"), count(&plain, "plugin_block")], [0, 0]);
        assert_eq!([count(&more, "plugin_item"), count(&more, "plugin_block")], [items, blocks]);
        // (The number of nodes comes first, in two bytes.)
        let nodes = |b: &[u8]| (b[0] & 127) as usize | (b[1] as usize) << 7;
        assert_eq!(nodes(&more), nodes(&plain) + items + blocks);
    }
}
