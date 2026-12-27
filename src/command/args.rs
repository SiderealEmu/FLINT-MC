//! Parsing command arguments, one function per vanilla argument type. The parsed values
//! are resolved against the world when the command runs.

use super::grammar::Grammar;
use super::holder::Holder;
use super::reader::{CResult, CmdError, Reader, java_uuid, short_id, t};
use super::selector::{self, Range, Selector};
use super::snbt;
use super::tree::Parser;
use crate::game::item::ItemStack;
use crate::game::loot::{Modifier, Whole, Written};
use crate::game::{codec, component_format, loot_format};
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use uuid::Uuid;
use std::sync::Arc;

/// Who is parsing (decides whether `@` selectors are allowed).
#[derive(Clone, Copy, Debug)]
pub struct ParseCtx {
    pub level: u8,
    /// Vanilla's `commands/entity_selectors`: from level 2, unless a player's permissions say
    /// otherwise (`minecraft.command.selector`).
    selectors: bool,
    /// `minecraft:<command>` is the game's own command, whatever plugins have of that name.
    /// (Vanilla has no such thing: only where plugins run, see `Sim::may_ask_the_game`.)
    games_own: bool,
}

impl ParseCtx {
    pub fn new(level: u8) -> ParseCtx {
        ParseCtx { level, selectors: level >= 2, games_own: false }
    }
    pub fn with_selectors(self, selectors: bool) -> ParseCtx {
        ParseCtx { selectors, ..self }
    }
    pub fn with_games_own(self, games_own: bool) -> ParseCtx {
        ParseCtx { games_own, ..self }
    }
    pub fn games_own(&self) -> bool {
        self.games_own
    }
    pub fn selectors(&self) -> bool {
        self.selectors
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Coord {
    Abs(f64),
    Rel(f64),
}

impl Coord {
    pub fn resolve(&self, base: f64) -> f64 {
        match *self {
            Coord::Abs(v) => v,
            Coord::Rel(v) => base + v,
        }
    }
    pub fn is_rel(&self) -> bool {
        matches!(self, Coord::Rel(_))
    }
}

/// Three coordinates: world (`1 ~2 3`) or local (`^ ^ ^1`).
#[derive(Clone, Debug, PartialEq)]
pub enum Coords {
    World([Coord; 3]),
    Local([f64; 3]),
    /// Two local ones (`^ ^1`), to the left and forwards, whatever the pitch.
    Flat([f64; 2]),
}

/// `block_state`: a block state with the properties that were given, and block entity data.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockInput {
    pub state: u16,
    pub props: Vec<(String, String)>,
    pub nbt: Option<Compound>,
}

/// `block_predicate`: a block or `#tag`, with properties and data to match.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockPredicate {
    /// Block name (without namespace) or tag name.
    pub id: String,
    pub tag: bool,
    pub props: Vec<(String, String)>,
    pub nbt: Option<Compound>,
    /// Of a block, not a tag (whose blocks change with the packs): its first state, and a bit
    /// for each of its states, set if it has the properties.
    pub fits: Option<(u16, Box<[u64]>)>,
}

impl BlockPredicate {
    /// Whether it fits a state, but for what the block holds.
    pub fn matches(&self, state: u16) -> bool {
        self.fits(state).unwrap_or_else(|| {
            let r = crate::data::blocks::registry();
            crate::data::items::tags().block(&self.id).is_some_and(|b| b.contains(r.block_index(state))) && self.props.iter().all(|(k, v)| r.prop(state, k) == Some(v.as_str()))
        })
    }

    /// Whether a state is of this block with these properties; `None` for a tag.
    #[inline]
    pub fn fits(&self, state: u16) -> Option<bool> {
        let (first, bits) = self.fits.as_ref()?;
        let n = state.wrapping_sub(*first) as usize;
        Some(bits.get(n >> 6).is_some_and(|w| w >> (n & 63) & 1 != 0))
    }
}

/// `item_stack`: an item with its component patch.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemInput {
    pub id: u16,
    pub components: Option<Compound>,
    /// One of it, once it has been made and found right: functions ask again and again.
    one: Made,
}

#[derive(Clone, Debug, Default)]
struct Made(std::sync::OnceLock<ItemStack>);

impl PartialEq for Made {
    /// (It follows from the rest.)
    fn eq(&self, _: &Made) -> bool {
        true
    }
}

impl ItemInput {
    /// So many of the item, if there can be such a stack (`ItemInput.createItemStack`).
    pub fn stack(&self, count: i32) -> CResult<ItemStack> {
        if count != 1 {
            return self.make(count);
        }
        if let Some(one) = self.one.0.get() {
            return Ok(one.clone());
        }
        let one = self.make(1)?;
        Ok(self.one.0.get_or_init(|| one).clone())
    }

