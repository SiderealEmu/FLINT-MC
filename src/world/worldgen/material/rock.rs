//! What the material rules give inside the rock.
//!
//! Rules are asked for each block, and nearly all of them are about the surface: how much stone is above, what
//! stands on it, how steep it is. Below the surface (vanilla asks the noise how deep that goes) and
//! further inside than any of them reaches, what is left of them hangs on the biome and the height, and it is the
//! same in every column of the world: deepslate here, stone there, bedrock below. So it is worked out once for each
//! height, whatever rules a data pack or a plugin has, and a stretch of a column is one look into a list. Only where
//! something else has a say in it (an ore vein, bands of ice) is a rule left to ask.
//!
//! And since it is known before a chunk's columns are, whole layers of it are laid down first (`State::lay`), and what
//! is not rock is written over them: caves, water, ore, and the ground near the surface.

use super::super::layers::Values;
use super::*;

/// What is known of a block.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// It is below the surface.
    Below,
    /// It is not, but no `StoneDepth` reaches it.
    Within,
}

impl Cond {
    /// What it comes to for the blocks at a height, if that is the same for all of them.
    fn known_at(&self, y: i32, place: Place) -> Option<bool> {
        match self {
            Cond::VGrad { true_at, false_at, .. } if y <= *true_at || y >= *false_at => Some(y <= *true_at),
            Cond::Y { anchor, mul: 0, add_stone: false } => Some(y >= *anchor),
            Cond::AbovePrelim => Some(place == Place::Within),
            Cond::StoneDepth { .. } if place == Place::Within => Some(false),
            Cond::Not(c) => c.known_at(y, place).map(|yes| !yes),
            _ => None,
        }
    }

    fn is_gradient(&self) -> bool {
        match self {
            Cond::VGrad { .. } => true,
            Cond::Not(c) => c.is_gradient(),
            _ => false,
        }
    }
}

impl Rule {
    /// What is left of it for ground that is open to the sky or to a cave above (`State::rule_at`).
    fn open(&self) -> Option<Rule> {
        fn known(c: &Cond) -> Option<bool> {
            match c {
                Cond::VGrad { .. } | Cond::StoneDepth { ceiling: true, .. } => Some(false),
                Cond::AbovePrelim | Cond::Water { .. } => Some(true),
                Cond::Not(c) => known(c).map(|yes| !yes),
                _ => None,
            }
        }
        self.left(&known, true)
    }

    /// Whether a block needs nothing but its place to be told what it gives.
    fn is_dice(&self) -> bool {
        match self {
            Rule::Block(_) => true,
            Rule::Sequence(all) => all.iter().all(Rule::is_dice),
            Rule::If(c, inner) => c.is_gradient() && inner.is_dice(),
            Rule::Bandlands | Rule::OreVein { .. } => false,
        }
    }

    /// Whether it (being dice) gives a block everywhere, and never a fluid, which would have to flow once the
    /// chunk is live.
    fn can_be_laid(&self) -> bool {
        fn dry(r: &Rule) -> bool {
            match r {
                Rule::Block(b) => !has_fluid(*b),
                Rule::Sequence(all) => all.iter().all(dry),
                Rule::If(_, inner) => dry(inner),
                _ => false,
            }
        }
        fn always(r: &Rule) -> bool {
            match r {
                Rule::Block(_) => true,
                Rule::Sequence(all) => all.iter().any(always),
                _ => false,
            }
        }
        always(self) && dry(self)
    }

