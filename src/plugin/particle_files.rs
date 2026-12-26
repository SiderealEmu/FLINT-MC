//! Particle effects from files (`custom-particle.file`): what Bedrock's resource packs hold as `.particle.json`, and what
//! Snowstorm, a free editor for them, makes.
//!
//! Bedrock clients play such a file by themselves. For Java's the server does it (`java::conn::effects`): from the same
//! formulas it works out what appears when, how it flies and what it looks like, for each player by itself. So chance may
//! have a part in it, and nothing of this is the simulation's.
//!
//! After Mojang's documentation of particles for 1.26, and tried against what Snowstorm shows. What only makes sense where
//! the blocks are known is left to Bedrock's clients: there particles bounce, on Java they fly through.

use super::formula::{Names, Steps};
use crate::skin::image::Image;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Seconds in a tick.
const STEP: f32 = 0.05;
/// The longest a particle lives here, in ticks, and an emitter that says when it ends.
const LONGEST: u32 = 1200;
/// How many appear in one tick at most.
const AT_ONCE: usize = 100;
/// How many pictures one can have in the font for Java, and how large each is.
const MAX_TILES: usize = 32;
const MAX_TILE: u32 = 64;

/// The variables that are there in every file, in the order of their places.
const GIVEN: [&str; 13] = [
    "emitter_age",
    "emitter_lifetime",
    "emitter_random_1",
    "emitter_random_2",
    "emitter_random_3",
    "emitter_random_4",
    "particle_age",
    "particle_lifetime",
    "particle_random_1",
    "particle_random_2",
    "particle_random_3",
    "particle_random_4",
    "entity_scale",
];
const EMITTER_AGE: usize = 0;
const EMITTER_LIFE: usize = 1;
const EMITTER_CHANCE: std::ops::Range<usize> = 2..6;
const AGE: usize = 6;
const LIFE: usize = 7;
const CHANCE: std::ops::Range<usize> = 8..12;
const SCALE: usize = 12;

type Three = [Steps; 3];

/// What stands in such a file, which may have comments in it.
pub fn json(file: &[u8]) -> Result<Json, String> {
    let text = crate::vanilla::bedrock::without_comments(&String::from_utf8_lossy(file));
    serde_json::from_str(&text).map_err(|e| format!("its file is no JSON: {e}"))
}

/// How long an emitter goes on.
#[derive(Clone, Debug, PartialEq)]
enum Lasts {
    Once(Steps),
    /// Again and again: how long, and how long it rests in between.
    Looping(Steps, Steps),
    /// As long as the second is 0, and only while the first is not.
    Asked(Steps, Steps),
}

#[derive(Clone, Debug, PartialEq)]
enum Rate {
    /// So many at the start.
    Instant(Steps),
    /// So many a second, and how many there are at most.
    Steady(Steps, Steps),
}

#[derive(Clone, Debug, PartialEq)]
enum Shape {
    Point,
    Sphere(Steps),
    Box(Three),
    /// How wide it is, and which way it faces.
    Disc(Steps, Three),
}

/// Which way particles set out.
#[derive(Clone, Debug, PartialEq)]
enum Way {
    Out,
    In,
    To(Three),
}

#[derive(Clone, Debug, PartialEq)]
enum Speed {
    One(Steps),
    /// Along each axis, whatever the way.
    Each(Three),
}

#[derive(Clone, Debug, PartialEq)]
enum Colour {
    Mixed(Box<[Steps; 4]>),
    /// Between colours: where, and what they are there.
    Between(Steps, Vec<(f32, [f32; 4])>),
}

/// Where in the picture it is, all in parts of its width and height.
#[derive(Clone, Debug, PartialEq)]
enum Part {
    Still([Steps; 2], [Steps; 2]),
    Film {
        from: [Steps; 2],
        size: [f32; 2],
        step: [f32; 2],
        /// Pictures a second, or none if they fill its life.
        pace: Option<f32>,
        most: Steps,
        again: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Bends {
    Straight(Vec<f32>),
    /// Through all points but the first and the last, which only say how it begins and ends.
    Smooth(Vec<f32>),
    Bezier([f32; 4]),
    /// Where each point is; what it comes to and with which slope on its left, and on its right.
    Chain(Vec<(f32, [f32; 2], [f32; 2])>),
}

/// A curve: a variable that is worked out anew each time.
#[derive(Clone, Debug, PartialEq)]
struct Curve {
    place: usize,
    input: Steps,
    range: Steps,
    bends: Bends,
}

/// How it stands: it looks at the player, it turns to them but stays upright, or it lies on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Facing,
    Upright,
    Flat,
}

/// A file that has been read.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    names: Names,
    begins: Steps,
    each_tick: Steps,
    lasts: Lasts,
    rate: Rate,
    offset: Three,
    shape: Shape,
    surface: bool,
    way: Way,
    speed: Speed,
    spin: [Steps; 2],
    /// What each particle does with its variables each tick.
    particle: Steps,
    life: Steps,
    ends: Steps,
    pull: Three,
    drag: Steps,
    twist: [Steps; 2],
    /// Its place or its angle at any time, if formulas say them.
    path: Option<Three>,
    turns: Option<Steps>,
    size: [Steps; 2],
    part: Part,
    colour: Colour,
    curves: Vec<Curve>,
    pub stands: Stands,
    /// It is as dark as the place where it is.
    pub lit: bool,
    /// The parts of the picture that are ever shown: where each begins and how large it is, in parts of the whole.
    tiles: Vec<[f32; 4]>,
}

type Read<T> = Result<T, String>;

fn hex(text: &str) -> Option<[f32; 4]> {
    let digits = text.strip_prefix('#')?;
    let n = u32::from_str_radix(digits, 16).ok()?;
    let n = match digits.len() {
        6 => n | 0xff << 24,
        8 => n,
        _ => return None,
    };
    Some([16, 8, 0, 24].map(|by| (n >> by & 0xff) as f32 / 255.0))
}

/// Reads the values of one part of a file.
struct Reader<'a> {
    names: Names,
    /// Which part, for what is told if something is wrong.
    what: String,
    of: Option<&'a Map<String, Json>>,
}

