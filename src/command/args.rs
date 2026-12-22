//! Parsing command arguments, one function per vanilla argument type. The parsed values
//! are resolved against the world when the command runs.

use super::reader::{CResult, CmdError, Reader, short_id, t};
use super::selector::{self, Range, Selector};
use super::snbt;
use super::tree::Parser;
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use uuid::Uuid;

/// Who is parsing (decides whether `@` selectors are allowed).
#[derive(Clone, Copy, Debug)]
pub struct ParseCtx {
    pub level: u8,
    /// Vanilla's `commands/entity_selectors`: from level 2, unless a player's permissions say
    /// otherwise (`minecraft.command.selector`).
    selectors: bool,
}

impl ParseCtx {
    pub fn new(level: u8) -> ParseCtx {
        ParseCtx { level, selectors: level >= 2 }
    }
    pub fn with_selectors(self, selectors: bool) -> ParseCtx {
        ParseCtx { selectors, ..self }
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
}

/// `item_stack`: an item with its component patch.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemInput {
    pub id: u16,
    pub components: Option<Compound>,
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
    Name(String),
    /// A UUID as typed: the entity with it, or that text as a name when there is none.
    Uuid(Uuid, String),
    Selector(Selector),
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
    Id(String),
    /// A tag (`#minecraft:logs`), normalised without `#`.
    TagId(String),
    Entity(Selector),
    Profiles(Selector),
    ScoreHolder(ScoreHolder),
    Pos(Coords),
    /// Two coordinates: column positions, `vec2`, rotations (yaw, pitch).
    Pos2([Coord; 2], bool),
    Angle(Coord),
    Block(BlockInput),
    BlockPred(BlockPredicate),
    Item(ItemInput),
    ItemPred(ItemPredicate),
    Text(Text),
    Message(Vec<MessagePart>),
    Nbt(Tag),
    Compound(Compound),
    Path(NbtPath),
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

pub fn entity_type_exists(id: &str) -> bool {
    crate::data::items::ENTITY_TYPES.contains(&short_id(id)) || crate::game::mob::own::find(id).is_some()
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
            bound_check(r, start, v, *lo, *hi, "float")?;
            Arg::Float(v)
        }
        Parser::Double(lo, hi) => {
            let start = r.pos;
            let v = r.read_double()?;
            bound_check(r, start, v, *lo, *hi, "double")?;
            Arg::Double(v)
        }
        Parser::Word => Arg::Str(r.read_unquoted()),
        Parser::QuotedString => Arg::Str(r.read_string()?),
        Parser::Greedy => {
            let s = r.remaining();
            r.pos = r.s.len();
            Arg::Str(s)
        }
        Parser::Entity { single, players } => {
            let start = r.pos;
            let s = selector::parse(r, ctx.selectors())?;
            if s.max > 1 && *single {
                r.pos = start;
                return Err(CmdError::key(if *players { "argument.player.toomany" } else { "argument.entity.toomany" }).at(r));
            }
            if s.include_entities && *players && !s.is_self() {
                r.pos = start;
                return Err(CmdError::key("argument.player.entities").at(r));
            }
            Arg::Entity(s)
        }
        Parser::GameProfile => {
            if r.can_read() && r.peek() == '@' {
                let start = r.pos;
                let s = selector::parse(r, ctx.selectors())?;
                if s.include_entities {
                    r.pos = start;
                    return Err(CmdError::key("argument.player.entities").at(r));
                }
                Arg::Profiles(s)
            } else {
                let start = r.pos;
                while r.can_read() && r.peek() != ' ' {
                    r.skip();
                }
                Arg::Profiles(Selector::named(r.slice(start, r.pos)))
            }
        }
        Parser::ScoreHolder { multiple } => {
            if r.can_read() && r.peek() == '@' {
                let start = r.pos;
                let s = selector::parse(r, ctx.selectors())?;
                if !multiple && s.max > 1 {
                    r.pos = start;
                    return Err(CmdError::key("argument.scoreHolder.empty").at(r));
                }
                Arg::ScoreHolder(ScoreHolder::Selector(s))
            } else {
                let start = r.pos;
                while r.can_read() && r.peek() != ' ' {
                    r.skip();
                }
                let name = r.slice(start, r.pos);
                if name == "*" {
                    Arg::ScoreHolder(ScoreHolder::All)
                } else if let Ok(u) = Uuid::parse_str(&name).map_err(|_| ()).and_then(|u| if name.contains('-') { Ok(u) } else { Err(()) }) {
                    Arg::ScoreHolder(ScoreHolder::Uuid(u, name))
                } else {
                    Arg::ScoreHolder(ScoreHolder::Name(name))
                }
            }
        }
        Parser::BlockPos => Arg::Pos(coords(r, false, true)?),
        Parser::Vec3 { center } => Arg::Pos(coords(r, *center, false)?),
        Parser::ColumnPos => Arg::Pos2(coords2(r, false, true, "argument.pos2d.incomplete")?, false),
        Parser::Vec2 { center } => Arg::Pos2(coords2(r, *center, false, "argument.pos2d.incomplete")?, false),
        Parser::Rotation => Arg::Pos2(coords2(r, false, false, "argument.rotation.incomplete")?, true),
        Parser::Angle => {
            if !r.can_read() {
                return Err(CmdError::key("argument.angle.incomplete").at(r));
            }
            if r.peek() == '^' {
                return Err(CmdError::key("argument.angle.invalid").at(r));
            }
            Arg::Angle(coord(r, false, false)?)
        }
        Parser::BlockState => Arg::Block(block_state(r)?),
        Parser::BlockPredicate => Arg::BlockPred(block_predicate(r)?),
        Parser::ItemStack => Arg::Item(item_input(r)?),
        Parser::ItemPredicate => Arg::ItemPred(item_predicate(r)?),
        Parser::Component => {
            let start = r.pos;
            let tag = snbt::parse_tag(r)?;
            check_component(&tag).map_err(|m| {
                let e = CmdError::tr("argument.component.invalid", vec![t(m)]);
                e.at_pos(r, start)
            })?;
            Arg::Text(Text(tag))
        }
        Parser::Style => {
            let start = r.pos;
            match snbt::parse_tag(r)? {
                Tag::Compound(c) => Arg::Compound(c),
                _ => return Err(CmdError::tr("argument.style.invalid", vec![t("not a compound")]).at_pos(r, start)),
            }
        }
        Parser::Message => Arg::Message(message(r, ctx)?),
        Parser::NbtCompound => Arg::Compound(snbt::parse_compound(r)?),
        Parser::NbtTag => Arg::Nbt(snbt::parse_tag(r)?),
        Parser::NbtPath => Arg::Path(nbt_path(r)?),
        Parser::Objective | Parser::Team => Arg::Str(r.read_unquoted()),
        Parser::ObjectiveCriteria => {
            let start = r.pos;
            while r.can_read() && r.peek() != ' ' {
                r.skip();
            }
            Arg::Str(r.slice(start, r.pos))
        }
        Parser::TeamColor => {
            let start = r.pos;
            let s = r.read_unquoted();
            match TEAM_COLORS.iter().position(|c| *c == s) {
                Some(i) => Arg::Color(i as u8),
                None => {
                    r.pos = start;
                    return Err(CmdError::tr("argument.color.invalid", vec![t(&s)]).at(r));
                }
            }
        }
        Parser::HexColor => {
            let start = r.pos;
            let s = r.read_unquoted();
            let v = if s.len() == 3 || s.len() == 6 { u32::from_str_radix(&s, 16).ok() } else { None };
            match v {
                Some(v) if s.len() == 6 => Arg::HexColor(v),
                Some(v) => {
                    let (rr, g, b) = ((v >> 8) & 15, (v >> 4) & 15, v & 15);
                    Arg::HexColor((rr * 17) << 16 | (g * 17) << 8 | b * 17)
                }
                None => {
                    r.pos = start;
                    return Err(CmdError::tr("argument.hexcolor.invalid", vec![t(&s)]).at(r));
                }
            }
        }
        Parser::Operation => {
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
                _ => return Err(CmdError::key("arguments.operation.invalid").at(r)),
            })
        }
        Parser::ScoreboardSlot => {
            let start = r.pos;
            let s = r.read_unquoted();
            let ok = matches!(s.as_str(), "list" | "sidebar" | "below_name") || s.strip_prefix("sidebar.team.").is_some_and(|c| TEAM_COLORS[..16].contains(&c));
            if !ok {
                r.pos = start;
                return Err(CmdError::tr("argument.scoreboardDisplaySlot.invalid", vec![t(&s)]).at(r));
            }
            Arg::Str(s)
        }
        Parser::Swizzle => {
            let start = r.pos;
            let mut bits = 0u8;
            while r.can_read() && r.peek() != ' ' {
                let b = match r.read() {
                    'x' => 1,
                    'y' => 2,
                    'z' => 4,
                    _ => 0,
                };
                if b == 0 || bits & b != 0 {
                    r.pos = start;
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
            let s = r.read_unquoted();
            match slot_range(&s) {
                Some(v) if *p == Parser::ItemSlots || v.len() == 1 => Arg::Slots(v),
                Some(_) => {
                    r.pos = start;
                    return Err(CmdError::tr("slot.only_single_allowed", vec![t(&s)]).at(r));
                }
                None => {
                    r.pos = start;
                    return Err(CmdError::tr("slot.unknown", vec![t(&s)]).at(r));
                }
            }
        }
        Parser::ResourceLocation | Parser::Dimension => Arg::Id(r.read_id()?),
        Parser::Function => {
            if r.can_read() && r.peek() == '#' {
                r.skip();
                Arg::TagId(r.read_id()?)
            } else {
                Arg::Id(r.read_id()?)
            }
        }
        Parser::Gamemode => {
            let start = r.pos;
            let s = r.read_unquoted();
            match selector::gamemode_by_name(&s) {
                Some(g) => Arg::Gamemode(g),
                None => {
                    r.pos = start;
                    return Err(CmdError::tr("argument.gamemode.invalid", vec![t(&s)]).at(r));
                }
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
            let ticks = (v * factor).round() as i64;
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
            let s = r.slice(start, r.pos);
            match Uuid::parse_str(&s) {
                Ok(u) if s.contains('-') => Arg::Uuid(u),
                _ => {
                    r.pos = start;
                    return Err(CmdError::key("argument.uuid.invalid").at(r));
                }
            }
        }
        Parser::IntRange => Arg::IntRange(selector::read_range_i64(r)?),
        Parser::FloatRange => Arg::FloatRange(selector::read_range_f64(r)?),
        Parser::Particle => {
            let start = r.pos;
            let id = r.read_id()?;
            let Some(ty) = crate::game::particle::by_name(&id) else {
                r.pos = start;
                return Err(CmdError::tr("particle.notFound", vec![t(&id)]).at(r));
            };
            let opts = if r.can_read() && r.peek() == '{' { Some(snbt::parse_compound(r)?) } else { None };
            if let Err(e) = crate::game::particle::parse(ty, opts.as_ref()) {
                return Err(CmdError::tr("particle.invalidOptions", vec![t(&e)]).at(r));
            }
            Arg::Particle(id, opts)
        }
        Parser::Heightmap => enum_arg(r, &["world_surface", "motion_blocking", "motion_blocking_no_leaves", "ocean_floor"])?,
        Parser::TemplateMirror => enum_arg(r, &["none", "left_right", "front_back"])?,
        Parser::TemplateRotation => enum_arg(r, &["none", "clockwise_90", "180", "counterclockwise_90"])?,
        // `SwingAnimationArgument`: the error points after the word.
        Parser::SwingAnimation => {
            let s = r.read_unquoted();
            match ["none", "whack", "stab"].into_iter().find(|v| *v == s) {
                Some(v) => Arg::Enum(v),
                None => return Err(CmdError::tr("argument.swing_animation.invalid", vec![t(&s)]).at(r)),
            }
        }
        Parser::Resource(reg) => {
            let id = r.read_id()?;
            check_resource(r, reg, &id)?;
            Arg::Id(id)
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
                Arg::Id(id)
            }
        }
        Parser::ResourceSelector(_) => {
            let start = r.pos;
            while r.can_read() && (super::reader::is_id_char(r.peek()) || r.peek() == '*' || r.peek() == '?') {
                r.skip();
            }
            Arg::Str(r.slice(start, r.pos))
        }
        // `ResourceOrIdArgument` for dialogs: an inline definition (SNBT, decoded while
        // parsing) or the id of a registered dialog.
        Parser::Dialog => {
            if r.can_read() && matches!(r.peek(), '{' | '[' | '"' | '\'') {
                let tag = snbt::parse_tag(r)?;
                if let Err(e) = check_dialog(&tag) {
                    return Err(CmdError::tr("argument.resource_or_id.failed_to_parse", vec![t(&e)]).at(r));
                }
                Arg::Inline(IdOrInline::Inline(tag))
            } else {
                if !(r.can_read() && super::reader::is_id_char(r.peek())) {
                    return Err(CmdError::key("snbt.parser.expected_unquoted_string").at(r));
                }
                let id = r.read_id()?;
                let full = full_id(&id);
                let short = full.strip_prefix("minecraft:").unwrap_or(&full);
                if !crate::data::java_registry("minecraft:dialog").contains(&short) {
                    return Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(&full), t("minecraft:dialog")]).at(r));
                }
                Arg::Inline(IdOrInline::Id(id))
            }
        }
        Parser::LootTable(_) | Parser::LootModifier(_) | Parser::Feature => {
            if r.can_read() && (r.peek() == '{' || r.peek() == '[') {
                Arg::Inline(IdOrInline::Inline(snbt::parse_tag(r)?))
            } else {
                let id = r.read_id()?;
                // `ResourceOrIdArgument` looks the id up while parsing (data packs included).
                let kind = match p {
                    Parser::LootTable(_) => Some(("loot_table", "minecraft:loot_table")),
                    Parser::LootModifier(_) => Some(("item_modifier", "minecraft:item_modifier")),
                    _ => None,
                };
                if let Some((kind, reg)) = kind {
                    if !crate::game::loot::exists(kind, &id) {
                        return Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(&full_id(&id)), t(reg)]).at(r));
                    }
                }
                Arg::Inline(IdOrInline::Id(id))
            }
        }
        // Vanilla `ResourceOrIdArgument`: an identifier when one can be read (so `5` is
        // `minecraft:5`), else inline SNBT decoded with the registry's codec.
        Parser::LootPredicate(_) | Parser::ContextIntProvider(_) | Parser::ContextFloatProvider(_) => {
            let (dir, reg) = match p {
                Parser::LootPredicate(_) => ("predicate", "minecraft:predicate"),
                Parser::ContextIntProvider(_) => ("context_int_provider", "minecraft:context_int_provider"),
                _ => ("context_float_provider", "minecraft:context_float_provider"),
            };
            if r.can_read() && super::reader::is_id_char(r.peek()) {
                let id = r.read_id()?;
                if !crate::game::predicate::registry_has(dir, &id) {
                    return Err(CmdError::tr("argument.resource_or_id.no_such_element", vec![t(&full_id(&id)), t(reg)]).at(r));
                }
                Arg::Inline(IdOrInline::Id(id))
            } else {
                let tag = snbt::parse_tag(r)?;
                let checked = match p {
                    Parser::LootPredicate(_) => crate::game::predicate::direct_condition(&tag).map(|_| ()),
                    Parser::ContextIntProvider(_) => crate::game::predicate::direct_int(&tag).map(|_| ()),
                    _ => crate::game::predicate::direct_float(&tag).map(|_| ()),
                };
                if let Err(e) = checked {
                    return Err(CmdError::tr("argument.resource_or_id.failed_to_parse", vec![t(&e)]).at(r));
                }
                Arg::Inline(IdOrInline::Inline(tag))
            }
        }
        Parser::SlotSource(_) => {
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
                    if r.can_read() && (r.peek() == '{' || r.peek() == '[') {
                        Arg::Inline(IdOrInline::Inline(snbt::parse_tag(r)?))
                    } else {
                        Arg::Inline(IdOrInline::Id(r.read_id()?))
                    }
                }
            }
        }
    })
}

