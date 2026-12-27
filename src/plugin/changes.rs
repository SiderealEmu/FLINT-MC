//! Which changes of blocks each plugin hears of (`hear-changes`). What does not concern any of them
//! is told from numbers: no plugin is called for it, and the parts of a world that tick side by side
//! need not wait for each other (`Heard` is known to all of them).

use super::{BlockCause, ChangeRule};
use crate::data::blocks::{BlockDef, flag, registry};
use crate::world::dim::Dim;
use crate::world::follow::States;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

/// So many rules one plugin can have.
const MOST_RULES: usize = 256;
/// And so many places in them.
const MOST_PLACES: usize = 100_000;

type Pos = [i32; 3];

/// Blocks given by id (`gems:ruby_lamp`), by tag (`#minecraft:beds`, as it is now) or all of a
/// plugin's (`gems:*`).
pub fn blocks_of(kinds: &[String], mut add: impl FnMut(&str, &'static BlockDef) -> Result<(), String>) -> Result<(), String> {
    let r = registry();
    let known = |id: &str| r.block(id.strip_prefix("minecraft:").unwrap_or(id)).ok_or_else(|| super::near::not_block(format!("there is no block {id}"), id));
    // (Each once: a list that names all of the game's blocks a thousand times would hold the game up.)
    let mut read = FxHashSet::default();
    for kind in kinds.iter().filter(|k| read.insert(k.as_str())) {
        let kind = &*super::own_names::block(kind);
        if let Some(tag) = kind.strip_prefix('#') {
            let tag = if tag.contains(':') { tag.to_string() } else { format!("minecraft:{tag}") };
            let members = crate::game::predicate::tag_members("block", &tag).ok_or_else(|| format!("there is no block tag #{tag}"))?;
            members.iter().try_for_each(|id| add(id, known(id)?))?;
        } else if let Some(of) = kind.strip_suffix(":*") {
            let mut any = false;
            for b in &r.blocks {
                let id = b.id();
                if id.split_once(':').is_some_and(|(space, _)| space == of) {
                    any = true;
                    add(&id, b)?;
                }
            }
            if !any {
                return Err(format!("there are no blocks {kind}"));
            }
        } else {
            add(kind, known(kind)?)?;
        }
    }
    Ok(())
}

/// The same list with nothing in it twice, to be kept: it is read again whenever tags change.
pub fn each_once(kinds: &mut Vec<String>) {
    kinds.sort_unstable();
    kinds.dedup();
}

/// Those that a plugin can follow: all of their states, but for the other places of one that takes
/// several.
pub fn states_to_follow(kinds: &[String]) -> Result<States, String> {
    let mut states = States::default();
    blocks_of(kinds, |id, block| {
        if registry().info(block.default).has(flag::AIR) {
            return Err(format!("{id} is nothing to follow"));
        }
        (block.base..block.base + block.state_count()).filter(|&s| !crate::data::places::is_other(s)).for_each(|s| states.add(s));
        Ok(())
    })?;
    Ok(states)
}

/// A block that is about to change.
#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub dim: Dim,
    pub at: Pos,
    pub old: u16,
    pub new: u16,
    pub cause: BlockCause,
}

/// From one corner to the other, both included.
struct Place {
    dim: Dim,
    low: Pos,
    high: Pos,
}

impl Place {
    fn holds(&self, dim: Dim, p: Pos) -> bool {
        dim == self.dim && (0..3).all(|i| (self.low[i]..=self.high[i]).contains(&p[i]))
    }
}

/// Places, found by the square something is in: each is in at most four of squares about its size.
#[derive(Default)]
struct Places {
    all: Vec<Place>,
    by_square: FxHashMap<(Dim, u8, i32, i32), Vec<u32>>,
    /// The sizes of squares there are, as powers of two.
    sizes: Vec<u8>,
}

impl Places {
    fn add(&mut self, p: Place) {
        let n = self.all.len() as u32;
        // (Squares of 2^31 blocks are two along each axis.)
        let two = |size: u8, i: usize| (p.high[i] >> size) - (p.low[i] >> size) <= 1;
        let size = (4..31).step_by(3).find(|&s| two(s, 0) && two(s, 2)).unwrap_or(31);
        for x in p.low[0] >> size..=p.high[0] >> size {
            for z in p.low[2] >> size..=p.high[2] >> size {
                self.by_square.entry((p.dim, size, x, z)).or_default().push(n);
            }
        }
        if !self.sizes.contains(&size) {
            self.sizes.push(size);
        }
        self.all.push(p);
    }