    /// What it (being dice) gives for a chunk's layer of blocks, written over those that `to` has already
    /// where it gives anything.
    fn lay(&self, [x0, y, z0]: [i32; 3], to: &mut [u16; 256]) {
        match self {
            Rule::Block(b) => to.fill(*b),
            // (The first has the last word.)
            Rule::Sequence(all) => all.iter().rev().for_each(|r| r.lay([x0, y, z0], to)),
            Rule::If(c, inner) => {
                let mut there = *to;
                inner.lay([x0, y, z0], &mut there);
                let (mut c, mut yes) = (c, true);
                while let Cond::Not(of) = c {
                    (c, yes) = (of, !yes);
                }
                let Cond::VGrad { true_at, false_at, random } = c else { unreachable!("not dice") };
                if y <= *true_at || y >= *false_at {
                    if (y <= *true_at) == yes {
                        *to = there;
                    }
                    return;
                }
                let chance = Cond::chance(y, *true_at, *false_at);
                for (i, (to, there)) in to.iter_mut().zip(there).enumerate() {
                    let i = i as i32;
                    if ((random.first_float(x0 + (i & 15), y, z0 + (i >> 4)) as f64) < chance) == yes {
                        *to = there;
                    }
                }
            }
            Rule::Bandlands | Rule::OreVein { .. } => unreachable!("not dice"),
        }
    }

    /// Whether it asks for the surface that the noise knows of.
    pub(super) fn asks_surface(&self) -> bool {
        let mut asks = false;
        let mut see = |mut c: &Cond| {
            while let Cond::Not(of) = c {
                c = of;
            }
            asks |= *c == Cond::AbovePrelim;
        };
        self.parts(&mut see, &mut |_| {});
        asks
    }

    /// Calls for the conditions in it, and for the densities of its ore veins.
    fn parts(&self, cond: &mut dyn FnMut(&Cond), vein: &mut dyn FnMut(usize)) {
        match self {
            Rule::Block(_) | Rule::Bandlands => {}
            Rule::Sequence(all) => all.iter().for_each(|r| r.parts(cond, vein)),
            Rule::If(c, inner) => {
                cond(c);
                inner.parts(cond, vein);
            }
            Rule::OreVein { density, .. } => vein(*density),
        }
    }
}

fn has_fluid(b: u16) -> bool {
    registry().info(b).has(crate::data::blocks::flag::HAS_FLUID)
}

/// What a layer of blocks becomes, but for ore veins.
#[derive(PartialEq)]
enum Layer {
    /// All the same (`None`: they stay what they are), as in the layers below down to this one.
    Same(Option<u16>, i32),
    /// What is left of the rules asks for the block's place alone.
    Dice(Rule),
    /// There is more to it: `State::over` and `State::apply` know.
    More,
}

#[derive(PartialEq, Default)]
pub(super) struct Layers {
    /// The height of the first.
    from: i32,
    all: Vec<Layer>,
    /// How far down each of them and those below it can be laid ahead; `i32::MAX` if it can't.
    laid: Vec<i32>,
    /// The densities of the ore veins that may be there.
    veins: Vec<usize>,
}

/// The most stone above (or below) a block for which a `StoneDepth` may hold: the larger of these, the
/// second with the column's surface depth.
struct Reach(i32, i32);

/// None: nothing is that near.
const NOTHING: i32 = i32::MIN / 2;

impl Reach {
    #[inline]
    fn of(&self, surface_depth: i32) -> i32 {
        self.0.max(self.1.saturating_add(surface_depth))
    }
}

/// The inside of the rock in one biome.
pub(super) struct Rock {
    pub(super) below: Arc<Layers>,
    within: Arc<Layers>,
    floor: Reach,
    ceiling: Reach,
    /// `Rule::open`, and the height from which it holds: no gradient goes up that far.
    open: (i32, Option<Rule>),
}