/// The first checks vanilla's `Dialog.DIRECT_CODEC` makes on an inline dialog, with its
/// error text (the client decodes the rest itself).
fn check_dialog(tag: &crate::nbt::Tag) -> Result<(), String> {
    use crate::nbt::Tag;
    let Tag::Compound(c) = tag else { return Err(format!("Not a map: {}", snbt::to_snbt(tag))) };
    let map = || format!("MapLike[{}]", snbt::to_snbt(tag));
    let Some(ty) = c.get("type") else { return Err(format!("No key type in {}", map())) };
    let ty = ty.as_str().map(full_id).unwrap_or_default();
    const TYPES: [&str; 5] = ["minecraft:notice", "minecraft:confirmation", "minecraft:multi_action", "minecraft:server_links", "minecraft:dialog_list"];
    if !TYPES.contains(&ty.as_str()) {
        return Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:dialog_type]: {ty}"));
    }
    if c.get("title").is_none() {
        return Err(format!("No key title in {}", map()));
    }
    Ok(())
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
    let exists = builtin_tag(short_reg, id).is_some() || crate::data::items::datapack_json(&format!("tags/{short_reg}/{}", short_id(id))).is_some();
    if exists { Ok(()) } else { Err(CmdError::tr("argument.resource_tag.not_found", vec![t(id), t(&full_id(reg))]).at(r)) }
}

