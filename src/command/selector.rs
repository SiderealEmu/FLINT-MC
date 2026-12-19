//! Entity selectors (`@p`, `@a[tag=x,limit=2]`, player names, UUIDs), parsed like vanilla's
//! `EntitySelectorParser`. Matching against the world happens in the game.

use super::reader::{CResult, CmdError, Reader, t};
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

#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    Name(String, bool),
    Gamemode(u8, bool),
    Team(String, bool),
    Type(String, bool),
    TypeTag(String, bool),
    Tag(String, bool),
    Nbt(Compound, bool),
    Scores(Vec<(String, Range<i64>)>),
    /// Advancement id -> done (or per-criterion done flags).
    Advancements(Vec<(String, AdvancementCheck)>),
    Predicate(String, bool),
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

#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    pub target: Target,
    pub max: usize,
    pub include_entities: bool,
    pub world_limited: bool,
    /// `@s`.
    pub current: bool,
    pub order: Order,
    pub pos: [Option<f64>; 3],
    pub delta: [Option<f64>; 3],
    pub distance: Option<Range<f64>>,
    pub level: Option<Range<i64>>,
    pub rot_x: Option<Range<f32>>,
    pub rot_y: Option<Range<f32>>,
    pub filters: Vec<Filter>,
    /// The entity type the selector can only match (`@a`, `type=pig`).
    pub only_type: Option<String>,
    /// `@`-selectors are restricted to permission level 2 in vanilla.
    pub uses_selectors: bool,
    /// `@a`, `@e` and friends match only living entities (not `@s` or names).
    pub alive_only: bool,
}

