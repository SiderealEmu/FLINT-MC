//! Formulas in the movements of plugins' mobs (`shapes`): what an animation has use for of
//! Molang, the language of Bedrock's resource packs, as in `math.sin(q.anim_time * 180) * 20`.
//!
//! Bedrock clients work a formula out by themselves. For Java clients the server does it, a few
//! ticks ahead (`game::mob::body`), so a formula may only ask what the server knows of a mob, and
//! nothing that chance decides. What is sent to Bedrock is written anew with all its brackets, so
//! that both read the same into it whatever version of the language a pack asks for.
//!
//! The formulas of particles (`particle_files`) may do more: they are worked out for one player alone, so chance is no harm there,
//! and they keep numbers in variables (`Steps`). So may those of the land that add-ons bring (`worldgen::feature::addon`), which can
//! also ask about the land (`Land`).
//!
//! After Mojang's documentation of Molang for 1.26: angles are in degrees, true is 1, and what cannot be
//! worked out, such as a division by nothing, is 0.

use std::fmt::{self, Display, Formatter};

/// The longest a formula may be, and several steps together.
const MAX_TEXT: usize = 1000;
const MAX_STEPS: usize = 4000;
/// How deep its brackets may go.
const MAX_DEPTH: usize = 40;

/// What a formula can ask of a mob.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    /// Seconds into the animation, and since the mob is there.
    pub anim_time: f32,
    pub life_time: f32,
    /// How far it has walked, and how much of a stride it is in (0 to 1): what the legs of the game's
    /// own mobs go by.
    pub distance: f32,
    pub stride: f32,
    /// Blocks a second, over the ground and up.
    pub speed: f32,
    pub rises: f32,
    /// Where its head looks, from where its body does (degrees up and down, then round).
    pub look: [f32; 2],
    pub health: f32,
    pub max_health: f32,
    pub on_ground: bool,
    pub moves: bool,
    pub in_water: bool,
    pub burns: bool,
    pub baby: bool,
    pub ridden: bool,
    pub rides: bool,
    pub alive: bool,
}

/// Seconds between two looks at a formula: a tick.
pub const STEP: f32 = 0.05;

type Ask = fn(&Facts) -> f32;

/// What can be asked, by its name after `query.`, and whether it goes by with time alone.
const QUERIES: [(&str, Ask, bool); 19] = [
    ("anim_time", |f| f.anim_time, true),
    ("life_time", |f| f.life_time, true),
    ("delta_time", |_| STEP, true),
    ("modified_distance_moved", |f| f.distance, false),
    ("modified_move_speed", |f| f.stride, false),
    ("ground_speed", |f| f.speed, false),
    ("vertical_speed", |f| f.rises, false),
    ("target_x_rotation", |f| f.look[0], false),
    ("target_y_rotation", |f| f.look[1], false),
    ("health", |f| f.health, false),
    ("max_health", |f| f.max_health, false),
    ("is_on_ground", |f| f.on_ground as u8 as f32, false),
    ("is_moving", |f| f.moves as u8 as f32, false),
    ("is_in_water", |f| f.in_water as u8 as f32, false),
    ("is_on_fire", |f| f.burns as u8 as f32, false),
    ("is_baby", |f| f.baby as u8 as f32, false),
    ("has_rider", |f| f.ridden as u8 as f32, false),
    ("is_riding", |f| f.rides as u8 as f32, false),
    ("is_alive", |f| f.alive as u8 as f32, false),
];

/// What the formulas of an add-on's features ask of the land they are put into.
pub trait Land {
    fn ask(&self, what: About, of: &[f32], names: &[String]) -> f32;
}

/// What can be asked of the land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum About {
    /// The place over the highest block of a column, and over the highest one that is no liquid.
    Heightmap,
    AboveSolid,
    /// Hills and valleys that go through the whole world, about -1 to 1.
    Noise,
    /// Whether a place is in one of these biomes.
    Biome,
}

/// What asks it, with how many numbers it takes at least.
const LAND: [(&str, About, usize); 4] =
    [("heightmap", About::Heightmap, 2), ("above_top_solid", About::AboveSolid, 2), ("noise", About::Noise, 2), ("is_biome", About::Biome, 0)];

type Work = fn([f32; 3]) -> f32;