    fn make(&self, count: i32) -> CResult<ItemStack> {
        let stack = ItemStack::with_patch(self.id, count.clamp(1, 99) as u8, self.components.clone());
        let max = ItemInput::most(&stack);
        if count > max {
            return Err(CmdError::tr("arguments.item.overstacked", vec![t(format!("minecraft:{}", crate::data::items::item(self.id).name)), t(max)]));
        }
        stack.wrong().map_or(Ok(stack), |e| Err(CmdError::tr("arguments.item.malformed", vec![t(e)])))
    }
    /// How many of it a stack holds. An empty one has no components that could say (vanilla
    /// `getComponents`), whatever was typed: one.
    pub fn most(stack: &ItemStack) -> i32 {
        if stack.is_empty() { 1 } else { stack.max_stack() as i32 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ItemTest {
    /// `component=value` (exact match), `component` (present), `!component` (absent).
    Component { name: String, value: Option<Tag>, negate: bool },
    /// `predicate~value` (sub-predicate match).
    Predicate { name: String, value: Tag, negate: bool },
}

/// `item_predicate`: `*`, an item, or `#tag`, with component tests (`|` alternatives).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemPredicate {
    pub any: bool,
    pub item: Option<u16>,
    pub tag: Option<String>,
    /// Groups ANDed together; each group is ORed alternatives.
    pub tests: Vec<Vec<ItemTest>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MessagePart {
    Text(String),
    Selector(Selector),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScoreHolder {
    All,
    /// (`Holder::Name`, ready to be looked up.)
    Name(Holder),
    /// A UUID as typed: the entity with it, or that text as a name when there is none.
    Uuid(Uuid, String),
    Selector(Box<Selector>),
}

/// An NBT path node (`foo`, `foo[0]`, `foo[]`, `foo{a:1}`, `[{a:1}]`, `{a:1}`).
#[derive(Clone, Debug, PartialEq)]
pub enum PathNode {
    Child(String),
    Index(i32),
    All,
    MatchElements(Compound),
    MatchChild(String, Compound),
    MatchRoot(Compound),
}

#[derive(Clone, Debug, PartialEq)]
pub struct NbtPath {
    pub text: String,
    pub nodes: Vec<PathNode>,
    /// Where each node ends in `text` ("Found no elements matching <text up to it>").
    pub ends: Vec<usize>,
}

impl NbtPath {
    /// The one field of the whole that all it finds is in, if there is only one.
    pub fn field(&self) -> Option<&str> {
        match self.nodes.first()? {
            PathNode::Child(name) | PathNode::MatchChild(name, _) => Some(name),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Set,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Min,
    Max,
    Swap,
}

/// A resource given by id or written out inline (loot tables, predicates, dialogs...).
#[derive(Clone, Debug, PartialEq)]
pub enum IdOrInline {
    Id(String),
    Inline(Tag),
}

/// A predicate written out in a command. It is read when it is first asked, and again only once the
/// data packs were loaded anew: `execute if predicate {...}` may run for every mob in every tick.
#[derive(Debug)]
pub struct Test {
    tag: Tag,
    read: parking_lot::RwLock<Option<(u64, TestRead)>>,
}

type TestRead = Result<std::sync::Arc<crate::game::predicate::Cond>, String>;

impl PartialEq for Test {
    fn eq(&self, other: &Test) -> bool {
        self.tag == other.tag
    }
}

impl Test {
    pub fn new(tag: Tag) -> Test {
        Test { tag, read: Default::default() }
    }

    pub fn cond(&self) -> TestRead {
        let load = crate::data::items::overlay_load();
        if let Some((of, read)) = &*self.read.read()
            && *of == load
        {
            return read.clone();
        }
        let read = crate::game::predicate::direct_condition(&crate::game::predicate::plain(&self.tag)).map(std::sync::Arc::new);
        *self.read.write() = Some((load, read.clone()));
        read
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Bool(bool),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    /// Words, strings and the names of objectives, teams, slots, criteria...
    Str(String),
    /// A resource location, normalised (`minecraft:stone`).
    Id(Arc<str>),
    /// A tag (`#minecraft:logs`), normalised without `#`.
    TagId(String),
    /// (Large things are boxed: most arguments are small, and packs have many.)
    Entity(Box<Selector>),
    Profiles(Box<Selector>),
    ScoreHolder(ScoreHolder),
    Pos(Coords),
    /// A rotation: yaw and pitch.
    Rotation([Coord; 2]),
    Angle(Coord),
    Block(BlockInput),
    BlockPred(Box<BlockPredicate>),
    Item(ItemInput),
    ItemPred(ItemPredicate),
    Text(Text),
    Message(Vec<MessagePart>),
    Nbt(Tag),
    Compound(Compound),
    Path(Arc<NbtPath>),
    IntRange(Range<i64>),
    FloatRange(Range<f64>),
    Particle(String, Option<Compound>),
    Gamemode(u8),
    Time(i32),
    Uuid(Uuid),
    /// Team colour index 0..15, or 16 for `reset`.
    Color(u8),
    HexColor(u32),
    Op(Operation),
    /// Axes bitmask: x 1, y 2, z 4.
    Swizzle(u8),
    /// `eyes` (true) or `feet`.
    Anchor(bool),
    Slots(Vec<i32>),
    /// A slot source given as a slot range name (`container.*`): its name and slots.
    NamedSlots(String, Vec<i32>),
    Enum(&'static str),
    Inline(IdOrInline),
    Test(std::sync::Arc<Test>),
    /// An item modifier or a loot table written out.
    Modifier(std::sync::Arc<Written<Modifier>>),
    Table(std::sync::Arc<Written<Whole>>),
}

pub const TEAM_COLORS: [&str; 17] = [
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
    "reset",
];

pub const HEIGHTMAPS: [&str; 4] = ["world_surface", "motion_blocking", "motion_blocking_no_leaves", "ocean_floor"];
pub const MIRRORS: [&str; 3] = ["none", "left_right", "front_back"];
pub const ROTATIONS: [&str; 4] = ["none", "clockwise_90", "180", "counterclockwise_90"];
pub const SWINGS: [&str; 3] = ["none", "whack", "stab"];

pub fn entity_type_exists(id: &str) -> bool {
    crate::data::items::ENTITY_TYPES.contains(&short_id(id)) || crate::game::mob::own::find(id).is_some()
}

/// A player's name in quotes (Bedrock players' names may have blanks; vanilla, which knows no
/// such names, reads up to the first blank). Without a closing quote, or if it does not fit, it is
/// none, and nothing is read.
fn quoted_name(r: &mut Reader, fits: fn(&str) -> bool) -> Option<String> {
    let start = r.pos;
    if r.can_read() && r.peek() == '"' {
        if let Ok(name) = r.read_quoted()
            && fits(&name)
            && (!r.can_read() || r.peek() == ' ')
        {
            return Some(name);
        }
        r.pos = start;
    }
    None
}

/// Parse one argument. The reader is at the argument's first character.
pub fn parse(p: &Parser, r: &mut Reader, ctx: &ParseCtx) -> CResult<Arg> {
    Ok(match p {
        Parser::Bool => Arg::Bool(r.read_bool()?),
        Parser::Integer(lo, hi) => {
            let start = r.pos;
            let v = r.read_int()?;
            bound_check(r, start, v, *lo, *hi, "integer")?;
            Arg::Int(v)
        }
        Parser::Long(lo, hi) => {
            let start = r.pos;
            let v = r.read_long()?;
            bound_check(r, start, v, *lo, *hi, "long")?;
            Arg::Long(v)
        }
        Parser::Float(lo, hi) => {
            let start = r.pos;
            let v = r.read_float()?;
            // (Where nothing else is said, brigadier's bounds: digits without an end read as infinity.)
            bound_check(r, start, v, lo.or(Some(f32::MIN)), hi.or(Some(f32::MAX)), "float")?;
            Arg::Float(v)
        }
        Parser::Double(lo, hi) => {
            let start = r.pos;
            let v = r.read_double()?;
            bound_check(r, start, v, lo.or(Some(f64::MIN)), hi.or(Some(f64::MAX)), "double")?;
            Arg::Double(v)
        }
        Parser::Word => Arg::Str(r.read_unquoted()),
        Parser::Choice(words) => {
            let start = r.pos;
            let word = r.read_unquoted();
            if !words.contains(&word) {
                return Err(CmdError::key("command.unknown.argument").at_pos(r, start));
            }
            Arg::Str(word)
        }
        Parser::QuotedString => Arg::Str(r.read_string()?),
        Parser::Greedy => {
            let s = r.remaining();
            r.pos = r.s.len();
            Arg::Str(s)
        }
        Parser::Entity { single, players } => {
            let s = selector::parse(r, ctx.selectors())?;
            // Vanilla points at the start of the whole command here.
            if s.max > 1 && *single {
                r.pos = 0;
                return Err(CmdError::key(if *players { "argument.player.toomany" } else { "argument.entity.toomany" }).at(r));
            }
            if s.include_entities && *players && !s.is_self() {
                r.pos = 0;
                return Err(CmdError::key("argument.player.entities").at(r));
            }
            Arg::Entity(s.into())
        }
        Parser::GameProfile => {
            if r.can_read() && r.peek() == '@' {
                let s = selector::parse(r, ctx.selectors())?;
                if s.include_entities {
                    return Err(CmdError::key("argument.player.entities").at(r));
                }
                Arg::Profiles(s.into())
            } else if let Some(name) = quoted_name(r, |n| !n.is_empty()) {
                Arg::Profiles(Selector::named(name).into())
            } else {
                let start = r.pos;
                while r.can_read() && r.peek() != ' ' {
                    r.skip();
                }
                Arg::Profiles(Selector::named(r.slice(start, r.pos)).into())
            }
        }
        Parser::ScoreHolder { multiple } => {
            if r.can_read() && r.peek() == '@' {
                let s = selector::parse(r, ctx.selectors())?;
                if !multiple && s.max > 1 {
                    return Err(CmdError::key("argument.entity.toomany").at(r));
                }
                Arg::ScoreHolder(ScoreHolder::Selector(s.into()))
            } else if let Some(name) = quoted_name(r, |n| n.contains(' ')) {
                Arg::ScoreHolder(ScoreHolder::Name(Holder::Name(name.into())))
            } else {
                let start = r.pos;
                while r.can_read() && r.peek() != ' ' {
                    r.skip();
                }
                let name = r.slice(start, r.pos);
                if name == "*" {
                    Arg::ScoreHolder(ScoreHolder::All)
                } else if let Some(u) = java_uuid(&name) {
                    Arg::ScoreHolder(ScoreHolder::Uuid(u, name))
                } else {
                    Arg::ScoreHolder(ScoreHolder::Name(Holder::Name(name.into())))
                }
            }
        }
        Parser::BlockPos => Arg::Pos(coords(r, false, true)?),
        Parser::Vec3 { center } => Arg::Pos(coords(r, *center, false)?),
        Parser::ColumnPos => Arg::Pos(flat_coords(r, false, true)?),
        Parser::Vec2 { center } => Arg::Pos(flat_coords(r, *center, false)?),
        Parser::Rotation => Arg::Rotation(coords2(r, false, false, "argument.rotation.incomplete")?),
        Parser::Angle => {
            if !r.can_read() {
                return Err(CmdError::key("argument.angle.incomplete").at(r));
            }
            let relative = r.peek() == '~';
            if relative {
                r.skip();
            }
            let v = if r.can_read() && r.peek() != ' ' { r.read_float()? } else { 0.0 };
            if !v.is_finite() {
                return Err(CmdError::key("argument.angle.invalid").at(r));
            }
            Arg::Angle(if relative { Coord::Rel(v as f64) } else { Coord::Abs(v as f64) })
        }
        Parser::BlockState => Arg::Block(block_state(r)?),
        Parser::BlockPredicate => Arg::BlockPred(block_predicate(r)?.into()),
        Parser::ItemStack => Arg::Item(item_input(r)?),
        Parser::ItemPredicate => Arg::ItemPred(item_predicate(r)?),
        Parser::Component => {
            let start = r.pos;
            let tag = snbt::parse_tag(r)?;
            match crate::game::component_format::text(&tag).result() {
                Ok(text) => Arg::Text(Text(text)),
                Err(e) => return Err(CmdError::tr("argument.component.invalid", vec![t(e)]).at_pos(r, start)),
            }
        }
        Parser::Style => {
            let start = r.pos;
            let tag = snbt::parse_tag(r)?;
            match crate::game::component_format::style(&tag).result() {
                Ok(Tag::Compound(style)) => Arg::Compound(style),
                e => return Err(CmdError::tr("argument.style.invalid", vec![t(e.err().unwrap_or_default())]).at_pos(r, start)),
            }
        }
        Parser::Message => Arg::Message(message(r, ctx)?),
        Parser::NbtCompound => Arg::Compound(snbt::parse_compound(r)?),
        Parser::NbtTag => Arg::Nbt(snbt::parse_tag(r)?),
        Parser::NbtPath => Arg::Path(nbt_path(r)?.into()),
        Parser::Objective | Parser::Team => Arg::Str(r.read_unquoted()),
        Parser::ObjectiveCriteria => {
            let start = r.pos;
            while r.can_read() && r.peek() != ' ' {
                r.skip();
            }
            let s = r.slice(start, r.pos);
            match crate::game::stats::criteria_name(&s) {
                Ok(name) => Arg::Str(name),
                Err(Some(wrong_id)) => return Err(CmdError::tr("command.exception", vec![t(&wrong_id)]).at(r)),
                Err(None) => return Err(CmdError::tr("argument.criteria.invalid", vec![t(&s)]).at_pos(r, start)),
            }
        }
        Parser::TeamColor => {
            let s = r.read_unquoted();
            match TEAM_COLORS.iter().position(|c| *c == s) {
                Some(i) => Arg::Color(i as u8),
                None => return Err(CmdError::tr("argument.color.invalid", vec![t(&s)]).at(r)),
            }
        }
        Parser::HexColor => {
            let s = r.read_unquoted();
            let digits = match s.len() {
                3 => 1,
                6 => 2,
                _ => return Err(CmdError::tr("argument.hexcolor.invalid", vec![t(&s)]).at(r)),
            };
            let mut color = 0;
            for part in s.as_bytes().chunks(digits) {
                let part = std::str::from_utf8(part).unwrap_or_default();
                // `Integer.parseInt` of each part, and its words where that is no number.
                let Ok(v) = i32::from_str_radix(part, 16) else {
                    let wrong = part.char_indices().position(|(i, c)| !(c.is_ascii_hexdigit() || i == 0 && part.len() > 1 && matches!(c, '+' | '-'))).unwrap_or(0);
                    return Err(CmdError::tr("command.exception", vec![t(format!("Error at index {wrong} in: \"{part}\""))]).at(r));
                };
                color = color << 8 | (if digits == 1 { v * 17 } else { v } & 255) as u32;
            }
            Arg::HexColor(color)
        }
        Parser::Operation => {
            if !r.can_read() {
                return Err(CmdError::key("arguments.operation.invalid").at(r));
            }
            let start = r.pos;
            while r.can_read() && r.peek() != ' ' {
                r.skip();
            }
            let s = r.slice(start, r.pos);
            Arg::Op(match s.as_str() {
                "=" => Operation::Set,
                "+=" => Operation::Add,
                "-=" => Operation::Sub,
                "*=" => Operation::Mul,
                "/=" => Operation::Div,
                "%=" => Operation::Mod,
                "<" => Operation::Min,
                ">" => Operation::Max,
                "><" => Operation::Swap,
                _ => return Err(CmdError::key("arguments.operation.invalid")),
            })
        }
        Parser::ScoreboardSlot => {
            let s = r.read_unquoted();
            let ok = matches!(s.as_str(), "list" | "sidebar" | "below_name") || s.strip_prefix("sidebar.team.").is_some_and(|c| TEAM_COLORS[..16].contains(&c));
            if !ok {
                return Err(CmdError::tr("argument.scoreboardDisplaySlot.invalid", vec![t(&s)]).at(r));
            }
            Arg::Str(s)
        }
        Parser::Swizzle => {
            let mut bits = 0u8;
            while r.can_read() && r.peek() != ' ' {
                let b = match r.read() {
                    'x' => 1,
                    'y' => 2,
                    'z' => 4,
                    _ => 0,
                };
                if b == 0 || bits & b != 0 {
                    return Err(CmdError::key("arguments.swizzle.invalid").at(r));
                }
                bits |= b;
            }
            Arg::Swizzle(bits)
        }
        Parser::EntityAnchor => {
            let start = r.pos;
            let s = r.read_unquoted();
            match s.as_str() {
                "eyes" => Arg::Anchor(true),
                "feet" => Arg::Anchor(false),
                _ => {
                    r.pos = start;
                    return Err(CmdError::tr("argument.anchor.invalid", vec![t(&s)]).at(r));
                }
            }
        }
        Parser::ItemSlot | Parser::ItemSlots => {
            let start = r.pos;
            while r.can_read() && r.peek() != ' ' {
                r.skip();
            }
            let s = r.slice(start, r.pos);
            match slot_range(&s) {
                Some(v) if *p == Parser::ItemSlots || v.len() == 1 => Arg::Slots(v),
                Some(_) => return Err(CmdError::tr("slot.only_single_allowed", vec![t(&s)]).at(r)),
                None => return Err(CmdError::tr("slot.unknown", vec![t(&s)]).at(r)),
            }
        }
        Parser::ResourceLocation | Parser::Dimension => Arg::Id(r.read_id()?.into()),
        Parser::Function => {
            if r.can_read() && r.peek() == '#' {
                r.skip();
                Arg::TagId(r.read_id()?)
            } else {
                Arg::Id(r.read_id()?.into())
            }
        }
        Parser::Gamemode => {
            let s = r.read_unquoted();
            match selector::gamemode_by_name(&s) {
                Some(g) => Arg::Gamemode(g),
                None => return Err(CmdError::tr("argument.gamemode.invalid", vec![t(&s)]).at(r)),
            }
        }
        Parser::Time(min) => {
            let v = r.read_double()?;
            let unit = r.read_unquoted();
            let factor = match unit.as_str() {
                "d" => 24000.0,
                "s" => 20.0,
                "t" | "" => 1.0,
                _ => return Err(CmdError::key("argument.time.invalid_unit").at(r)),
            };
            let ticks = (v * factor + 0.5).floor() as i64;
            let lo = min.unwrap_or(i32::MIN) as i64;
            if ticks < lo {
                return Err(CmdError::tr("argument.time.tick_count_too_low", vec![t(lo), t(ticks)]).at(r));
            }
            if ticks > i32::MAX as i64 {
                return Err(CmdError::tr("argument.time.tick_count_too_high", vec![t(i32::MAX), t(ticks)]).at(r));
            }
            Arg::Time(ticks as i32)
        }
        Parser::Uuid => {
            let start = r.pos;
            while r.can_read() && (r.peek().is_ascii_hexdigit() || r.peek() == '-') {
                r.skip();
            }
            match java_uuid(&r.slice(start, r.pos)) {
                Some(u) => Arg::Uuid(u),
                None => {
                    r.pos = start;
                    return Err(CmdError::key("argument.uuid.invalid").at(r));
                }
            }
        }
        Parser::IntRange => Arg::IntRange(selector::read_range_i64(r)?),
        Parser::FloatRange => Arg::FloatRange(selector::read_range_f64(r)?),
        Parser::Particle => {
            let id = r.read_id()?;
            let ty = crate::game::particle::by_name(&id);
            let content = crate::plugin::content::get().filter(|_| ty.is_none());
            let own = content.as_ref().and_then(|c| c.particle(&id)).map(|kind| kind.effect.is_some());
            if ty.is_none() && own.is_none() {
                return Err(CmdError::tr("particle.notFound", vec![t(&id)]).at(r));
            }
            let opts = if r.can_read() && r.peek() == '{' { Some(snbt::parse_compound(r)?) } else { None };
            let Some(ty) = ty else {
                return match crate::plugin::sparks::options(opts.as_ref(), own == Some(true)) {
                    Ok(_) => Ok(Arg::Particle(id, opts)),
                    Err(e) => Err(CmdError::tr("particle.invalidOptions", vec![t(&e)])),
                };
            };
            let name = crate::game::particle::name(ty);
            match crate::game::env_format::particle_options(name, &opts.unwrap_or_default()) {
                crate::game::codec::Read { val: Some(opts), err: None } => Arg::Particle(id, Some(opts)),
                read => return Err(CmdError::tr("particle.invalidOptions", vec![t(&read.err.unwrap_or_default())])),
            }
        }
        Parser::Heightmap => enum_arg(r, &HEIGHTMAPS)?,
        Parser::TemplateMirror => enum_arg(r, &MIRRORS)?,
        Parser::TemplateRotation => enum_arg(r, &ROTATIONS)?,
        // `SwingAnimationArgument`: the error points after the word.
        Parser::SwingAnimation => {
            let s = r.read_unquoted();
            match SWINGS.into_iter().find(|v| *v == s) {
                Some(v) => Arg::Enum(v),
                None => return Err(CmdError::tr("argument.swing_animation.invalid", vec![t(&s)]).at(r)),
            }
        }
        Parser::Resource(reg) => {
            let id = r.read_id()?;
            check_resource(r, reg, &id)?;
            Arg::Id(id.into())
        }
        Parser::ResourceOrTag(reg) => {
            if r.can_read() && r.peek() == '#' {
                r.skip();
                let id = r.read_id()?;
                check_tag(r, reg, &id)?;
                Arg::TagId(id)
            } else {
                let id = r.read_id()?;
                check_resource(r, reg, &id)?;
                Arg::Id(id.into())
            }
        }
        Parser::ResourceSelector(_) => {
            let start = r.pos;
            while r.can_read() && (super::reader::is_id_char(r.peek()) || r.peek() == '*' || r.peek() == '?') {
                r.skip();
            }
            Arg::Str(r.slice(start, r.pos))
        }
        Parser::Dialog => Arg::Inline(match id_or_inline(r)? {
            IdOrInline::Inline(tag) => match crate::game::dialog_format::dialog(&tag).result() {
                Ok(dialog) => IdOrInline::Inline(dialog),
                Err(e) => return Err(CmdError::tr("argument.resource_or_id.failed_to_parse", vec![t(&e)]).at(r)),
            },
            IdOrInline::Id(id) => {
                if !crate::data::java_registry("minecraft:dialog").contains(&short_id(&id)) {
                    return Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(&id), t("minecraft:dialog")]).at(r));
                }
                IdOrInline::Id(id)
            }
        }),
        Parser::Feature => Arg::Inline(match id_or_inline(r)? {
            IdOrInline::Id(id) => {
                if crate::data::items::datapack_json(&format!("worldgen/feature/{}", short_id(&id))).is_none() {
                    return Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(&id), t("minecraft:worldgen/feature")]).at(r));
                }
                IdOrInline::Id(id)
            }
            IdOrInline::Inline(tag) => match feature(&tag) {
                Ok(()) => IdOrInline::Inline(tag),
                Err(e) => return Err(CmdError::tr("argument.resource_or_id.failed_to_parse", vec![t(&e)]).at(r)),
            },
        }),
        Parser::LootTable(place) => match loot_entry(r, "loot_table", loot_format::table, *place)? {
            Arg::Inline(IdOrInline::Inline(tag)) => Arg::Table(Written::new(tag)),
            by_id => by_id,
        },
        Parser::LootModifier(place) => match loot_entry(r, "item_modifier", loot_format::modifier, *place)? {
            Arg::Inline(IdOrInline::Inline(tag)) => Arg::Modifier(Written::new(tag)),
            by_id => by_id,
        },
        Parser::LootPredicate(place) => match loot_entry(r, "predicate", loot_format::condition, *place)? {
            Arg::Inline(IdOrInline::Inline(tag)) => Arg::Test(std::sync::Arc::new(Test::new(tag))),
            by_id => by_id,
        },
        Parser::ContextIntProvider(place) => loot_entry(r, "context_int_provider", loot_format::int_provider, *place)?,
        Parser::ContextFloatProvider(place) => loot_entry(r, "context_float_provider", loot_format::float_provider, *place)?,
        Parser::SlotSource(place) => {
            // Vanilla `SlotSourceArgument`: a slot range name (read up to the next space),
            // else a slot source id or an inline one.
            let start = r.pos;
            while r.can_read() && r.peek() != ' ' {
                r.skip();
            }
            let s = r.slice(start, r.pos);
            match slot_range(&s) {
                Some(v) => Arg::NamedSlots(s, v),
                None => {
                    r.pos = start;
                    loot_entry(r, "slot_source", loot_format::slot_source, *place)?
                }
            }
        }
    })
}

/// The grammar of vanilla's `ResourceOrIdArgument`: an identifier when one can be read (so `5` is
/// `minecraft:5`), else a value written out.
fn id_or_inline(r: &mut Reader) -> CResult<IdOrInline> {
    let start = r.pos;
    r.skip_ws();
    if r.can_read() && super::reader::is_id_char(r.peek()) {
        if let Ok(id) = r.read_id() {
            return Ok(IdOrInline::Id(id));
        }
    }
    r.pos = start;
    Ok(IdOrInline::Inline(snbt::parse_tag(r)?))
}

/// Whether a feature of world generation written out in a command can be read: vanilla's words for
/// the mistakes in its outermost part, world generation's own for those further in.
fn feature(tag: &Tag) -> Result<(), String> {
    let show = || crate::game::predicate::show(tag);
    let map = tag.as_compound().ok_or_else(|| format!("Not a map: {}", show()))?;
    let kind = map.get("type").ok_or_else(|| format!("No key type in MapLike[{}]", show()))?;
    codec::read(&codec::C::Named("worldgen/feature_type"), kind).result()?;
    let read = crate::world::worldgen::feature::configured(&crate::game::predicate::tag_json(tag));
    read.map(|_| ()).map_err(|e| match e.strip_prefix("missing field ") {
        Some(k) if map.get(k).is_none() => format!("No key {k} in MapLike[{}]", show()),
        _ => e,
    })
}

/// Vanilla `ResourceOrIdArgument` of what the data packs or vanilla have, or written out and read
/// with the registry's codec. It may only ask for what there is in the place it is used in
/// (`ValidatableResourceOrIdArgument`).
fn loot_entry(r: &mut Reader, dir: &'static str, read: fn(&Tag) -> crate::game::codec::Read, place: u32) -> CResult<Arg> {
    let entry = match id_or_inline(r)? {
        IdOrInline::Id(id) => {
            let there = if crate::game::loot::PACK_DIRS.contains(&dir) { crate::game::loot::exists(dir, &id) } else { crate::game::predicate::registry_has(dir, &id) };
            if !there {
                return Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(&id), t(&format!("minecraft:{dir}"))]).at(r));
            }
            IdOrInline::Id(id)
        }
        IdOrInline::Inline(tag) => IdOrInline::Inline(read(&tag).result().map_err(|e| CmdError::tr("argument.resource_or_id.failed_to_parse", vec![t(&e)]).at(r))?),
    };
    let value = match &entry {
        IdOrInline::Id(id) => serde_json::Value::String(id.clone()),
        IdOrInline::Inline(tag) => crate::game::predicate::tag_json(tag),
    };
    crate::game::loot_context::check(dir, &value, place).map_err(|_| CmdError::key("argument.resource.validation_failed"))?;
    Ok(Arg::Inline(entry))
}