impl Rock {
    /// `before`: the layers of other biomes, which mostly have the same ones.
    pub(super) fn new(rule: Option<&Rule>, heights: std::ops::Range<i32>, secondary: super::super::interval::Interval, before: &Mutex<Vec<Arc<Layers>>>) -> Rock {
        let (mut veins, mut floor, mut ceiling) = (Vec::new(), Reach(NOTHING, NOTHING), Reach(NOTHING, NOTHING));
        let mut from = i32::MIN;
        if let Some(rule) = rule {
            let mut depth = |mut c: &Cond| {
                while let Cond::Not(of) = c {
                    c = of;
                }
                if let Cond::VGrad { true_at, false_at, .. } = c {
                    // (The lower end has the first word if a pack has them the wrong way round.)
                    from = from.max(*false_at).max(true_at.saturating_add(1));
                }
                let Cond::StoneDepth { offset, add_surface, secondary: range, ceiling: is_ceiling } = c else { return };
                // (As in `State::stone_depth`, at both ends of what the noise can give.)
                let most = [secondary.min, secondary.max].map(|s| ((s as f64 + 1.0) / 2.0 * *range as f64) as i32);
                let reach = offset.saturating_add(1).saturating_add(most[0].max(most[1]).max(0));
                let of = if *is_ceiling { &mut ceiling } else { &mut floor };
                let to = if *add_surface { &mut of.1 } else { &mut of.0 };
                *to = reach.max(*to).max(NOTHING);
            };
            let mut vein = |v| {
                if !veins.contains(&v) {
                    veins.push(v);
                }
            };
            rule.parts(&mut depth, &mut vein);
        }
        let layers = |place: Place| {
            let mut all: Vec<Layer> = Vec::with_capacity(heights.len());
            for y in heights.clone() {
                let left = rule.and_then(|r| r.left(&|c| c.known_at(y, place), false));
                all.push(match left {
                    None => Layer::Same(None, y),
                    Some(Rule::Block(b)) => Layer::Same(Some(b), y),
                    Some(r) if r.is_dice() => Layer::Dice(r),
                    Some(_) => Layer::More,
                });
                if let [.., Layer::Same(below, down_to), Layer::Same(b, to)] = &mut all[..]
                    && below == b
                {
                    *to = *down_to;
                }
            }
            let mut laid = Vec::with_capacity(all.len());
            for (y, layer) in heights.clone().zip(&all) {
                let can = match layer {
                    Layer::Same(b, _) => b.is_some_and(|b| !has_fluid(b)),
                    Layer::Dice(rule) => rule.can_be_laid(),
                    Layer::More => false,
                };
                laid.push(if can { laid.last().map_or(y, |&down_to: &i32| down_to.min(y)) } else { i32::MAX });
            }
            let new = Layers { from: heights.start, all, laid, veins: veins.clone() };
            let mut before = before.lock().unwrap();
            match before.iter().find(|l| ***l == new) {
                Some(same) => same.clone(),
                None => {
                    before.push(Arc::new(new));
                    before[before.len() - 1].clone()
                }
            }
        };
        Rock { below: layers(Place::Below), within: layers(Place::Within), floor, ceiling, open: (from, rule.and_then(Rule::open)) }
    }
}

impl Layers {
    /// Where a height is in the lists.
    #[inline]
    fn at(&self, y: i32) -> Option<usize> {
        usize::try_from(y - self.from).ok().filter(|&i| i < self.all.len())
    }
}

/// What the rules give for a stretch of rock.
pub enum Inside {
    /// What `lay` has put there, down to this height.
    Laid(i32),
    /// This block, down to this height.
    Is(i32, Option<u16>),
}

/// Layers of rock that `lay` has put down, from the lowest height to below the last.
pub(super) type Laid<'r> = (&'r Layers, std::ops::Range<i32>);