/// The functions, by their names after `math.`, with how many numbers they take.
const FUNCTIONS: [(&str, usize, Work); 25] = [
    ("abs", 1, |[a, ..]| a.abs()),
    ("acos", 1, |[a, ..]| a.acos().to_degrees()),
    ("asin", 1, |[a, ..]| a.asin().to_degrees()),
    ("atan", 1, |[a, ..]| a.atan().to_degrees()),
    ("atan2", 2, |[a, b, _]| a.atan2(b).to_degrees()),
    ("ceil", 1, |[a, ..]| a.ceil()),
    ("clamp", 3, |[a, b, c]| a.max(b).min(c)),
    ("copy_sign", 2, |[a, b, _]| a.copysign(b)),
    ("cos", 1, |[a, ..]| a.to_radians().cos()),
    ("exp", 1, |[a, ..]| a.exp()),
    ("floor", 1, |[a, ..]| a.floor()),
    ("hermite_blend", 1, |[a, ..]| a * a * (3.0 - 2.0 * a)),
    ("inverse_lerp", 3, |[a, b, c]| (c - a) / (b - a)),
    ("lerp", 3, |[a, b, c]| a + (b - a) * c),
    ("lerprotate", 3, |[a, b, c]| a + least_angle(b - a) * c),
    ("ln", 1, |[a, ..]| a.ln()),
    ("max", 2, |[a, b, _]| a.max(b)),
    ("min", 2, |[a, b, _]| a.min(b)),
    ("min_angle", 1, |[a, ..]| least_angle(a)),
    ("mod", 2, |[a, b, _]| a % b),
    ("pow", 2, |[a, b, _]| a.powf(b)),
    ("round", 1, |[a, ..]| a.round()),
    ("sin", 1, |[a, ..]| a.to_radians().sin()),
    ("sqrt", 1, |[a, ..]| a.sqrt()),
    ("trunc", 1, |[a, ..]| a.trunc()),
];

fn least_angle(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// The curves of `math.ease_in_quad` and the like, as things begin (`ease_in_`): the others are the same
/// curves turned round (`ease_out_`) or both, one half each (`ease_in_out_`).
const CURVES: [(&str, fn(f32) -> f32); 10] = [
    ("quad", |t| t * t),
    ("cubic", |t| t.powi(3)),
    ("quart", |t| t.powi(4)),
    ("quint", |t| t.powi(5)),
    ("sine", |t| 1.0 - (t * std::f32::consts::FRAC_PI_2).cos()),
    ("expo", |t| if t <= 0.0 { 0.0 } else { (10.0 * t - 10.0).exp2() }),
    ("circ", |t| 1.0 - (1.0 - t * t).max(0.0).sqrt()),
    ("back", |t| 2.70158 * t.powi(3) - 1.70158 * t * t),
    ("elastic", |t| if t <= 0.0 || t >= 1.0 { t } else { -(10.0 * t - 10.0).exp2() * ((10.0 * t - 10.75) * std::f32::consts::TAU / 3.0).sin() }),
    ("bounce", |t| 1.0 - bounce(1.0 - t)),
];

/// A ball that falls onto the end and bounces there.
fn bounce(t: f32) -> f32 {
    const HIGH: f32 = 7.5625;
    const WIDE: f32 = 2.75;
    let from = |t: f32, up: f32| HIGH * t * t + up;
    match t * WIDE {
        x if x < 1.0 => from(t, 0.0),
        x if x < 2.0 => from(t - 1.5 / WIDE, 0.75),
        x if x < 2.5 => from(t - 2.25 / WIDE, 0.9375),
        _ => from(t - 2.625 / WIDE, 0.984375),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    In,
    Out,
    InOut,
}

fn eased(curve: usize, way: Way, [from, to, t]: [f32; 3]) -> f32 {
    let (f, t) = (CURVES[curve].1, t.clamp(0.0, 1.0));
    let far = match way {
        Way::In => f(t),
        Way::Out => 1.0 - f(1.0 - t),
        Way::InOut if t < 0.5 => f(2.0 * t) / 2.0,
        Way::InOut => 1.0 - f(2.0 - 2.0 * t) / 2.0,
    };
    from + (to - from) * far
}

const OPERATORS: [(&str, fn(f32, f32) -> f32); 12] = [
    ("*", |a, b| a * b),
    ("/", |a, b| a / b),
    ("+", |a, b| a + b),
    ("-", |a, b| a - b),
    // (Before those that begin the same way.)
    ("<=", |a, b| (a <= b) as u8 as f32),
    (">=", |a, b| (a >= b) as u8 as f32),
    ("<", |a, b| (a < b) as u8 as f32),
    (">", |a, b| (a > b) as u8 as f32),
    ("==", |a, b| (a == b) as u8 as f32),
    ("!=", |a, b| (a != b) as u8 as f32),
    ("&&", |a, b| (a != 0.0 && b != 0.0) as u8 as f32),
    ("||", |a, b| (a != 0.0 || b != 0.0) as u8 as f32),
];

/// Which of them are of one rank, those first that bind closest.
const RANKS: [std::ops::Range<usize>; 6] = [0..2, 2..4, 4..8, 8..10, 10..11, 11..12];

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Number(f32),
    Asks(usize),
    Minus(Box<Node>),
    Not(Box<Node>),
    Two(usize, Box<[Node; 2]>),
    /// `a ? b : c`; without the last it is 0.
    Choice(Box<[Node; 3]>),
    Math(usize, Vec<Node>),
    Eased(usize, Way, Box<[Node; 3]>),
    /// What is kept in a variable, or something else as long as nothing is.
    Kept(usize, Option<Box<Node>>),
    /// So many numbers by chance, added up: how many, the least and the most, and whether they are whole.
    Chance(Box<[Node; 3]>, bool),
    /// What the land is like, with the numbers and names it was asked with.
    Land(About, Vec<Node>, Vec<String>),
}

/// What a formula has to go by.
struct Ground<'a> {
    facts: &'a Facts,
    /// What the variables hold, by their places in [`Names`]: not a number where nothing was put there yet.
    kept: &'a [f32],
    rng: &'a mut fastrand::Rng,
    land: Option<&'a dyn Land>,
}