impl<'a> Reader<'a> {
    fn part(&mut self, parts: &'a Map<String, Json>, name: &str) -> bool {
        self.of = parts.get(&format!("minecraft:{name}")).and_then(Json::as_object);
        self.what = name.into();
        self.of.is_some()
    }

    fn value(&self, key: &str) -> Option<&'a Json> {
        self.of?.get(key)
    }

    fn read(&mut self, v: &Json, key: &str) -> Read<Steps> {
        match v {
            Json::Number(n) => Ok(Steps::number(n.as_f64().unwrap_or(0.0) as f32)),
            Json::Bool(b) => Ok(Steps::number(*b as u8 as f32)),
            Json::String(s) => {
                Steps::read(s, &mut self.names).map_err(|why| format!("{}: {key}: the formula \"{}\" {why}", self.what, s.chars().take(60).collect::<String>()))
            }
            _ => Err(format!("{}: {key} is neither a number nor a formula", self.what)),
        }
    }

    fn one(&mut self, key: &str, or: f32) -> Read<Steps> {
        self.value(key).map_or(Ok(Steps::number(or)), |v| self.read(v, key))
    }

    fn some<const N: usize>(&mut self, v: &Json, key: &str) -> Read<[Steps; N]> {
        let list = v.as_array().filter(|l| l.len() >= N).ok_or_else(|| format!("{}: {key} is no list of {N}", self.what))?;
        let all: Read<Vec<Steps>> = list.iter().take(N).map(|v| self.read(v, key)).collect();
        all.map(|all| all.try_into().unwrap_or_else(|_| unreachable!("so many were taken")))
    }

    fn many<const N: usize>(&mut self, key: &str, or: [f32; N]) -> Read<[Steps; N]> {
        self.value(key).map_or(Ok(or.map(Steps::number)), |v| self.some(v, key))
    }

    fn flag(&self, key: &str) -> bool {
        self.value(key).and_then(Json::as_bool).unwrap_or(false)
    }

    fn colour(&mut self) -> Read<Colour> {
        let white = Colour::Mixed(Box::new([1.0; 4].map(Steps::number)));
        let plain = |c: [f32; 4]| Colour::Mixed(Box::new(c.map(Steps::number)));
        match self.value("color") {
            None => Ok(white),
            Some(Json::String(s)) => hex(s).map(plain).ok_or_else(|| format!("{}: {s:?} is no colour", self.what)),
            Some(Json::Array(list)) => {
                let mut list = list.clone();
                list.resize(list.len().max(4), Json::from(1));
                self.some(&Json::Array(list), "color").map(|c| Colour::Mixed(Box::new(c)))
            }
            Some(Json::Object(o)) => {
                let at = o.get("interpolant").map_or(Ok(Steps::number(0.0)), |v| self.read(v, "interpolant"))?;
                let shade = |v: &Json| match v {
                    Json::String(s) => hex(s),
                    Json::Array(l) if l.len() >= 3 => Some([0, 1, 2, 3].map(|i| l.get(i).and_then(Json::as_f64).unwrap_or(1.0) as f32)),
                    _ => None,
                };
                let stops: Option<Vec<(f32, [f32; 4])>> = match o.get("gradient") {
                    Some(Json::Array(l)) => {
                        let last = l.len().saturating_sub(1).max(1) as f32;
                        l.iter().enumerate().map(|(i, v)| Some((i as f32 / last, shade(v)?))).collect()
                    }
                    Some(Json::Object(o)) => o.iter().map(|(at, v)| Some((at.trim().parse().ok()?, shade(v)?))).collect(),
                    _ => None,
                };
                let mut stops = stops.filter(|s| !s.is_empty()).ok_or_else(|| format!("{}: its gradient has no colours", self.what))?;
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                Ok(Colour::Between(at, stops))
            }
            Some(_) => Err(format!("{}: color is no colour", self.what)),
        }
    }

    fn picture(&mut self) -> Read<Part> {
        let whole =
            |of: &Map<String, Json>| ["texture_width", "texture_height"].map(|k| of.get(k).and_then(Json::as_f64).filter(|v| *v > 0.0).unwrap_or(1.0) as f32);
        let Some(uv) = self.value("uv").and_then(Json::as_object) else {
            return Ok(Part::Still([0.0; 2].map(Steps::number), [1.0; 2].map(Steps::number)));
        };
        let whole = whole(uv);
        // (Whatever unit the file counts in, here it is the picture's width and height.)
        let mut within = |r: &mut Self, of: &Map<String, Json>, key: &str, or: [f32; 2]| -> Read<[Steps; 2]> {
            let v = of.get(key).map_or(Ok(or.map(Steps::number)), |v| r.some::<2>(v, key))?;
            let [x, y] = v;
            Ok([(x, whole[0]), (y, whole[1])].map(|(v, by)| v.divided(by)))
        };
        let Some(film) = uv.get("flipbook").and_then(Json::as_object) else {
            return Ok(Part::Still(within(self, uv, "uv", [0.0; 2])?, within(self, uv, "uv_size", whole)?));
        };
        let from = within(self, film, "base_UV", [0.0; 2])?;
        let fixed = |key: &str, or: [f32; 2]| {
            let v = film.get(key).and_then(Json::as_array);
            [0, 1].map(|i| v.and_then(|v| v.get(i)).and_then(Json::as_f64).map_or(or[i], |v| v as f32) / whole[i])
        };
        let most = film.get("max_frame").map_or(Ok(Steps::number(1.0)), |v| self.read(v, "max_frame"))?;
        let flag = |key: &str| film.get(key).and_then(Json::as_bool).unwrap_or(false);
        let pace = film.get("frames_per_second").and_then(Json::as_f64).unwrap_or(8.0) as f32;
        Ok(Part::Film {
            from,
            size: fixed("size_UV", whole),
            step: fixed("step_UV", [0.0; 2]),
            pace: (!flag("stretch_to_lifetime")).then_some(pace),
            most,
            again: flag("loop"),
        })
    }

    fn curves(&mut self, all: Option<&'a Json>) -> Read<Vec<Curve>> {
        let mut out = Vec::new();
        for (name, c) in all.and_then(Json::as_object).into_iter().flatten() {
            self.what = format!("the curve {name}");
            self.of = c.as_object();
            let own = name.split_once('.').filter(|(family, _)| ["v", "variable"].contains(family)).map(|(_, own)| own.to_ascii_lowercase());
            let own = own.ok_or_else(|| format!("{} does not begin with \"variable.\"", self.what))?;
            let number = |v: &Json| v.as_f64().map(|v| v as f32);
            let list = |v: Option<&Json>| v.and_then(Json::as_array).and_then(|l| l.iter().map(number).collect::<Option<Vec<f32>>>()).filter(|l| !l.is_empty());
            let nodes = self.value("nodes");
            let bends = match self.value("type").and_then(Json::as_str).unwrap_or("linear") {
                "linear" => list(nodes).map(Bends::Straight),
                "catmull_rom" => list(nodes).map(|l| if l.len() < 4 { Bends::Straight(l) } else { Bends::Smooth(l) }),
                "bezier" => list(nodes).and_then(|l| <[f32; 4]>::try_from(l).ok()).map(Bends::Bezier),
                "bezier_chain" => nodes.and_then(Json::as_object).map(|o| {
                    let mut all: Vec<(f32, [f32; 2], [f32; 2])> = o
                        .iter()
                        .filter_map(|(at, v)| {
                            let get = |key: &str, or: &str| v.get(key).or_else(|| v.get(or)).and_then(number).unwrap_or(0.0);
                            let side = |s: &str| [get(&format!("{s}_value"), "value"), get(&format!("{s}_slope"), "slope")];
                            Some((at.trim().parse().ok()?, side("left"), side("right")))
                        })
                        .collect();
                    all.sort_by(|a, b| a.0.total_cmp(&b.0));
                    Bends::Chain(all)
                }),
                other => return Err(format!("{} is of the type {other}, which is not known", self.what)),
            };
            let bends = bends.ok_or_else(|| format!("{} has no nodes as its type needs them", self.what))?;
            out.push(Curve { place: self.names.place(&own), input: self.one("input", 0.0)?, range: self.one("horizontal_range", 1.0)?, bends });
        }
        Ok(out)
    }
}