impl<'r> State<'r> {
    /// Puts down the rock of a whole chunk below a height, as it is where nothing else has a say, instead of its blocks
    /// `over`. If that is air, no column may end below, and what is not rock there has to be written over it, air as
    /// well. Returns the height: nothing was laid down from there up. (`blocks`: those of the chunk, from `min_y` up.)
    pub fn lay(&mut self, ctx: &mut Ctx, blocks: &mut super::super::layers::Layers<u16>, min_y: i32, top: i32, over: u16) -> i32 {
        const NONE: i32 = i32::MIN;
        #[cfg(test)]
        if ONE_BY_ONE.get() {
            return NONE;
        }
        // (The first biome seen is the lowest one's, and mostly there is only one.)
        let (Some(&low), Some(&high)) = (self.biomes.first(), self.biomes.last()) else { return NONE };
        let v = self.vol;
        if [v.size_x, v.step_x, v.size_z, v.step_z] != [16, 1, 16, 1] {
            return NONE;
        }
        // Where the surface of some column may begin. (What is laid down for the wrong side of it is found out column
        // by column, and is mostly the same rock.)
        let surface = if self.rules.has_surface && !self.open { self.levels(ctx).iter().fold(f32::MAX, |a, &b| a.min(b)).floor() as i32 - 8 } else { i32::MIN };
        let from = min_y.max(v.min_y);
        let split = surface.clamp(from, top.max(from));
        let rules = self.rules;
        self.laid = [(&*rules.rock(low).below, from..split), (&*rules.rock(high).within, split..top)];
        for section in (from - min_y) >> 4..(top - min_y + 15) >> 4 {
            let y0 = min_y + section * 16;
            let layers = |y: i32| self.laid.iter().find(|(_, heights)| heights.contains(&y)).and_then(|(l, _)| Some((l, l.at(y)?))).filter(|&(l, i)| l.laid[i] != i32::MAX);
            // Whether other blocks are there as well.
            let mixed = match blocks.section(section as usize) {
                Values::All(b) if b == over => false,
                Values::All(_) => continue,
                _ => true,
            };
            if !mixed
                && let Some((l, i)) = layers(y0 + 15)
                && let Layer::Same(Some(b), down_to) = l.all[i]
                && (down_to <= y0 && self.laid.iter().any(|(_, heights)| heights.contains(&y0) && heights.contains(&(y0 + 15)))
                    || (y0..y0 + 15).all(|y| layers(y).is_some_and(|(l, i)| matches!(l.all[i], Layer::Same(Some(other), _) if other == b))))
            {
                blocks.fill_section(section as usize, b);
                continue;
            }
            for y in y0..y0 + 16 {
                let Some((l, i)) = layers(y) else { continue };
                let layer = (y - min_y) as usize;
                let mut rock = [0; 256];
                match &l.all[i] {
                    Layer::Same(Some(b), _) if !mixed => {
                        blocks.fill_layer(layer, *b);
                        continue;
                    }
                    Layer::Same(Some(b), _) => rock.fill(*b),
                    Layer::Dice(rule) => rule.lay([v.min_x, y, v.min_z], &mut rock),
                    _ => continue,
                }
                for (to, rock) in blocks.layer(layer).iter_mut().zip(rock) {
                    *to = if *to == over { rock } else { *to };
                }
            }
        }
        top
    }

    /// The rules for a solid block in a biome, and how far down they hold in its column. Near the surface most
    /// blocks are the same few cases: no water above, no cave right below, and none of the rules for the depths.
    #[inline]
    pub(super) fn rule_at(&mut self, ctx: &mut Ctx, biome: BiomeId, y: i32, stone_below: i32, water_height: i32) -> (Option<&'r Rule>, i32) {
        let rules = self.rules;
        let rock = rules.rock(biome);
        if water_height == i32::MIN && y >= rock.open.0 {
            let ceiling = rock.ceiling.of(self.surface_depth);
            let surface = if rules.has_surface { self.min_surface_level(ctx) } else { i32::MIN };
            if y >= surface && stone_below > ceiling {
                // (Less and less stone below.)
                return (rock.open.1.as_ref(), rock.open.0.max(surface).max(y - (stone_below - ceiling) + 1));
            }
        }
        (rules.in_biome(biome), i32::MIN)
    }