/// The variables of some formulas that belong together, by their names without `variable.` in front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names(Vec<String>);

impl Names {
    /// The place of one, which it gets now if it has none.
    pub fn place(&mut self, name: &str) -> usize {
        self.find(name).unwrap_or_else(|| {
            self.0.push(name.into());
            self.0.len() - 1
        })
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|n| n == name)
    }

    /// Room for all of them, with nothing in it.
    pub fn room(&self) -> Vec<f32> {
        vec![f32::NAN; self.0.len()]
    }
}

/// A formula that may keep numbers in variables, as in `variable.a = math.random(1, 2); variable.a * 3`.
#[derive(Clone, Debug, PartialEq)]
pub struct Steps(Vec<Step>);

#[derive(Clone, Debug, PartialEq)]
enum Step {
    /// What something comes to, and the variable that keeps it.
    Number(Option<usize>, Node),
    /// `return ...`: that is all.
    Return(Node),
    /// `variable.a ?? { ... }`: only while none of these variables has anything in it.
    Unless(Vec<usize>, Vec<Step>),
    /// `... ? { ... } : { ... }`
    Either(Node, [Vec<Step>; 2]),
}

/// Does them, one after the other: what the last came to, and whether that was a `return`.
fn run_all(steps: &[Step], kept: &mut [f32], rng: &mut fastrand::Rng, land: Option<&dyn Land>) -> (f32, bool) {
    let mut last = 0.0;
    for step in steps {
        let of = |node: &Node, kept: &[f32], rng: &mut fastrand::Rng| node.of(&mut Ground { facts: &Facts::default(), kept, rng, land });
        let block = match step {
            Step::Number(into, node) => {
                last = of(node, kept, rng);
                if let Some(v) = into.and_then(|i| kept.get_mut(i)) {
                    *v = last;
                }
                continue;
            }
            Step::Return(node) => return (of(node, kept, rng), true),
            Step::Unless(these, _) if these.iter().any(|i| kept.get(*i).is_some_and(|v| !v.is_nan())) => continue,
            Step::Unless(_, block) => block,
            Step::Either(node, [yes, no]) => {
                if of(node, kept, rng) != 0.0 {
                    yes
                } else {
                    no
                }
            }
        };
        if let (v, true) = run_all(block, kept, rng, land) {
            return (v, true);
        }
        last = 0.0;
    }
    (last, false)
}

impl Steps {
    pub fn read(text: &str, names: &mut Names) -> Result<Steps, String> {
        if text.len() > MAX_STEPS {
            return Err(format!("is longer than {MAX_STEPS} letters"));
        }
        let mut r = Reader { text: text.as_bytes(), at: 0, depth: 0, names: Some(names) };
        let all = r.steps()?;
        match r.next() {
            None => Ok(Steps(all)),
            Some(_) => Err(format!("goes on with \"{}\", which makes no sense there", r.rest())),
        }
    }

    pub fn number(v: f32) -> Steps {
        Steps(vec![Step::Number(None, Node::Number(v))])
    }

    /// What it always comes to, if that is one number.
    pub fn always(&self) -> Option<f32> {
        match self.0.as_slice() {
            [Step::Number(None, Node::Number(n)) | Step::Return(Node::Number(n))] => Some(*n),
            _ => None,
        }
    }

    /// The same, with what it comes to divided by a number.
    pub fn divided(mut self, by: f32) -> Steps {
        divide(&mut self.0, by, true);
        self
    }

    /// Do them, one after the other. What the last of them comes to.
    pub fn run(&self, kept: &mut [f32], rng: &mut fastrand::Rng) -> f32 {
        run_all(&self.0, kept, rng, None).0
    }

    /// The same where there is land to ask about.
    pub fn run_in(&self, kept: &mut [f32], rng: &mut fastrand::Rng, land: &dyn Land) -> f32 {
        run_all(&self.0, kept, rng, Some(land)).0
    }
}

/// Divides what they come to: the last of them, if it `ends` them, and each `return`.
fn divide(steps: &mut [Step], by: f32, ends: bool) {
    let all = steps.len();
    for (i, step) in steps.iter_mut().enumerate() {
        let counts = matches!(step, Step::Return(_)) || ends && i + 1 == all;
        match step {
            Step::Number(_, node) | Step::Return(node) if counts => {
                *node = match std::mem::replace(node, Node::Number(0.0)) {
                    Node::Number(n) => Node::Number(n / by),
                    n => Node::Two(1, Box::new([n, Node::Number(by)])),
                }
            }
            Step::Number(..) | Step::Return(_) => {}
            Step::Unless(_, block) => divide(block, by, false),
            Step::Either(_, both) => both.iter_mut().for_each(|block| divide(block, by, false)),
        }
    }
}

/// A formula that has been read.
#[derive(Clone, Debug, PartialEq)]
pub struct Formula(Node);

