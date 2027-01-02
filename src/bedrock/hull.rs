//! Whole pieces of a moving structure as one entity, for Bedrock clients that have the pack with
//! what plugins add. A block of a structure is a creature to these clients (`held`), with six
//! animations to work out on each frame, and a ship has hundreds: two in a sea battle made an
//! Xbox lag. Here a plate of the same block (`decor::plates`), up to six by six, is one entity
//! of Flint's own that is itself what is seen, with a single short script. So is a plate of slabs, and
//! a row of stairs, fences or chains.
//!
//! The entity stands in the middle of its plate. Which form it has, which block it is made of and
//! which way that lies are properties of the entity; how it is turned are the same three numbers
//! that lead the foxes, which an Xbox was seen to follow. The outer bone lies on its side, so that a
//! ship's heading is a turn about the last of Bedrock's axes: about the middle one, a ship that
//! heads east and rolls would have no one way to write her turn.
//!
//! Only plain cubes with one picture round their sides and one at both ends can be drawn so
//! (`src/assets/hull_cubes.txt` lists the game's own, by `tools/gen_hull_cubes.py`), and what the game
//! makes of these. The pictures are those the client has for its blocks (but for the chain's). Nobody can stand on such an entity or hit it: for that,
//! each block near the player still has a fox, unseen and with nothing in its mouth
//! (`mobs::under`).

use super::display::{M3, from_quat, mul, rot_x, rot_y};
use super::held::{FINE, FOLLOW, LED, add, angles, apply, close, num, rot_z, transpose};
use crate::data::behavior;
use crate::data::blocks::registry;
use crate::game::mob::decor::plates::{Along, MOST};
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;
use crate::plugin::content::{self, Block};
use crate::plugin::models::Face;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The entity type, and its number in the list of types.
pub const ACTOR: &str = "flint:hull";
pub const RID: i32 = super::hand::LOOK_RID - 1;

/// Its properties, sorted by name as the client has them: which way the block lies (`Cube::lie`),
/// which one it is (`Looks::all`) and the plate's form (`FORMS`).
const PROPERTIES: [&str; 3] = ["flint:axis", "flint:look", "flint:shape"];
/// The most different blocks there are. (Each has its pictures in the entity's list.)
const MOST_LOOKS: usize = 512;
/// A chain's picture. Bedrock has no picture of the same layout as Java's, so this is one of Flint's own.
const CHAIN: &str = "textures/flint/hull_chain";

/// The paths of a block's pictures, on its sides and at its ends.
type Pictures = [String; 2];

/// How a plate is drawn, by its pictures: a client has a render controller for each, in this order, and every
/// one that it uses is one more thing to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    /// The same picture on all sides: at once.
    Same,
    /// The sides, and then the ends.
    Two,
    /// A picture with holes, seen from both sides.
    Holes,
}

struct Looks {
    /// Sorted by `Way`.
    all: Vec<Pictures>,
    /// The game's own blocks and those of plugins, the latter with each way they are drawn.
    game: HashMap<&'static str, u16>,
    own: HashMap<(String, usize), u16>,
}

impl Looks {
    fn of(blocks: &[Block]) -> Looks {
        let (mut all, mut known) = (Vec::new(), HashMap::new());
        let mut number = |pictures: Pictures| {
            let new = all.len();
            let n = *known.entry(pictures.clone()).or_insert(new);
            if n == new && new < MOST_LOOKS {
                all.push(pictures);
            }
            (n < MOST_LOOKS).then_some(n as u16)
        };
        let game = include_str!("../assets/hull_cubes.txt").lines().filter_map(|line| {
            let mut words = line.split(' ');
            let (name, side) = (words.next()?, words.next()?);
            // (What light goes through is not drawn by these: glass, ice.)
            if !behavior::solid_render(registry().block(name)?.default) {
                return None;
            }
            let path = |picture: &str| Some(format!("textures/{}", crate::plugin::repaint::same_on_bedrock(&format!("block/{picture}"))?));
            Some((name, number([path(side)?, path(words.next().unwrap_or(side))?])?))
        });
        let mut game: HashMap<&'static str, u16> = game.collect();
        for name in registry().blocks.iter().map(|b| b.name) {
            let look = match Kind::named(name) {
                Kind::Full => None,
                Kind::Chain => number([CHAIN, CHAIN].map(String::from)),
                _ => cut_from(name).and_then(|from| game.get(from).copied()),
            };
            game.extend(look.map(|look| (name, look)));
        }
        let ways = blocks.iter().flat_map(|b| (0..b.drawn.len()).map(move |way| (b, way)));
        let mut own: HashMap<(String, usize), u16> = ways.filter_map(|(b, way)| Some(((b.id.clone(), way), number(b.plain_cube(way)?)?))).collect();
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|&n| Way::of(&all[n]));
        let mut now = vec![0; all.len()];
        order.iter().enumerate().for_each(|(new, &old)| now[old] = new as u16);
        game.values_mut().chain(own.values_mut()).for_each(|n| *n = now[*n as usize]);
        Looks { all: order.into_iter().map(|n| std::mem::take(&mut all[n])).collect(), game, own }
    }

    /// Which of them are drawn this way.
    fn range(&self, way: Way) -> std::ops::Range<usize> {
        let before = |way: Way| self.all.iter().filter(|p| Way::of(p) < way).count();
        before(way)..before(way) + self.all.iter().filter(|p| Way::of(p) == way).count()
    }
}

impl Way {
    fn of([sides, ends]: &Pictures) -> Way {
        match sides == ends {
            true if sides == CHAIN => Way::Holes,
            true => Way::Same,
            false => Way::Two,
        }
    }
}