/// Vanilla tags the data pack cache leaves out (point of interest types).
pub fn builtin_tag(kind: &str, tag: &str) -> Option<&'static [&'static str]> {
    const VILLAGE: [&str; 15] = [
        "minecraft:armorer", "minecraft:butcher", "minecraft:cartographer", "minecraft:cleric", "minecraft:farmer", "minecraft:fisherman", "minecraft:fletcher",
        "minecraft:leatherworker", "minecraft:librarian", "minecraft:mason", "minecraft:shepherd", "minecraft:toolsmith", "minecraft:weaponsmith",
        "minecraft:home", "minecraft:meeting",
    ];
    match (kind, tag.strip_prefix("minecraft:").unwrap_or(tag)) {
        ("point_of_interest_type", "acquirable_job_site") => Some(&VILLAGE[..13]),
        ("point_of_interest_type", "bee_home") => Some(&["minecraft:beehive", "minecraft:bee_nest"]),
        ("point_of_interest_type", "village") => Some(&VILLAGE),
        _ => None,
    }
}

fn full_id(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn enum_arg(r: &mut Reader, values: &[&'static str]) -> CResult<Arg> {
    let start = r.pos;
    let s = r.read_unquoted();
    match values.iter().find(|v| **v == s) {
        Some(v) => Ok(Arg::Enum(v)),
        None => {
            r.pos = start;
            Err(CmdError::tr("argument.enum.invalid", vec![t(&s)]).at(r))
        }
    }
}

fn bound_check<T: PartialOrd + crate::command::reader::TrArg + Copy>(r: &mut Reader, start: usize, v: T, lo: Option<T>, hi: Option<T>, kind: &str) -> CResult<()> {
    if let Some(lo) = lo {
        if v < lo {
            r.pos = start;
            return Err(CmdError::tr(&format!("argument.{kind}.low"), vec![t(lo), t(v)]).at(r));
        }
    }
    if let Some(hi) = hi {
        if v > hi {
            r.pos = start;
            return Err(CmdError::tr(&format!("argument.{kind}.big"), vec![t(hi), t(v)]).at(r));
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
    if rel && text.is_empty() {
        return Ok(Coord::Rel(0.0));
    }
    if !rel && text.is_empty() {
        return Err(CmdError::key(if int { "argument.pos.missing.int" } else { "argument.pos.missing.double" }).at(r));
    }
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

fn coords2(r: &mut Reader, center: bool, int: bool, incomplete_key: &str) -> CResult<[Coord; 2]> {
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
            return Err(CmdError::tr("argument.block.property.novalue", vec![t(&key), t(name)]).at(r));
        }
        r.skip();
        r.skip_ws();
        let vs = r.pos;
        let val = r.read_string()?;
        if let Some(b) = block {
            let p = b.props.iter().find(|p| p.name == key).unwrap();
            if !p.values.contains(&val.as_str()) {
                r.pos = vs;
                return Err(CmdError::tr("argument.block.property.invalid", vec![t(name), t(&val), t(&key)]).at(r));
            }
        }
        out.push((key, val));
        r.skip_ws();
        if r.can_read() {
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
    Ok(BlockPredicate { id: name, tag, props, nbt })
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

fn item_input(r: &mut Reader) -> CResult<ItemInput> {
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
            let ks = r.pos;
            let neg = r.can_read() && r.peek() == '!';
            if neg {
                r.skip();
            }
            let key = component_key(r)?;
            if !crate::data::items::COMPONENT_TYPES.contains(&short_id(&key)) {
                r.pos = ks;
                return Err(CmdError::tr("arguments.item.component.unknown", vec![t(&key)]).at(r));
            }
            let stored = if neg { format!("!{key}") } else { key.clone() };
            if c.get(&stored).is_some() || c.get(&if neg { key.clone() } else { format!("!{key}") }).is_some() {
                r.pos = ks;
                return Err(CmdError::tr("arguments.item.component.repeated", vec![t(&key)]).at(r));
            }
            r.skip_ws();
            if neg {
                c.insert(stored, Tag::Compound(Compound::new()));
            } else {
                r.expect('=')?;
                r.skip_ws();
                let v = normalize_component(short_id(&key), snbt::parse_tag(r)?);
                c.insert(stored, v);
            }
            r.skip_ws();
            if r.can_read() && r.peek() == ',' {
                r.skip();
            } else if !(r.can_read() && r.peek() == ']') {
                return Err(CmdError::tr("parsing.expected", vec![t(']')]).at(r));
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
    Ok(ItemInput { id: item, components: comps })
}

/// An item's components with their full ids, each as vanilla's codec would store it.
pub(crate) fn full_components(c: Compound) -> Compound {
    let mut out = Compound::new();
    for (k, v) in c.0 {
        let (no, id) = k.strip_prefix('!').map_or(("", k.as_str()), |id| ("!", id));
        let v = normalize_component(short_id(id), v);
        out.insert(if id.contains(':') { k } else { format!("{no}minecraft:{id}") }, v);
    }
    out
}

/// A component value as vanilla's codec would store it: enchantment maps keyed by full ids
/// (`{silk_touch:1}` becomes `{"minecraft:silk_touch":1}`).
fn normalize_component(name: &str, v: Tag) -> Tag {
    match (name, v) {
        ("enchantments" | "stored_enchantments", Tag::Compound(c)) => {
            let mut out = Compound::new();
            for (k, val) in c.0 {
                let k = if k.contains(':') { k } else { format!("minecraft:{k}") };
                out.insert(k, val);
            }
            Tag::Compound(out)
        }
        ("note_block_sound", Tag::String(s)) => Tag::String(namespaced(s)),
        ("banner_patterns", Tag::List(t, mut l)) => {
            for e in &mut l {
                if let Tag::Compound(c) = e {
                    full_id_at(c, "pattern");
                }
            }
            Tag::List(t, l)
        }
        ("container_loot", Tag::Compound(mut c)) => {
            full_id_at(&mut c, "loot_table");
            if let Some(seed) = c.int("seed") {
                c.insert("seed", Tag::Long(seed));
            }
            Tag::Compound(c)
        }
        ("lock", Tag::Compound(mut c)) => {
            full_id_at(&mut c, "items");
            Tag::Compound(c)
        }
        ("container", Tag::List(t, mut l)) => {
            for e in &mut l {
                if let Tag::Compound(c) = e
                    && let Some(Tag::Compound(item)) = c.0.iter_mut().find(|(k, _)| k == "item").map(|(_, v)| v)
                {
                    full_template(item);
                }
            }
            Tag::List(t, l)
        }
        ("bundle_contents" | "charged_projectiles", Tag::List(t, mut l)) => {
            for e in &mut l {
                if let Tag::Compound(item) = e {
                    full_template(item);
                }
            }
            Tag::List(t, l)
        }
        ("use_remainder" | "sulfur_cube_content", Tag::Compound(mut item)) => {
            full_template(&mut item);
            Tag::Compound(item)
        }
        // Book text is "filterable": a bare page or title is stored as `{raw: ...}`.
        ("writable_book_content" | "written_book_content", Tag::Compound(mut c)) => {
            let wrap = |v: Tag| match v {
                Tag::Compound(x) if x.get("raw").is_some() => Tag::Compound(x),
                v => {
                    // In a list of mixed kinds the parser wraps a bare value as `{"": value}`.
                    let v = match v {
                        Tag::Compound(mut x) if x.0.len() == 1 && x.0[0].0.is_empty() => x.0.remove(0).1,
                        v => v,
                    };
                    let mut o = Compound::new();
                    o.insert("raw", v);
                    Tag::Compound(o)
                }
            };
            for (k, val) in c.0.iter_mut() {
                match (k.as_str(), std::mem::replace(val, Tag::Byte(0))) {
                    ("pages", Tag::List(_, l)) if !l.is_empty() => *val = Tag::List(10, l.into_iter().map(wrap).collect()),
                    ("title", v) => *val = wrap(v),
                    (_, v) => *val = v,
                }
            }
            Tag::Compound(c)
        }
        (_, v) => crate::game::item::full_form(name, v),
    }
}

/// An `ItemStackTemplate`: the item's full id, no count of one, its components in full.
fn full_template(item: &mut Compound) {
    full_id_at(item, "id");
    if item.int("count") == Some(1) {
        item.remove("count");
    }
    if let Some(Tag::Compound(c)) = item.0.iter_mut().find(|(k, _)| k == "components").map(|(_, v)| v) {
        *c = full_components(std::mem::take(c));
    }
}

/// An id with its namespace (`#` tags too).
fn namespaced(s: String) -> String {
    match s.strip_prefix('#') {
        _ if s.contains(':') => s,
        Some(tag) => format!("#minecraft:{tag}"),
        None => format!("minecraft:{s}"),
    }
}

fn full_id_at(c: &mut Compound, key: &str) {
    if let Some(Tag::String(s)) = c.0.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v) {
        *s = namespaced(std::mem::take(s));
    }
}

fn item_predicate(r: &mut Reader) -> CResult<ItemPredicate> {
    let start = r.pos;
    let mut p = ItemPredicate { any: false, item: None, tag: None, tests: Vec::new() };
    if r.can_read() && r.peek() == '*' {
        r.skip();
        p.any = true;
    } else if r.can_read() && r.peek() == '#' {
        r.skip();
        let id = r.read_id()?;
        if crate::data::items::tags().item(short_id(&id)).is_none() {
            // `ItemPredicateArgument` reports it after the id (block tags go back to the `#`).
            return Err(CmdError::tr("arguments.item.tag.unknown", vec![t(&id)]).at(r));
        }
        p.tag = Some(id);
    } else {
        let id = r.read_id()?;
        // An item a plugin added (`gems:ruby`): the item that carries it, with its mark.
        let plugin = crate::plugin::content::get().and_then(|c| c.item(&id).map(|it| c.stack(it, 1).id));
        let Some(item) = plugin.or_else(|| id.strip_prefix("minecraft:").and_then(crate::data::items::item_id)) else {
            r.pos = start;
            return Err(CmdError::tr("argument.item.id.invalid", vec![t(&id)]).at(r));
        };
        p.item = Some(item);
        if plugin.is_some() {
            let mut mark = Compound::new();
            mark.insert(crate::plugin::content::MARK, Tag::String(id));
            p.tests.push(vec![ItemTest::Predicate { name: "minecraft:custom_data".into(), value: Tag::Compound(mark), negate: false }]);
        }
    }
    if r.can_read() && r.peek() == '[' {
        r.skip();
        r.skip_ws();
        let mut group: Vec<ItemTest> = Vec::new();
        while r.can_read() && r.peek() != ']' {
            r.skip_ws();
            let neg = r.can_read() && r.peek() == '!';
            if neg {
                r.skip();
            }
            let key = component_key(r)?;
            r.skip_ws();
            let test = if r.can_read() && r.peek() == '=' {
                r.skip();
                r.skip_ws();
                ItemTest::Component { name: key, value: Some(snbt::parse_tag(r)?), negate: neg }
            } else if r.can_read() && r.peek() == '~' {
                r.skip();
                r.skip_ws();
                ItemTest::Predicate { name: key, value: snbt::parse_tag(r)?, negate: neg }
            } else {
                ItemTest::Component { name: key, value: None, negate: neg }
            };
            group.push(test);
            r.skip_ws();
            if r.can_read() && r.peek() == '|' {
                r.skip();
                continue;
            }
            p.tests.push(std::mem::take(&mut group));
            if r.can_read() && r.peek() == ',' {
                r.skip();
            } else if !(r.can_read() && r.peek() == ']') {
                return Err(CmdError::tr("parsing.expected", vec![t(']')]).at(r));
            }
        }
        r.expect(']')?;
    }
    Ok(p)
}

/// A message: text with `@` selectors that are replaced by names (when allowed).
fn message(r: &mut Reader, ctx: &ParseCtx) -> CResult<Vec<MessagePart>> {
    let text = r.remaining();
    let base = r.pos;
    r.pos = r.s.len();
    if text.chars().count() > 256 {
        return Err(CmdError::tr("argument.message.too_long", vec![t(text.chars().count()), t(256)]).at(r));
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
            let mut sub = Reader { s: r.s.clone(), pos: base + i };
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

/// Check a parsed tag is a plausible text component (vanilla validates through its codec).
pub fn check_component(t: &Tag) -> Result<(), String> {
    match t {
        Tag::String(_) => Ok(()),
        Tag::List(_, v) => {
            if v.is_empty() {
                return Err("empty list".into());
            }
            v.iter().try_for_each(check_component)
        }
        Tag::Compound(c) => {
            let has = ["text", "translate", "score", "selector", "keybind", "nbt", "object", "type", ""].iter().any(|k| c.get(k).is_some());
            if !has {
                return Err("No key text, translate, score, selector, keybind, nbt or object in compound".into());
            }
            if let Some(extra) = c.get("extra") {
                check_component(extra)?;
            }
            Ok(())
        }
        Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_) | Tag::Float(_) | Tag::Double(_) => Ok(()),
        _ => Err("not a text component".into()),
    }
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
                    return Err(CmdError::key("arguments.nbtpath.node.invalid").at(r));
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
    if nodes.is_empty() {
        return Err(CmdError::key("arguments.nbtpath.node.invalid").at(r));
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
        assert_eq!(p(Parser::ItemSlot, "armor.head").unwrap(), Arg::Slots(vec![103]));
        assert_eq!(p(Parser::IntRange, "1..").unwrap(), Arg::IntRange((Some(1), None)));
        assert!(matches!(p(Parser::Component, "{text:\"hi\",color:red}").unwrap(), Arg::Text(_)));
        assert!(matches!(p(Parser::Message, "hello @a").unwrap(), Arg::Message(v) if v.len() == 2));
    }
}