impl Formula {
    /// Read one. What is wrong with it is told in words that go on after "the formula ...".
    pub fn read(text: &str) -> Result<Formula, String> {
        if text.len() > MAX_TEXT {
            return Err(format!("is longer than {MAX_TEXT} letters"));
        }
        let mut r = Reader { text: text.as_bytes(), at: 0, depth: 0, names: None };
        let node = r.choice()?;
        match r.next() {
            None => Ok(Formula(node)),
            Some(b';' | b'=') => Err("is more than one expression: there is nothing here that could be kept in a variable".into()),
            Some(_) => Err(format!("goes on with \"{}\", which makes no sense there", r.rest())),
        }
    }

    pub fn of(&self, facts: &Facts) -> f32 {
        // (Nothing in it goes by chance.)
        self.0.of(&mut Ground { facts, kept: &[], rng: &mut fastrand::Rng::with_seed(0), land: None })
    }

    /// Whether it asks for anything (else it is always the same), and whether for more than the time.
    pub fn asks(&self) -> [bool; 2] {
        let mut asks = [false; 2];
        self.0.each(&mut |n| {
            if let Node::Asks(q) = n {
                asks[0] = true;
                asks[1] |= !QUERIES[*q].2;
            }
        });
        asks
    }
}

/// As Bedrock's pack is to have it.
impl Display for Formula {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Node {
    fn of(&self, on: &mut Ground) -> f32 {
        let v = match self {
            Node::Number(n) => *n,
            Node::Asks(q) => QUERIES[*q].1(on.facts),
            Node::Minus(a) => -a.of(on),
            Node::Not(a) => (a.of(on) == 0.0) as u8 as f32,
            Node::Two(o, ab) => OPERATORS[*o].1(ab[0].of(on), ab[1].of(on)),
            Node::Choice(abc) => {
                let [a, b, c] = &**abc;
                if a.of(on) != 0.0 { b.of(on) } else { c.of(on) }
            }
            Node::Math(k, list) => {
                let mut v = [0.0; 3];
                list.iter().zip(&mut v).for_each(|(n, v)| *v = n.of(on));
                FUNCTIONS[*k].2(v)
            }
            Node::Eased(curve, way, abc) => eased(*curve, *way, abc.each_ref().map(|n| n.of(on))),
            Node::Kept(i, or) => match (on.kept.get(*i).copied().unwrap_or(f32::NAN), or) {
                (v, Some(or)) if v.is_nan() => or.of(on),
                (v, _) => v,
            },
            Node::Chance(abc, whole) => {
                let [times, least, most] = abc.each_ref().map(|n| n.of(on));
                let one = |rng: &mut fastrand::Rng| match whole {
                    true => (least + rng.f32() * (most - least + 1.0)).floor().min(most),
                    false => least + rng.f32() * (most - least),
                };
                (0..times.clamp(0.0, 100.0) as u32).map(|_| one(on.rng)).sum()
            }
            Node::Land(what, list, names) => {
                let list: Vec<f32> = list.iter().map(|n| n.of(on)).collect();
                on.land.map_or(0.0, |land| land.ask(*what, &list, names))
            }
        };
        if v.is_finite() { v } else { 0.0 }
    }

    fn each(&self, f: &mut impl FnMut(&Node)) {
        f(self);
        match self {
            Node::Number(_) | Node::Asks(_) => {}
            Node::Minus(a) | Node::Not(a) => a.each(f),
            Node::Two(_, ab) => ab.iter().for_each(|n| n.each(f)),
            Node::Choice(abc) | Node::Eased(_, _, abc) | Node::Chance(abc, _) => abc.iter().for_each(|n| n.each(f)),
            Node::Kept(_, or) => or.iter().for_each(|n| n.each(f)),
            Node::Math(_, list) | Node::Land(_, list, _) => list.iter().for_each(|n| n.each(f)),
        }
    }
}

impl Display for Node {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let mut call = |name: &str, list: &[Node]| {
            write!(f, "math.{name}(")?;
            for (i, n) in list.iter().enumerate() {
                write!(f, "{}{n}", if i == 0 { "" } else { ", " })?;
            }
            write!(f, ")")
        };
        match self {
            Node::Math(k, list) => call(FUNCTIONS[*k].0, list),
            Node::Eased(curve, way, abc) => {
                let way = match way {
                    Way::In => "in",
                    Way::Out => "out",
                    Way::InOut => "in_out",
                };
                call(&format!("ease_{way}_{}", CURVES[*curve].0), &**abc)
            }
            Node::Number(n) => write!(f, "{n}"),
            Node::Asks(q) => write!(f, "query.{}", QUERIES[*q].0),
            Node::Minus(a) => write!(f, "(-{a})"),
            Node::Not(a) => write!(f, "(!{a})"),
            Node::Two(o, ab) => write!(f, "({} {} {})", ab[0], OPERATORS[*o].0, ab[1]),
            Node::Choice(abc) => write!(f, "({} ? {} : {})", abc[0], abc[1], abc[2]),
            // (Only in steps, which are sent as they came.)
            Node::Kept(i, _) => write!(f, "variable.{i}"),
            Node::Chance(..) => write!(f, "math.random"),
            Node::Land(what, ..) => write!(f, "query.{what:?}"),
        }
    }
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    depth: usize,
    /// The variables, where there can be some: then there is chance too.
    names: Option<&'a mut Names>,
}