fn looks() -> &'static Looks {
    static T: OnceLock<Looks> = OnceLock::new();
    T.get_or_init(|| Looks::of(content::get().map_or(&[], |c| &c.blocks)))
}

/// What a block is that can be drawn together with others.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Full,
    Slab,
    Stairs,
    Fence,
    Chain,
}

impl Kind {
    fn named(name: &str) -> Kind {
        match name {
            _ if name.ends_with("_slab") => Kind::Slab,
            _ if name.ends_with("_stairs") => Kind::Stairs,
            // (This one has a picture of its own.)
            _ if name.ends_with("_fence") && name != "bamboo_fence" => Kind::Fence,
            "iron_chain" => Kind::Chain,
            _ => Kind::Full,
        }
    }
}

/// The block whose pictures a slab, stairs or a fence has.
fn cut_from(name: &str) -> Option<&'static str> {
    // (Its sides are not those of the block.)
    let (stem, _) = name.rsplit_once('_').filter(|_| name != "smooth_stone_slab")?;
    ["", "s", "_planks", "_block"].iter().find_map(|end| registry().block(&format!("{stem}{end}"))).map(|b| b.name)
}

/// A block that can be drawn together with others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cube {
    look: u16,
    /// How it is turned (`lies`).
    lie: u8,
    kind: Kind,
}

/// How a block is drawn as a part of a plate, if it can be.
pub fn cube(state: u16) -> Option<Cube> {
    let (reg, looks) = (registry(), looks());
    let block = reg.block_of(state);
    let prop = |name: &str| reg.prop(state, name);
    let axis = match prop("axis") {
        Some("x") => 1,
        Some("z") => 2,
        _ => 0,
    };
    if reg.is_custom(state) {
        let own = content::get()?.block(block.name)?;
        let look = *looks.own.get(&(own.id.clone(), own.way_drawn((state - block.base) as usize)))?;
        return Some(Cube { look, lie: axis, kind: Kind::Full });
    }
    let (look, mut kind) = (*looks.game.get(block.name)?, Kind::named(block.name));
    let lie = match kind {
        Kind::Slab => match prop("type")? {
            "top" => OVER,
            kept => {
                if kept == "double" {
                    kind = Kind::Full;
                }
                0
            }
        },
        // (Corners are drawn by themselves.)
        Kind::Stairs if prop("shape") != Some("straight") => return None,
        Kind::Stairs => {
            let round = ["north", "east", "south", "west"].iter().position(|f| prop("facing") == Some(f))? as u8;
            match (prop("half"), round) {
                (Some("top"), _) => OVER + round,
                (_, 0) => 0,
                _ => ROUND + round,
            }
        }
        _ => axis,
    };
    Some(Cube { look, lie, kind })
}

/// The sides a fence is joined to something on, as bits: 1 west, 2 east, 4 north, 8 south.
pub fn links(state: u16) -> u8 {
    let on = |name: &str| (registry().prop(state, name) == Some("true")) as u8;
    on("west") | on("east") << 1 | on("north") << 2 | on("south") << 3
}

/// Which others a block can be drawn together with: those of the same first number, along these axes.
pub fn alike(state: u16) -> Option<(u16, Along)> {
    let (cube, reg) = (cube(state)?, registry());
    let state = reg.with_prop(state, "waterlogged", "false");
    Some(match cube.kind {
        Kind::Full => (state, Along::Any),
        Kind::Slab => (state, Along::Level),
        Kind::Chain => (state, Along::Line([1, 0, 2][cube.lie as usize])),
        Kind::Stairs => (state, Along::Line(if apply(&lies(cube.lie), [1.0, 0.0, 0.0])[0].abs() > 0.5 { 0 } else { 2 })),
        // One that is joined to nothing is a post, which goes on up and down. Corners are drawn by themselves.
        Kind::Fence => {
            let plain = ["north", "east", "south", "west"].iter().fold(state, |s, side| reg.with_prop(s, side, "false"));
            match links(state) {
                0 => (plain, Along::Line(1)),
                1..=3 => (reg.with_prop(plain, "east", "true"), Along::Line(0)),
                4 | 8 | 12 => (reg.with_prop(plain, "south", "true"), Along::Line(2)),
                _ => return None,
            }
        }
    })
}

/// What a plate looks like, before it is turned: `lies` turns it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    /// Cubes: how far it goes along x, y and z. One of the three is 1.
    Plate([u8; 3]),
    /// Slabs, so far along x and z.
    Slabs([u8; 2]),
    /// So many stairs along x, which go up to the north.
    Stairs(u8),
    /// So many fences along x, and whether they are joined to something at the lower and at the higher end.
    Fences(u8, bool, bool),
    /// Fences on top of each other, joined to nothing.
    Posts(u8),
    /// So many chains along y.
    Chains(u8),
}

fn forms() -> impl Iterator<Item = Form> {
    let all = || 1..=MOST as u8;
    let plates = all().flat_map(move |x| all().flat_map(move |y| all().map(move |z| [x, y, z]))).filter(|f| f.contains(&1));
    let slabs = all().flat_map(move |x| all().map(move |z| Form::Slabs([x, z])));
    let fences = all().flat_map(|n| (0..4).map(move |ends| Form::Fences(n, ends & 1 != 0, ends & 2 != 0)));
    plates.map(Form::Plate).chain(slabs).chain(all().map(Form::Stairs)).chain(fences).chain(all().map(Form::Posts)).chain(all().map(Form::Chains))
}

