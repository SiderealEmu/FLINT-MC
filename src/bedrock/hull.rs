//! Whole pieces of a moving structure as one entity, for Bedrock clients that have the pack with
//! what plugins add. A block of a structure is a creature to these clients (`held`), with six
//! animations to work out on each frame, and a ship has hundreds: two in a sea battle made an
//! Xbox lag. Here a plate of the same block (`decor::plates`), up to six by six, is one entity
//! of Flint's own that is itself what is seen, with a single short script.
//!
//! Only with `hull_entity = true` under `[bedrock]` until somebody has seen it on a real client.
//!
//! The entity stands in the middle of its plate. Which form it has, which block it is made of and
//! which way that lies are properties of the entity; how it is turned are the same three numbers
//! that lead the foxes, which an Xbox was seen to follow. The outer bone lies on its side, so that a
//! ship's heading is a turn about the last of Bedrock's axes: about the middle one, a ship that
//! heads east and rolls would have no one way to write her turn.
//!
//! Only plain cubes with one picture round their sides and one at both ends can be drawn so
//! (`src/assets/hull_cubes.txt` lists the game's own, by `tools/gen_hull_cubes.py`). The pictures are
//! those the client has for its blocks. Nobody can stand on such an entity or hit it: for that,
//! each block near the player still has a fox, unseen and with nothing in its mouth
//! (`mobs::under`).

use super::display::{M3, from_quat, mul, rot_x, rot_y};
use super::held::{FINE, FOLLOW, LED, add, angles, apply, close, num, transpose};
use crate::data::behavior;
use crate::data::blocks::registry;
use crate::game::mob::decor::plates::MOST;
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

/// Its properties, sorted by name as the client has them: which way the block lies (`Cube::axis`),
/// which one it is (`Looks::all`) and the plate's form (`FORMS`).
const PROPERTIES: [&str; 3] = ["flint:axis", "flint:look", "flint:shape"];
/// The most different blocks there are. (Each has its pictures in the entity's list.)
const MOST_LOOKS: usize = 512;

/// The paths of a block's pictures, on its sides and at its ends.
type Pictures = [String; 2];

struct Looks {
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
        let game = game.collect();
        let ways = blocks.iter().flat_map(|b| (0..b.drawn.len()).map(move |way| (b, way)));
        let own = ways.filter_map(|(b, way)| Some(((b.id.clone(), way), number(b.plain_cube(way)?)?))).collect();
        Looks { all, game, own }
    }
}

fn looks() -> &'static Looks {
    static T: OnceLock<Looks> = OnceLock::new();
    T.get_or_init(|| Looks::of(content::get().map_or(&[], |c| &c.blocks)))
}

/// A block that plates can be made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cube {
    look: u16,
    /// Along which axis it lies: 0 for y (up), 1 for x, 2 for z.
    axis: u8,
}

/// How a block is drawn as a part of a plate, if it can be.
pub fn cube(state: u16) -> Option<Cube> {
    let (reg, looks) = (registry(), looks());
    let block = reg.block_of(state);
    let look = if reg.is_custom(state) {
        let own = content::get()?.block(block.name)?;
        *looks.own.get(&(own.id.clone(), own.way_drawn((state - block.base) as usize)))?
    } else {
        *looks.game.get(block.name)?
    };
    let axis = match reg.prop(state, "axis") {
        Some("x") => 1,
        Some("z") => 2,
        _ => 0,
    };
    Some(Cube { look, axis })
}

/// How far each form goes along x, y and z: one of the three is 1.
fn forms() -> impl Iterator<Item = [u8; 3]> {
    let all = || 1..=MOST as u8;
    all().flat_map(move |x| all().flat_map(move |y| all().map(move |z| [x, y, z]))).filter(|f| f.contains(&1))
}

