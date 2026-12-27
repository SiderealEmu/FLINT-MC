//! Entity selectors (`@p`, `@a[tag=x,limit=2]`, player names, UUIDs), parsed like vanilla's
//! `EntitySelectorParser`. Matching against the world happens in the game.

use super::reader::{CResult, CmdError, Reader, t};
use super::suggest::Hint;
use crate::nbt::Compound;
use uuid::Uuid;

pub type Range<T> = (Option<T>, Option<T>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Arbitrary,
    Nearest,
    Furthest,
    Random,
}

/// An entity type somebody asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeName {
    pub id: String,
    /// Its number (`mob::types`), if it is one of vanilla's.
    pub ty: Option<u16>,
}

impl From<&str> for TypeName {
    fn from(id: &str) -> TypeName {
        TypeName { id: id.to_string(), ty: crate::game::mob::types::by_name(id) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    Name(String, bool),
    Gamemode(u8, bool),
    Team(String, bool),
    Type(TypeName, bool),
    TypeTag(String, bool),
    Tag(String, bool),
    Nbt(Compound, bool),
    Scores(Vec<(String, Range<i64>)>),
    /// Advancement id -> done (or per-criterion done flags).
    Advancements(Vec<(String, AdvancementCheck)>),
    Predicate(String, bool),
}

impl Filter {
    /// Whether a look at the entity tells.
    pub fn is_quick(&self) -> bool {
        self.cost() == 0
    }

    /// Which takes longer to ask of an entity.
    fn cost(&self) -> u8 {
        match self {
            Filter::Gamemode(..) | Filter::Type(..) | Filter::TypeTag(..) | Filter::Tag(..) => 0,
            Filter::Name(..) => 1,
            Filter::Scores(_) => 2,
            Filter::Team(..) => 3,
            Filter::Advancements(_) => 4,
            Filter::Nbt(..) => 5,
            Filter::Predicate(..) => 6,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AdvancementCheck {
    Done(bool),
    Criteria(Vec<(String, bool)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A player name.
    Name(String),
    Uuid(Uuid),
    /// `@x` with options.
    Selector(char),
}

/// What a selector seldom asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seldom {
    pub pos: [Option<f64>; 3],
    pub delta: [Option<f64>; 3],
    pub level: Option<Range<i64>>,
    pub rot_x: Option<Range<f32>>,
    pub rot_y: Option<Range<f32>>,
}

/// (Animations of data packs hold tens of thousands of them, so it is kept small.)
#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    pub target: Target,
    pub max: usize,
    pub include_entities: bool,
    pub world_limited: bool,
    /// `@s`.
    pub current: bool,
    pub order: Order,
    pub distance: Option<Range<f64>>,
    /// None: nothing of it.
    pub seldom: Option<Box<Seldom>>,
    pub filters: Vec<Filter>,
    /// The entity type the selector can only match (`@a`, `type=pig`).
    pub only_type: Option<TypeName>,
    /// `@`-selectors are restricted to permission level 2 in vanilla.
    pub uses_selectors: bool,
    /// `@e` and `@n` match only living entities.
    pub alive_only: bool,
    /// A hash of what it asks that is a matter of the entity alone, not of who asks from where:
    /// selectors with the same one mean the same entities (`Sim::find_kept`). 0: not known.
    pub whom: u64,
}

impl Selector {
    /// Just `@s`: the source, whoever it is.
    #[inline]
    pub fn is_source(&self) -> bool {
        self.current
            && self.include_entities
            && matches!(self.target, Target::Selector(_))
            && self.filters.is_empty()
            && self.only_type.is_none()
            && self.distance.is_none()
            && self.seldom.is_none()
            && !self.alive_only
    }
    #[inline]
    pub fn seldom(&self) -> &Seldom {
        static NOTHING: Seldom = Seldom { pos: [None; 3], delta: [None; 3], level: None, rot_x: None, rot_y: None };
        self.seldom.as_deref().unwrap_or(&NOTHING)
    }
    fn new(target: Target) -> Self {
        Selector {
            target,
            max: 1,
            include_entities: false,
            world_limited: false,
            current: false,
            order: Order::Arbitrary,
            distance: None,
            seldom: None,
            filters: Vec::new(),
            only_type: None,
            uses_selectors: false,
            alive_only: false,
            whom: 0,
        }
    }
    /// `whom`, now that all is read. What is quick to say no comes first.
    fn mark(&mut self) {
        self.filters.sort_by_key(Filter::cost);
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        let s = self.seldom();
        let bits = |r: &Option<Range<f32>>| r.map(|(a, b)| (a.map(f32::to_bits), b.map(f32::to_bits)));
        (self.include_entities, self.alive_only, self.only_type.as_ref().map(|t| &t.id), s.level, bits(&s.rot_x), bits(&s.rot_y)).hash(&mut h);
        for f in &self.filters {
            match f {
                Filter::Name(n, inv) => (1u8, n, inv).hash(&mut h),
                Filter::Gamemode(g, inv) => (2u8, g, inv).hash(&mut h),
                Filter::Type(ty, inv) => (3u8, &ty.id, inv).hash(&mut h),
                Filter::TypeTag(tag, inv) => (4u8, tag, inv).hash(&mut h),
                Filter::Tag(tag, inv) => (5u8, tag, inv).hash(&mut h),
                // (`of_itself` in roster.rs.)
                Filter::Team(..) | Filter::Nbt(..) | Filter::Scores(..) | Filter::Advancements(..) | Filter::Predicate(..) => {}
            }
        }
        // (The last bit tells other things apart, and it is never 0.)
        self.whom = h.finish() | 2;
    }
    /// A player name (no `@`).
    pub fn named(name: String) -> Self {
        Selector::new(Target::Name(name))
    }
    pub fn uuid(u: Uuid) -> Self {
        let mut s = Selector::new(Target::Uuid(u));
        s.include_entities = true;
        s
    }
    pub fn is_self(&self) -> bool {
        self.current
    }
    /// A selector matching exactly the command's own entity (`@s`), as `execute` builds it.
    pub fn this() -> Self {
        let mut s = Selector::new(Target::Selector('s'));
        s.current = true;
        s.include_entities = true;
        s
    }
}

/// Number ranges (`1..5`, `..3`, `2`), vanilla `MinMaxBounds`.
pub fn read_range_f64(r: &mut Reader) -> CResult<Range<f64>> {
    sorted_range(r, super::reader::java_double, "parsing.double.invalid")
}

/// A range of angles: `170..-170` goes over the back.
fn read_range_degrees(r: &mut Reader) -> CResult<Range<f32>> {
    read_range(r, |s| super::reader::java_double(s).map(|_| s.parse::<f32>().unwrap_or_default()), "parsing.float.invalid")
}

pub fn read_range_i64(r: &mut Reader) -> CResult<Range<i64>> {
    sorted_range(r, |s| s.parse::<i32>().ok().map(|v| v as i64), "parsing.int.invalid")
}

fn sorted_range<T: Copy + PartialOrd>(r: &mut Reader, conv: impl Fn(&str) -> Option<T>, invalid: &'static str) -> CResult<Range<T>> {
    let start = r.pos;
    match read_range(r, conv, invalid)? {
        (Some(a), Some(b)) if a > b => {
            r.pos = start;
            Err(CmdError::key("argument.range.swapped").at(r))
        }
        range => Ok(range),
    }
}

fn read_range<T: Copy>(r: &mut Reader, conv: impl Fn(&str) -> Option<T>, invalid: &'static str) -> CResult<Range<T>> {
    if !r.can_read() {
        return Err(CmdError::key("argument.range.empty").at(r));
    }
    let start = r.pos;
    let num = |r: &mut Reader| -> CResult<Option<T>> {
        let s = r.pos;
        while r.can_read() {
            let c = r.peek();
            let ok = c.is_ascii_digit() || c == '-' || (c == '.' && r.peek_at(1) != Some('.'));
            if !ok {
                break;
            }
            r.skip();
        }
        let text = r.slice(s, r.pos);
        if text.is_empty() {
            return Ok(None);
        }
        conv(&text).map(Some).ok_or_else(|| CmdError::tr(invalid, vec![t(&text)]).at(r))
    };
    let res = (|| {
        let min = num(r)?;
        let max = if r.can_read_n(2) && r.peek() == '.' && r.peek_at(1) == Some('.') {
            r.pos += 2;
            num(r)?
        } else {
            min
        };
        if min.is_none() && max.is_none() {
            return Err(CmdError::key("argument.range.empty").at(r));
        }
        Ok((min, max))
    })();
    res.map_err(|mut e| {
        r.pos = start;
        e.cursor = start;
        e
    })
}

pub fn in_range<T: PartialOrd>(r: &Range<T>, v: T) -> bool {
    r.0.as_ref().is_none_or(|lo| v >= *lo) && r.1.as_ref().is_none_or(|hi| v <= *hi)
}

pub const GAMEMODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];

pub fn gamemode_by_name(s: &str) -> Option<u8> {
    GAMEMODES.iter().position(|g| *g == s).map(|i| i as u8)
}

/// Tracks a "may appear once, or negated several times" option (`InvertableSetOptionState`).
#[derive(Default)]
struct Invertable {
    positive: bool,
    /// Negated values, or tags.
    several: bool,
}
impl Invertable {
    /// Whether another value can follow, negated at least.
    fn any(&self) -> bool {
        !self.positive
    }
    fn can(&self, inverted: bool) -> bool {
        if inverted { !self.positive } else { !self.positive && !self.several }
    }
    fn mark(&mut self, inverted: bool) {
        if inverted {
            self.several = true;
        } else {
            self.positive = true;
        }
    }
}

/// Parse a selector, name or UUID. `allow_selectors`: the source may use `@` selectors.
pub fn parse(r: &mut Reader, allow_selectors: bool) -> CResult<Selector> {
    let start = r.pos;
    r.hint(|| Hint::NameOrSelector(allow_selectors));
    if r.can_read() && r.peek() == '@' {
        if !allow_selectors {
            return Err(CmdError::key("argument.entity.selector.not_allowed").at(r));
        }
        r.skip();
        r.hint(|| Hint::Selector);
        if !r.can_read() {
            return Err(CmdError::key("argument.entity.selector.missing").at(r));
        }
        let ts = r.pos;
        let c = r.read();
        let mut s = Selector::new(Target::Selector(c));
        s.uses_selectors = true;
        match c {
            'a' => {
                s.max = usize::MAX;
                s.only_type = Some("minecraft:player".into());
            }
            'e' => {
                s.max = usize::MAX;
                s.include_entities = true;
                s.alive_only = true;
            }
            'n' => {
                s.include_entities = true;
                s.order = Order::Nearest;
                s.alive_only = true;
            }
            'p' => {
                s.order = Order::Nearest;
                s.only_type = Some("minecraft:player".into());
            }
            'r' => {
                s.order = Order::Random;
                s.only_type = Some("minecraft:player".into());
            }
            's' => {
                s.include_entities = true;
                s.current = true;
            }
            _ => {
                r.pos = ts;
                return Err(CmdError::tr("argument.entity.selector.unknown", vec![t(format!("@{c}"))]).at(r));
            }
        }
        r.hint(|| Hint::Open);
        if r.can_read() && r.peek() == '[' {
            r.skip();
            options(r, &mut s)?;
        }
        let _ = start;
        s.mark();
        return Ok(s);
    }
    // A name or UUID.
    let s0 = r.pos;
    if r.can_read() {
        r.hint(|| Hint::Name(s0));
    }
    let name = r.read_string()?;
    if let Some(u) = super::reader::java_uuid(&name) {
        let mut s = Selector::new(Target::Uuid(u));
        s.include_entities = true;
        return Ok(s);
    }
    if name.is_empty() || name.chars().count() > 16 {
        r.pos = s0;
        return Err(CmdError::key("argument.entity.invalid").at(r));
    }
    Ok(Selector::new(Target::Name(name)))
}

/// Vanilla's selector options (`EntitySelectorOptions`).
const OPTIONS: [&str; 21] = [
    "name", "distance", "level", "x", "y", "z", "dx", "dy", "dz", "x_rotation", "y_rotation", "limit", "sort", "gamemode", "team", "type", "tag", "nbt", "scores", "advancements", "predicate",
];

fn options(r: &mut Reader, s: &mut Selector) -> CResult<()> {
    let (mut name_st, mut gm_st, mut team_st, mut type_st) = (Invertable::default(), Invertable::default(), Invertable::default(), Invertable::default());
    let (mut limited, mut sorted, mut scores, mut advancements) = (false, false, false, false);
    let mut type_tags: Vec<String> = Vec::new();
    // Whether an option can still be given.
    macro_rules! can {
        ($key:expr) => {
            match $key {
                    "name" => name_st.any(),
                    "gamemode" => gm_st.any(),
                    "team" => team_st.any(),
                    "type" => type_st.any(),
                    "distance" => s.distance.is_none(),
                    "level" => s.seldom().level.is_none(),
                    "x" => s.seldom().pos[0].is_none(),
                    "y" => s.seldom().pos[1].is_none(),
                    "z" => s.seldom().pos[2].is_none(),
                    "dx" => s.seldom().delta[0].is_none(),
                    "dy" => s.seldom().delta[1].is_none(),
                    "dz" => s.seldom().delta[2].is_none(),
                    "x_rotation" => s.seldom().rot_x.is_none(),
                    "y_rotation" => s.seldom().rot_y.is_none(),
                    "limit" => !s.current && !limited,
                    "sort" => !s.current && !sorted,
                    "scores" => !scores,
                    "advancements" => !advancements,
                    _ => true,
            }
        };
    }
    r.hint(|| Hint::Keys(OPTIONS.into_iter().filter(|k| can!(*k)).collect()));
    r.skip_ws();
    while r.can_read() && r.peek() != ']' {
        r.skip_ws();
        let start = r.pos;
        let key = r.read_string()?;
        let inapplicable = |r: &mut Reader, at: usize, opt: &str| {
            r.pos = at;
            Err(CmdError::tr("argument.entity.options.inapplicable", vec![t(opt)]).at(r))
        };
        if !OPTIONS.contains(&key.as_str()) {
            r.pos = start;
            return Err(CmdError::tr("argument.entity.options.unknown", vec![t(&key)]).at(r));
        }
        if !can!(key.as_str()) {
            return inapplicable(r, start, &key);
        }
        r.skip_ws();
        if !r.can_read() || r.peek() != '=' {
            r.pos = start;
            return Err(CmdError::tr("argument.entity.options.valueless", vec![t(&key)]).at(r));
        }
        r.skip();
        r.skip_ws();
        r.hint(|| Hint::Nothing);
        let vstart = r.pos;
        match key.as_str() {
            "name" => {
                let inv = invert(r);
                let v = r.read_string()?;
                if !name_st.can(inv) {
                    return inapplicable(r, vstart, "name");
                }
                name_st.mark(inv);
                s.filters.push(Filter::Name(v, inv));
            }
            "distance" => {
                let v = read_range_f64(r)?;
                if v.0.is_some_and(|x| x < 0.0) || v.1.is_some_and(|x| x < 0.0) {
                    r.pos = vstart;
                    return Err(CmdError::key("argument.entity.options.distance.negative").at(r));
                }
                s.distance = Some(v);
                s.world_limited = true;
            }
            "level" => {
                let v = read_range_i64(r)?;
                if v.0.is_some_and(|x| x < 0) || v.1.is_some_and(|x| x < 0) {
                    r.pos = vstart;
                    return Err(CmdError::key("argument.entity.options.level.negative").at(r));
                }
                s.seldom.get_or_insert_default().level = Some(v);
                s.include_entities = false;
            }
            "x" | "y" | "z" | "dx" | "dy" | "dz" => {
                let i = match key.as_bytes()[key.len() - 1] {
                    b'x' => 0,
                    b'y' => 1,
                    _ => 2,
                };
                let v = Some(r.read_double()?);
                let seldom = s.seldom.get_or_insert_default();
                *if key.starts_with('d') { &mut seldom.delta[i] } else { &mut seldom.pos[i] } = v;
                s.world_limited = true;
            }
            "x_rotation" | "y_rotation" => {
                let v = read_range_degrees(r)?;
                let seldom = s.seldom.get_or_insert_default();
                *if key == "x_rotation" { &mut seldom.rot_x } else { &mut seldom.rot_y } = Some(v);
            }
            "limit" => {
                let n = r.read_int()?;
                if n < 1 {
                    r.pos = vstart;
                    return Err(CmdError::key("argument.entity.options.limit.toosmall").at(r));
                }
                s.max = n as usize;
                limited = true;
            }
            "sort" => {
                let v = r.read_unquoted();
                r.hint(|| Hint::Sort);
                s.order = match v.as_str() {
                    "nearest" => Order::Nearest,
                    "furthest" => Order::Furthest,
                    "random" => Order::Random,
                    "arbitrary" => Order::Arbitrary,
                    _ => {
                        r.pos = vstart;
                        return Err(CmdError::tr("argument.entity.options.sort.irreversible", vec![t(&v)]).at(r));
                    }
                };
                sorted = true;
            }
            "gamemode" => {
                r.hint(|| Hint::GameMode { plain: gm_st.can(false), negated: gm_st.can(true) });
                let inv = invert(r);
                if !gm_st.can(inv) {
                    return inapplicable(r, vstart, "gamemode");
                }
                let v = r.read_unquoted();
                let Some(g) = gamemode_by_name(&v) else {
                    r.pos = vstart;
                    return Err(CmdError::tr("argument.entity.options.mode.invalid", vec![t(&v)]).at(r));
                };
                s.include_entities = false;
                gm_st.mark(inv);
                s.filters.push(Filter::Gamemode(g, inv));
            }
            "team" => {
                let inv = invert(r);
                let v = r.read_unquoted();
                if !team_st.can(inv) {
                    return inapplicable(r, vstart, "team");
                }
                team_st.mark(inv);
                s.filters.push(Filter::Team(v, inv));
            }
            "type" => {
                r.hint(|| Hint::Type { plain: type_st.can(false), negated: type_st.can(true), tags: type_tags.clone() });
                let inv = invert(r);
                r.skip_ws();
                if r.can_read() && r.peek() == '#' {
                    r.skip();
                    r.skip_ws();
                    let id = r.read_id()?;
                    if type_tags.contains(&id) {
                        return inapplicable(r, vstart, "type");
                    }
                    type_st.several = true;
                    type_tags.push(id.clone());
                    s.filters.push(Filter::TypeTag(id, inv));
                } else {
                    if !type_st.can(inv) {
                        return inapplicable(r, vstart, "type");
                    }
                    let id = r.read_id()?;
                    if !super::args::entity_type_exists(&id) {
                        r.pos = vstart;
                        return Err(CmdError::tr("argument.entity.options.type.invalid", vec![t(&id)]).at(r));
                    }
                    if id == "minecraft:player" && !inv {
                        s.include_entities = false;
                    }
                    if !inv {
                        s.only_type = Some(id.as_str().into());
                    }
                    type_st.mark(inv);
                    s.filters.push(Filter::Type(id.as_str().into(), inv));
                }
            }
            "tag" => {
                let inv = invert(r);
                let v = r.read_unquoted();
                s.filters.push(Filter::Tag(v, inv));
            }
            "nbt" => {
                let inv = invert(r);
                let c = super::snbt::parse_compound(r)?;
                s.filters.push(Filter::Nbt(c, inv));
            }
            "scores" => {
                r.expect('{')?;
                r.skip_ws();
                let mut list = Vec::new();
                while r.can_read() && r.peek() != '}' {
                    r.skip_ws();
                    let name = r.read_unquoted();
                    r.skip_ws();
                    r.expect('=')?;
                    r.skip_ws();
                    last_wins(&mut list, name, read_range_i64(r)?);
                    r.skip_ws();
                    if r.can_read() && r.peek() == ',' {
                        r.skip();
                    }
                }
                r.expect('}')?;
                if !list.is_empty() {
                    s.filters.push(Filter::Scores(list));
                }
                scores = true;
            }
            "advancements" => {
                r.expect('{')?;
                r.skip_ws();
                let mut list = Vec::new();
                while r.can_read() && r.peek() != '}' {
                    r.skip_ws();
                    let id = r.read_id()?;
                    r.skip_ws();
                    r.expect('=')?;
                    r.skip_ws();
                    if r.can_read() && r.peek() == '{' {
                        r.skip();
                        r.skip_ws();
                        let mut crit = Vec::new();
                        while r.can_read() && r.peek() != '}' {
                            r.skip_ws();
                            let c = r.read_unquoted();
                            r.skip_ws();
                            r.expect('=')?;
                            r.skip_ws();
                            last_wins(&mut crit, c, r.read_bool()?);
                            r.skip_ws();
                            if r.can_read() && r.peek() == ',' {
                                r.skip();
                            }
                        }
                        r.skip_ws();
                        r.expect('}')?;
                        r.skip_ws();
                        last_wins(&mut list, id, AdvancementCheck::Criteria(crit));
                    } else {
                        last_wins(&mut list, id, AdvancementCheck::Done(r.read_bool()?));
                    }
                    r.skip_ws();
                    if r.can_read() && r.peek() == ',' {
                        r.skip();
                    }
                }
                r.expect('}')?;
                if !list.is_empty() {
                    s.filters.push(Filter::Advancements(list));
                    s.include_entities = false;
                }
                advancements = true;
            }
            "predicate" => {
                let inv = invert(r);
                let id = r.read_id()?;
                s.filters.push(Filter::Predicate(id, inv));
            }
            _ => unreachable!(),
        }
        r.skip_ws();
        r.hint(|| Hint::NextOrClose);
        if r.can_read() {
            match r.peek() {
                ',' => {
                    r.skip();
                    r.hint(|| Hint::Keys(OPTIONS.into_iter().filter(|k| can!(*k)).collect()));
                }
                ']' => break,
                _ => return Err(CmdError::key("argument.entity.options.unterminated").at(r)),
            }
        }
    }
    if r.can_read() {
        r.skip();
        r.hint(|| Hint::Nothing);
        s.filters.shrink_to_fit();
        Ok(())
    } else {
        Err(CmdError::key("argument.entity.options.unterminated").at(r))
    }
}

/// What `scores` and `advancements` ask, by name: said twice, the last one counts.
fn last_wins<K: PartialEq, V>(list: &mut Vec<(K, V)>, key: K, value: V) {
    match list.iter_mut().find(|(k, _)| *k == key) {
        Some((_, v)) => *v = value,
        None => list.push((key, value)),
    }
}

fn invert(r: &mut Reader) -> bool {
    r.skip_ws();
    if r.can_read() && r.peek() == '!' {
        r.skip();
        r.skip_ws();
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_selectors() {
        let s = parse(&mut Reader::new("@e[type=minecraft:pig,limit=2,sort=nearest,tag=!a,distance=..5]"), true).unwrap();
        assert_eq!(s.max, 2);
        assert_eq!(s.order, Order::Nearest);
        assert_eq!(s.distance, Some((None, Some(5.0))));
        assert!(s.filters.contains(&Filter::Tag("a".into(), true)));
        assert_eq!(s.only_type, Some("pig".into()).map(|t: TypeName| TypeName { id: "minecraft:pig".into(), ..t }));
        let s = parse(&mut Reader::new("Steve"), true).unwrap();
        assert_eq!(s.target, Target::Name("Steve".into()));
        assert!(parse(&mut Reader::new("@s[limit=1]"), true).is_err());
        assert!(parse(&mut Reader::new("@a"), false).is_err());
        let s = parse(&mut Reader::new("@a[scores={kills=1..},gamemode=!creative]"), true).unwrap();
        assert_eq!(s.filters.len(), 2);
        let s = parse(&mut Reader::new("dd12be42-52a9-4a91-a8a1-11c01849e498"), true).unwrap();
        assert!(matches!(s.target, Target::Uuid(_)));
    }
}