    /// What the rules give for the rock from `s.high` down, and how far down that goes (to `s.low` at most).
    /// None if they have to be asked. (`all` and `min_y`: as for `biome_run`; the stretch's biome isn't looked at.)
    #[inline]
    pub fn inside(&mut self, ctx: &mut Ctx, s: &Stretch, all: &super::super::zoom::Biomes, min_y: i32) -> Option<Inside> {
        #[cfg(test)]
        if ONE_BY_ONE.get() {
            return None;
        }
        let rules = self.rules;
        let surface = if rules.has_surface { self.min_surface_level(ctx) } else { i32::MIN };
        let (layers, low): (&'r Layers, i32) = match self.below {
            Some(below) if s.high < surface => (below, s.low),
            _ => {
                let (biome, low) = self.biome_run(s.high, s.low, all, min_y);
                let rock = rules.rock(biome);
                if s.high < surface {
                    (&rock.below, low)
                } else {
                    let (floor, ceiling) = (rock.floor.of(self.surface_depth), rock.ceiling.of(self.surface_depth));
                    if s.stone_above <= floor || s.stone_below <= ceiling {
                        return None;
                    }
                    // (Less and less stone below.)
                    (&rock.within, low.max(surface).max(s.high - (s.stone_below - ceiling) + 1))
                }
            }
        };
        let i = layers.at(s.high)?;
        // Is it there already? The same layers, or others that have the same block here.
        for (of, heights) in &self.laid {
            if !heights.contains(&s.high) {
                continue;
            }
            let down_to = if std::ptr::eq(*of, layers) {
                of.laid[i]
            } else {
                match (&of.all[i], &layers.all[i]) {
                    (Layer::Same(a, to), Layer::Same(b, down_to)) if a == b && of.laid[i] != i32::MAX => *to.max(down_to),
                    _ => i32::MAX,
                }
            };
            if down_to != i32::MAX {
                let low = low.max(down_to).max(heights.start);
                return Some(Inside::Laid(self.clear_of_veins(layers, low, s.high)?));
            }
        }
        match &layers.all[i] {
            Layer::Same(block, down_to) => Some(Inside::Is(self.clear_of_veins(layers, low.max(*down_to), s.high)?, *block)),
            Layer::Dice(rule) => {
                self.clear_of_veins(layers, s.high, s.high)?;
                self.update_y(s.stone_above, s.stone_below, s.water_height, s.high);
                Some(Inside::Is(s.high, self.eval(ctx, rule, &|_, _, _| 0)))
            }
            Layer::More => None,
        }
    }

    /// How far down from `high`, at most to `low`, the column has no ore vein.
    fn clear_of_veins(&mut self, layers: &Layers, mut low: i32, high: i32) -> Option<i32> {
        if self.veins_off {
            return Some(low);
        }
        for &v in &layers.veins {
            if self.xz_in_volume && !self.never_positive[v] {
                let (first, last) = self.vein_ends(v);
                if high < first || low > last {
                    continue;
                }
                if high > last {
                    low = last + 1;
                    continue;
                }
            }
            low = high - self.no_vein(v, low, high)? + 1;
        }
        Some(low)
    }

    /// The lowest and the highest block of the column that may have an ore vein of a density.
    fn vein_ends(&mut self, density: usize) -> (i32, i32) {
        const ALL: (i32, i32) = (i32::MIN, i32::MAX);
        let Some((column, _, ends)) = self.vein_ends.iter_mut().find(|(_, of, _)| *of == density) else {
            self.vein_ends.push((self.update_xz - 1, density, ALL));
            return self.vein_ends(density);
        };
        if *column != self.update_xz {
            *column = self.update_xz;
            *ends = ALL;
            if let (Some(d), false) = (&self.getters[density].0, self.rules.getters[density].is2d)
                && let Some(from) = d.index_of_block(self.block_x, self.vol.min_y, self.block_z)
            {
                let all = d.run(from, from + self.vol.size_y as usize - 1);
                // (Sixteen at a time: in most columns there is nothing at all.)
                let some = |part: &&[f32]| part.iter().fold(0, |n, &d| n | !(d <= 0.0) as u32) != 0;
                *ends = match all.chunks(16).position(|part| some(&part)) {
                    None => (i32::MAX, i32::MIN),
                    Some(first) => (self.vol.min_y + first as i32 * 16, self.vol.min_y + all.chunks(16).rposition(|part| some(&part)).unwrap_or(first) as i32 * 16 + 15),
                };
            }
        }
        *ends
    }
}