impl Bends {
    /// What it comes to at a place from 0 to 1.
    fn at(&self, x: f32) -> f32 {
        let x = if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 };
        let along = |parts: usize| {
            let far = x * parts as f32;
            let i = (far as usize).min(parts.saturating_sub(1));
            (i, far - i as f32)
        };
        match self {
            Bends::Straight(l) if l.len() == 1 => l[0],
            Bends::Straight(l) => {
                let (i, t) = along(l.len() - 1);
                l[i] + (l[i + 1] - l[i]) * t
            }
            Bends::Smooth(l) => {
                let (i, t) = along(l.len() - 3);
                let [a, b, c, d] = [l[i], l[i + 1], l[i + 2], l[i + 3]];
                0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            }
            Bends::Bezier([a, b, c, d]) => {
                let u = 1.0 - x;
                u * u * u * a + 3.0 * u * u * x * b + 3.0 * u * x * x * c + x * x * x * d
            }
            Bends::Chain(l) => {
                let Some(next) = l.iter().position(|p| p.0 > x) else { return l.last().map_or(0.0, |p| p.1[0]) };
                let Some(from) = next.checked_sub(1).map(|i| l[i]) else { return l[next].1[0] };
                let to = l[next];
                let wide = to.0 - from.0;
                let t = (x - from.0) / wide;
                let (a, d) = (from.2[0], to.1[0]);
                let [b, c] = [a + from.2[1] * wide / 3.0, d - to.1[1] * wide / 3.0];
                Bends::Bezier([a, b, c, d]).at(t)
            }
        }
    }
}

impl Effect {
    /// Read a file, and find out which parts of its picture it shows.
    pub fn read(file: &[u8]) -> Read<Effect> {
        let file = json(file)?;
        let effect = file.get("particle_effect").and_then(Json::as_object).ok_or("its file has no \"particle_effect\"")?;
        Effect::parts(effect).map_err(|why| format!("its file: {why}"))
    }