impl Form {
    /// How many blocks it goes along each axis.
    fn size(self) -> [u8; 3] {
        match self {
            Form::Plate(size) => size,
            Form::Slabs([x, z]) => [x, 1, z],
            Form::Stairs(n) | Form::Fences(n, ..) => [n, 1, 1],
            Form::Posts(n) | Form::Chains(n) => [1, n, 1],
        }
    }
}

/// `Cube::lie` of what is turned to the east (so far on for each quarter), and of what is upside down.
const ROUND: u8 = 2;
const OVER: u8 = 6;
const LIES: u8 = 10;

/// How a block that lies one way is turned from one that stands and faces north: 1 and 2 lie along x and z, 3 to 5
/// face east, south and west, and from 6 on they are upside down and face all four.
fn lies(lie: u8) -> M3 {
    let round = |n: u8| rot_y([0.0, -90.0, 180.0, 90.0][n as usize % 4]);
    match lie {
        1 => mul(&rot_y(-90.0), &rot_x(-90.0)),
        2 => rot_x(-90.0),
        OVER.. => mul(&round(lie - OVER), &rot_z(180.0)),
        3.. => round(lie - ROUND),
        _ => rot_x(0.0),
    }
}

/// How the outer bone lies.
fn outer() -> M3 {
    rot_x(-90.0)
}

/// What a client is told of one plate.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    properties: [i32; 3],
    /// The angles of the bone that turns, and the numbers that say so.
    angles: [f64; 3],
    numbers: [i32; 3],
    /// Where the middle of the plate is.
    pub at: [f64; 3],
}

impl Told {
    /// A plate of this block that goes `size` along the structure's axes. The middle of the
    /// bottom of its lowest corner's block is at `pos`, and the structure is turned by `turn`. `ends`: what a row
    /// of fences is joined to beyond its ends (as `links` has it).
    pub fn new(state: u16, size: [u8; 3], ends: u8, pos: [f64; 3], turn: [f32; 4], last: Option<&Told>) -> Option<Told> {
        let (mut cube, turn) = (cube(state)?, from_quat(turn));
        let middle = size.map(|n| (n as f64 - 1.0) / 2.0);
        let at = add(add(pos, [0.0, 0.5, 0.0]), apply(&turn, middle));
        // (As the block has it, which lies in the structure.)
        let along_z = size[2] > 1 || size[0] == 1 && ends & 3 == 0;
        if cube.kind == Kind::Fence && along_z {
            // (Its x is then the structure's z.)
            cube.lie = ROUND + 1;
        }
        let own = apply(&transpose(&lies(cube.lie)), size.map(f64::from)).map(|v| v.abs().round() as u8);
        let form = match cube.kind {
            Kind::Full => Form::Plate(own),
            Kind::Slab => Form::Slabs([own[0], own[2]]),
            Kind::Stairs => Form::Stairs(own[0]),
            Kind::Chain => Form::Chains(own[1]),
            Kind::Fence if ends == 0 && size[0] == 1 && size[2] == 1 => Form::Posts(own[1]),
            Kind::Fence if along_z => Form::Fences(own[0], ends & 4 != 0, ends & 8 != 0),
            Kind::Fence => Form::Fences(own[0], ends & 1 != 0, ends & 2 != 0),
        };
        let shape = forms().position(|f| f == form)? as i32;
        let body = mul(&transpose(&outer()), &mul(&turn, &outer()));
        let angles = angles(&body, last.map(|l| l.angles));
        let numbers = angles.map(|v| ((v * FINE).round() as i32).rem_euclid((360.0 * FINE) as i32));
        let mut told = Told { properties: [cube.lie as i32, cube.look as i32, shape], angles, numbers, at };
        if let Some(last) = last.filter(|l| close(l.numbers, told.numbers)) {
            // (Small differences must not add up.)
            (told.angles, told.numbers) = (last.angles, last.numbers);
        }
        Some(told)
    }

    /// The numbers that are not as they were `last`, by their keys.
    pub fn numbers(&self, last: Option<&Told>) -> Vec<(u32, i32)> {
        let new = |i: &usize| last.is_none_or(|l| l.numbers[*i] != self.numbers[*i]);
        [2, 0, 1].into_iter().filter(new).map(|i| (LED[i].0, self.numbers[i])).collect()
    }

    /// Whether the client has to hear of more than a new place.
    pub fn differs(&self, last: &Told) -> bool {
        self.numbers != last.numbers || self.properties != last.properties
    }

    /// The properties as AddActor and SetActorData carry them.
    pub fn put_properties(&self, b: &mut Vec<u8>, last: Option<&Told>) {
        let new = |i: &usize| last.is_none_or(|l| l.properties[*i] != self.properties[*i]);
        b.uvar((0..3).filter(new).count() as u32);
        for i in (0..3).filter(new) {
            b.uvar(i as u32);
            b.zz32(self.properties[i]);
        }
        b.uvar(0);
    }
}

/// The body of SyncActorProperty: the properties' definitions.
pub fn property_definitions() -> Compound {
    let most = [LIES as i32 - 1, looks().all.len().max(2) as i32 - 1, forms().count() as i32 - 1];
    let props = PROPERTIES.into_iter().zip(most).map(|(name, most)| {
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        c.insert("type", Tag::Int(0));
        c.insert("min", Tag::Int(0));
        c.insert("max", Tag::Int(most));
        Tag::Compound(c)
    });
    let mut c = Compound::new();
    c.insert("properties", Tag::List(10, props.collect()));
    c.insert("type", Tag::String(ACTOR.into()));
    c
}