/// Whether a registry holds an id, for the registries checked while parsing (vanilla's
/// `ResourceArgument` and `ResourceOrTagArgument` resolve the id then). None: not checked
/// here (the command checks it when it runs).
fn registry_has(reg: &str, id: &str) -> Option<bool> {
    let reg = reg.strip_prefix("minecraft:").unwrap_or(reg);
    // Advancements come from data packs too: ask the loaded set once there is one.
    if reg == "advancement" {
        if let Some(found) = crate::game::advancement::exists(id) {
            return Some(found);
        }
    }
    if reg == "recipe" {
        return Some(crate::game::recipe::recipes().by_name(id).is_some());
    }
    let Some(short) = id.strip_prefix("minecraft:") else {
        // Another namespace: only what comes from files can have entries there (data packs',
        // plugins'), and the biomes, which are listed with them.
        return match reg {
            "worldgen/biome" => Some(crate::data::blocks::registry().biome(id).is_some()),
            _ if DATA_REGISTRIES.contains(&reg) => Some(crate::data::items::datapack_json(&format!("{reg}/{id}")).is_some()),
            "entity_type" => Some(crate::game::mob::own::find(id).is_some()),
            "attribute" | "mob_effect" | "point_of_interest_type" => Some(false),
            _ => None,
        };
    };
    let data = |dir: &str| crate::data::items::datapack_json(&format!("{dir}/{short}")).is_some();
    Some(match reg {
        "attribute" => crate::game::mob::types_gen::attr::INFO.iter().any(|i| i.0 == short),
        "entity_type" => crate::game::mob::types::by_name(short).is_some(),
        "mob_effect" => crate::game::effect::by_name(short).is_some(),
        "point_of_interest_type" => POI_TYPES.contains(&short),
        "worldgen/biome" => crate::data::blocks::registry().biome(short).is_some(),
        _ if DATA_REGISTRIES.contains(&reg) => data(reg),
        _ => return None,
    })
}