/// How a block that lies along an axis is turned from one that stands.
fn lies(axis: u8) -> M3 {
    match axis {
        1 => mul(&rot_y(-90.0), &rot_x(-90.0)),
        2 => rot_x(-90.0),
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
    /// bottom of its lowest corner's block is at `pos`, and the structure is turned by `turn`.
    pub fn new(state: u16, size: [u8; 3], pos: [f64; 3], turn: [f32; 4], last: Option<&Told>) -> Option<Told> {
        let (cube, turn) = (cube(state)?, from_quat(turn));
        let middle = size.map(|n| (n as f64 - 1.0) / 2.0);
        let at = add(add(pos, [0.0, 0.5, 0.0]), apply(&turn, middle));
        // (As the block has it, which lies in the structure.)
        let own = apply(&transpose(&lies(cube.axis)), size.map(f64::from)).map(|v| v.abs().round() as u8);
        let shape = forms().position(|f| f == own)? as i32;
        let body = mul(&transpose(&outer()), &mul(&turn, &outer()));
        let angles = angles(&body, last.map(|l| l.angles));
        let numbers = angles.map(|v| ((v * FINE).round() as i32).rem_euclid((360.0 * FINE) as i32));
        let mut told = Told { properties: [cube.axis as i32, cube.look as i32, shape], angles, numbers, at };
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
    let most = [2, looks().all.len().max(2) as i32 - 1, forms().count() as i32 - 1];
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

/// The boxes of one form: a block each, with the faces that show, sides or ends.
fn cubes([x, y, z]: [u8; 3], ends: bool) -> Vec<Json> {
    let size = [x, y, z].map(f64::from);
    let faces: &[(Face, usize, bool)] = if ends {
        &[(Face::Up, 1, true), (Face::Down, 1, false)]
    } else {
        &[(Face::East, 0, true), (Face::West, 0, false), (Face::South, 2, true), (Face::North, 2, false)]
    };
    let mut out = Vec::new();
    for at in (0..x).flat_map(|i| (0..y).flat_map(move |j| (0..z).map(move |k| [i, j, k]))) {
        let shows = |(_, axis, high): &&(Face, usize, bool)| at[*axis] == if *high { size[*axis] as u8 - 1 } else { 0 };
        let uv: serde_json::Map<String, Json> = faces.iter().filter(shows).map(|(f, ..)| (f.bedrock().to_string(), json!({ "uv": [0, 0], "uv_size": [16, 16] }))).collect();
        if uv.is_empty() {
            continue;
        }
        // From the middle, in pixels; the last axis is the other way round.
        let low: [f64; 3] = std::array::from_fn(|i| (at[i] as f64 - size[i] / 2.0) * 16.0);
        out.push(json!({ "origin": [low[0], low[1], -low[2] - 16.0], "size": [16, 16, 16], "uv": uv }));
    }
    out
}

fn geometry(n: usize, form: [u8; 3]) -> Json {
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
    let mut s = format!("v.k=v.seen==1?math.clamp(q.delta_time*{},0.05,1):1;v.seen=1;", num(FOLLOW));
    for ((_, query, _), axis) in LED.into_iter().zip(["x", "y", "z"]) {
        s.push_str(&format!("v.{axis}=math.lerprotate(v.{axis},{query}/{},v.k);", num(FINE)));
    }
    s
}

fn animation() -> Json {
    let stand = [0, 1, 2].map(|i| {
        let [y, x, z] = [0, 1, 2].map(|axis| num(angles(&mul(&transpose(&outer()), &lies(axis)), None)[i]));
        json!(format!("q.property('flint:axis')==0?{y}:(q.property('flint:axis')==1?{x}:{z})"))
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

/// Whether the owner wants it (`hull_entity`); said once, before the packs are made.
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
    let forms: Vec<[u8; 3]> = forms().collect();
    // Each picture once.
    let mut pictures: Vec<&str> = looks.all.iter().flatten().map(String::as_str).collect();
    (pictures.sort_unstable(), pictures.dedup());
    let picture = |path: &String| format!("Texture.{}", named("p", pictures.binary_search(&path.as_str()).unwrap_or(0)));
    let controller = |part: usize| {
        json!({
            "arrays": {
                "geometries": { "Array.shapes": (0..forms.len()).map(|n| format!("Geometry.{}", named("s", n))).collect::<Vec<_>>() },
                "textures": { "Array.pictures": looks.all.iter().map(|l| picture(&l[part])).collect::<Vec<_>>() },
            },
            "geometry": "Array.shapes[q.property('flint:shape')]",
            "materials": [{ "*": "Material.default" }],
            "textures": ["Array.pictures[q.property('flint:look')]"],
            "part_visibility": [{ "*": true }, { PARTS[1 - part]: false }],
        })
    };
    let entity = json!({
        "format_version": "1.10.0",
        "minecraft:client_entity": { "description": {
            "identifier": ACTOR,
            "materials": { "default": "entity_alphatest" },
            "textures": pictures.iter().enumerate().map(|(n, p)| (named("p", n), json!(p))).collect::<serde_json::Map<_, _>>(),
            "geometry": (0..forms.len()).map(|n| (named("s", n), json!(format!("geometry.flint.hull_{n}")))).collect::<serde_json::Map<_, _>>(),
            "animations": { "pose": "animation.flint.hull" },
            "scripts": {
                "initialize": ["v.seen=0;v.x=0;v.y=0;v.z=0;"],
                "pre_animation": [each_frame()],
                "animate": ["pose"],
            },
            "render_controllers": ["controller.render.flint.hull_sides", "controller.render.flint.hull_ends"],
        } }
    });
    let shapes = json!({ "format_version": "1.12.0", "minecraft:geometry": forms.iter().enumerate().map(|(n, f)| geometry(n, *f)).collect::<Vec<_>>() });
    let controllers = json!({
        "format_version": "1.8.0",
        "render_controllers": { "controller.render.flint.hull_sides": controller(0), "controller.render.flint.hull_ends": controller(1) },
    });
    vec![
        ("models/entity/flint_hull.geo.json".into(), text(shapes)),
        ("animations/flint_hull.animation.json".into(), text(animation())),
        ("render_controllers/flint_hull.json".into(), text(controllers)),
        ("entity/flint_hull.entity.json".into(), text(entity)),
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
mod tests {
    use super::super::held::bone;
    use super::super::held::tests::{near, turn};
    use super::super::molang::Actor;
    use super::*;
    use crate::game::kind::set_str;

    fn block(name: &str) -> u16 {
        registry().block(name).unwrap().default
    }

    fn file(name: &str) -> Json {
        serde_json::from_slice(&made(looks()).iter().find(|f| f.0 == name).unwrap().1).unwrap()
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
                    let told = Told::new(set_str(log, "axis", axis), size, pos, q, None).unwrap();
                    let mut c = Client::new(&told);
                    c.frame(0.0);
                    // The form it is told to have goes as far as the plate does.
                    let form = forms().nth(told.properties[2] as usize).unwrap().map(f64::from);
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
            Told::new(block("stone"), [3, 1, 3], [0.0; 3], q, last).unwrap()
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
        assert_eq!((shapes.len(), it["geometry"].as_object().unwrap().len()), (91, 91));
        for (n, form) in forms().enumerate() {
            let [x, y, z] = form.map(u64::from);
            let faces = |bone: usize| -> u64 { shapes[n]["bones"][3 + bone]["cubes"].as_array().unwrap().iter().map(|c| c["uv"].as_object().unwrap().len() as u64).sum() };
            assert_eq!((faces(0), faces(1)), (2 * y * (x + z), 2 * x * z), "{form:?}");
        }
        let controllers = file("render_controllers/flint_hull.json");
        let textures = it["textures"].as_object().unwrap();
        for (part, name) in ["sides", "ends"].into_iter().enumerate() {
            let c = &controllers["render_controllers"][format!("controller.render.flint.hull_{name}")];
            let list = c["arrays"]["textures"]["Array.pictures"].as_array().unwrap();
            assert_eq!(list.len(), looks().all.len());
            for (n, picture) in list.iter().enumerate() {
                assert_eq!(textures[picture.as_str().unwrap().strip_prefix("Texture.").unwrap()], json!(looks().all[n][part]));
            }
        }
        let pictures = |name: &str| looks().all[cube(block(name)).unwrap().look as usize].clone();
        assert_eq!(pictures("oak_log"), ["textures/blocks/log_oak", "textures/blocks/log_oak_top"]);
        assert_eq!(pictures("white_wool"), ["textures/blocks/wool_colored_white", "textures/blocks/wool_colored_white"]);
        for other in ["glass", "oak_stairs", "chest", "oak_leaves", "furnace", "water"] {
            assert!(cube(block(other)).is_none(), "{other}");
        }
    }
}