type Read = Result<Node, String>;

impl Reader<'_> {
    /// The next letter that is no space.
    fn next(&mut self) -> Option<u8> {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.text.get(self.at).copied()
    }

    fn rest(&self) -> String {
        String::from_utf8_lossy(&self.text[self.at..]).chars().take(20).collect()
    }

    fn eat(&mut self, what: &str) -> bool {
        self.next();
        let yes = self.text[self.at..].starts_with(what.as_bytes());
        self.at += if yes { what.len() } else { 0 };
        yes
    }

    fn need(&mut self, what: &str) -> Result<(), String> {
        if self.eat(what) {
            return Ok(());
        }
        Err(match self.next() {
            Some(_) => format!("needs a \"{what}\" before \"{}\"", self.rest()),
            None => format!("ends where a \"{what}\" is missing"),
        })
    }

    /// All steps up to the end, or to the bracket that closes the block they are in.
    fn steps(&mut self) -> Result<Vec<Step>, String> {
        let mut all = Vec::new();
        loop {
            while self.eat(";") {}
            if self.next().is_none_or(|c| c == b'}') {
                return Ok(all);
            }
            let step = self.step()?;
            // (Behind a block nothing has to stand.)
            let block = matches!(step, Step::Unless(..) | Step::Either(..));
            all.push(step);
            if !block && self.next().is_some_and(|c| c != b';' && c != b'}') {
                return Err(format!("goes on with \"{}\", which makes no sense there", self.rest()));
            }
        }
    }

    fn step(&mut self) -> Result<Step, String> {
        let from = self.at;
        if self.next().is_some_and(|c| c.is_ascii_alphabetic()) {
            let name = self.word();
            if name == "return" {
                return self.choice().map(Step::Return);
            }
            if self.next() == Some(b'=') && self.text.get(self.at + 1) != Some(&b'=') {
                self.at += 1;
                let into = self.variable(&name).ok_or_else(|| format!("puts something into \"{name}\", which is no variable"))?;
                return Ok(Step::Number(Some(into), self.choice()?));
            }
            if self.eat("??") && self.next() == Some(b'{') {
                let place = self.variable(&name).ok_or_else(|| format!("asks whether there is a \"{name}\", which is no variable"))?;
                let block = self.block()?;
                // (`variable.at` is there if `variable.at.x` is.)
                let names = self.names.as_deref().map_or(&[][..], |n| &n.0);
                let parts = format!("{}.", names[place]);
                return Ok(Step::Unless((0..names.len()).filter(|i| *i == place || names[*i].starts_with(&parts)).collect(), block));
            }
            self.at = from;
        }
        let asked = self.row(RANKS.len())?;
        if self.next() == Some(b'?') {
            self.at += 1;
            if self.next() == Some(b'{') {
                let yes = self.block()?;
                let no = if self.eat(":") { self.block()? } else { Vec::new() };
                return Ok(Step::Either(asked, [yes, no]));
            }
        }
        self.at = from;
        self.choice().map(|node| Step::Number(None, node))
    }

    /// Steps in `{ }`.
    fn block(&mut self) -> Result<Vec<Step>, String> {
        self.need("{")?;
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("has more than {MAX_DEPTH} brackets in each other"));
        }
        let all = self.steps()?;
        self.depth -= 1;
        self.need("}")?;
        Ok(all)
    }

    /// The place of a variable, by its whole name.
    fn variable(&mut self, name: &str) -> Option<usize> {
        let names = self.names.as_mut()?;
        let (family, own) = name.split_once('.').filter(|(_, own)| !own.is_empty())?;
        match family {
            "v" | "variable" => Some(names.place(own)),
            // (Those that last for one formula only. Nobody can tell them from others here.)
            "t" | "temp" => Some(names.place(&format!("temp.{own}"))),
            _ => None,
        }
    }

    fn word(&mut self) -> String {
        let from = self.at;
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || b"._".contains(c)) {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.text[from..self.at]).to_ascii_lowercase()
    }

    fn choice(&mut self) -> Read {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("has more than {MAX_DEPTH} brackets in each other"));
        }
        let mut v = self.row(RANKS.len())?;
        if self.next() == Some(b'?') {
            self.at += 1;
            if self.next() == Some(b'?') {
                return Err("has a \"??\", which is for variables: there are none here".into());
            }
            let yes = self.choice()?;
            let no = if self.eat(":") { self.choice()? } else { Node::Number(0.0) };
            v = Node::Choice(Box::new([v, yes, no]));
        }
        self.depth -= 1;
        Ok(v)
    }

    /// Operators of the first `rank` ranks, those of one rank from left to right.
    fn row(&mut self, rank: usize) -> Read {
        let Some(rank) = rank.checked_sub(1) else { return self.one() };
        let mut v = self.row(rank)?;
        while let Some(o) = RANKS[rank].clone().find(|o| self.eat(OPERATORS[*o].0)) {
            v = Node::Two(o, Box::new([v, self.row(rank)?]));
        }
        Ok(v)
    }

    fn one(&mut self) -> Read {
        // (Many signs in a row are as deep as brackets.)
        let sign = match self.next() {
            Some(c @ (b'-' | b'!')) => c,
            Some(b'(') => {
                self.at += 1;
                let v = self.choice()?;
                self.need(")")?;
                return Ok(v);
            }
            Some(b'0'..=b'9' | b'.') => return self.number(),
            Some(c) if c.is_ascii_alphabetic() => return self.name(),
            Some(_) => return Err(format!("has \"{}\" where a number should be", self.rest())),
            None => return Err("ends where a number should be".into()),
        };
        self.at += 1;
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("has more than {MAX_DEPTH} brackets in each other"));
        }
        let v = Box::new(self.one()?);
        self.depth -= 1;
        Ok(if sign == b'-' { Node::Minus(v) } else { Node::Not(v) })
    }

    fn number(&mut self) -> Read {
        let from = self.at;
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
            self.at += 1;
        }
        let text = String::from_utf8_lossy(&self.text[from..self.at]).into_owned();
        // (Blockbench writes 0.5f as others do.)
        if self.text.get(self.at).is_some_and(|c| c.eq_ignore_ascii_case(&b'f')) {
            self.at += 1;
        }
        text.parse().ok().filter(|n: &f32| n.is_finite()).map(Node::Number).ok_or_else(|| format!("has the number \"{text}\""))
    }

    fn name(&mut self) -> Read {
        let name = self.word();
        if let Some(place) = self.variable(&name) {
            let or = if self.eat("??") { Some(Box::new(self.one()?)) } else { None };
            return Ok(Node::Kept(place, or));
        }
        let (family, own) = name.split_once('.').unwrap_or((&name, ""));
        match family {
            "true" => Ok(Node::Number(1.0)),
            "false" => Ok(Node::Number(0.0)),
            "q" | "query" if self.names.is_some() && self.next() == Some(b'(') => self.land(&name, own),
            "q" | "query" => match QUERIES.iter().position(|q| q.0 == own) {
                Some(q) => Ok(Node::Asks(q)),
                // (Nothing stands behind a particle that could be asked.)
                None if self.names.is_some() => Ok(Node::Number(0.0)),
                None => Err(format!("asks for \"{name}\": what can be asked is {}", QUERIES.map(|q| q.0).join(", "))),
            },
            "math" if own == "pi" => Ok(Node::Number(std::f32::consts::PI)),
            "math" if self.names.is_some() && (own.starts_with("random") || own.starts_with("die_roll")) => self.chance(&name, own),
            "math" if own.starts_with("random") || own.starts_with("die_roll") => Err(format!("has \"{name}\": chance would show every player something else")),
            "math" => self.function(&name, own),
            "v" | "variable" | "t" | "temp" | "c" | "context" => Err(format!("has \"{name}\": there are no variables here")),
            _ => Err(format!("has \"{name}\", which is not known")),
        }
    }

    /// What stands in brackets behind the name of a function.
    fn list(&mut self) -> Result<Vec<Node>, String> {
        self.need("(")?;
        let mut list = vec![self.choice()?];
        while self.eat(",") {
            list.push(self.choice()?);
        }
        self.need(")")?;
        Ok(list)
    }

    /// `query.heightmap(x, z)`: only features of land ask such things.
    fn land(&mut self, name: &str, own: &str) -> Read {
        let (_, what, takes) = LAND.iter().find(|l| l.0 == own).ok_or_else(|| format!("asks for \"{name}\", which is not known"))?;
        self.need("(")?;
        let (mut list, mut names) = (Vec::new(), Vec::new());
        while !self.eat(")") {
            match self.next() {
                Some(quote @ (b'\'' | b'"')) => {
                    self.at += 1;
                    let from = self.at;
                    while self.text.get(self.at).is_some_and(|c| *c != quote) {
                        self.at += 1;
                    }
                    names.push(String::from_utf8_lossy(&self.text[from..self.at]).into_owned());
                    self.need(if quote == b'"' { "\"" } else { "'" })?;
                }
                _ => list.push(self.choice()?),
            }
            if !self.eat(",") && self.next() != Some(b')') {
                return Err(match self.next() {
                    Some(_) => format!("needs a \")\" before \"{}\"", self.rest()),
                    None => "ends where a \")\" is missing".into(),
                });
            }
        }
        if list.len() < *takes {
            return Err(format!("gives \"{name}\" {} numbers instead of {takes}", list.len()));
        }
        Ok(Node::Land(*what, list, names))
    }

    /// `math.random(least, most)`, `math.die_roll(times, least, most)`, and the same with whole numbers.
    fn chance(&mut self, name: &str, own: &str) -> Read {
        let mut list = self.list()?;
        match own {
            "random" | "random_integer" => list.insert(0, Node::Number(1.0)),
            "die_roll" | "die_roll_integer" => {}
            _ => return Err(format!("has \"{name}\", which is not known")),
        }
        let list = <[Node; 3]>::try_from(list).map_err(|l| format!("gives \"{name}\" {} numbers, not as many as it takes", l.len()))?;
        Ok(Node::Chance(Box::new(list), own.ends_with("_integer")))
    }

    fn function(&mut self, name: &str, own: &str) -> Read {
        let curve = |way: Way, own: &str| CURVES.iter().position(|c| c.0 == own).map(|c| (c, way));
        // (The longest first: `ease_in_out_sine` begins as `ease_in_` does.)
        let ways = [("ease_in_out_", Way::InOut), ("ease_out_", Way::Out), ("ease_in_", Way::In)];
        let eased = ways.iter().find_map(|(begins, way)| curve(*way, own.strip_prefix(begins)?));
        let known = FUNCTIONS.iter().position(|f| f.0 == own);
        let takes = match (eased, known) {
            (Some(_), _) => 3,
            (_, Some(k)) => FUNCTIONS[k].1,
            _ => return Err(format!("has \"{name}\", which is not known")),
        };
        let list = self.list()?;
        if list.len() != takes {
            return Err(format!("gives \"{name}\" {} number{} instead of {takes}", list.len(), if list.len() == 1 { "" } else { "s" }));
        }
        Ok(match (eased, known) {
            (Some((curve, way)), _) => Node::Eased(curve, way, Box::new(<[Node; 3]>::try_from(list).expect("three were counted"))),
            (_, k) => Node::Math(k.unwrap_or_default(), list),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str, facts: &Facts) -> f32 {
        let f = Formula::read(text).unwrap_or_else(|why| panic!("{text}: {why}"));
        let v = f.of(facts);
        // What Bedrock gets says the same.
        let again = Formula::read(&f.to_string()).unwrap_or_else(|why| panic!("{f}: {why}"));
        assert_eq!(again.of(facts), v, "{text} is written {f}");
        v
    }

    #[test]
    fn formulas_come_to_what_they_say() {
        let facts = Facts { anim_time: 0.5, life_time: 7.0, stride: 0.25, distance: 3.0, on_ground: true, look: [10.0, -20.0], ..Default::default() };
        let near = |text: &str, v: f32| {
            let is = of(text, &facts);
            assert!((is - v).abs() < 1e-3, "{text} is {is}, not {v}");
        };
        near("1 + 2 * 3 - 4 / 2", 5.0);
        near("10 - 3 - 2", 5.0);
        near("-2 * -(3 + 1)", 8.0);
        near("math.sin(query.anim_time * 180) * 20", 20.0);
        near("Math.Cos(Q.Anim_Time*360)*.5f", -0.5);
        near("math.cos(query.modified_distance_moved * 38.17) * 80 * query.modified_move_speed", (3.0f32 * 38.17).to_radians().cos() * 20.0);
        near("q.target_x_rotation - q.target_y_rotation", 30.0);
        near("q.life_time > 5 ? 1 : 2", 1.0);
        near("q.life_time > 5 && !q.is_on_ground ? 1 : q.anim_time == 0.5 ? 3 : 4", 3.0);
        near("q.is_on_fire ? 9", 0.0);
        near("1 < 2 == true", 1.0);
        near("0 || 2 && 3", 1.0);
        near("math.clamp(12, 0, 10) + math.mod(7, 4) + math.pi", 13.0 + std::f32::consts::PI);
        near("math.lerprotate(350, 10, 0.5)", 360.0);
        near("math.atan2(1, 1)", 45.0);
        near("math.min_angle(270)", -90.0);
        near("math.hermite_blend(0.25)", 0.15625);
        near("math.ease_in_quad(10, 20, 0.5)", 12.5);
        near("math.ease_out_quad(10, 20, 0.5)", 17.5);
        near("math.ease_in_out_sine(0, 1, 0.5)", 0.5);
        for (curve, _) in CURVES {
            for way in ["in", "out", "in_out"] {
                near(&format!("math.ease_{way}_{curve}(2, 5, 0)"), 2.0);
                near(&format!("math.ease_{way}_{curve}(2, 5, 1)"), 5.0);
            }
        }
        // What cannot be worked out is nothing.
        near("1 / 0 + math.sqrt(-1) + math.ln(0)", 0.0);
        near("0.00001 * 100000", 1.0);
    }

    #[test]
    fn steps_keep_numbers_and_go_by_chance() {
        let mut names = Names::default();
        let mut rng = fastrand::Rng::with_seed(1);
        let mut run = |text: &str, names: &mut Names| {
            let steps = Steps::read(text, names).unwrap();
            steps.run(&mut names.room(), &mut rng)
        };
        assert_eq!(run("variable.a = 2; v.b = v.a * 3; return v.b + variable.A;", &mut names), 8.0);
        assert_eq!((names.find("a"), names.find("b"), names.find("c")), (Some(0), Some(1), None));
        assert_eq!(run("v.color.r ?? 0.5", &mut names), 0.5);
        assert_eq!(run("v.color.r + 1", &mut names), 1.0);
        assert_eq!(run("v.x = v.a == 0 ? 4 : 5; temp.y = v.x; t.y", &mut names), 4.0);
        assert_eq!(run("query.nobody_knows + q.anim_time + 1", &mut names), 1.0);
        // Blocks, as in the game's own files.
        assert_eq!(run("v.at ?? { v.at.x = 3; v.at.y = 4; }; v.at.x + v.at.y", &mut names), 7.0);
        assert_eq!(run("v.at.y = 1; v.at ?? { v.at.x = 3; v.at.y = 4; }; v.at.x + v.at.y", &mut names), 1.0);
        assert_eq!(run("v.p = 2; v.p > 1 ? { v.q = 5; } : { v.q = 6; } v.p < 1 ? { return 9; }; v.q", &mut names), 5.0);
        assert_eq!(run("v.p = 2; v.p > 1 ? { return v.p * 4; }; 3", &mut names), 8.0);
        let half = Steps::read("v.p ?? { return 8; }; v.p = 1; 6", &mut names).unwrap().divided(2.0);
        let mut room = names.room();
        assert_eq!((half.run(&mut room, &mut fastrand::Rng::new()), names.find("p")), (4.0, Some(names.place("p"))));
        room[names.place("p")] = 0.0;
        assert_eq!(half.run(&mut room, &mut fastrand::Rng::new()), 3.0);
        assert_eq!(run("", &mut names), 0.0);
        assert_eq!(run("q.heightmap(1, 2) + 1", &mut names), 1.0);
        struct Hill;
        impl Land for Hill {
            fn ask(&self, what: About, of: &[f32], names: &[String]) -> f32 {
                match what {
                    About::Heightmap => of[0] * 100.0 + of[1],
                    About::Biome => names.contains(&"minecraft:desert".to_string()) as u8 as f32,
                    _ => -0.5,
                }
            }
        }
        for (text, v) in [
            ("variable.x = 3; query.heightmap(variable.x, 4 + 1) * 2", 610.0),
            ("q.noise(v.x / 200.0, 1) < -0.4 ? math.random(7, 7) : 0", 7.0),
            ("query.is_biome('minecraft:plains', \"minecraft:desert\") && !q.is_biome('minecraft:plains')", 1.0),
        ] {
            let steps = Steps::read(text, &mut names).unwrap();
            assert_eq!(steps.run_in(&mut names.room(), &mut fastrand::Rng::with_seed(1), &Hill), v, "{text}");
        }
        let seen: std::collections::BTreeSet<i32> = (0..200).map(|_| run("math.random_integer(1, 3)", &mut names) as i32).collect();
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [1, 2, 3]);
        assert!((0..200).map(|_| run("math.random(-1, 1)", &mut names)).all(|v| (-1.0..1.0).contains(&v)));
        assert!((0..200).map(|_| run("math.die_roll(3, 1, 2)", &mut names)).all(|v| (3.0..6.0).contains(&v)));
        assert_eq!([Steps::read("0.5", &mut names).unwrap().always(), Steps::read("v.a", &mut names).unwrap().always()], [Some(0.5), None]);
        for (wrong, why) in [
            ("query.x = 2", "no variable"),
            ("v.a = 2 v.b", "makes no sense"),
            ("math.random(1)", "not as many"),
            ("loop(3, {v.a = 1;})", "not known"),
            ("v.a =", "ends where"),
            ("q.heightmap(1)", "1 numbers instead of 2"),
            ("q.heightmap(1, 2", "is missing"),
            ("q.is_biome('a", "is missing"),
            ("q.any_tag('a')", "not known"),
            ("v.a ?? { v.a = 1;", "is missing"),
            ("v.a = 1; }", "makes no sense"),
        ] {
            let said = Steps::read(wrong, &mut names).unwrap_err();
            assert!(said.contains(why), "{wrong}: {said}");
        }
    }

    #[test]
    fn what_makes_no_sense_is_told() {
        let why = |text: &str| Formula::read(text).unwrap_err();
        assert!(why("math.sin(").contains("ends where a number should be"));
        assert!(why("math.sin(1").contains("a \")\" is missing"));
        assert!(why("1 2").contains("goes on with \"2\""));
        assert!(why("math.sin(1, 2)").contains("2 numbers instead of 1"));
        assert!(why("math.sinus(1)").contains("math.sinus"));
        assert!(why("q.is_angry * 3").contains("what can be asked is anim_time, life_time"));
        assert!(why("variable.x + 1").contains("no variables"));
        assert!(why("math.random(0, 1)").contains("chance"));
        assert!(why("v.x = 3; return 2;").contains("no variables"));
        assert!(why("q.anim_time; 3").contains("more than one"));
        assert!(why("").contains("ends"));
        assert!(why("ü").contains("where a number should be"));
        assert!(why(&"(".repeat(999)).contains("brackets"));
        assert!(why(&"-".repeat(999)).contains("brackets"));
        assert!(why(&"1+".repeat(999)).contains("longer"));
    }

    #[test]
    fn a_formula_says_what_it_asks_for() {
        let asks = |text: &str| Formula::read(text).unwrap().asks();
        assert_eq!(asks("1 + 2"), [false, false]);
        assert_eq!(asks("math.sin(q.anim_time)"), [true, false]);
        assert_eq!(asks("math.sin(q.anim_time) * q.ground_speed"), [true, true]);
    }
}