    fn parts(effect: &Map<String, Json>) -> Read<Effect> {
        let nothing = Map::new();
        let parts = effect.get("components").and_then(Json::as_object).unwrap_or(&nothing);
        let mut r = Reader { names: Names::default(), what: String::new(), of: None };
        GIVEN.iter().for_each(|name| {
            r.names.place(name);
        });
        let curves = r.curves(effect.get("curves"))?;

        r.part(parts, "emitter_initialization");
        let (begins, each_tick) = (r.one("creation_expression", 0.0)?, r.one("per_update_expression", 0.0)?);
        let lasts = if r.part(parts, "emitter_lifetime_looping") {
            Lasts::Looping(r.one("active_time", 10.0)?, r.one("sleep_time", 0.0)?)
        } else if r.part(parts, "emitter_lifetime_expression") {
            Lasts::Asked(r.one("activation_expression", 1.0)?, r.one("expiration_expression", 0.0)?)
        } else {
            r.part(parts, "emitter_lifetime_once");
            Lasts::Once(r.one("active_time", 10.0)?)
        };
        let rate = if r.part(parts, "emitter_rate_steady") {
            Rate::Steady(r.one("spawn_rate", 1.0)?, r.one("max_particles", 50.0)?)
        } else if r.part(parts, "emitter_rate_instant") {
            Rate::Instant(r.one("num_particles", 10.0)?)
        } else {
            // (`emitter_rate_manual`: whoever starts it wants one.)
            Rate::Instant(Steps::number(1.0))
        };

        let mut shape = Shape::Point;
        for name in ["sphere", "box", "disc", "custom", "entity_aabb", "point"] {
            if !r.part(parts, &format!("emitter_shape_{name}")) {
                continue;
            }
            shape = match name {
                "sphere" => Shape::Sphere(r.one("radius", 1.0)?),
                "box" => Shape::Box(r.many("half_dimensions", [0.0; 3])?),
                "disc" => {
                    let faces = match r.value("plane_normal").and_then(Json::as_str) {
                        Some("x") => [1.0, 0.0, 0.0].map(Steps::number),
                        Some("y") => [0.0, 1.0, 0.0].map(Steps::number),
                        Some("z") => [0.0, 0.0, 1.0].map(Steps::number),
                        _ => r.many("plane_normal", [0.0, 1.0, 0.0])?,
                    };
                    Shape::Disc(r.one("radius", 1.0)?, faces)
                }
                // (There is no entity: about as large as a player.)
                "entity_aabb" => Shape::Box([0.3, 0.9, 0.3].map(Steps::number)),
                _ => Shape::Point,
            };
            break;
        }
        let offset = r.many("offset", [0.0; 3])?;
        let surface = r.flag("surface_only");
        let way = match r.value("direction") {
            Some(Json::String(s)) if s.eq_ignore_ascii_case("inwards") => Way::In,
            Some(v @ Json::Array(_)) => Way::To(r.some(v, "direction")?),
            _ => Way::Out,
        };

        r.what = "particle_initial_speed".into();
        let speed = match parts.get("minecraft:particle_initial_speed") {
            Some(v @ Json::Array(_)) => Speed::Each(r.some(v, "speed")?),
            Some(v) => Speed::One(r.read(v, "speed")?),
            None => Speed::One(Steps::number(0.0)),
        };
        r.part(parts, "particle_initial_spin");
        let spin = [r.one("rotation", 0.0)?, r.one("rotation_rate", 0.0)?];
        r.part(parts, "particle_initialization");
        let particle = r.one("per_update_expression", 0.0)?;
        r.part(parts, "particle_lifetime_expression");
        let (life, ends) = (r.one("max_lifetime", 1.0)?, r.one("expiration_expression", 0.0)?);
        r.part(parts, "particle_motion_dynamic");
        let (pull, drag) = (r.many("linear_acceleration", [0.0; 3])?, r.one("linear_drag_coefficient", 0.0)?);
        let twist = [r.one("rotation_acceleration", 0.0)?, r.one("rotation_drag_coefficient", 0.0)?];
        r.part(parts, "particle_motion_parametric");
        let path = r.value("relative_position").map(|v| r.some(v, "relative_position")).transpose()?;
        let turns = r.value("rotation").map(|v| r.read(v, "rotation")).transpose()?;

        r.part(parts, "particle_appearance_billboard");
        let size = r.many("size", [0.1; 2])?;
        let stands = match r.value("facing_camera_mode").and_then(Json::as_str).unwrap_or("rotate_xyz") {
            "rotate_y" | "lookat_y" => Stands::Upright,
            "emitter_transform_xz" => Stands::Flat,
            _ => Stands::Facing,
        };
        let part = r.picture()?;
        r.part(parts, "particle_appearance_tinting");
        let colour = r.colour()?;
        let lit = parts.contains_key("minecraft:particle_appearance_lighting");
        let names = r.names;
        let mut effect = Effect {
            names,
            begins,
            each_tick,
            lasts,
            rate,
            offset,
            shape,
            surface,
            way,
            speed,
            spin,
            particle,
            life,
            ends,
            pull,
            drag,
            twist,
            path,
            turns,
            size,
            part,
            colour,
            curves,
            stands,
            lit,
            tiles: Vec::new(),
        };
        effect.tiles = effect.shown();
        Ok(effect)
    }

    /// The parts of the picture its particles show, as some of them tell that appear here. The same each time.
    fn shown(&self) -> Vec<[f32; 4]> {
        let mut rng = fastrand::Rng::with_seed(1);
        let mut all: Vec<[f32; 4]> = Vec::new();
        for _ in 0..64 {
            let mut emitter = Emitter::with(Arc::new(self.clone()), &[], fastrand::Rng::with_seed(rng.u64(..)));
            emitter.vars[EMITTER_AGE] = 0.0;
            let mut one = emitter.particle();
            // (Films go by quickly: one that was seen at 32 moments was seen whole.)
            let life = one.life.max(1);
            for i in 0..32 {
                one.age = life * i / 32;
                one.look_around();
                let tile = one.part();
                if !all.iter().any(|t| same(t, &tile)) && all.len() < MAX_TILES {
                    all.push(tile);
                }
            }
        }
        all.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
        all
    }

    /// Those parts one below the other, each as wide as it is high: what Java's font is made of.
    pub fn column(&self, picture: &Image) -> Image {
        let (w, h) = (picture.w as f32, picture.h as f32);
        let largest = self.tiles.iter().map(|t| (t[2].abs() * w).max(t[3].abs() * h)).fold(1.0, f32::max);
        let side = (largest.ceil() as u32).clamp(1, MAX_TILE);
        let mut out = Image::new(side, side * self.tiles.len() as u32);
        for (n, [x, y, wide, high]) in self.tiles.iter().enumerate() {
            for v in 0..side {
                for u in 0..side {
                    let at =
                        |from: f32, size: f32, i: u32, whole: f32| ((from + size * (i as f32 + 0.5) / side as f32) * whole).floor().rem_euclid(whole) as u32;
                    let from = ((at(*y, *high, v, h) * picture.w + at(*x, *wide, u, w)) * 4) as usize;
                    let to = (((n as u32 * side + v) * side + u) * 4) as usize;
                    out.rgba[to..to + 4].copy_from_slice(&picture.rgba[from..from + 4]);
                }
            }
        }
        out
    }

    /// How large one is and how many there are, about: for players who only see dust instead.
    pub fn about(self: &Arc<Self>) -> (f32, i32) {
        let mut emitter = Emitter::with(self.clone(), &[], fastrand::Rng::with_seed(1));
        let many = emitter.many();
        let [w, h] = emitter.particle().frame().size;
        (w.max(h), many.clamp(1.0, 64.0) as i32)
    }
}