/// The bones, one in the other, and the two in the last of them: the sides and the ends, which have a
/// picture each.
const BONES: [&str; 3] = ["flint_lie", "flint_turn", "flint_stand"];
const PARTS: [&str; 2] = ["flint_sides", "flint_ends"];

/// A box of a form, from its block's corner in pixels, and the sides it has at the ends of the form only.
struct Part {
    from: [f64; 3],
    to: [f64; 3],
    /// Along each axis: the lower and the higher face, if they are there: always (`Some(false)`) or only where the
    /// form ends that way (`Some(true)`).
    faces: [[Option<bool>; 2]; 3],
}

const ALWAYS: [Option<bool>; 2] = [Some(false); 2];
const AT_ENDS: [Option<bool>; 2] = [Some(true); 2];

/// What the `n`th block of a form of so many is made of. (In a row of fences, the bars go from post to post. Beyond
/// its ends they go as far as the block does: what the fence is joined to there draws its own half, if it has one.)
fn parts(form: Form, n: u8) -> Vec<Part> {
    let part = |from: [f64; 3], to: [f64; 3], faces| Part { from, to, faces };
    match form {
        Form::Plate(_) => vec![part([0.0; 3], [16.0; 3], [AT_ENDS; 3])],
        Form::Slabs(_) => vec![part([0.0; 3], [16.0, 8.0, 16.0], [AT_ENDS, ALWAYS, AT_ENDS])],
        Form::Stairs(_) => vec![
            part([0.0; 3], [16.0, 8.0, 16.0], [AT_ENDS, ALWAYS, ALWAYS]),
            part([0.0, 8.0, 0.0], [16.0, 16.0, 8.0], [AT_ENDS, [None, Some(false)], ALWAYS]),
        ],
        Form::Posts(_) => vec![part([6.0, 0.0, 6.0], [10.0, 16.0, 10.0], [ALWAYS, AT_ENDS, ALWAYS])],
        Form::Fences(all, low, high) => {
            let mut out = vec![part([6.0, 0.0, 6.0], [10.0, 16.0, 10.0], [ALWAYS; 3])];
            let mut bars = |from: f64, to: f64, ends| {
                for y in [6.0, 12.0] {
                    out.push(part([from, y, 7.0], [to, y + 3.0, 9.0], [ends, ALWAYS, ALWAYS]));
                }
            };
            if n == 0 && low {
                bars(0.0, 6.0, [Some(false), None]);
            }
            if n + 1 < all {
                bars(10.0, 22.0, [None; 2]);
            } else if high {
                bars(10.0, 16.0, [None, Some(false)]);
            }
            out
        }
        // (`cubes` has these.)
        Form::Chains(_) => Vec::new(),
    }
}

/// The boxes of one form, with the faces that show: sides or ends.
fn cubes(form: Form, ends: bool) -> Vec<Json> {
    let [x, y, z] = form.size();
    let size = [x, y, z].map(f64::from);
    let mut out = Vec::new();
    if let Form::Chains(n) = form {
        // Two strips of its picture that cross.
        for (at, turn) in (0..if ends { 0 } else { n }).flat_map(|at| [(at, 45), (at, -45)]) {
            let uv = json!({ "uv": [if turn > 0 { 0 } else { 3 }, 0], "uv_size": [3, 16] });
            let low = (at as f64 - size[1] / 2.0) * 16.0;
            out.push(json!({ "origin": [-1.5, low, 0.0], "size": [3, 16, 0], "pivot": [0, 0, 0], "rotation": [0, turn, 0], "uv": { "north": uv, "south": uv } }));
        }
        return out;
    }
    let faces: &[(Face, usize, usize)] =
        if ends { &[(Face::Up, 1, 1), (Face::Down, 1, 0)] } else { &[(Face::East, 0, 1), (Face::West, 0, 0), (Face::South, 2, 1), (Face::North, 2, 0)] };
    for at in (0..x).flat_map(|i| (0..y).flat_map(move |j| (0..z).map(move |k| [i, j, k]))) {
        for part in parts(form, at[0].max(at[1])) {
            let shows = |(_, axis, high): &&(Face, usize, usize)| {
                let end = [0, size[*axis] as u8 - 1][*high];
                part.faces[*axis][*high].is_some_and(|only| !only || at[*axis] == end)
            };
            let long: [f64; 3] = std::array::from_fn(|i| part.to[i] - part.from[i]);
            let uv = |axis: usize| {
                // The piece of the picture that is there on a whole block. (Bars go on beyond it.)
                let (u, v) = [(2, 1), (0, 2), (0, 1)][axis];
                let top = if v == 1 { 16.0 - part.to[1] } else { part.from[v] };
                json!({ "uv": [part.from[u].clamp(0.0, 16.0 - long[u]), top], "uv_size": [long[u], long[v]] })
            };
            let uv: serde_json::Map<String, Json> = faces.iter().filter(shows).map(|(f, axis, _)| (f.bedrock().to_string(), uv(*axis))).collect();
            if uv.is_empty() {
                continue;
            }
            // From the middle, in pixels; the last axis is the other way round.
            let low: [f64; 3] = std::array::from_fn(|i| (at[i] as f64 - size[i] / 2.0) * 16.0 + part.from[i]);
            out.push(json!({ "origin": [low[0], low[1], -low[2] - long[2]], "size": long, "uv": uv }));
        }
    }
    out
}