impl Selector {
    fn new(target: Target) -> Self {
        Selector {
            target,
            max: 1,
            include_entities: false,
            world_limited: false,
            current: false,
            order: Order::Arbitrary,
            pos: [None; 3],
            delta: [None; 3],
            distance: None,
            level: None,
            rot_x: None,
            rot_y: None,
            filters: Vec::new(),
            only_type: None,
            uses_selectors: false,
            alive_only: false,
        }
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
    read_range(r, |s| s.parse::<f64>().ok().filter(|_| !s.ends_with('.') || s.len() > 1), "parsing.double.invalid")
}

pub fn read_range_i64(r: &mut Reader) -> CResult<Range<i64>> {
    read_range(r, |s| s.parse::<i32>().ok().map(|v| v as i64), "parsing.int.invalid")
}

fn read_range<T: Copy + PartialOrd>(r: &mut Reader, conv: impl Fn(&str) -> Option<T>, invalid: &str) -> CResult<Range<T>> {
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
        let fixed = if text.starts_with('.') { format!("0{text}") } else if text.starts_with("-.") { text.replacen("-.", "-0.", 1) } else { text.clone() };
        conv(&fixed).map(Some).ok_or_else(|| CmdError::tr(invalid, vec![t(&text)]).at(r))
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
        if let (Some(a), Some(b)) = (min, max) {
            if a > b {
                return Err(CmdError::key("argument.range.swapped").at(r));
            }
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

const GAMEMODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];

pub fn gamemode_by_name(s: &str) -> Option<u8> {
    GAMEMODES.iter().position(|g| *g == s).map(|i| i as u8)
}

/// Tracks a "may appear once, or negated several times" option (`InvertableSetOptionState`).
#[derive(Default)]
struct Invertable {
    positive: bool,
    negative: bool,
}
impl Invertable {
    fn can(&self, inverted: bool) -> bool {
        if inverted { !self.positive } else { !self.positive && !self.negative }
    }
    fn mark(&mut self, inverted: bool) {
        if inverted {
            self.negative = true;
        } else {
            self.positive = true;
        }
    }
}

/// Parse a selector, name or UUID. `allow_selectors`: the source may use `@` selectors.
pub fn parse(r: &mut Reader, allow_selectors: bool) -> CResult<Selector> {
    let start = r.pos;
    if r.can_read() && r.peek() == '@' {
        if !allow_selectors {
            return Err(CmdError::key("argument.entity.selector.not_allowed").at(r));
        }
        r.skip();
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
                s.alive_only = true;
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
        if r.can_read() && r.peek() == '[' {
            r.skip();
            options(r, &mut s)?;
        }
        let _ = start;
        return Ok(s);
    }
    // A name or UUID.
    let s0 = r.pos;
    let name = r.read_string()?;
    if let Ok(u) = Uuid::parse_str(&name).map_err(|_| ()).and_then(|u| if name.contains('-') { Ok(u) } else { Err(()) }) {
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

fn options(r: &mut Reader, s: &mut Selector) -> CResult<()> {
    let (mut name_st, mut gm_st, mut team_st, mut type_st) = (Invertable::default(), Invertable::default(), Invertable::default(), Invertable::default());
    let (mut limited, mut sorted, mut scores, mut advancements) = (false, false, false, false);
    let mut type_tags: Vec<String> = Vec::new();
    r.skip_ws();
    while r.can_read() && r.peek() != ']' {
        r.skip_ws();
        let start = r.pos;
        let key = r.read_string()?;
        let inapplicable = |r: &mut Reader, at: usize, opt: &str| {
            r.pos = at;
            Err(CmdError::tr("argument.entity.options.inapplicable", vec![t(opt)]).at(r))
        };
        let known = ["name", "distance", "level", "x", "y", "z", "dx", "dy", "dz", "x_rotation", "y_rotation", "limit", "sort", "gamemode", "team", "type", "tag", "nbt", "scores", "advancements", "predicate"];
        if !known.contains(&key.as_str()) {
            r.pos = start;
            return Err(CmdError::tr("argument.entity.options.unknown", vec![t(&key)]).at(r));
        }
        r.skip_ws();
        if !r.can_read() || r.peek() != '=' {
            r.pos = start;
            return Err(CmdError::tr("argument.entity.options.valueless", vec![t(&key)]).at(r));
        }
        r.skip();
        r.skip_ws();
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
                if s.distance.is_some() {
                    return inapplicable(r, start, "distance");
                }
                let v = read_range_f64(r)?;
                if v.0.is_some_and(|x| x < 0.0) || v.1.is_some_and(|x| x < 0.0) {
                    r.pos = vstart;
                    return Err(CmdError::key("argument.entity.options.distance.negative").at(r));
                }
                s.distance = Some(v);
                s.world_limited = true;
            }
            "level" => {
                if s.level.is_some() {
                    return inapplicable(r, start, "level");
                }
                let v = read_range_i64(r)?;
                if v.0.is_some_and(|x| x < 0) || v.1.is_some_and(|x| x < 0) {
                    r.pos = vstart;
                    return Err(CmdError::key("argument.entity.options.level.negative").at(r));
                }
                s.level = Some(v);
                s.include_entities = false;
            }
            "x" | "y" | "z" | "dx" | "dy" | "dz" => {
                let i = match key.as_bytes()[key.len() - 1] {
                    b'x' => 0,
                    b'y' => 1,
                    _ => 2,
                };
                let slot = if key.starts_with('d') { &mut s.delta[i] } else { &mut s.pos[i] };
                if slot.is_some() {
                    return inapplicable(r, start, &key);
                }
                *slot = Some(r.read_double()?);
                s.world_limited = true;
            }
            "x_rotation" | "y_rotation" => {
                let v = read_range_f64(r)?;
                let v = (v.0.map(|x| x as f32), v.1.map(|x| x as f32));
                if key == "x_rotation" {
                    s.rot_x = Some(v);
                } else {
                    s.rot_y = Some(v);
                }
            }
            "limit" => {
                if s.current || limited {
                    return inapplicable(r, start, "limit");
                }
                let n = r.read_int()?;
                if n < 1 {
                    r.pos = vstart;
                    return Err(CmdError::key("argument.entity.options.limit.toosmall").at(r));
                }
                s.max = n as usize;
                limited = true;
            }
            "sort" => {
                if s.current || sorted {
                    return inapplicable(r, start, "sort");
                }
                let v = r.read_unquoted();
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
                let inv = invert(r);
                r.skip_ws();
                if r.can_read() && r.peek() == '#' {
                    r.skip();
                    r.skip_ws();
                    let id = r.read_id()?;
                    if type_st.positive || type_tags.contains(&id) {
                        return inapplicable(r, vstart, "type");
                    }
                    type_tags.push(id.clone());
                    s.filters.push(Filter::TypeTag(id, inv));
                } else {
                    if !type_st.can(inv) {
                        return inapplicable(r, vstart, "type");
                    }
                    let id = r.read_id()?;
                    if !crate::data::java_registry("entity_type").is_empty() && !crate::data::java_registry("entity_type").contains(&super::reader::short_id(&id)) && !super::args::entity_type_exists(&id) {
                        r.pos = vstart;
                        return Err(CmdError::tr("argument.entity.options.type.invalid", vec![t(&id)]).at(r));
                    }
                    if id == "minecraft:player" && !inv {
                        s.include_entities = false;
                    }
                    if !inv {
                        s.only_type = Some(id.clone());
                    }
                    type_st.mark(inv);
                    s.filters.push(Filter::Type(id, inv));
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
                if scores {
                    return inapplicable(r, start, "scores");
                }
                r.expect('{')?;
                r.skip_ws();
                let mut list = Vec::new();
                while r.can_read() && r.peek() != '}' {
                    r.skip_ws();
                    let name = r.read_unquoted();
                    r.skip_ws();
                    r.expect('=')?;
                    r.skip_ws();
                    list.push((name, read_range_i64(r)?));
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
                if advancements {
                    return inapplicable(r, start, "advancements");
                }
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
                            crit.push((c, r.read_bool()?));
                            r.skip_ws();
                            if r.can_read() && r.peek() == ',' {
                                r.skip();
                            }
                        }
                        r.skip_ws();
                        r.expect('}')?;
                        r.skip_ws();
                        list.push((id, AdvancementCheck::Criteria(crit)));
                    } else {
                        list.push((id, AdvancementCheck::Done(r.read_bool()?)));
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
        if r.can_read() {
            match r.peek() {
                ',' => r.skip(),
                ']' => break,
                _ => return Err(CmdError::key("argument.entity.options.unterminated").at(r)),
            }
        }
    }
    if r.can_read() {
        r.skip();
        Ok(())
    } else {
        Err(CmdError::key("argument.entity.options.unterminated").at(r))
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
        assert_eq!(s.only_type.as_deref(), Some("minecraft:pig"));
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