/// The registries `registry_has` looks up in the data pack's files.
const DATA_REGISTRIES: [&str; 7] = ["advancement", "damage_type", "enchantment", "timeline", "world_clock", "worldgen/structure", "worldgen/template_pool"];

/// Vanilla's point of interest types.
pub const POI_TYPES: [&str; 21] = [
    "armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher", "leatherworker", "librarian", "mason", "shepherd", "toolsmith",
    "weaponsmith", "home", "meeting", "beehive", "bee_nest", "nether_portal", "lodestone", "test_instance", "lightning_rod",
];

/// `ERROR_UNKNOWN_RESOURCE` with the reader's context.
fn check_resource(r: &Reader, reg: &str, id: &str) -> CResult<()> {
    match registry_has(reg, id) {
        Some(false) => Err(CmdError::tr("argument.resource.not_found", vec![t(id), t(&full_id(reg))]).at(r)),
        _ => Ok(()),
    }
}

/// `ERROR_UNKNOWN_TAG` with the reader's context.
fn check_tag(r: &Reader, reg: &str, id: &str) -> CResult<()> {
    let short_reg = reg.strip_prefix("minecraft:").unwrap_or(reg);
    if registry_has(reg, "minecraft:").is_none() {
        return Ok(());
    }
    let exists = crate::data::items::datapack_json(&format!("tags/{short_reg}/{}", short_id(id))).is_some();
    if exists { Ok(()) } else { Err(CmdError::tr("argument.resource_tag.not_found", vec![t(id), t(&full_id(reg))]).at(r)) }
}