fn geometry(n: usize, form: Form) -> Json {
    let bone = |name: &str, parent: Option<&str>| {
        let mut b = json!({ "name": name, "pivot": [0, 0, 0] });
        if let Some(parent) = parent {
            b["parent"] = json!(parent);
        }
        b
    };
    let mut bones: Vec<Json> = (0..BONES.len()).map(|i| bone(BONES[i], i.checked_sub(1).map(|i| BONES[i]))).collect();
    for (i, name) in PARTS.into_iter().enumerate() {
        let mut b = bone(name, BONES.last().copied());
        b["cubes"] = json!(cubes(form, i == 1));
        bones.push(b);
    }
    json!({
        "description": {
            "identifier": format!("geometry.flint.hull_{n}"),
            "texture_width": 16,
            "texture_height": 16,
            // (As far as a corner of the largest is from its middle, both ways.)
            "visible_bounds_width": 10,
            "visible_bounds_height": 10,
            "visible_bounds_offset": [0, 0, 0],
        },
        "bones": bones,
    })
}

/// What the client works out before it draws a plate: the angles go after the numbers.
fn each_frame() -> String {
    let mut s = format!("v.lie=q.property('flint:axis');v.k=v.seen==1?math.clamp(q.delta_time*{},0.05,1):1;v.seen=1;", num(FOLLOW));
    for ((_, query, _), axis) in LED.into_iter().zip(["x", "y", "z"]) {
        s.push_str(&format!("v.{axis}=math.lerprotate(v.{axis},{query}/{},v.k);", num(FINE)));
    }
    s
}

fn animation() -> Json {
    let stand = [0, 1, 2].map(|i| {
        let way = |lie: u8| num(angles(&mul(&transpose(&outer()), &lies(lie)), None)[i]);
        // (The most common are asked for first.)
        json!((0..LIES - 1).rev().fold(way(LIES - 1), |rest, lie| format!("v.lie=={lie}?{}:({rest})", way(lie))))
    });
    json!({
        "format_version": "1.8.0",
        "animations": { "animation.flint.hull": {
            "loop": true,
            "animation_length": 3600,
            "bones": {
                BONES[0]: { "rotation": angles(&outer(), None) },
                BONES[1]: { "rotation": ["v.x", "v.y", "v.z"] },
                BONES[2]: { "rotation": stand },
            },
        } }
    })
}

static OFFERED: AtomicBool = AtomicBool::new(false);

/// Whether the owner wants it (`whole_hulls`); said once, before the packs are made.
pub fn configure(wanted: bool) {
    OFFERED.store(wanted, Relaxed);
}

/// Whether the pack has it.
pub fn offered() -> bool {
    OFFERED.load(Relaxed)
}

/// What goes into the pack with what plugins add, these blocks among it.
pub fn files(blocks: &[Block]) -> Vec<(String, Vec<u8>)> {
    if offered() { made(&Looks::of(blocks)) } else { Vec::new() }
}

fn made(looks: &Looks) -> Vec<(String, Vec<u8>)> {
    let text = |v: Json| serde_json::to_vec(&v).unwrap_or_default();
    let named = |what: &str, n: usize| if n == 0 { "default".to_string() } else { format!("{what}{n}") };
    let forms: Vec<Form> = forms().collect();
    // Each picture once.
    let mut pictures: Vec<&str> = looks.all.iter().flatten().map(String::as_str).collect();
    (pictures.sort_unstable(), pictures.dedup());
    let picture = |path: &String| format!("Texture.{}", named("p", pictures.binary_search(&path.as_str()).unwrap_or(0)));
    // What there is nothing to see through is drawn as such, and without the faces that look away: in a ship there
    // are many plates behind each other, and every face of them is some work for each dot of the screen it is on.
    let controller = |part: usize, material: &str, only: bool| {
        let mut shows = vec![json!({ "*": true })];
        shows.extend(only.then(|| json!({ PARTS[1 - part]: false })));
        json!({
            "arrays": {
                "geometries": { "Array.shapes": (0..forms.len()).map(|n| format!("Geometry.{}", named("s", n))).collect::<Vec<_>>() },
                "textures": { "Array.pictures": looks.all.iter().map(|l| picture(&l[part])).collect::<Vec<_>>() },
            },
            "geometry": "Array.shapes[q.property('flint:shape')]",
            "materials": [{ "*": material }],
            "textures": ["Array.pictures[q.property('flint:look')]"],
            "part_visibility": shows,
        })
    };
    let is = |way: Way| {
        let std::ops::Range { start, end } = looks.range(way);
        format!("q.property('flint:look')>={start}&&q.property('flint:look')<{end}")
    };
    let controllers = [
        ("controller.render.flint.hull", Way::Same, controller(0, "Material.default", false)),
        ("controller.render.flint.hull_sides", Way::Two, controller(0, "Material.default", true)),
        ("controller.render.flint.hull_ends", Way::Two, controller(1, "Material.default", true)),
        ("controller.render.flint.hull_holes", Way::Holes, controller(0, "Material.holes", true)),
    ];
    let entity = json!({
        "format_version": "1.10.0",
        "minecraft:client_entity": { "description": {
            "identifier": ACTOR,
            "materials": { "default": "entity", "holes": "entity_alphatest" },
            "textures": pictures.iter().enumerate().map(|(n, p)| (named("p", n), json!(p))).collect::<serde_json::Map<_, _>>(),
            "geometry": (0..forms.len()).map(|n| (named("s", n), json!(format!("geometry.flint.hull_{n}")))).collect::<serde_json::Map<_, _>>(),
            "animations": { "pose": "animation.flint.hull" },
            "scripts": {
                "initialize": ["v.lie=0;v.seen=0;v.x=0;v.y=0;v.z=0;"],
                "pre_animation": [each_frame()],
                "animate": ["pose"],
            },
            "render_controllers": controllers.iter().map(|(name, way, _)| json!({ *name: is(*way) })).collect::<Vec<_>>(),
        } }
    });
    let shapes = json!({ "format_version": "1.12.0", "minecraft:geometry": forms.iter().enumerate().map(|(n, f)| geometry(n, *f)).collect::<Vec<_>>() });
    let controllers = json!({
        "format_version": "1.8.0",
        "render_controllers": controllers.into_iter().map(|(name, _, c)| (name.to_string(), c)).collect::<serde_json::Map<_, _>>(),
    });
    vec![
        ("models/entity/flint_hull.geo.json".into(), text(shapes)),
        ("animations/flint_hull.animation.json".into(), text(animation())),
        ("render_controllers/flint_hull.json".into(), text(controllers)),
        ("entity/flint_hull.entity.json".into(), text(entity)),
        (format!("{CHAIN}.png"), include_bytes!("../assets/hull_chain.png").to_vec()),
    ]
}