    fn holds(&self, dim: Dim, p: Pos) -> bool {
        let here = self.sizes.iter().filter_map(|&s| self.by_square.get(&(dim, s, p[0] >> s, p[2] >> s)));
        here.flatten().any(|&n| self.all[n as usize].holds(dim, p))
    }
}

struct Rule {
    /// (None: any.)
    before: Option<States>,
    after: Option<States>,
    /// A bit for each cause.
    causes: u32,
    within: Option<Places>,
    turns: bool,
    afterwards: bool,
}

impl Rule {
    fn read(r: &ChangeRule, places: &mut usize) -> Result<Rule, String> {
        let states = |kinds: &[String]| {
            let mut states = States::default();
            blocks_of(kinds, |_, b| {
                (b.base..b.base + b.state_count()).for_each(|s| states.add(s));
                Ok(())
            })?;
            Ok::<_, String>((!kinds.is_empty()).then_some(states))
        };
        let mut within = None;
        for w in &r.within {
            *places += 1;
            if *places > MOST_PLACES {
                return Err(format!("the rules have more than {MOST_PLACES} places"));
            }
            if w.from.dimension != w.to.dimension {
                return Err("the corners of a place are in two dimensions".into());
            }
            let (a, b) = ([w.from.x, w.from.y, w.from.z], [w.to.x, w.to.y, w.to.z]);
            let corner = |pick: fn(i32, i32) -> i32| std::array::from_fn(|i| pick(a[i], b[i]));
            within.get_or_insert_with(Places::default).add(Place { dim: crate::game::game_dim(w.from.dimension), low: corner(i32::min), high: corner(i32::max) });
        }
        let causes = if r.causes.is_empty() { u32::MAX } else { r.causes.iter().fold(0, |all, &c| all | 1 << c as u32) };
        Ok(Rule { before: states(&r.before)?, after: states(&r.after)?, causes, within, turns: r.turns, afterwards: r.afterwards })
    }

    fn fits(&self, c: &Change) -> bool {
        self.causes >> c.cause as u32 & 1 != 0
            && self.before.as_ref().is_none_or(|s| s.has(c.old))
            && self.after.as_ref().is_none_or(|s| s.has(c.new))
            && (self.turns || !same_block(c.old, c.new))
            && self.within.as_ref().is_none_or(|w| w.holds(c.dim, c.at))
    }
}

fn same_block(a: u16, b: u16) -> bool {
    let r = registry();
    r.block_index(a) == r.block_index(b)
}

/// What one plugin asked to hear of.
pub struct Rules {
    said: Vec<ChangeRule>,
    rules: Vec<Rule>,
}

impl Rules {
    pub fn read(mut said: Vec<ChangeRule>) -> Result<Rules, String> {
        if said.len() > MOST_RULES {
            return Err(format!("{} rules are too many: at most {MOST_RULES}", said.len()));
        }
        for r in &mut said {
            each_once(&mut r.before);
            each_once(&mut r.after);
        }
        let mut places = 0;
        let rules = said.iter().map(|r| Rule::read(r, &mut places)).collect::<Result<_, _>>()?;
        Ok(Rules { said, rules })
    }

    /// The same with the blocks that are in the tags by now. (What is not there any more is no
    /// block; a rule that has none left fits nothing.)
    pub fn anew(&self) -> Rules {
        let mut places = 0;
        let read = |r: &ChangeRule, places: &mut usize| {
            let there = |kinds: &[String]| kinds.iter().filter(|k| blocks_of(std::slice::from_ref(k), |_, _| Ok(())).is_ok()).cloned().collect::<Vec<_>>();
            let now = ChangeRule { before: there(&r.before), after: there(&r.after), ..r.clone() };
            let gone = |was: &[String], now: &[String]| now.is_empty() && !was.is_empty();
            if gone(&r.before, &now.before) || gone(&r.after, &now.after) { None } else { Rule::read(&now, places).ok() }
        };
        Rules { said: self.said.clone(), rules: self.said.iter().filter_map(|r| read(r, &mut places)).collect() }
    }