fn full_id(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn enum_arg(r: &mut Reader, values: &[&'static str]) -> CResult<Arg> {
    let s = r.read_unquoted();
    match values.iter().find(|v| **v == s) {
        Some(v) => Ok(Arg::Enum(v)),
        None => Err(CmdError::tr("argument.enum.invalid", vec![t(&s)]).at(r)),
    }
}

fn bound_check<T: PartialOrd + crate::command::reader::TrArg + Copy>(r: &mut Reader, start: usize, v: T, lo: Option<T>, hi: Option<T>, kind: &str) -> CResult<()> {
    if let Some(lo) = lo {
        if v < lo {
            r.pos = start;
            return Err(CmdError::tr(format!("argument.{kind}.low"), vec![t(lo), t(v)]).at(r));
        }
    }
    if let Some(hi) = hi {
        if v > hi {
            r.pos = start;
            return Err(CmdError::tr(format!("argument.{kind}.big"), vec![t(hi), t(v)]).at(r));
        }
    }
    Ok(())
}

/// Slot names (`container.5`, `weapon.mainhand`, `armor.*`) to slot numbers, like vanilla's
/// `SlotRanges`.
pub fn slot_range(s: &str) -> Option<Vec<i32>> {
    let ranges: [(&str, i32, i32); 7] = [("container.", 0, 54), ("hotbar.", 0, 9), ("inventory.", 9, 27), ("enderchest.", 200, 27), ("mob.inventory.", 300, 8), ("horse.", 500, 15), ("player.crafting.", 500, 4)];
    for (prefix, off, n) in ranges {
        if let Some(rest) = s.strip_prefix(prefix) {
            if rest == "*" {
                return Some((off..off + n).collect());
            }
            if let Ok(i) = rest.parse::<i32>() {
                if (0..n).contains(&i) && !rest.starts_with('+') && (rest == "0" || !rest.starts_with('0')) {
                    return Some(vec![off + i]);
                }
            }
        }
    }
    Some(match s {
        "contents" => vec![0],
        "weapon" | "weapon.mainhand" => vec![98],
        "weapon.offhand" => vec![99],
        "weapon.*" => vec![98, 99],
        "armor.head" => vec![103],
        "armor.chest" => vec![102],
        "armor.legs" => vec![101],
        "armor.feet" => vec![100],
        "armor.body" => vec![105],
        "armor.*" => vec![103, 102, 101, 100, 105],
        "saddle" => vec![106],
        "horse.chest" | "player.cursor" => vec![499],
        _ => return None,
    })
}

fn coord(r: &mut Reader, center: bool, int: bool) -> CResult<Coord> {
    if r.can_read() && r.peek() == '^' {
        return Err(CmdError::key("argument.pos.mixed").at(r));
    }
    if !r.can_read() {
        return Err(CmdError::key(if int { "argument.pos.missing.int" } else { "argument.pos.missing.double" }).at(r));
    }
    let rel = if r.peek() == '~' {
        r.skip();
        true
    } else {
        false
    };
    let start = r.pos;
    let v = if r.can_read() && r.peek() != ' ' {
        if rel || !int { r.read_double()? } else { r.read_int()? as f64 }
    } else {
        0.0
    };
    let text = r.slice(start, r.pos);
    // (Nothing at all between two spaces is 0.)
    let v = if !text.contains('.') && !rel && center { v + 0.5 } else { v };
    Ok(if rel { Coord::Rel(v) } else { Coord::Abs(v) })
}

fn local(r: &mut Reader, start: usize) -> CResult<f64> {
    if !r.can_read() {
        return Err(CmdError::key("argument.pos.missing.double").at(r));
    }
    if r.peek() != '^' {
        r.pos = start;
        return Err(CmdError::key("argument.pos.mixed").at(r));
    }
    r.skip();
    if r.can_read() && r.peek() != ' ' { r.read_double() } else { Ok(0.0) }
}

/// Three coordinates (vanilla `WorldCoordinates` / `LocalCoordinates`).
pub fn coords(r: &mut Reader, center: bool, int: bool) -> CResult<Coords> {
    let start = r.pos;
    let incomplete = |r: &mut Reader| {
        r.pos = start;
        Err(CmdError::key("argument.pos3d.incomplete").at(r))
    };
    if r.can_read() && r.peek() == '^' {
        let x = local(r, start)?;
        if !(r.can_read() && r.peek() == ' ') {
            return incomplete(r);
        }
        r.skip();
        let y = local(r, start)?;
        if !(r.can_read() && r.peek() == ' ') {
            return incomplete(r);
        }
        r.skip();
        let z = local(r, start)?;
        return Ok(Coords::Local([x, y, z]));
    }
    let x = coord(r, center, int)?;
    if !(r.can_read() && r.peek() == ' ') {
        return incomplete(r);
    }
    r.skip();
    let y = coord(r, false, int)?;
    if !(r.can_read() && r.peek() == ' ') {
        return incomplete(r);
    }
    r.skip();
    let z = coord(r, center, int)?;
    Ok(Coords::World([x, y, z]))
}

/// Two coordinates, x and z (`WorldCoordinates.parseXZ`, `LocalCoordinates.parseXZ`).
fn flat_coords(r: &mut Reader, center: bool, int: bool) -> CResult<Coords> {
    if !(r.can_read() && r.peek() == '^') {
        let [x, z] = coords2(r, center, int, "argument.pos2d.incomplete")?;
        return Ok(Coords::World([x, Coord::Abs(0.0), z]));
    }
    let start = r.pos;
    let left = local(r, start)?;
    if !(r.can_read() && r.peek() == ' ') {
        r.pos = start;
        return Err(CmdError::key("argument.pos2d.incomplete").at(r));
    }
    r.skip();
    Ok(Coords::Flat([left, local(r, start)?]))
}

fn coords2(r: &mut Reader, center: bool, int: bool, incomplete_key: &'static str) -> CResult<[Coord; 2]> {
    let start = r.pos;
    if !r.can_read() {
        return Err(CmdError::key(incomplete_key).at(r));
    }
    let a = coord(r, center, int)?;
    if !(r.can_read() && r.peek() == ' ') {
        r.pos = start;
        return Err(CmdError::key(incomplete_key).at(r));
    }
    r.skip();
    let b = coord(r, center, int)?;
    Ok([a, b])
}

fn props(r: &mut Reader, block: Option<&crate::data::blocks::BlockDef>, name: &str) -> CResult<Vec<(String, String)>> {
    // At '['.
    r.skip();
    r.skip_ws();
    // The last value while nothing has come after it: without a block vanilla points there.
    let mut last = None;
    // Vanilla does not say which tag it was.
    let name = if block.is_some() { name } else { "minecraft:" };
    let mut out: Vec<(String, String)> = Vec::new();
    while r.can_read() && r.peek() != ']' {
        r.skip_ws();
        let ks = r.pos;
        let key = r.read_string()?;
        if let Some(b) = block {
            if !b.props.iter().any(|p| p.name == key) {
                r.pos = ks;
                return Err(CmdError::tr("argument.block.property.unknown", vec![t(name), t(&key)]).at(r));
            }
        }
        if out.iter().any(|(k, _)| *k == key) {
            r.pos = ks;
            return Err(CmdError::tr("argument.block.property.duplicate", vec![t(&key), t(name)]).at(r));
        }
        r.skip_ws();
        if !r.can_read() || r.peek() != '=' {
            if block.is_none() {
                r.pos = ks;
            }
            return Err(CmdError::tr("argument.block.property.novalue", vec![t(&key), t(name)]).at(r));
        }
        r.skip();
        r.skip_ws();
        let vs = r.pos;
        let mut val = r.read_string()?;
        last = Some(vs);
        if let Some(b) = block {
            let p = b.props.iter().find(|p| p.name == key).unwrap();
            // Numbers are read as such (`04`).
            if p.values[0].parse::<i32>().is_ok() {
                val = val.parse::<i32>().map_or(val, |n| n.to_string());
            }
            if !p.values.contains(&val.as_str()) {
                r.pos = vs;
                return Err(CmdError::tr("argument.block.property.invalid", vec![t(name), t(&val), t(&key)]).at(r));
            }
        }
        out.push((key, val));
        r.skip_ws();
        if r.can_read() {
            last = None;
            match r.peek() {
                ',' => {
                    r.skip();
                    continue;
                }
                ']' => break,
                _ => return Err(CmdError::key("argument.block.property.unclosed").at(r)),
            }
        }
    }
    if !r.can_read() {
        if let (Some(at), None) = (last, block) {
            r.pos = at;
        }
        return Err(CmdError::key("argument.block.property.unclosed").at(r));
    }
    r.skip();
    Ok(out)
}

fn block_state(r: &mut Reader) -> CResult<BlockInput> {
    let start = r.pos;
    if r.can_read() && r.peek() == '#' {
        return Err(CmdError::key("argument.block.tag.disallowed").at(r));
    }
    let id = r.read_id()?;
    let reg = crate::data::blocks::registry();
    // A vanilla block, or a block a plugin added by its own full id (`gems:ruby_ore`).
    let Some(def) = reg.block(&id).filter(|d| d.id() == id) else {
        r.pos = start;
        return Err(CmdError::tr("argument.block.id.invalid", vec![t(&id)]).at(r));
    };
    let props = if r.can_read() && r.peek() == '[' { props(r, Some(def), &id)? } else { Vec::new() };
    let state = reg.state(def.name, |k| props.iter().find(|(pk, _)| pk == k).map(|(_, v)| v.as_str())).unwrap_or(def.default);
    let nbt = if r.can_read() && r.peek() == '{' { Some(snbt::parse_compound(r)?) } else { None };
    Ok(BlockInput { state, props, nbt })
}

fn block_predicate(r: &mut Reader) -> CResult<BlockPredicate> {
    let start = r.pos;
    let tag = r.can_read() && r.peek() == '#';
    if tag {
        r.skip();
    }
    let id = r.read_id()?;
    let reg = crate::data::blocks::registry();
    let name = short_id(&id).to_string();
    let def = if tag { None } else { reg.block(&name) };
    if tag {
        if crate::data::items::tags().block(&name).is_none() {
            r.pos = start;
            return Err(CmdError::tr("arguments.block.tag.unknown", vec![t(&id)]).at(r));
        }
    } else if def.is_none_or(|d| d.id() != id) {
        // (a block a plugin added goes by its own full id, `gems:ruby_ore`)
        r.pos = start;
        return Err(CmdError::tr("argument.block.id.invalid", vec![t(&id)]).at(r));
    }
    let props = if r.can_read() && r.peek() == '[' { props(r, def, &id)? } else { Vec::new() };
    let nbt = if r.can_read() && r.peek() == '{' { Some(snbt::parse_compound(r)?) } else { None };
    let fits = def.map(|d| {
        let mut bits = vec![0; (d.state_count() as usize).div_ceil(64)].into_boxed_slice();
        for n in (0..d.state_count()).filter(|n| props.iter().all(|(k, v)| reg.prop(d.base + n, k) == Some(v.as_str()))) {
            bits[n as usize >> 6] |= 1u64 << (n & 63);
        }
        (d.base, bits)
    });
    Ok(BlockPredicate { id: name, tag, props, nbt, fits })
}

/// The name of a component an item can be given (`ItemParser.readComponentType`).
fn component_type(r: &mut Reader) -> CResult<String> {
    if !r.can_read() {
        return Err(CmdError::key("arguments.item.component.expected").at(r));
    }
    let start = r.pos;
    let id = component_key(r)?;
    if id.strip_prefix("minecraft:").is_some_and(component_format::is_stored) {
        return Ok(id);
    }
    r.pos = start;
    Err(CmdError::tr("arguments.item.component.unknown", vec![t(&id)]).at(r))
}

fn component_key(r: &mut Reader) -> CResult<String> {
    let start = r.pos;
    while r.can_read() && super::reader::is_id_char(r.peek()) {
        r.skip();
    }
    let s = r.slice(start, r.pos);
    super::reader::valid_id(&s).ok_or_else(|| {
        r.pos = start;
        CmdError::tr("argument.id.invalid", vec![]).at(r)
    })
}

pub fn item_input(r: &mut Reader) -> CResult<ItemInput> {
    let start = r.pos;
    let id = r.read_id()?;
    // An item a plugin added (`gems:ruby`) is the item that carries it with the
    // components that make it the plugin's.
    let plugin = crate::plugin::content::get().and_then(|c| c.item(&id).map(|it| c.stack(it, 1)));
    let Some(item) = plugin.as_ref().map(|s| s.id).or_else(|| id.strip_prefix("minecraft:").and_then(crate::data::items::item_id)) else {
        r.pos = start;
        return Err(CmdError::tr("argument.item.id.invalid", vec![t(&id)]).at(r));
    };
    let mut comps: Option<Compound> = None;
    if r.can_read() && r.peek() == '[' {
        r.skip();
        let mut c = Compound::new();
        r.skip_ws();
        while r.can_read() && r.peek() != ']' {
            r.skip_ws();
            let neg = r.can_read() && r.peek() == '!';
            if neg {
                r.skip();
            }
            let key = component_type(r)?;
            let no = format!("!{key}");
            if c.get(&key).is_some() || c.get(&no).is_some() {
                return Err(CmdError::tr("arguments.item.component.repeated", vec![t(&key)]));
            }
            if neg {
                c.insert(no, Tag::Compound(Compound::new()));
            } else {
                r.skip_ws();
                r.expect('=')?;
                r.skip_ws();
                let start = r.pos;
                let v = snbt::parse_tag(r)?;
                let v = component_format::component(short_id(&key), &v).result().map_err(|e| {
                    r.pos = start;
                    CmdError::tr("arguments.item.component.malformed", vec![t(&key), t(e)]).at(r)
                })?;
                c.insert(key, v);
            }
            r.skip_ws();
            if !(r.can_read() && r.peek() == ',') {
                break;
            }
            r.skip();
            r.skip_ws();
            if !r.can_read() {
                return Err(CmdError::key("arguments.item.component.expected").at(r));
            }
        }
        r.expect(']')?;
        if !c.0.is_empty() {
            comps = Some(c);
        }
    }
    if let Some(own) = plugin.and_then(|s| s.components) {
        // What was typed wins, but the item stays the plugin's (its mark is kept).
        let c = comps.get_or_insert_with(Compound::new);
        for (k, v) in own.0 {
            match (c.0.iter_mut().find(|(have, _)| *have == k), v) {
                (Some((_, Tag::Compound(typed))), Tag::Compound(mark)) if k == "minecraft:custom_data" => {
                    for (mk, mv) in mark.0 {
                        typed.insert(mk, mv);
                    }
                }
                (Some(_), _) => {}
                (None, v) => {
                    if c.get(&format!("!{k}")).is_none() {
                        c.insert(k, v);
                    }
                }
            }
        }
    }
    Ok(ItemInput { id: item, components: comps, one: Made::default() })
}

const COUNT: &str = "minecraft:count";

fn item_predicate(r: &mut Reader) -> CResult<ItemPredicate> {
    Grammar::new(r).parse(Grammar::item_filter)
}

/// A text that is an item predicate and nothing else.
pub fn item_filter(text: &str) -> CResult<ItemPredicate> {
    let mut r = Reader::new(text);
    let p = item_predicate(&mut r)?;
    if r.can_read() { Err(CmdError::key("command.unknown.argument").at(&r)) } else { Ok(p) }
}

/// The stack that `/give` makes of a text, for tests.
#[cfg(test)]
pub fn item_stack(text: &str) -> CResult<ItemStack> {
    item_input(&mut Reader::new(text))?.stack(1)
}

/// The rules of `ComponentPredicateParser`, with the types of `ItemPredicateArgument`.
impl Grammar<'_> {
    fn item_filter(&mut self) -> Option<ItemPredicate> {
        let mut p = self.filter_type()?;
        if self.attempt(|g| g.one("[")).is_some() {
            if let Some(tests) = self.attempt(Self::filter_tests) {
                p.tests.extend(tests);
            }
            self.one("]")?;
        }
        Some(p)
    }

    /// `ResourceLookupRule`: an id, and what `find` makes of it.
    fn looked_up<T>(&mut self, find: impl FnOnce(&str) -> Result<T, &'static str>) -> Option<T> {
        self.r.skip_ws();
        let start = self.r.pos;
        let id = match self.r.read_id() {
            Ok(id) if self.r.pos > start => id,
            _ => {
                self.complain(start, CmdError::key("argument.id.invalid"));
                return None;
            }
        };
        find(&id).map_err(|key| self.complain(start, CmdError::tr(key, vec![t(&id)]).at(self.r))).ok()
    }

    fn filter_type(&mut self) -> Option<ItemPredicate> {
        let none = ItemPredicate { any: false, item: None, tag: None, tests: Vec::new() };
        let item = self.attempt(|g| {
            g.looked_up(|id| {
                // An item a plugin added (`gems:ruby`): the item that carries it, with its mark.
                if let Some(carrier) = crate::plugin::content::get().and_then(|c| c.item(id).map(|it| c.stack(it, 1).id)) {
                    let mut mark = Compound::new();
                    mark.insert(crate::plugin::content::MARK, Tag::String(id.into()));
                    return Ok((carrier, vec![vec![ItemTest::Predicate { name: "minecraft:custom_data".into(), value: Tag::Compound(mark), negate: false }]]));
                }
                let item = id.strip_prefix("minecraft:").and_then(crate::data::items::item_id);
                item.map(|i| (i, Vec::new())).ok_or("argument.item.id.invalid")
            })
        });
        if let Some((item, tests)) = item {
            return Some(ItemPredicate { item: Some(item), tests, ..none });
        }
        if self.attempt(|g| g.one("#")).is_some() {
            let known = |id: &str| crate::data::items::tags().item(short_id(id)).map(|_| id.to_string()).ok_or("arguments.item.tag.unknown");
            return Some(ItemPredicate { tag: Some(self.looked_up(known)?), ..none });
        }
        self.one("*")?;
        Some(ItemPredicate { any: true, ..none })
    }

    /// All of these have to hold, and one of each group.
    fn filter_tests(&mut self) -> Option<Vec<Vec<ItemTest>>> {
        let mut all = vec![self.filter_group()?];
        while let Some(more) = self.attempt(|g| g.one(",").and_then(|_| g.filter_group())) {
            all.push(more);
        }
        Some(all)
    }

    fn filter_group(&mut self) -> Option<Vec<ItemTest>> {
        let mut any = vec![self.filter_term()?];
        while let Some(more) = self.attempt(|g| g.one("|").and_then(|_| g.filter_term())) {
            any.push(more);
        }
        Some(any)
    }

    fn filter_term(&mut self) -> Option<ItemTest> {
        if let Some(test) = self.attempt(|g| g.filter_test(false)) {
            return Some(test);
        }
        self.one("!")?;
        self.filter_test(true)
    }

    fn filter_test(&mut self, negate: bool) -> Option<ItemTest> {
        let component = |id: &str| {
            let known = id == COUNT || id.strip_prefix("minecraft:").is_some_and(component_format::is_stored);
            known.then(|| id.to_string()).ok_or("arguments.item.component.unknown")
        };
        let predicate = |id: &str| {
            let known = id == COUNT || codec::known("data_component_predicate_type", id) || codec::known("data_component_type", id);
            known.then(|| id.to_string()).ok_or("arguments.item.predicate.unknown")
        };
        if let Some(name) = self.attempt(|g| g.looked_up(component).filter(|_| g.one("=").is_some())) {
            let tag = self.filter_value()?;
            let read = if name == COUNT { component_format::test("count", &tag) } else { component_format::component(short_id(&name), &tag) };
            let value = self.checked(&name, "arguments.item.component.malformed", read)?;
            return Some(ItemTest::Component { name, value: Some(value), negate });
        }
        if let Some(name) = self.attempt(|g| g.looked_up(predicate).filter(|_| g.one("~").is_some())) {
            let tag = self.filter_value()?;
            let value = self.checked(&name, "arguments.item.predicate.malformed", component_format::test(short_id(&name), &tag))?;
            let value = crate::game::component_tests::ready(short_id(&name), value);
            return Some(ItemTest::Predicate { name, value, negate });
        }
        Some(ItemTest::Component { name: self.looked_up(component)?, value: None, negate })
    }

    /// `TagParseRule`: data by its own grammar, whose complaints count as ones about its start.
    fn filter_value(&mut self) -> Option<Tag> {
        self.r.skip_ws();
        let start = self.r.pos;
        snbt::parse_tag(self.r).map_err(|e| self.complain(start, e)).ok()
    }

    fn checked(&mut self, name: &str, key: &'static str, read: codec::Read) -> Option<Tag> {
        read.result().map_err(|m| self.complain(self.r.pos, CmdError::tr(key, vec![t(name), t(m)]))).ok()
    }
}

/// A message: text with `@` selectors that are replaced by names (when allowed).
fn message(r: &mut Reader, ctx: &ParseCtx) -> CResult<Vec<MessagePart>> {
    let text = r.remaining();
    let base = r.pos;
    r.pos = r.s.len();
    if text.chars().count() > 256 {
        return Err(CmdError::tr("argument.message.too_long", vec![t(text.chars().count()), t(256)]));
    }
    if !ctx.selectors() {
        return Ok(vec![MessagePart::Text(text)]);
    }
    let mut parts = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut lit = String::new();
    while i < chars.len() {
        if chars[i] == '@' && i + 1 < chars.len() && "parsen".contains(chars[i + 1]) {
            let mut sub = Reader { s: r.s.clone(), pos: base + i, hint: None, parts: r.parts };
            match selector::parse(&mut sub, true) {
                Ok(sel) => {
                    if !lit.is_empty() {
                        parts.push(MessagePart::Text(std::mem::take(&mut lit)));
                    }
                    parts.push(MessagePart::Selector(sel));
                    i = sub.pos - base;
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        lit.push(chars[i]);
        i += 1;
    }
    if !lit.is_empty() {
        parts.push(MessagePart::Text(lit));
    }
    Ok(parts)
}

fn path_name(r: &mut Reader) -> CResult<String> {
    if r.can_read() && Reader::is_quote(r.peek()) {
        return r.read_quoted();
    }
    let start = r.pos;
    while r.can_read() && !matches!(r.peek(), ' ' | '"' | '\'' | '[' | ']' | '.' | '{' | '}') {
        r.skip();
    }
    if r.pos == start {
        return Err(CmdError::key("arguments.nbtpath.node.invalid").at(r));
    }
    Ok(r.slice(start, r.pos))
}

/// An NBT path in a text or a file, where it may also be empty: all there is.
pub fn stored_path(r: &mut Reader) -> CResult<NbtPath> {
    if r.can_read() { nbt_path(r) } else { Ok(NbtPath { text: String::new(), nodes: Vec::new(), ends: Vec::new() }) }
}

/// An NBT path (vanilla `NbtPathArgument`).
pub fn nbt_path(r: &mut Reader) -> CResult<NbtPath> {
    let start = r.pos;
    let mut nodes = Vec::new();
    let mut ends = Vec::new();
    let mut root = true;
    while r.can_read() && r.peek() != ' ' {
        match r.peek() {
            '{' => {
                if !root {
                    return Err(CmdError::key("arguments.nbtpath.node.invalid").at(r));
                }
                nodes.push(PathNode::MatchRoot(snbt::parse_compound(r)?));
            }
            '[' => {
                r.skip();
                if !r.can_read() {
                    // Vanilla looks past the end here, and Java's own words are the answer.
                    let n = r.s.len();
                    return Err(CmdError::new(Text::plain(format!("Could not parse command: Index {n} out of bounds for length {n}"))).at(r));
                }
                match r.peek() {
                    '{' => {
                        let c = snbt::parse_compound(r)?;
                        r.expect(']')?;
                        nodes.push(PathNode::MatchElements(c));
                    }
                    ']' => {
                        r.skip();
                        nodes.push(PathNode::All);
                    }
                    _ => {
                        let i = r.read_int()?;
                        r.expect(']')?;
                        nodes.push(PathNode::Index(i));
                    }
                }
            }
            _ => {
                let name = path_name(r)?;
                if r.can_read() && r.peek() == '{' {
                    let c = snbt::parse_compound(r)?;
                    nodes.push(PathNode::MatchChild(name, c));
                } else {
                    nodes.push(PathNode::Child(name));
                }
            }
        }
        root = false;
        ends.push(r.pos - start);
        if r.can_read() {
            let c = r.peek();
            if c == ' ' || c == '[' || c == '{' {
                continue;
            }
            r.expect('.')?;
        }
    }
    Ok(NbtPath { text: r.slice(start, r.pos), nodes, ends })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(parser: Parser, s: &str) -> CResult<Arg> {
        parse(&parser, &mut Reader::new(s), &ParseCtx::new(4))
    }
    #[test]
    fn parses_args() {
        assert_eq!(p(Parser::Integer(Some(1), None), "5").unwrap(), Arg::Int(5));
        assert!(p(Parser::Integer(Some(1), None), "0").is_err());
        // Digits without an end are more than the most there is, also where no bound is given.
        let (many, says) = ("9".repeat(400), |r: CResult<Arg>| r.err().unwrap().msg().to_plain());
        assert_eq!(says(p(Parser::Double(None, None), &many)), "Double must not be more than 1.7976931348623157E308: found Infinity");
        assert_eq!(says(p(Parser::Double(None, None), &format!("-{many}"))), "Double must not be less than -1.7976931348623157E308: found -Infinity");
        assert_eq!(says(p(Parser::Float(Some(0.0), None), &many)), "Float must not be more than 3.4028235E38: found Infinity");
        assert_eq!(p(Parser::BlockPos, "~ ~1 5").unwrap(), Arg::Pos(Coords::World([Coord::Rel(0.0), Coord::Rel(1.0), Coord::Abs(5.0)])));
        assert_eq!(p(Parser::Vec3 { center: true }, "1 2 3").unwrap(), Arg::Pos(Coords::World([Coord::Abs(1.5), Coord::Abs(2.0), Coord::Abs(3.5)])));
        assert_eq!(p(Parser::Vec3 { center: true }, "^ ^ ^2").unwrap(), Arg::Pos(Coords::Local([0.0, 0.0, 2.0])));
        assert!(p(Parser::BlockPos, "1 2").is_err());
        let Arg::Block(b) = p(Parser::BlockState, "oak_stairs[facing=east]{a:1}").unwrap() else { panic!() };
        assert_eq!(crate::data::blocks::registry().prop(b.state, "facing"), Some("east"));
        assert!(b.nbt.is_some());
        assert!(p(Parser::BlockState, "oak_stairs[nope=1]").is_err());
        let Arg::Item(i) = p(Parser::ItemStack, "diamond_sword[damage=5,!enchantments]").unwrap() else { panic!() };
        assert_eq!(i.components.unwrap().get("minecraft:damage"), Some(&Tag::Int(5)));
        assert_eq!(p(Parser::Time(Some(0)), "1d").unwrap(), Arg::Time(24000));
        assert_eq!(p(Parser::Time(Some(0)), "2.5s").unwrap(), Arg::Time(50));
        let Arg::Path(path) = p(Parser::NbtPath, "Inventory[0].components.\"minecraft:damage\"").unwrap() else { panic!() };
        assert_eq!(path.nodes.len(), 4);
        // Quotes are a part of a score holder's name, but for names with blanks.
        let holder = |s| p(Parser::ScoreHolder { multiple: true }, s).unwrap();
        for (given, name) in [("\"q\" 5", "\"q\""), ("\"\"", "\"\""), ("\"q", "\"q"), ("\"a b\" 5", "a b")] {
            assert_eq!(holder(given), Arg::ScoreHolder(ScoreHolder::Name(Holder::Name(name.into()))));
        }
        assert_eq!(p(Parser::ItemSlot, "armor.head").unwrap(), Arg::Slots(vec![103]));
        assert_eq!(p(Parser::IntRange, "1..").unwrap(), Arg::IntRange((Some(1), None)));
        assert!(matches!(p(Parser::Component, "{text:\"hi\",color:red}").unwrap(), Arg::Text(_)));
        assert!(matches!(p(Parser::Message, "hello @a").unwrap(), Arg::Message(v) if v.len() == 2));
    }

    /// What vanilla 26.4.1 says to values that cannot be (tools/parity/item_values.py tries
    /// thousands of them).
    #[test]
    fn wrong_values_are_refused_in_vanillas_words() {
        let said = |parser: Parser, s: &str| p(parser, s).unwrap_err().msg().to_plain();
        for (given, want) in [
            ("max_stack_size=500", "Malformed 'minecraft:max_stack_size' component: 'Value must be within range [1;99]: 500'"),
            ("food={nutrition:-1}", "Malformed 'minecraft:food' component: 'No key saturation in MapLike[{nutrition:-1}]; Value must be non-negative: -1'"),
            ("enchantments={nope:1}", "Malformed 'minecraft:enchantments' component: 'Failed to get element minecraft:nope from registry minecraft:enchantment missed input: {nope:1}'"),
            ("trim={material:iron}", "Malformed 'minecraft:trim' component: 'No key pattern in MapLike[{material:\"iron\"}]'"),
            ("dyed_color=x,damage=3", "Malformed 'minecraft:dyed_color' component: 'Failed to parse either. First: Not a number; Second: Not a list: \"x\"'"),
            ("container=[{slot:300,item:{id:dirt}}]", "Malformed 'minecraft:container' component: 'Value 300 outside of range [0:255]'"),
            ("nope=1", "Unknown item component 'minecraft:nope'"),
        ] {
            assert_eq!(said(Parser::ItemStack, &format!("stone[{given}]")), want);
        }
        let Arg::Item(both) = p(Parser::ItemStack, "stone[max_damage=5,max_stack_size=5]").unwrap() else { panic!() };
        assert_eq!(both.stack(1).unwrap_err().msg().to_plain(), "Malformed item: 'Item cannot be both damageable and stackable'");
        assert_eq!(said(Parser::Component, "{text:a,click_event:{action:open_url,url:'ftp://a.b'}}"), "Invalid chat component 'Unsupported protocol in URI: ftp://a.b: ftp://a.b'");
        assert_eq!(said(Parser::Component, "{text:a,click_event:{action:open_url,url:'https://a b/c'}}"), "Invalid chat component 'Illegal character in authority at index 9: https://a b/c'");
        assert_eq!(said(Parser::Style, "{color:nope}"), "Invalid style 'Invalid color name: nope'");
    }

    /// `/place feature`: a feature is looked up when the command is read, so a function that names
    /// none that exists is not run at all.
    #[test]
    fn features_are_looked_up_at_once() {
        let said = |s: &str| p(Parser::Feature, s).unwrap_err().msg().to_plain();
        assert_eq!(said("1"), "Can't find element 'minecraft:1' in registry 'minecraft:worldgen/feature'");
        for (given, want) in [
            ("Oak", "Not a map: \"Oak\""),
            ("[]", "Not a map: []"),
            ("{}", "No key type in MapLike[{}]"),
            ("{type:1}", "Not a string"),
            ("{type:'no op'}", "Not a valid resource location: no op Non [a-z0-9/._-] character in path of location: minecraft:no op"),
            ("{type:nope}", "Unknown registry key in ResourceKey[minecraft:root / minecraft:worldgen/feature_type]: minecraft:nope"),
            ("{type:simple_block}", "No key to_place in MapLike[{type:\"simple_block\"}]"),
        ] {
            assert_eq!(said(given), format!("Failed to parse structure: {want}"));
        }
        let all = crate::command::suggest::registry("worldgen/feature");
        assert!(all.len() > 100, "{}", all.len());
        for id in &all {
            let file = crate::data::items::datapack_json(&format!("worldgen/feature/{}", short_id(id))).unwrap();
            let kind = file["type"].as_str().unwrap();
            assert!(codec::known("worldgen/feature_type", kind), "{id}: {kind}");
        }
        for good in ["oak", "minecraft:oak", "{type:no_op}", "{type:\"minecraft:no_op\",config:{}}"] {
            assert!(matches!(p(Parser::Feature, good), Ok(Arg::Inline(_))), "{good}");
        }
    }
}