/// What tells these files from those of another version, or of other plugins. Never 0.
pub fn mark() -> u64 {
    static T: OnceLock<u64> = OnceLock::new();
    *T.get_or_init(|| {
        let bytes = made(looks());
        let bytes = bytes.iter().flat_map(|(name, data)| name.bytes().chain(data.iter().copied()));
        bytes.fold(0xcbf2_9ce4_8422_2325u64, |n, b| (n ^ b as u64).wrapping_mul(0x100_0000_01b3)) | 1
    })
}

#[cfg(test)]
pub mod tests {
    use super::super::held::bone;
    use super::super::held::tests::{near, turn};
    use super::super::molang::Actor;
    use super::*;
    use crate::game::kind::set_str;

    fn block(name: &str) -> u16 {
        registry().block(name).unwrap().default
    }

    /// A file of the pack. (They are large: each is read once.)
    fn file(name: &str) -> &'static Json {
        static FILES: OnceLock<HashMap<String, Json>> = OnceLock::new();
        let read = || made(looks()).iter().filter_map(|(name, data)| Some((name.to_string(), serde_json::from_slice(data).ok()?))).collect();
        &FILES.get_or_init(read)[name]
    }

    /// A client that draws one plate: its actor, and the bones' angles as the pack says them.
    struct Client {
        actor: Actor,
        script: String,
        bones: Vec<Json>,
    }

    impl Client {
        fn new(told: &Told) -> Client {
            let entity = file("entity/flint_hull.entity.json");
            let scripts = &entity["minecraft:client_entity"]["description"]["scripts"];
            let moves = file("animations/flint_hull.animation.json");
            let bones = &moves["animations"]["animation.flint.hull"]["bones"];
            let mut c = Client { actor: Actor::default(), script: scripts["pre_animation"][0].as_str().unwrap().into(), bones: BONES.map(|b| bones[b]["rotation"].clone()).to_vec() };
            c.actor.run(scripts["initialize"][0].as_str().unwrap());
            c.hear(told, None);
            c
        }

        fn hear(&mut self, told: &Told, last: Option<&Told>) {
            for (key, v) in told.numbers(last) {
                self.actor.properties.insert(LED.iter().find(|l| l.0 == key).unwrap().1.into(), v as f64);
            }
            for (name, v) in PROPERTIES.iter().zip(told.properties) {
                self.actor.properties.insert(name.to_string(), v as f64);
            }
        }

        fn frame(&mut self, time: f64) {
            self.actor.properties.insert("q.delta_time".into(), time);
            let script = self.script.clone();
            self.actor.run(&script);
        }

        /// Where a point of the form is drawn (from the entity, in blocks).
        fn point(&mut self, p: [f64; 3]) -> [f64; 3] {
            let turns: Vec<M3> = self
                .bones
                .iter()
                .map(|b| bone([0, 1, 2].map(|i| b[i].as_f64().unwrap_or_else(|| self.actor.value(b[i].as_str().unwrap())))))
                .collect();
            turns.iter().rev().fold(p, |p, t| apply(t, p))
        }
    }

    /// Each block of a plate is drawn where it is, and lies as it does, however its structure is turned.
    #[test]
    fn a_plate_is_drawn_where_its_blocks_are() {
        let log = block("oak_log");
        let ways = [(0.0, 0.0, 0.0), (90.0, 0.0, 0.0), (90.0, 7.0, -4.0), (-90.0, 3.0, 5.0), (180.0, -8.0, 2.0), (33.0, 60.0, 80.0)];
        for (axis, along) in [("y", [0.0, 1.0, 0.0]), ("x", [1.0, 0.0, 0.0]), ("z", [0.0, 0.0, 1.0])] {
            for size in [[1, 1, 1], [6, 1, 3], [1, 4, 2], [5, 2, 1]] {
                for (yaw, pitch, roll) in ways {
                    let q = [turn(1, yaw), turn(0, pitch), turn(2, roll)].map(|q| q.map(f64::from));
                    let q = crate::game::turn::then(crate::game::turn::then(q[2], q[1]), q[0]).map(|v| v as f32);
                    let (pos, m) = ([10.0, 64.0, -3.0], from_quat(q));
                    let told = Told::new(set_str(log, "axis", axis), size, 0, pos, q, None).unwrap();
                    let mut c = Client::new(&told);
                    c.frame(0.0);
                    // The form it is told to have goes as far as the plate does.
                    let form = forms().nth(told.properties[2] as usize).unwrap().size().map(f64::from);
                    let far = add(told.at, c.point(form.map(|v| v / 2.0)));
                    let middle = add(add(pos, [0.0, 0.5, 0.0]), apply(&m, size.map(|n| (n as f64 - 1.0) / 2.0)));
                    near(told.at, middle, 1e-3);
                    let half = apply(&transpose(&m), add(far, middle.map(|v| -v)));
                    near(half.map(f64::abs), size.map(|n| n as f64 / 2.0), 6e-3);
                    // Its ends are where the log's are.
                    let up = apply(&transpose(&m), c.point([0.0, 1.0, 0.0]));
                    near(up.map(f64::abs), along, 2e-3);
                }
            }
        }
    }

    /// A ship that heads east or west and rolls keeps her shape from one number to the next.
    #[test]
    fn it_turns_the_short_way() {
        let of = |yaw: f32, roll: f32, last: Option<&Told>| {
            let q = crate::game::turn::then(turn(2, roll).map(f64::from), turn(1, yaw).map(f64::from)).map(|v| v as f32);
            Told::new(block("stone"), [3, 1, 3], 0, [0.0; 3], q, last).unwrap()
        };
        let mut told = of(85.0, 2.0, None);
        let mut c = Client::new(&told);
        c.frame(0.0);
        let mut was = c.point([1.5, 0.5, 1.5]);
        for step in 1..200 {
            let new = of(85.0 + step as f32, 2.0 * (step as f32 / 5.0).cos(), Some(&told));
            c.hear(&new, Some(&told));
            told = new;
            for _ in 0..3 {
                c.frame(1.0 / 60.0);
                let now = c.point([1.5, 0.5, 1.5]);
                near(now, was, 0.06);
                was = now;
            }
        }
        // Less than anybody sees is no news.
        let told = of(10.0, 0.0, None);
        assert!(!of(10.05, 0.0, Some(&told)).differs(&told) && of(10.2, 0.0, Some(&told)).differs(&told));
    }

    /// The pack's files name each other, each form is closed, and each block has its pictures.
    #[test]
    fn the_files_fit_together() {
        let entity = file("entity/flint_hull.entity.json");
        let it = &entity["minecraft:client_entity"]["description"];
        let shapes = file("models/entity/flint_hull.geo.json");
        let shapes = shapes["minecraft:geometry"].as_array().unwrap();
        assert_eq!((shapes.len(), it["geometry"].as_object().unwrap().len()), (forms().count(), forms().count()));
        for (n, form) in forms().enumerate() {
            let [x, y, z] = form.size().map(u64::from);
            let faces = |bone: usize| -> u64 { shapes[n]["bones"][3 + bone]["cubes"].as_array().unwrap().iter().map(|c| c["uv"].as_object().unwrap().len() as u64).sum() };
            let bars = |low, high| 2 * (x - 1 + low as u64 + high as u64);
            let caps = |low, high| 2 * (low as u64 + high as u64);
            let want = match form {
                Form::Plate(_) => (2 * y * (x + z), 2 * x * z),
                Form::Slabs(_) => (2 * (x + z), 2 * x * z),
                Form::Stairs(_) => (4 + 4 * x, 3 * x),
                Form::Fences(_, low, high) => (4 * x + 2 * bars(low, high) + caps(low, high), 2 * x + 2 * bars(low, high)),
                Form::Posts(_) => (4 * y, 2),
                Form::Chains(_) => (4 * y, 0),
            };
            assert_eq!((faces(0), faces(1)), want, "{form:?}");
        }
        let controllers = file("render_controllers/flint_hull.json");
        let textures = it["textures"].as_object().unwrap();
        for (part, name) in [(0, ""), (0, "_sides"), (1, "_ends"), (0, "_holes")] {
            let c = &controllers["render_controllers"][format!("controller.render.flint.hull{name}")];
            let list = c["arrays"]["textures"]["Array.pictures"].as_array().unwrap();
            assert_eq!(list.len(), looks().all.len());
            for (n, picture) in list.iter().enumerate() {
                assert_eq!(textures[picture.as_str().unwrap().strip_prefix("Texture.").unwrap()], json!(looks().all[n][part]));
            }
        }
        // Each look is drawn once if one picture does, and only a chain is seen through.
        for (n, [sides, ends]) in looks().all.iter().enumerate() {
            let mut actor = Actor::default();
            actor.properties.insert("flint:look".into(), n as f64);
            let used: Vec<&str> = it["render_controllers"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|c| c.as_object().unwrap())
                .filter(|c| actor.value(c.1.as_str().unwrap()) != 0.0)
                .map(|c| &c.0["controller.render.flint.hull".len()..])
                .collect();
            let want: &[&str] = if sides == CHAIN {
                &["_holes"]
            } else if sides == ends {
                &[""]
            } else {
                &["_sides", "_ends"]
            };
            assert_eq!(used, want, "{sides} {ends}");
        }
        let pictures = |name: &str| looks().all[cube(block(name)).unwrap().look as usize].clone();
        assert_eq!(pictures("oak_log"), ["textures/blocks/log_oak", "textures/blocks/log_oak_top"]);
        assert_eq!(pictures("white_wool"), ["textures/blocks/wool_colored_white", "textures/blocks/wool_colored_white"]);
        assert_eq!(pictures("spruce_slab"), pictures("spruce_planks"));
        assert_eq!(pictures("nether_brick_fence"), pictures("nether_bricks"));
        assert_eq!(pictures("cobblestone_stairs"), pictures("cobblestone"));
        assert_eq!(cube(set_str(block("oak_slab"), "type", "double")), cube(block("oak_planks")));
        for other in ["glass", "sandstone_stairs", "smooth_stone_slab", "bamboo_fence", "oak_fence_gate", "oak_door", "chest", "oak_leaves", "furnace", "water"] {
            assert!(cube(block(other)).is_none(), "{other}");
        }
    }

    /// Whether one piece has something at a point of the structure, in blocks from the middle of its lowest block.
    pub fn drawn(state: u16, size: [u8; 3], ends: u8) -> impl Fn([f64; 3]) -> bool {
        let shapes = file("models/entity/flint_hull.geo.json");
        let told = Told::new(state, size, ends, [0.0, -0.5, 0.0], [0.0, 0.0, 0.0, 1.0], None).unwrap();
        let mut c = Client::new(&told);
        c.frame(0.0);
        let bones = &shapes["minecraft:geometry"][told.properties[2] as usize]["bones"];
        let boxes: Vec<[[f64; 3]; 2]> = (3..5)
            .flat_map(|b| bones[b]["cubes"].as_array().unwrap())
            .map(|b| {
                let v = |what: &str| [0, 1, 2].map(|i| b[what][i].as_f64().unwrap());
                let ([x, y, z], [a, b, c]) = (v("origin"), v("size"));
                [[x, y, -z - c], [x + a, y + b, -z]].map(|p| p.map(|v| v / 16.0))
            })
            .collect();
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| c.point(a));
        move |p| {
            // Back from where it is drawn to the form's own axes.
            let off = add(p, told.at.map(|v| -v));
            let own = axes.map(|a| (0..3).map(|i| a[i] * off[i]).sum::<f64>());
            boxes.iter().any(|[low, high]| (0..3).all(|i| (low[i] - 1e-3..=high[i] + 1e-3).contains(&own[i])))
        }
    }

    /// Slabs, stairs, fences and chains are drawn as they stand, each in its place: whether there is something at a
    /// point of the structure (in blocks, from the middle of its block at 0, 0, 0).
    #[test]
    fn rows_are_drawn_as_their_blocks_stand() {
        let there = |state: u16, size: [u8; 3], ends: u8, points: &[([f64; 3], bool)]| {
            let drawn = drawn(state, size, ends);
            for (p, want) in points {
                assert_eq!(drawn(*p), *want, "{size:?} {ends} at {p:?}");
            }
        };
        let with = |name: &str, props: &[(&str, &str)]| props.iter().fold(block(name), |s, (k, v)| set_str(s, k, v));
        there(with("oak_slab", &[("type", "bottom")]), [3, 1, 2], 0, &[([2.0, -0.3, 1.0], true), ([2.0, 0.3, 1.0], false)]);
        there(with("oak_slab", &[("type", "top")]), [3, 1, 2], 0, &[([2.0, 0.3, 1.0], true), ([0.0, -0.3, 0.0], false)]);
        for (facing, [x, z], size) in [("north", [0.0, -0.3], [2, 1, 1]), ("east", [0.3, 0.0], [1, 1, 2]), ("south", [0.0, 0.3], [2, 1, 1]), ("west", [-0.3, 0.0], [1, 1, 2])] {
            for (half, up) in [("bottom", 0.3), ("top", -0.3)] {
                let last = [size[0] as f64 - 1.0, 0.0, size[2] as f64 - 1.0];
                let points = [([x, up, z], true), ([-x, up, -z], false), ([-x, -up, -z], true), ([x, -up, z], true)];
                there(with("oak_stairs", &[("facing", facing), ("half", half)]), size, 0, &points.map(|(p, hit)| (add(p, last), hit)));
            }
        }
        let fence = |sides: &[&str]| with("oak_fence", &sides.iter().map(|s| (*s, "true")).collect::<Vec<_>>());
        there(fence(&["east"]), [3, 1, 1], 2, &[([1.0, 0.4, 0.0], true), ([1.5, 0.35, 0.0], true), ([1.5, 0.1, 0.0], false), ([2.45, 0.35, 0.0], true), ([2.6, 0.35, 0.0], false), ([-0.4, 0.35, 0.0], false)]);
        there(fence(&["south"]), [1, 1, 3], 4, &[([0.0, 0.35, -0.45], true), ([0.0, 0.35, -0.6], false), ([0.0, 0.35, 1.5], true), ([0.0, 0.35, 2.4], false), ([0.4, 0.35, 0.0], false)]);
        there(fence(&["north"]), [1, 1, 1], 4, &[([0.0, 0.35, -0.45], true), ([0.0, 0.35, -0.6], false), ([0.0, 0.35, 0.4], false)]);
        there(fence(&[]), [1, 4, 1], 0, &[([0.0, 3.4, 0.0], true), ([0.0, 0.0, 0.0], true), ([0.0, 1.5, 0.3], false)]);
        there(with("iron_chain", &[("axis", "x")]), [4, 1, 1], 0, &[([3.4, 0.0, 0.0], true), ([-0.4, 0.0, 0.0], true), ([1.0, 0.4, 0.0], false)]);
        // Which go together.
        let same = |a: u16, b: u16| alike(a).unwrap() == alike(b).unwrap();
        assert!(same(fence(&["east"]), fence(&["east", "west"])) && !same(fence(&["east"]), fence(&["north"])) && alike(fence(&["north", "west"])).is_none() && !same(fence(&[]), fence(&["east"])));
        assert!(!same(with("oak_stairs", &[("facing", "north")]), with("oak_stairs", &[("facing", "south")])));
        assert_eq!(alike(fence(&[])).unwrap().1, Along::Line(1));
        assert_eq!(alike(with("oak_stairs", &[("facing", "east")])).unwrap().1, Along::Line(2));
        assert_eq!(alike(with("iron_chain", &[("axis", "z")])).unwrap().1, Along::Line(2));
        assert!(alike(with("oak_stairs", &[("shape", "inner_left")])).is_none());
    }
}