    /// Whether the plugin is asked about this change before it happens.
    pub fn asks(&self, c: &Change) -> bool {
        self.rules.iter().any(|r| !r.afterwards && r.fits(c))
    }

    /// Whether it is told of it when it has happened.
    pub fn is_told(&self, c: &Change) -> bool {
        self.rules.iter().any(|r| r.afterwards && r.fits(c)) && !self.asks(c)
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// What all plugins together hear of. The parts of a world that tick side by side share it.
#[derive(Default)]
pub struct Heard {
    /// One of them hears of everything.
    pub all: bool,
    /// The rules of the others that have some.
    of: Vec<Arc<Rules>>,
    /// All that any of their rules is about.
    before: Mask,
    after: Mask,
    /// Whether one is about a wire of redstone whose power changes.
    pub dust: bool,
}

#[derive(Default)]
struct Mask {
    any: bool,
    states: States,
}

impl Mask {
    fn add(&mut self, of: &Option<States>) {
        match of {
            None => self.any = true,
            Some(s) => self.states.add_all(s),
        }
    }

    #[inline]
    fn has(&self, s: u16) -> bool {
        self.any || self.states.has(s)
    }
}

impl Heard {
    /// Of these plugins that hear of blocks at all: the rules of each, or none for everything.
    pub fn of(plugins: &[Option<Arc<Rules>>]) -> Heard {
        let mut h = Heard { all: plugins.iter().any(Option::is_none), ..Heard::default() };
        let wire = registry().block("redstone_wire").map_or(0..0, |b| b.base..b.base + b.state_count());
        for rules in plugins.iter().flatten().filter(|r| !r.is_empty()) {
            for r in &rules.rules {
                h.before.add(&r.before);
                h.after.add(&r.after);
                let has = |s: &Option<States>| s.as_ref().is_none_or(|s| wire.clone().any(|w| s.has(w)));
                h.dust |= r.turns && has(&r.before) && has(&r.after);
            }
            h.of.push(rules.clone());
        }
        h.dust |= h.all;
        h
    }

    /// Whether it is what these come to.
    pub fn is_of(&self, plugins: &[Option<Arc<Rules>>]) -> bool {
        let some = || plugins.iter().flatten().filter(|r| !r.is_empty());
        self.all == plugins.iter().any(Option::is_none) && some().count() == self.of.len() && some().zip(&self.of).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    /// Nobody hears of any change.
    pub fn nothing(&self) -> bool {
        !self.all && self.of.is_empty()
    }

    /// Whether somebody is asked about this one, and whether somebody is told of it afterwards.
    #[inline]
    pub fn hears(&self, c: &Change) -> (bool, bool) {
        if !(self.before.has(c.old) && self.after.has(c.new)) {
            return (self.all, false);
        }
        (self.all || self.of.iter().any(|r| r.asks(c)), self.of.iter().any(|r| r.is_told(c)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{BlockPos, BlockRange, Dimension};

    /// (`with`: one property and its value.)
    fn st(name: &str, with: &str) -> u16 {
        let (key, value) = with.split_once('=').unwrap_or_default();
        registry().state(name, |k| (k == key).then_some(value)).unwrap()
    }
    fn names(of: &[&str]) -> Vec<String> {
        of.iter().map(|s| s.to_string()).collect()
    }

    /// Blocks that are named again and again are looked up once.
    #[test]
    fn a_long_list_is_read_once() {
        let kinds = vec!["minecraft:*".to_string(); 100_000];
        let mut n = 0;
        blocks_of(&kinds, |_, _| Ok(n += 1)).unwrap();
        assert!((1000..5000).contains(&n), "{n}");
        assert_eq!(Rules::read(vec![ChangeRule { before: kinds, ..any() }]).unwrap().said[0].before.len(), 1);
    }

    fn any() -> ChangeRule {
        ChangeRule { before: vec![], after: vec![], causes: vec![], within: vec![], turns: false, afterwards: false }
    }
    fn range(d: Dimension, a: Pos, b: Pos) -> BlockRange {
        let p = |[x, y, z]: Pos| BlockPos { dimension: d, x, y, z };
        BlockRange { from: p(a), to: p(b) }
    }
    fn change(old: u16, new: u16) -> Change {
        Change { dim: Dim::Overworld, at: [5, 64, 5], old, new, cause: BlockCause::Fluid }
    }
    fn fits(rule: ChangeRule, c: Change) -> bool {
        let later = Arc::new(Rules::read(vec![ChangeRule { afterwards: true, ..rule.clone() }]).unwrap());
        let rules = Arc::new(Rules::read(vec![rule]).unwrap());
        let one = rules.asks(&c);
        assert_eq!((later.asks(&c), later.is_told(&c), rules.is_told(&c)), (false, one, false));
        assert_eq!(Heard::of(&[Some(rules.clone())]).hears(&c), (one, false), "all together say the same");
        assert_eq!(Heard::of(&[Some(later.clone())]).hears(&c), (false, one));
        assert_eq!(Heard::of(&[Some(later), Some(rules)]).hears(&c), (one, one));
        one
    }

    #[test]
    fn all_that_a_rule_says_has_to_be_so() {
        let (air, stone, water) = (0, st("stone", ""), st("water", ""));
        let (bed, lamp, lit) = (st("red_bed", ""), st("redstone_lamp", "lit=false"), st("redstone_lamp", "lit=true"));
        assert!(fits(any(), change(water, stone)));
        let to_stone = ChangeRule { after: names(&["stone", "minecraft:cobblestone"]), ..any() };
        assert!(fits(to_stone.clone(), change(water, stone)) && !fits(to_stone.clone(), change(stone, water)));
        assert!(!fits(ChangeRule { before: names(&["#beds"]), ..to_stone.clone() }, change(water, stone)));
        assert!(fits(ChangeRule { before: names(&["#beds"]), ..to_stone.clone() }, change(bed, stone)));
        assert!(fits(ChangeRule { causes: vec![BlockCause::Other, BlockCause::Fluid], ..to_stone.clone() }, change(water, stone)));
        assert!(!fits(ChangeRule { causes: vec![BlockCause::Entity], ..to_stone }, change(water, stone)));
        let of_all = ChangeRule { before: names(&["flint_test:*"]), ..any() };
        assert!(fits(of_all.clone(), change(st("flint_test:axle", ""), air)) && !fits(of_all, change(stone, air)));
        // Only the state.
        assert!(!fits(any(), change(lamp, lit)) && fits(ChangeRule { turns: true, ..any() }, change(lamp, lit)));
    }

    #[test]
    fn places_hold_both_corners() {
        let there = |places: Vec<BlockRange>, at: Pos, dim: Dim| fits(ChangeRule { within: places, ..any() }, Change { at, dim, ..change(1, 0) });
        let small = || range(Dimension::Overworld, [20, 70, -3], [-20, 60, 3]);
        let wide = || range(Dimension::Nether, [-5000, i32::MIN, -5000], [5000, i32::MAX, 5000]);
        for (at, is) in [([20, 70, 3], true), ([-20, 60, -3], true), ([21, 70, 3], false), ([0, 71, 0], false), ([0, 65, 4], false), ([-21, 65, 0], false)] {
            assert_eq!(there(vec![small()], at, Dim::Overworld), is, "{at:?}");
            assert_eq!(there(vec![wide(), small()], at, Dim::Overworld), is, "{at:?}");
        }
        assert!(!there(vec![small()], [0, 65, 0], Dim::Nether));
        assert!(there(vec![small(), wide()], [5000, 0, -5000], Dim::Nether) && !there(vec![wide()], [5001, 0, 0], Dim::Nether));
        // Very many of them are found as fast as one.
        let many = (0..50_000).map(|i| range(Dimension::Overworld, [i * 40, 0, 0], [i * 40 + 9, 99, 9])).collect();
        let rules = Rules::read(vec![ChangeRule { within: many, ..any() }]).unwrap();
        let begun = std::time::Instant::now();
        let n = (0..200_000).filter(|x| rules.asks(&Change { at: [x * 10, 50, 5], ..change(1, 0) })).count();
        assert_eq!(n, 50_000);
        assert!(begun.elapsed().as_secs() < 2);
    }

    /// Whatever its size, a place takes little room and is found at its corners and not beside them.
    #[test]
    fn places_of_all_sizes_are_found() {
        let mut places = Places::default();
        let sizes = [0, 1, 15, 16, 17, 40, 127, 128, 1000, 70_000, 9_000_000, 1 << 29];
        for (i, wide) in sizes.into_iter().enumerate() {
            let x = i as i32 * 7 - 40;
            places.add(Place { dim: Dim::Overworld, low: [x, i as i32, x - wide], high: [x + wide, i as i32, x] });
        }
        places.add(Place { dim: Dim::Overworld, low: [i32::MIN, -9, i32::MIN], high: [i32::MAX, -9, i32::MAX] });
        for (i, wide) in sizes.into_iter().enumerate() {
            let (x, y) = (i as i32 * 7 - 40, i as i32);
            assert!(places.holds(Dim::Overworld, [x, y, x]) && places.holds(Dim::Overworld, [x + wide, y, x - wide]), "{wide}");
            for beside in [[x - 1, y, x], [x + wide + 1, y, x], [x, y, x + 1], [x, y, x - wide - 1]] {
                assert!(!places.holds(Dim::Overworld, beside), "{wide}: {beside:?}");
            }
        }
        assert!([i32::MIN, -1, 0, i32::MAX].iter().all(|&x| places.holds(Dim::Overworld, [x, -9, -x.max(-9)])));
        assert!(places.by_square.values().map(Vec::len).sum::<usize>() <= 4 * places.all.len());
    }

    #[test]
    fn what_there_is_none_of_is_said() {
        let wrong = |r: ChangeRule| Rules::read(vec![r]).err().unwrap();
        assert_eq!(wrong(ChangeRule { before: names(&["minecraft:stonk"]), ..any() }), "there is no block minecraft:stonk: did you mean minecraft:stone?");
        assert_eq!(wrong(ChangeRule { after: names(&["#minecraft:bedz"]), ..any() }), "there is no block tag #minecraft:bedz");
        assert_eq!(wrong(ChangeRule { after: names(&["nobody:*"]), ..any() }), "there are no blocks nobody:*");
        let mut two = range(Dimension::Nether, [0; 3], [1; 3]);
        two.to.dimension = Dimension::TheEnd;
        assert_eq!(wrong(ChangeRule { within: vec![two], ..any() }), "the corners of a place are in two dimensions");
        assert!(Rules::read(vec![any(); MOST_RULES + 1]).is_err());
        assert!(wrong(ChangeRule { within: vec![range(Dimension::Nether, [0; 3], [1; 3]); MOST_PLACES + 1], ..any() }).contains("100000"));
    }

    #[test]
    fn all_plugins_together() {
        let (wire, on) = (st("redstone_wire", "power=0"), st("redstone_wire", "power=3"));
        let rules = |r: Vec<ChangeRule>| Some(Arc::new(Rules::read(r).unwrap()));
        let (none, stone) = (rules(vec![]), rules(vec![ChangeRule { after: names(&["stone"]), turns: true, ..any() }]));
        let water = rules(vec![ChangeRule { before: names(&["water"]), ..any() }]);
        assert!(Heard::of(&[]).nothing() && Heard::of(&[none.clone()]).nothing());
        assert!(Heard::of(&[none.clone(), None]).all && Heard::of(&[None]).dust);
        let h = Heard::of(&[stone.clone(), none.clone(), water.clone()]);
        assert!(!h.all && !h.nothing() && !h.dust && h.is_of(&[stone.clone(), water.clone()]) && !h.is_of(&[stone.clone()]) && !h.is_of(&[None, stone, water]));
        // (Water into something: the second's. Something into stone: the first's.)
        let (dirt, st_stone, st_water) = (st("dirt", ""), st("stone", ""), st("water", ""));
        let asks = |h: &Heard, old, new| h.hears(&change(old, new)).0;
        assert!(asks(&h, dirt, st_stone) && asks(&h, st_water, dirt) && !asks(&h, dirt, st_water) && !asks(&h, wire, on));
        let dust = Heard::of(&[rules(vec![ChangeRule { turns: true, ..any() }])]);
        assert!(dust.dust && !dust.all && asks(&dust, wire, on));
        assert!(!Heard::of(&[rules(vec![any()])]).dust);
    }
}