fn same(a: &[f32; 4], b: &[f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

/// An effect that is going on somewhere.
pub struct Emitter {
    effect: Arc<Effect>,
    vars: Vec<f32>,
    rng: fastrand::Rng,
    /// Ticks since it began, and since this round of it did; how long one lasts, and how long it rests then.
    age: u32,
    round: u32,
    active: u32,
    rest: u32,
    /// What of a particle is due.
    owed: f32,
    /// How many of a hundred are shown, where there are too many for a client.
    share: f32,
    /// When each of its particles is gone.
    alive: Vec<u32>,
}

/// One of its particles.
#[derive(Clone, Debug)]
pub struct Particle {
    effect: Arc<Effect>,
    vars: Vec<f32>,
    rng: fastrand::Rng,
    age: u32,
    /// How many ticks it lives.
    life: u32,
    /// Where its emitter is counted from: its offset.
    from: [f32; 3],
    pos: [f32; 3],
    /// A second.
    speed: [f32; 3],
    angle: f32,
    turning: f32,
}

/// What one looks like at some moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// From where the effect was started.
    pub pos: [f32; 3],
    /// How wide and high it is, in blocks, and by how many degrees it is turned.
    pub size: [f32; 2],
    pub angle: f32,
    /// Red, green, blue, and how much of it is there.
    pub colour: [f32; 4],
    /// Which picture of the font.
    pub tile: u32,
}

fn ticks(seconds: f32) -> u32 {
    (seconds / STEP).round().clamp(0.0, LONGEST as f32) as u32
}

fn length(v: [f32; 3]) -> f32 {
    v.iter().map(|v| v * v).sum::<f32>().sqrt()
}

/// As long as 1, or nothing if it is nothing.
fn unit(v: [f32; 3]) -> [f32; 3] {
    let far = length(v);
    if far > 1e-6 { v.map(|v| v / far) } else { [0.0; 3] }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl Emitter {
    /// Start one. `given` are variables from who starts it, by their names without `variable.`. Of more particles than
    /// `most` at the same time only some are shown.
    pub fn new(effect: Arc<Effect>, given: &[(String, f32)], most: f32) -> Emitter {
        let mut e = Emitter::with(effect, given, fastrand::Rng::new());
        e.share = (most / e.many().max(1.0)).min(1.0);
        e
    }

    /// How many there are at the same time, about.
    fn many(&mut self) -> f32 {
        let effect = self.effect.clone();
        let life = self.particle().life as f32 * STEP;
        let mut run = |s: &Steps| s.run(&mut self.vars, &mut self.rng).max(0.0);
        match &effect.rate {
            Rate::Instant(n) => run(n),
            Rate::Steady(rate, most) => (run(rate) * life).min(run(most)),
        }
    }

    fn with(effect: Arc<Effect>, given: &[(String, f32)], mut rng: fastrand::Rng) -> Emitter {
        let mut vars = effect.names.room();
        vars[EMITTER_AGE] = 0.0;
        vars[SCALE] = 1.0;
        EMITTER_CHANCE.for_each(|i| vars[i] = rng.f32());
        for (name, v) in given {
            if let Some(place) = effect.names.find(name) {
                vars[place] = *v;
            }
        }
        effect.begins.run(&mut vars, &mut rng);
        let mut e = Emitter { effect, vars, rng, age: 0, round: 0, active: 0, rest: 0, owed: 0.0, share: 1.0, alive: Vec::new() };
        e.begin_round();
        e
    }

    fn begin_round(&mut self) {
        let effect = self.effect.clone();
        let mut seconds = |s: &Steps| s.run(&mut self.vars, &mut self.rng);
        let (active, rest) = match &effect.lasts {
            Lasts::Once(active) => (seconds(active), 0.0),
            Lasts::Looping(active, rest) => (seconds(active), seconds(rest)),
            Lasts::Asked(..) => (f32::MAX, 0.0),
        };
        self.vars[EMITTER_LIFE] = if active == f32::MAX { 0.0 } else { active };
        (self.round, self.active, self.rest) = (0, ticks(active).max(1), ticks(rest));
        EMITTER_CHANCE.for_each(|i| self.vars[i] = self.rng.f32());
    }

    /// What appears in the next tick; None once nothing comes any more.
    pub fn go(&mut self) -> Option<Vec<Particle>> {
        let effect = self.effect.clone();
        if self.round >= self.active + self.rest {
            if !matches!(effect.lasts, Lasts::Looping(..)) {
                return None;
            }
            self.begin_round();
        }
        self.vars[EMITTER_AGE] = self.round as f32 * STEP;
        curve(&effect, &mut self.vars, &mut self.rng);
        effect.each_tick.run(&mut self.vars, &mut self.rng);
        let mut run = |s: &Steps| s.run(&mut self.vars, &mut self.rng);
        let mut active = self.round < self.active;
        if let Lasts::Asked(begins, ends) = &effect.lasts {
            if self.age >= LONGEST || self.age > 0 && run(ends) != 0.0 {
                return None;
            }
            active = run(begins) != 0.0;
        }
        self.alive.retain(|gone| *gone > self.age);
        let due = match &effect.rate {
            Rate::Instant(n) if self.round == 0 => run(n).max(0.0) as usize,
            Rate::Instant(_) => 0,
            Rate::Steady(rate, most) if active => {
                self.owed += (run(rate).max(0.0) * STEP).min(AT_ONCE as f32);
                // (The first one comes at once.)
                let due = if self.age == 0 { self.owed.ceil() } else { self.owed.floor() };
                self.owed -= due;
                (due as usize).min((run(most).max(0.0) as usize).saturating_sub(self.alive.len()))
            }
            Rate::Steady(..) => 0,
        };
        let mut out: Vec<Particle> = (0..due.min(AT_ONCE)).map(|_| self.particle()).collect();
        self.alive.extend(out.iter().map(|p| self.age + p.life));
        if self.share < 1.0 {
            out.retain(|_| self.rng.f32() < self.share);
        }
        self.age += 1;
        self.round += 1;
        Some(out)
    }

    fn particle(&mut self) -> Particle {
        let effect = self.effect.clone();
        let mut vars = self.vars.clone();
        CHANCE.for_each(|i| vars[i] = self.rng.f32());
        vars[AGE] = 0.0;
        let rng = &mut self.rng;
        let life = effect.life.run(&mut vars, rng).max(0.0);
        vars[LIFE] = life;
        curve(&effect, &mut vars, rng);
        let mut three = |s: &Three| [0, 1, 2].map(|i| s[i].run(&mut vars, rng));
        let from = three(&effect.offset);
        let (place, by_shape) = match &effect.shape {
            Shape::Point => ([0.0; 3], true),
            Shape::Box(half) => {
                let half = three(half);
                (half, false)
            }
            Shape::Sphere(_) => ([0.0; 3], false),
            Shape::Disc(_, faces) => (three(faces), false),
        };
        // Any way at all, as likely as any other.
        let any = |rng: &mut fastrand::Rng| {
            let (up, round) = (rng.f32() * 2.0 - 1.0, rng.f32() * std::f32::consts::TAU);
            let wide = (1.0 - up * up).max(0.0).sqrt();
            [wide * round.cos(), up, wide * round.sin()]
        };
        let at = match &effect.shape {
            Shape::Point => [0.0; 3],
            Shape::Sphere(radius) => {
                let radius = radius.run(&mut vars, rng);
                let far = if effect.surface { 1.0 } else { rng.f32().cbrt() };
                any(rng).map(|v| v * far * radius)
            }
            Shape::Box(_) => {
                let mut at = place.map(|half| (rng.f32() * 2.0 - 1.0) * half);
                if effect.surface {
                    // One of its sides, a larger one more often.
                    let [x, y, z] = place;
                    let sides = [y * z, x * z, x * y];
                    let mut pick = rng.f32() * sides.iter().sum::<f32>();
                    let axis = sides.iter().position(|s| {
                        pick -= s;
                        pick <= 0.0
                    });
                    let axis = axis.unwrap_or(0);
                    at[axis] = if rng.bool() { place[axis] } else { -place[axis] };
                }
                at
            }
            Shape::Disc(radius, _) => {
                let radius = radius.run(&mut vars, rng);
                let faces = unit(place);
                let aside = unit(cross(faces, if faces[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
                let other = cross(faces, aside);
                let (round, far) = (rng.f32() * std::f32::consts::TAU, if effect.surface { 1.0 } else { rng.f32().sqrt() });
                [0, 1, 2].map(|i| (aside[i] * round.cos() + other[i] * round.sin()) * far * radius)
            }
        };
        let way = match &effect.way {
            Way::Out | Way::In => {
                let out = if by_shape || length(at) < 1e-6 { any(rng) } else { unit(at) };
                if effect.way == Way::In { out.map(|v| -v) } else { out }
            }
            Way::To(to) => unit([0, 1, 2].map(|i| to[i].run(&mut vars, rng))),
        };
        let speed = match &effect.speed {
            Speed::One(s) => {
                let s = s.run(&mut vars, rng);
                way.map(|v| v * s)
            }
            Speed::Each(s) => [0, 1, 2].map(|i| s[i].run(&mut vars, rng)),
        };
        let [angle, turning] = [0, 1].map(|i| effect.spin[i].run(&mut vars, rng));
        let rng = fastrand::Rng::with_seed(rng.u64(..));
        let pos = [0, 1, 2].map(|i| from[i] + at[i]);
        let mut p = Particle { effect, vars, rng, age: 0, life: ticks(life), from, pos, speed, angle, turning };
        p.look_around();
        p
    }
}

/// Work the curves out.
fn curve(effect: &Effect, vars: &mut [f32], rng: &mut fastrand::Rng) {
    for c in &effect.curves {
        let (x, range) = (c.input.run(vars, rng), c.range.run(vars, rng));
        vars[c.place] = c.bends.at(if range == 0.0 { 0.0 } else { x / range });
    }
}

impl Particle {
    pub fn life(&self) -> u32 {
        self.life
    }

    fn run(&mut self, s: &Steps) -> f32 {
        s.run(&mut self.vars, &mut self.rng)
    }

    /// Bring its variables up to its age, and what only goes by them.
    fn look_around(&mut self) {
        let effect = self.effect.clone();
        self.vars[AGE] = self.age as f32 * STEP;
        curve(&effect, &mut self.vars, &mut self.rng);
        self.run(&effect.particle);
        if let Some(path) = &effect.path {
            self.pos = [0, 1, 2].map(|i| self.from[i] + self.run(&path[i]));
        }
        if let Some(turns) = &effect.turns {
            self.angle = self.run(turns);
        }
        if self.age > 0 && self.run(&effect.ends) != 0.0 {
            self.life = self.age;
        }
    }

    /// A tick later.
    fn go(&mut self) {
        let effect = self.effect.clone();
        self.age += 1;
        if effect.path.is_none() {
            let drag = self.run(&effect.drag);
            for i in 0..3 {
                let pull = self.run(&effect.pull[i]);
                // (What the air takes in a tick is at most all.)
                self.speed[i] = (self.speed[i] + pull * STEP) * (1.0 - (drag * STEP).clamp(-1.0, 1.0));
                self.pos[i] += self.speed[i] * STEP;
            }
        }
        if effect.turns.is_none() {
            let [more, drag] = [0, 1].map(|i| self.run(&effect.twist[i]));
            self.turning = (self.turning + more * STEP) * (1.0 - (drag * STEP).clamp(-1.0, 1.0));
            self.angle += self.turning * STEP;
        }
        self.look_around();
    }

    /// The part of the picture it shows.
    fn part(&mut self) -> [f32; 4] {
        let effect = self.effect.clone();
        match &effect.part {
            Part::Still(from, size) => {
                let [x, y] = [0, 1].map(|i| self.run(&from[i]));
                let [w, h] = [0, 1].map(|i| self.run(&size[i]));
                [x, y, w, h]
            }
            Part::Film { from, size, step, pace, most, again } => {
                let most = self.run(most).floor().max(1.0);
                let n = match pace {
                    Some(pace) => (self.age as f32 * STEP * pace).floor(),
                    None => (self.age as f32 / self.life.max(1) as f32 * most).floor(),
                };
                let n = if *again && pace.is_some() { n % most } else { n.min(most - 1.0) };
                let [x, y] = [0, 1].map(|i| self.run(&from[i]) + step[i] * n);
                [x, y, size[0], size[1]]
            }
        }
    }

    /// What it looks like now.
    fn frame(&mut self) -> Frame {
        let effect = self.effect.clone();
        // (Half as wide as it is seen.)
        let size = [0, 1].map(|i| (self.run(&effect.size[i]) * 2.0).clamp(0.0, 64.0));
        let colour = match &effect.colour {
            Colour::Mixed(c) => [0, 1, 2, 3].map(|i| self.run(&c[i])),
            Colour::Between(at, stops) => {
                let at = self.run(at);
                match stops.iter().position(|s| s.0 > at) {
                    Some(0) => stops[0].1,
                    None => stops[stops.len() - 1].1,
                    Some(n) => {
                        let ((a, from), (b, to)) = (stops[n - 1], stops[n]);
                        [0, 1, 2, 3].map(|i| from[i] + (to[i] - from[i]) * (at - a) / (b - a))
                    }
                }
            }
        };
        let part = self.part();
        let off = |t: &[f32; 4]| t.iter().zip(&part).map(|(a, b)| (a - b).abs()).sum::<f32>();
        let tile = effect.tiles.iter().enumerate().min_by(|a, b| off(a.1).total_cmp(&off(b.1))).map_or(0, |(i, _)| i);
        Frame { pos: self.pos, size, angle: self.angle, colour: colour.map(|v| v.clamp(0.0, 1.0)), tile: tile as u32 }
    }

    /// Its whole life, tick by tick, and one more: how it is as it goes.
    pub fn film(mut self) -> Vec<Frame> {
        let mut all = vec![self.frame()];
        while self.age < self.life {
            self.go();
            all.push(self.frame());
        }
        all
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json as j;

    /// A file with these parts.
    pub fn file(parts: Json, curves: Json) -> Vec<u8> {
        let all = j!({
            "format_version": "1.10.0",
            "particle_effect": {
                "description": { "identifier": "test:effect", "basic_render_parameters": { "material": "particles_blend", "texture": "textures/particle/particles" } },
                "curves": curves,
                "components": parts,
            },
        });
        serde_json::to_vec(&all).unwrap()
    }

    fn effect(parts: Json, curves: Json) -> Arc<Effect> {
        Arc::new(Effect::read(&file(parts, curves)).unwrap())
    }

    /// What appears in each of the first ticks.
    fn come(effect: &Arc<Effect>, ticks: usize) -> Vec<Option<usize>> {
        let mut e = Emitter::new(effect.clone(), &[], 1000.0);
        (0..ticks).map(|_| e.go().map(|l| l.len())).collect()
    }

    fn one(effect: &Arc<Effect>) -> Particle {
        Emitter::new(effect.clone(), &[], 1000.0).go().unwrap().remove(0)
    }

    #[test]
    fn they_come_when_the_file_says() {
        let once = effect(j!({ "minecraft:emitter_rate_instant": { "num_particles": 5 }, "minecraft:emitter_lifetime_once": { "active_time": 0.1 } }), j!({}));
        assert_eq!(come(&once, 4), [Some(5), Some(0), None, None]);
        let steady = j!({ "spawn_rate": 10, "max_particles": 3 });
        let looping = effect(
            j!({ "minecraft:emitter_rate_steady": steady, "minecraft:emitter_lifetime_looping": { "active_time": 0.2, "sleep_time": 0.1 }, "minecraft:particle_lifetime_expression": { "max_lifetime": 10 } }),
            j!({}),
        );
        // One each second tick, never more than three, and nothing while it rests.
        assert_eq!(come(&looping, 12), [1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0].map(Some));
        let asked = effect(
            j!({ "minecraft:emitter_rate_steady": { "spawn_rate": 20 }, "minecraft:emitter_lifetime_expression": { "activation_expression": "v.emitter_age > 0.1", "expiration_expression": "v.emitter_age > 0.25" } }),
            j!({}),
        );
        assert_eq!(come(&asked, 8), [Some(0), Some(0), Some(0), Some(1), Some(1), Some(1), None, None]);
        assert_eq!(come(&effect(j!({ "minecraft:emitter_rate_manual": {} }), j!({})), 2), [Some(1), Some(0)]);
        // A client that has room for ten sees about ten of a hundred.
        let many = effect(j!({ "minecraft:emitter_rate_instant": { "num_particles": 100 } }), j!({}));
        let shown = (0..50).map(|_| Emitter::new(many.clone(), &[], 10.0).go().unwrap().len()).sum::<usize>();
        assert!((350..650).contains(&shown), "{shown}");
    }

    #[test]
    fn they_fly_as_the_file_says() {
        let fall = effect(
            j!({
                "minecraft:emitter_shape_point": { "offset": [0, 1, 0], "direction": [2, 0, 0] },
                "minecraft:particle_initial_speed": 4,
                "minecraft:particle_lifetime_expression": { "max_lifetime": 1 },
                "minecraft:particle_motion_dynamic": { "linear_acceleration": [0, -10, 0] },
            }),
            j!({}),
        );
        let film = one(&fall).film();
        assert_eq!(film.len(), 21);
        assert_eq!(film[0].pos, [0.0, 1.0, 0.0]);
        let end = film[20].pos;
        assert!((end[0] - 4.0).abs() < 0.01 && (end[1] - (1.0 - 5.0)).abs() < 0.3 && end[2] == 0.0, "{end:?}");
        // Round and round, by a formula.
        let round = effect(
            j!({
                "minecraft:particle_motion_parametric": { "relative_position": ["math.cos(v.particle_age * 360)", 0, "math.sin(v.particle_age * 360)"], "rotation": "v.particle_age * 90" },
                "minecraft:particle_lifetime_expression": { "max_lifetime": 1 },
            }),
            j!({}),
        );
        let film = one(&round).film();
        assert!((film[5].pos[2] - 1.0).abs() < 0.001 && (film[10].pos[0] + 1.0).abs() < 0.001 && (film[10].angle - 45.0).abs() < 0.001);
        // Out of a ball, a box and a disc, each where it should be.
        let shape = |name: &str, of: Json| effect(j!({ format!("minecraft:emitter_shape_{name}"): of, "minecraft:particle_initial_speed": 1 }), j!({}));
        let ball = shape("sphere", j!({ "radius": 2, "surface_only": true, "direction": "inwards" }));
        let cube = shape("box", j!({ "half_dimensions": [1, 2, 3], "surface_only": true }));
        let disc = shape("disc", j!({ "radius": 2, "plane_normal": "x" }));
        for _ in 0..200 {
            let p = one(&ball);
            assert!((length(p.pos) - 2.0).abs() < 0.001 && (length(p.speed) - 1.0).abs() < 0.001);
            assert!((0..3).map(|i| p.pos[i] * p.speed[i]).sum::<f32>() < -1.99);
            let at = one(&cube).pos;
            assert!([1.0, 2.0, 3.0].iter().zip(at).any(|(half, v)| (v.abs() - half).abs() < 0.001) && at[0].abs() <= 1.001, "{at:?}");
            let at = one(&disc).pos;
            assert!(at[0].abs() < 0.001 && length(at) <= 2.001, "{at:?}");
        }
    }

    #[test]
    fn they_look_as_the_file_says() {
        let parts = j!({
            "minecraft:particle_lifetime_expression": { "max_lifetime": "v.long" },
            "minecraft:emitter_initialization": { "creation_expression": "v.long = v.given ?? 1;" },
            "minecraft:particle_appearance_billboard": {
                "size": ["v.grow", 0.5], "facing_camera_mode": "rotate_y",
                "uv": { "texture_width": 32, "texture_height": 16, "flipbook": { "base_UV": [0, 8], "size_UV": [8, 8], "step_UV": [8, 0], "max_frame": 4, "stretch_to_lifetime": true } },
            },
            "minecraft:particle_appearance_tinting": { "color": { "interpolant": "v.particle_age / v.particle_lifetime", "gradient": { "0.0": "#FFFF0000", "1.0": "#000000FF" } } },
            "minecraft:particle_appearance_lighting": {},
        });
        let e = effect(
            parts,
            j!({ "variable.grow": { "type": "linear", "nodes": [0, 1, 0], "input": "v.particle_age", "horizontal_range": "v.particle_lifetime" } }),
        );
        assert!(e.lit && e.stands == Stands::Upright);
        let film = one(&e).film();
        assert_eq!((film.len(), film[0].size, film[10].size, film[5].size), (21, [0.0, 1.0], [2.0, 1.0], [1.0, 1.0]));
        assert_eq!((film[0].colour, film[20].colour), ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0]));
        assert_eq!([0, 4, 5, 11, 15, 20].map(|i| film[i].tile), [0, 0, 1, 2, 3, 3]);
        // The four pictures of the lower row, one below the other.
        let mut picture = Image::new(32, 16);
        for (i, px) in picture.rgba.chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&[(i % 32 / 8 + i / 32 / 8 * 4) as u8, 0, 0, 255]);
        }
        let column = e.column(&picture);
        assert_eq!((column.w, column.h), (8, 32));
        assert_eq!([0, 9, 18, 31].map(|y| column.get(3, y)[0]), [4, 5, 6, 7]);
        // Who starts it can say more.
        let film = Emitter::new(e, &[("given".into(), 0.5)], 1000.0).go().unwrap().remove(0).film();
        assert_eq!(film.len(), 11);
    }

    #[test]
    fn a_picture_by_chance_is_one_of_those_in_the_pack() {
        let e = effect(
            j!({ "minecraft:particle_appearance_billboard": { "size": [0.1, 0.1], "uv": { "texture_width": 4, "texture_height": 1, "uv": ["math.floor(v.particle_random_1 * 4)", 0], "uv_size": [1, 1] } } }),
            j!({}),
        );
        assert_eq!(e.tiles.len(), 4);
        let seen: std::collections::BTreeSet<u32> = (0..100).flat_map(|_| one(&e).film()).map(|f| f.tile).collect();
        assert_eq!(seen.len(), 4);
        assert_eq!(effect(j!({}), j!({})).tiles, [[0.0, 0.0, 1.0, 1.0]]);
    }

    #[test]
    fn curves_go_through_their_points() {
        let near = |b: &Bends, at: f32, v: f32| assert!((b.at(at) - v).abs() < 0.001, "{b:?} is {} at {at}", b.at(at));
        let straight = Bends::Straight(vec![1.0, 3.0, 2.0]);
        [(0.0, 1.0), (0.25, 2.0), (0.5, 3.0), (1.0, 2.0), (2.0, 2.0), (-1.0, 1.0), (f32::NAN, 1.0)].iter().for_each(|(at, v)| near(&straight, *at, *v));
        let smooth = Bends::Smooth(vec![0.0, 1.0, 2.0, 5.0, 0.0]);
        [(0.0, 1.0), (0.5, 2.0), (1.0, 5.0)].iter().for_each(|(at, v)| near(&smooth, *at, *v));
        let bezier = Bends::Bezier([0.0, 1.0, 1.0, 0.0]);
        [(0.0, 0.0), (0.5, 0.75), (1.0, 0.0)].iter().for_each(|(at, v)| near(&bezier, *at, *v));
        let chain = Bends::Chain(vec![(0.0, [0.0, 0.0], [2.0, 0.0]), (0.5, [4.0, 0.0], [6.0, 0.0]), (1.0, [8.0, 0.0], [0.0, 0.0])]);
        [(0.0, 2.0), (0.25, 3.0), (0.5, 6.0), (0.75, 7.0), (1.0, 8.0)].iter().for_each(|(at, v)| near(&chain, *at, *v));
    }

    #[test]
    fn what_is_wrong_is_told() {
        for (parts, curves, why) in [
            (j!({ "minecraft:particle_initial_speed": "math.nope(1)" }), j!({}), "particle_initial_speed: speed: the formula \"math.nope(1)\" has"),
            (j!({ "minecraft:emitter_shape_point": { "offset": [1] } }), j!({}), "emitter_shape_point: offset is no list of 3"),
            (j!({ "minecraft:particle_appearance_tinting": { "color": "red" } }), j!({}), "no colour"),
            (j!({}), j!({ "size": {} }), "does not begin with"),
            (j!({}), j!({ "variable.a": { "type": "wild", "nodes": [1] } }), "not known"),
            (j!({}), j!({ "variable.a": { "type": "bezier", "nodes": [1] } }), "no nodes"),
        ] {
            let said = Effect::read(&file(parts, curves)).unwrap_err();
            assert!(said.contains(why), "{said}");
        }
        assert!(Effect::read(b"{").unwrap_err().contains("no JSON") && Effect::read(b"{}").unwrap_err().contains("particle_effect"));
    }
}
