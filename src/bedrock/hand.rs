//! Item displays, and block displays that are turned or stretched, for Bedrock clients that have
//! a pack of Flint's: an entity type of Flint's own with nothing to see but what it holds.
//! Only with `display_entity = true` under `[bedrock]` until somebody has seen it on a real
//! client: `held`'s fox, which everybody else gets, was right on one, but for glides that follow
//! each other all the time and things with three different sizes.
//!
//! Its bones do what the Java client does with a display: they go where the display is, turn
//! as it is turned or towards the viewer, and then take its transformation step by step
//! (`held::Steps`). The last bone is the hand. The client draws what a hand holds small, askew
//! and beside it, as in a player's fist (`Kind::grip`), so the hand undoes that.
//!
//! All the numbers are properties of the entity, 31 of the 32 it may have. A client works out
//! the way from one pose to the next itself, as the Java client does: places and sizes go
//! straight, turns the shortest way round, each in the time the display asks for.
//!
//! What a resource pack for Java draws of boxes (`plugin::item_looks`: the furniture and the moving
//! models that data packs make of item displays) is shown by a second type with the same bones, `LOOK`,
//! for every client: the last bone has the boxes themselves, so nothing depends on how a hand holds things.
//!
//! How a hand holds things was worked out from the Java client of old, which Bedrock's was made
//! after. That agrees with what others found by trying on real Bedrock clients: GeyserDisplayEntity's
//! turn of the hand sets a picture upright by these numbers, and the Bedrock wiki's turn of an
//! armour stand's arm sets a block square to the world. What is known to be missing:
//! - what has an "attachable" on Bedrock (bows, crossbows, tridents, shields, spears) is held in
//!   a way of its own and comes out askew;
//! - whether the front of a block (a furnace's) comes out where Java has it is not known.

use super::display::{M3, billboard, mul, rot_x, rot_y};
use super::held::{Drawn, add, angles, apply, diag, drawn, num, rot_z, transpose};
use crate::data::items::ITEMS;
use crate::game::ItemStack;
use crate::game::mob::data::Synced;
use crate::game::mob::types_gen::meta as m;
use crate::nbt::{Compound, Tag};
use crate::net::buf::Put;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The entity type, and its number in the list of types (below those of plugins' models).
pub const ACTOR: &str = "flint:hand";
pub const RID: i32 = crate::plugin::models::FIRST_RID - 1;

/// The entity that is itself what a display shows, one of all looks of boxes, and its number.
pub const LOOK: &str = "flint:look";
pub const LOOK_RID: i32 = RID - 1;
/// Which look it is. (The last by its name, so that all others have the same numbers as a hand's.)
const WHICH: &str = "flint:which";

/// Farther than this no number goes (pixels, or times as large).
const FARTHEST: f64 = 4096.0;
/// The most a change is counted to; the next is the first again.
const MOST: i32 = 100;

/// How the client holds an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Kind {
    /// A picture, by its lower corner.
    Flat,
    /// A picture held by its end ("hand equipped").
    Tool,
    /// The same the other way up.
    Rod,
    Block,
}

const KINDS: [Kind; 4] = [Kind::Flat, Kind::Tool, Kind::Rod, Kind::Block];

/// Where a hand has a thing of size one: its own axes (right, up, front) and its middle, in
/// blocks, as east, up and south are for an entity that looks south.
type Grip = (M3, [f64; 3]);

impl Kind {
    fn of(d: &Drawn) -> Kind {
        if d.solid {
            return Kind::Block;
        }
        if let Some(own) = crate::plugin::content::get().and_then(|c| c.of(&d.item)) {
            return if own.handheld { Kind::Tool } else { Kind::Flat };
        }
        if let Some(look) = crate::plugin::item_looks::on_display(&d.item) {
            return if look.handheld { Kind::Tool } else { Kind::Flat };
        }
        match ITEMS.get(d.item.id as usize).map_or("", |i| i.name) {
            "fishing_rod" | "carrot_on_a_stick" | "warped_fungus_on_a_stick" => Kind::Rod,
            "stick" | "debug_stick" | "bone" | "blaze_rod" | "breeze_rod" | "mace" => Kind::Tool,
            n if ["_sword", "_axe", "_pickaxe", "_shovel", "_hoe", "_spear"].iter().any(|end| n.ends_with(end)) => Kind::Tool,
            _ => Kind::Flat,
        }
    }

    /// What the client does with what a hand holds: the old Java client's steps
    /// (`RenderBiped.renderEquippedItems`, `ItemRenderer.renderItem`), which draw in a space
    /// that has up and south the other way round.
    fn grip(self) -> Grip {
        /// First `b`, then `a`.
        fn then(a: Grip, b: Grip) -> Grip {
            (mul(&a.0, &b.0), add(a.1, apply(&a.0, b.1)))
        }
        let go = |x: f64, y: f64, z: f64| (diag([1.0; 3]), [x, y, z]);
        let of = |turn: M3| (turn, [0.0; 3]);
        // A picture is a plate that goes from one corner to the left and away. (Held by its end
        // it is mirrored, so the side that has it the right way round is the other one.)
        let front = if self == Kind::Flat { -1.0 } else { 1.0 };
        let plate = [
            go(0.0, -0.3, 0.0),
            of(diag([1.5; 3])),
            of(rot_y(50.0)),
            of(rot_z(335.0)),
            go(-0.9375, -0.0625, 0.0),
            go(0.5, 0.5, -0.03125),
            of(diag([-1.0, 1.0, front])),
        ];
        let tool = [go(0.0, 0.1875, 0.0), of(diag([0.625, -0.625, 0.625])), of(rot_x(-100.0)), of(rot_y(45.0))];
        let first: &[Grip] = match self {
            Kind::Flat => &[go(0.25, 0.1875, -0.1875), of(diag([0.375; 3])), of(rot_z(60.0)), of(rot_x(-90.0)), of(rot_z(20.0))],
            Kind::Tool => &tool,
            Kind::Rod => &[&[of(rot_z(180.0)), go(0.0, -0.125, 0.0)], &tool[..]].concat(),
            Kind::Block => &[go(0.0, 0.1875, -0.3125), of(rot_x(20.0)), of(rot_y(45.0)), of(diag([-0.375, -0.375, 0.375])), of(rot_y(90.0))],
        };
        let last = if self == Kind::Block { &[][..] } else { &plate };
        first.iter().chain(last).fold(of(diag([1.0, -1.0, -1.0])), |all, step| then(all, *step))
    }

    /// The hand's place (pixels), Bedrock's angles and size that set what it holds straight, in
    /// the middle and a block large.
    fn undo(self) -> ([f64; 3], [f64; 3], f64) {
        let (axes, middle) = self.grip();
        let size = (0..3).map(|r| axes[r][0] * axes[r][0]).sum::<f64>().sqrt();
        let turn = transpose(&axes.map(|r| r.map(|v| v / size)));
        let [x, y, z] = apply(&turn, middle.map(|v| -v * 16.0 / size));
        ([x, y, -z], angles(&turn, None), 1.0 / size)
    }
}

/// The entity's properties sorted by name, as the client has them; a property's number is its
/// place here. `p00` to `p02`: how far the display is from the entity. `p03`, `p04`: how the
/// display is turned, up and down and round. `p05` to `p18`: its transformation, that is the
/// place, the left rotation (a quaternion), the size and the right rotation. `p19` to `p24`:
/// where the item is in that, and how large.
const PROPERTIES: [&str; 31] = [
    "flint:glide",
    "flint:nth",
    "flint:p00",
    "flint:p01",
    "flint:p02",
    "flint:p03",
    "flint:p04",
    "flint:p05",
    "flint:p06",
    "flint:p07",
    "flint:p08",
    "flint:p09",
    "flint:p10",
    "flint:p11",
    "flint:p12",
    "flint:p13",
    "flint:p14",
    "flint:p15",
    "flint:p16",
    "flint:p17",
    "flint:p18",
    "flint:p19",
    "flint:p20",
    "flint:p21",
    "flint:p22",
    "flint:p23",
    "flint:p24",
    "flint:turn_nth",
    "flint:turn_time",
    "flint:wait",
    "flint:way",
];
/// The whole numbers' places: which change this is, which turn, and the way (`Told.way`).
const WHOLE: [u32; 3] = [1, 27, 30];
/// The places of the times: a change's, a turn's, and how long the change waits.
const TIMES: [u32; 3] = [0, 28, 29];
const NUMBERS: usize = 25;
/// The numbers of the turn and of the transformation, which glide, and the quaternions among
/// these.
const TURN: std::ops::Range<usize> = 3..5;
const SHAPE: std::ops::Range<usize> = 5..19;
const TURNS: [usize; 2] = [8, 15];

/// A turn as a quaternion.
fn to_quat(a: &M3) -> [f64; 4] {
    // (By the largest of its numbers, or little would be left of it.)
    let all = [1.0 + a[0][0] - a[1][1] - a[2][2], 1.0 - a[0][0] + a[1][1] - a[2][2], 1.0 - a[0][0] - a[1][1] + a[2][2], 1.0 + a[0][0] + a[1][1] + a[2][2]];
    let k = (1..4).fold(0, |k, i| if all[i] > all[k] { i } else { k });
    let (xy, xz, yz) = (a[0][1] + a[1][0], a[0][2] + a[2][0], a[1][2] + a[2][1]);
    let (wx, wy, wz) = (a[2][1] - a[1][2], a[0][2] - a[2][0], a[1][0] - a[0][1]);
    let q = [[all[0], xy, xz, wx], [xy, all[1], yz, wy], [xz, yz, all[2], wz], [wx, wy, wz, all[3]]][k];
    let len = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    q.map(|v| v / len)
}

/// What a client is told of one display.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub item: ItemStack,
    /// The entity is itself what is shown: this one of the looks.
    which: Option<u16>,
    /// What is held (`Kind`) times four, and how the display turns to its viewer.
    way: i32,
    p: [f32; NUMBERS],
    /// The count of changes and of turns, and the seconds they take and wait.
    nth: [i32; 2],
    times: [f32; 3],
}

impl Told {
    /// A display whose entity stands `actor` from it. `None`: it shows nothing that can be held.
    pub fn new(d: &Synced, yaw: f32, pitch: f32, actor: [f64; 3]) -> Option<Told> {
        Some(Told::with(drawn(d)?, [pitch as f64, yaw as f64], actor, billboard(d).min(3) as i32))
    }

    /// A thing that is turned by its own steps alone, by an entity at its place.
    pub fn piece(shown: &Drawn) -> Told {
        Told::with(shown.clone(), [0.0; 2], [0.0; 3], 0)
    }

    fn with(shown: Drawn, turn: [f64; 2], actor: [f64; 3], eye: i32) -> Told {
        let s = &shown.steps;
        let place = |v: [f64; 3]| [v[0] * 16.0, v[1] * 16.0, v[2] * -16.0];
        let mut form = s.form;
        // (Bedrock would draw a mirrored thing inside out.)
        if s.size.iter().chain(&form).filter(|v| **v < 0.0).count() % 2 == 1 {
            form[2] = -form[2];
        }
        let left = to_quat(&s.left);
        let mut p = [0.0; NUMBERS];
        let all = [&place(actor.map(|v| -v))[..], &turn, &place(s.at), &left, &s.size, &to_quat(&s.right), &place(s.place), &form];
        for (to, v) in p.iter_mut().zip(all.into_iter().flatten()) {
            *to = v.clamp(-FARTHEST, FARTHEST) as f32 + 0.0;
        }
        let way = Kind::of(&shown) as i32 * 4 + eye;
        Told { item: shown.item, which: shown.thing, way, p, nth: [0; 2], times: [0.0; 3] }
    }

    /// The entity type, and what it has to hold if it is a hand.
    pub fn actor(&self) -> &'static str {
        if self.which.is_some() { LOOK } else { ACTOR }
    }

    pub fn holds(&self) -> Option<&ItemStack> {
        self.which.is_none().then_some(&self.item)
    }

    /// The same after it was `last`: a change that takes `time` seconds from `wait` on, a turn
    /// that takes `turn`.
    pub fn after(mut self, last: &Told, (wait, time): (f64, f64), turn: f64) -> Told {
        let next = |n: i32| n % MOST + 1;
        (self.nth, self.times) = (last.nth, last.times);
        if self.p[SHAPE] != last.p[SHAPE] {
            self.nth[0] = next(last.nth[0]);
            (self.times[0], self.times[2]) = (time.clamp(0.0, 3600.0) as f32, wait.clamp(-3600.0, 3600.0) as f32);
        }
        if self.p[TURN] != last.p[TURN] {
            self.nth[1] = next(last.nth[1]);
            self.times[1] = turn.clamp(0.0, 3600.0) as f32;
        }
        self
    }

    /// Whether a client that was told `last` sees another pose.
    pub fn moved(&self, last: &Told) -> bool {
        self.p != last.p || self.way != last.way || self.which != last.which
    }

    /// The properties as AddActor and SetActorData carry them: the whole numbers, then the
    /// others, of each only those that are not as they were `last`.
    pub fn write(&self, b: &mut Vec<u8>, last: Option<&Told>) {
        let whole = |t: &Told| [t.nth[0], t.nth[1], t.way];
        let (new, old) = (whole(self), last.map(whole));
        let told = |i: &usize| old.is_none_or(|o| o[*i] != new[*i]);
        let which = self.which.filter(|_| last.is_none_or(|l| l.which != self.which));
        b.uvar((0..new.len()).filter(told).count() as u32 + which.is_some() as u32);
        for i in (0..new.len()).filter(told) {
            b.uvar(WHOLE[i]);
            b.zz32(new[i]);
        }
        if let Some(which) = which {
            b.uvar(PROPERTIES.len() as u32);
            b.zz32(which as i32);
        }
        let parts = |t: &Told| -> [f32; 3 + NUMBERS] { std::array::from_fn(|i| if i < 3 { t.times[i] } else { t.p[i - 3] }) };
        let (new, old) = (parts(self), last.map(parts));
        let told = |i: &usize| old.is_none_or(|o| o[*i] != new[*i]);
        b.uvar((0..new.len()).filter(told).count() as u32);
        for i in (0..new.len()).filter(told) {
            b.uvar(if i < 3 { TIMES[i] } else { i as u32 - 1 });
            b.f32_le(new[i]);
        }
    }
}

/// The body of SyncActorProperty: the properties' definitions, of a hand or of the entity that is one of so many `looks`.
pub fn property_definitions(looks: Option<usize>) -> Compound {
    let whole = |i: usize| WHOLE.contains(&(i as u32)).then_some(MOST);
    let names = PROPERTIES.iter().enumerate().map(|(i, name)| (*name, whole(i)));
    let props = names.chain(looks.map(|n| (WHICH, Some(n as i32 - 1)))).map(|(name, most)| {
        let mut c = Compound::new();
        c.insert("name", Tag::String(name.into()));
        if let Some(most) = most {
            c.insert("type", Tag::Int(0));
            c.insert("min", Tag::Int(0));
            c.insert("max", Tag::Int(most));
        } else {
            c.insert("type", Tag::Int(1));
            c.insert("min", Tag::Float(-FARTHEST as f32));
            c.insert("max", Tag::Float(FARTHEST as f32));
        }
        Tag::Compound(c)
    });
    let mut c = Compound::new();
    c.insert("properties", Tag::List(10, props.collect()));
    c.insert("type", Tag::String(if looks.is_some() { LOOK } else { ACTOR }.into()));
    c
}

/// What the client works out before it draws the entity, on every frame something moves: where
/// everything is, `v.p03` to `v.p18`, and the turns as angles (`v.a..`, `v.b..`).
/// (In pieces of a length that is known to work.)
fn each_frame() -> Vec<String> {
    let q = |name: &str| format!("q.property('flint:{name}')");
    let p = |i: usize| q(&format!("p{i:02}"));
    // Where each number is when a change is first heard of, and how much of it is done.
    let from = |s: &mut String, range: std::ops::Range<usize>, drawn: &str| {
        for i in range {
            let _ = write!(s, "v.f{i:02}=v.new?({drawn}?v.p{i:02}:{}):v.f{i:02};", p(i));
        }
    };
    let share = |time: &str, since: &str| format!("{time}>0?math.clamp((q.life_time-{since})/{time},0,1):1");

    let mut turn = format!("v.new=v.turn!={};", q("turn_nth"));
    from(&mut turn, TURN, "v.turn>=0");
    let _ = write!(turn, "v.turned=v.new?q.life_time:v.turned;v.turn={};", q("turn_nth"));
    let _ = write!(turn, "v.round={};", share(&q("turn_time"), "v.turned"));
    for i in TURN {
        let _ = write!(turn, "v.p{i:02}=math.lerprotate(v.f{i:02},{},v.round);", p(i));
    }

    let mut start = String::new();
    from(&mut start, SHAPE, "v.nth>=0");
    let mut pose = String::new();
    let _ = write!(pose, "v.since=v.new?q.life_time+{}:v.since;v.nth={};", q("wait"), q("nth"));
    let _ = write!(pose, "v.done={};", share(&q("glide"), "v.since"));
    for i in SHAPE.filter(|i| !TURNS.iter().any(|t| (*t..t + 4).contains(i))) {
        let _ = write!(pose, "v.p{i:02}=math.lerp(v.f{i:02},{},v.done);", p(i));
    }
    let how = format!("v.eye=math.mod({0},4);v.kind=math.floor({0}/4);", q("way"));
    let turn = format!("(v.turn!={}||v.round<1)?{{{turn}}};", q("turn_nth"));
    let mut all = vec![how, turn, format!("v.new=v.nth!={};v.go=v.new||v.done<1;", q("nth"))];
    all.extend([start, pose].map(|s| format!("v.go?{{{s}}};")));
    for (t, a) in TURNS.into_iter().zip(["a", "b"]) {
        let mut pose = String::new();
        // Java's way from one quaternion to another (JOML's `slerp`): the shorter one.
        let both = (t..t + 4).map(|i| format!("v.f{i:02}*{}", p(i))).collect::<Vec<_>>().join("+");
        let _ = write!(pose, "v.dot={both};v.sign=v.dot<0?-1:1;v.arc=math.acos(math.min(v.dot*v.sign,1));");
        pose.push_str("v.old=v.arc>0.1?math.sin((1-v.done)*v.arc)/math.sin(v.arc):1-v.done;");
        pose.push_str("v.now=(v.arc>0.1?math.sin(v.done*v.arc)/math.sin(v.arc):v.done)*v.sign;");
        for i in t..t + 4 {
            let _ = write!(pose, "v.p{i:02}=v.old*v.f{i:02}+v.now*{};", p(i));
        }
        // A quaternion as a turn round, a turn over and another turn round. (No other way of
        // writing it in a bone's angles holds for every turn without a case of its own.)
        let [x, y, z, w] = [0, 1, 2, 3].map(|i| format!("v.p{:02}", t + i));
        let _ = write!(pose, "v.half=math.atan2({y},{w});v.side=math.atan2({z},{x});");
        let _ = write!(pose, "v.{a}x=2*math.atan2(math.sqrt({x}*{x}+{z}*{z}),math.sqrt({y}*{y}+{w}*{w}));");
        let _ = write!(pose, "v.{a}y=v.side-v.half;v.{a}z=0-v.side-v.half;");
        all.push(format!("v.go?{{{pose}}};"));
    }
    all
}

/// The bones, each in the one before it. (A bone goes to its place, is turned and then sized.)
const BONES: [&str; 7] = ["flint_place", "flint_left", "flint_size", "flint_right", "flint_round", "flint_item", "rightItem"];

/// `name`: the animation; without the hand itself if nothing is to be held.
fn animation(name: &str, hand: bool) -> Json {
    let holds = hand;
    let by_kind = |f: &dyn Fn(Kind) -> f64| {
        let [a, b, c, d] = KINDS.map(|k| num(f(k)));
        format!("v.kind==0?{a}:(v.kind==1?{b}:(v.kind==2?{c}:{d}))")
    };
    let own = |first: usize| [0, 1, 2].map(|i| format!("v.p{:02}", first + i));
    let hand = [0, 1, 2].map(|i| (by_kind(&|k| k.undo().0[i]), by_kind(&|k| k.undo().1[i])));
    let hand_size = [(); 3].map(|_| by_kind(&|k| k.undo().2));
    let told = |first: usize| [0, 1, 2].map(|i| format!("q.property('flint:p{:02}')", first + i));
    let (hand_at, hand_turn) = (hand.clone().map(|h| h.0), hand.map(|h| h.1));
    let bones = [
        json!({
            "position": told(0),
            "rotation": ["v.eye>1?q.rotation_to_camera(0):v.p03", "(v.eye==1||v.eye==3)?q.rotation_to_camera(1):v.p04", 0],
        }),
        json!({ "position": own(5), "rotation": ["v.ax", "v.ay", 0] }),
        json!({ "rotation": [0, "v.az", 0], "scale": own(12) }),
        json!({ "rotation": ["v.bx", "v.by", 0] }),
        json!({ "rotation": [0, "v.bz", 0] }),
        json!({ "position": told(19), "scale": told(22) }),
        json!({ "position": hand_at, "rotation": hand_turn, "scale": hand_size }),
    ];
    json!({
        "format_version": "1.8.0",
        "animations": {
            name: {
                "loop": true,
                "animation_length": 3600,
                "bones": BONES.into_iter().zip(bones).take(if holds { BONES.len() } else { BONES.len() - 1 }).map(|(n, b)| (n.to_string(), b)).collect::<serde_json::Map<_, _>>(),
            }
        }
    })
}

/// The bones, one in the other, with what is in one of them.
fn shape(identifier: String, size: [usize; 2], bones: &[&str], (at, cubes): (usize, Json)) -> Json {
    let bone = |(i, name): (usize, &&str)| {
        let mut b = json!({ "name": name, "pivot": [0, 0, 0] });
        if i > 0 {
            b["parent"] = json!(bones[i - 1]);
        }
        if i == at {
            b["cubes"] = cubes.clone();
        }
        b
    };
    json!({
        "format_version": "1.12.0",
        "minecraft:geometry": [{
            "description": {
                "identifier": identifier,
                "texture_width": size[0],
                "texture_height": size[1],
                "visible_bounds_width": 16,
                "visible_bounds_height": 16,
                "visible_bounds_offset": [0, 0, 0],
            },
            "bones": bones.iter().enumerate().map(bone).collect::<Vec<Json>>(),
        }],
    })
}

/// How a client begins to draw either.
fn scripts() -> Json {
    json!({
        "initialize": ["v.nth=-1;v.done=1;v.turn=-1;v.round=1;"],
        "pre_animation": each_frame(),
        "animate": ["pose"],
    })
}

/// Something made of boxes that `LOOK` can be.
pub struct Thing {
    /// The file with its pictures, without its ending: one under the other, each sixteen wide and high as `cubes` count.
    pub picture: String,
    pub tiles: usize,
    /// Whether anything of it is half seen through.
    pub clear: bool,
    /// Round its middle, as an entity has them.
    pub cubes: Vec<Json>,
}

/// The files of `LOOK`, which can be each of these things.
pub fn thing_files(things: &[Thing]) -> Vec<(String, Vec<u8>)> {
    if things.is_empty() {
        return Vec::new();
    }
    let text = |v: Json| serde_json::to_vec(&v).unwrap_or_default();
    // Which has the same boxes first.
    let mut first: HashMap<(usize, Vec<u8>), usize> = HashMap::new();
    let boxes: Vec<usize> = things.iter().enumerate().map(|(n, t)| *first.entry((t.tiles, text(json!(t.cubes)))).or_insert(n)).collect();
    let named = |n: usize| if n == 0 { "default".to_string() } else { format!("look{n}") };
    let all = |f: &dyn Fn(usize) -> String| (0..things.len()).map(|n| (named(n), json!(f(n)))).collect::<serde_json::Map<_, _>>();
    let array = |f: &dyn Fn(usize) -> String| (0..things.len()).map(f).collect::<Vec<_>>();
    let of = |array: &str| format!("Array.{array}[q.property('{WHICH}')]");
    let controller = json!({
        "format_version": "1.8.0",
        "render_controllers": { "controller.render.flint.look": {
            "arrays": {
                "geometries": { "Array.shapes": array(&|n| format!("Geometry.{}", named(n))) },
                "materials": { "Array.looks": array(&|n| if things[n].clear { "Material.blended" } else { "Material.default" }.to_string()) },
                "textures": { "Array.pictures": array(&|n| format!("Texture.{}", named(n))) },
            },
            "geometry": of("shapes"),
            "materials": [{ "*": of("looks") }],
            "textures": [of("pictures")],
        } }
    });
    let entity = json!({
        "format_version": "1.10.0",
        "minecraft:client_entity": { "description": {
            "identifier": LOOK,
            "materials": { "default": "entity_alphatest", "blended": "entity_alphablend" },
            "textures": all(&|n| things[n].picture.clone()),
            "geometry": all(&|n| format!("geometry.flint.stand_{}", boxes[n])),
            "animations": { "pose": "animation.flint.look" },
            "scripts": scripts(),
            "render_controllers": ["controller.render.flint.look"],
        } }
    });
    let last = BONES.len() - 2;
    // (Heads differ in their pictures only.)
    let shapes = things.iter().enumerate().filter(|(n, _)| boxes[*n] == *n).map(|(n, t)| {
        let shape = shape(format!("geometry.flint.stand_{n}"), [16, 16 * t.tiles], &BONES[..=last], (last, json!(t.cubes)));
        (format!("models/entity/flint_stand_{n}.geo.json"), text(shape))
    });
    let others = [
        ("animations/flint_look.animation.json", animation("animation.flint.look", false)),
        ("entity/flint_look.entity.json", entity),
        ("render_controllers/flint_look.json", controller),
    ];
    shapes.chain(others.map(|(path, v)| (path.to_string(), text(v)))).collect()
}

static OFFERED: AtomicBool = AtomicBool::new(false);

/// Whether the owner wants it (`display_entity`); said once, before the packs are made.
pub fn configure(wanted: bool) {
    OFFERED.store(wanted, Relaxed);
}

/// Whether the packs have it.
pub fn offered() -> bool {
    OFFERED.load(Relaxed)
}

/// What goes into the packs.
pub fn files() -> &'static [(String, Vec<u8>)] {
    if offered() { made() } else { &[] }
}

/// The entity's files, for each of the packs.
fn made() -> &'static [(String, Vec<u8>)] {
    static T: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    T.get_or_init(|| {
        let text = |v: Json| serde_json::to_vec(&v).unwrap_or_default();
        // (A speck of nothing: that a client draws an entity without a single box is not known.)
        let speck = json!([{ "origin": [-0.05, -0.05, -0.05], "size": [0.1, 0.1, 0.1], "uv": [0, 0] }]);
        let geometry = shape("geometry.flint.hand".into(), [16, 16], &BONES, (0, speck));
        let entity = json!({
            "format_version": "1.10.0",
            "minecraft:client_entity": {
                "description": {
                    "identifier": ACTOR,
                    "materials": { "default": "entity_alphatest" },
                    "textures": { "default": "textures/entity/flint/hand" },
                    "geometry": { "default": "geometry.flint.hand" },
                    "animations": { "pose": "animation.flint.hand" },
                    "scripts": scripts(),
                    "render_controllers": ["controller.render.default"],
                    "enable_attachables": true,
                }
            }
        });
        vec![
            ("textures/entity/flint/hand.png".into(), crate::skin::image::Image::new(16, 16).encode_png()),
            ("models/entity/flint_hand.geo.json".into(), text(geometry)),
            ("animations/flint_hand.animation.json".into(), text(animation("animation.flint.hand", true))),
            ("entity/flint_hand.entity.json".into(), text(entity)),
        ]
    })
}

/// What tells these files from those of another version (which a client may have from another
/// server or from before an update). Never 0.
pub fn mark() -> u64 {
    static T: OnceLock<u64> = OnceLock::new();
    *T.get_or_init(|| {
        let bytes = made().iter().flat_map(|(name, data)| name.bytes().chain(data.iter().copied()));
        bytes.fold(0xcbf2_9ce4_8422_2325u64, |n, b| (n ^ b as u64).wrapping_mul(0x100_0000_01b3)) | 1
    })
}

#[cfg(test)]
mod tests {
    use super::super::display::{from_quat, vec3};
    use super::super::held::bone;
    use super::super::held::tests::{display, item, java, near, points, turn};
    use super::super::molang::Actor;
    use super::*;
    use crate::game::mob::data::Value;
    use crate::game::mob::types_gen::id as ty;

    const ONE: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    /// A client that has the pack and one of the entities.
    struct Client {
        hand: Actor,
        before: Vec<String>,
        bones: Vec<Json>,
        /// The boxes it is drawn as itself.
        cubes: Json,
        told: Told,
    }

    type Pack = [(String, Vec<u8>)];

    fn file(pack: &Pack, name: &str) -> Json {
        serde_json::from_slice(&pack.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("no {name}")).1).unwrap()
    }

    impl Client {
        fn new(told: &Told) -> Client {
            Client::with(made(), told)
        }

        fn with(pack: &Pack, told: &Told) -> Client {
            let kind = told.actor().strip_prefix("flint:").unwrap();
            let entity = file(pack, &format!("entity/flint_{kind}.entity.json"));
            let entity = &entity["minecraft:client_entity"]["description"];
            assert_eq!(entity["identifier"], told.actor());
            let scripts = &entity["scripts"];
            let list = |v: &Json| v.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>();
            let geometry = file(pack, &told.which.map_or("models/entity/flint_hand.geo.json".into(), |n| format!("models/entity/flint_stand_{n}.geo.json")));
            let moves = file(pack, &format!("animations/flint_{kind}.animation.json"));
            let bones = geometry["minecraft:geometry"][0]["bones"].as_array().unwrap().iter();
            let mut parent = Json::Null;
            let bones = bones
                .map(|b| {
                    assert_eq!((&b["parent"], &b["pivot"]), (&parent, &json!([0, 0, 0])));
                    parent = b["name"].clone();
                    moves["animations"][entity["animations"]["pose"].as_str().unwrap()]["bones"][b["name"].as_str().unwrap()].clone()
                })
                .collect();
            let mut c = Client {
                hand: Actor::default(),
                before: list(&scripts["pre_animation"]),
                bones,
                cubes: geometry["minecraft:geometry"][0]["bones"][5]["cubes"].clone(),
                told: told.clone(),
            };
            for s in list(&scripts["initialize"]) {
                c.hand.run(&s);
            }
            c.hear(told, None);
            c
        }

        fn hear(&mut self, told: &Told, last: Option<&Told>) {
            let mut b = Vec::new();
            told.write(&mut b, last);
            let mut r = crate::net::buf::Reader::new(&b);
            for _ in 0..r.uvar().unwrap() {
                let (i, v) = (r.uvar().unwrap(), r.zz32().unwrap());
                if i as usize == PROPERTIES.len() {
                    assert_eq!(Some(v as u16), told.which);
                    continue;
                }
                assert!(WHOLE.contains(&i) && (0..=MOST).contains(&v));
                self.hand.properties.insert(PROPERTIES[i as usize].into(), v as f64);
            }
            for _ in 0..r.uvar().unwrap() {
                let (i, v) = (r.uvar().unwrap(), r.f32_le().unwrap());
                assert!(!WHOLE.contains(&i));
                self.hand.properties.insert(PROPERTIES[i as usize].into(), v as f64);
            }
            assert_eq!(r.remaining(), 0);
            assert_eq!(self.hand.properties.len(), PROPERTIES.len());
        }

        /// The display changes: what the server sends of it.
        fn go(&mut self, d: &Synced, actor: [f64; 3], (yaw, pitch): (f32, f32), glide: (f64, f64), turn: f64) {
            let new = Told::new(d, yaw, pitch, actor).unwrap().after(&self.told, glide, turn);
            let last = std::mem::replace(&mut self.told, new.clone());
            self.hear(&new, Some(&last));
        }

        fn frame(&mut self, life: f64) {
            self.hand.life = life;
            for s in self.before.clone() {
                self.hand.run(&s);
            }
        }

        /// Where a point of the item (from its middle, in blocks) is drawn from the entity.
        fn point(&mut self, p: [f64; 3]) -> [f64; 3] {
            let kind = KINDS[self.hand.vars["v.kind"] as usize];
            let (axes, middle) = kind.grip();
            self.in_bones(add(middle, apply(&axes, p)).map(|v| v * 16.0))
        }

        /// The same for a corner of the first of its boxes: which end of each axis.
        fn corner(&mut self, end: [bool; 3]) -> [f64; 3] {
            let of = |what: &str| -> [f64; 3] { std::array::from_fn(|i| self.cubes[0][what][i].as_f64().unwrap()) };
            let (from, size, pivot) = (of("origin"), of("size"), of("pivot"));
            // (The last axis goes north in a shape: the far end of a box is the near one in it.)
            let ends = [end[0], end[1], !end[2]];
            let p: [f64; 3] = std::array::from_fn(|i| from[i] + if ends[i] { size[i] } else { 0.0 } - pivot[i]);
            let turned = apply(&bone(of("rotation")), [p[0], p[1], -p[2]]);
            self.in_bones(add([pivot[0], pivot[1], -pivot[2]], turned))
        }

        fn in_bones(&mut self, mut p: [f64; 3]) -> [f64; 3] {
            for b in self.bones.clone().iter().rev() {
                let mut three = |what: &str, or: f64| -> [f64; 3] {
                    std::array::from_fn(|i| match &b[what][i] {
                        Json::String(s) => self.hand.value(s),
                        Json::Null => or,
                        n => n.as_f64().unwrap(),
                    })
                };
                let (at, turned, size) = (three("position", 0.0), three("rotation", 0.0), three("scale", 1.0));
                p = add([at[0], at[1], -at[2]], apply(&bone(turned), std::array::from_fn(|i| p[i] * size[i])));
            }
            p.map(|v| v / 16.0)
        }
    }

    #[test]
    fn a_hand_holds_things_as_others_found_it_does() {
        // GeyserDisplayEntity's animation turns the hand by these angles, and pictures stand
        // upright: their front to the north and their right to the west, as Java's do.
        let axes = mul(&bone([285.9, 348.0, 345.0]), &Kind::Flat.grip().0);
        for (axis, to) in [([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]), ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]), ([0.0, 0.0, 1.0], [0.0, 0.0, -1.0])] {
            near(apply(&axes, axis).map(|v| v / 0.5625), to, 0.015);
        }
        // The Bedrock wiki turns an armour stand's arm so, and a block is square to the world
        // but for the turn round, which it takes back by the stand's own.
        let axes = mul(&bone([-200.0, 35.0, 0.0]), &Kind::Block.grip().0);
        near(apply(&axes, [0.0, 1.0, 0.0]).map(f64::abs), [0.0, 0.375, 0.0], 1e-3);
        for kind in KINDS {
            let (at, turned, size) = kind.undo();
            let (axes, middle) = kind.grip();
            for p in points() {
                let held = add(middle, apply(&axes, p)).map(|v| v * 16.0 * size);
                near(add([at[0], at[1], -at[2]], apply(&bone(turned), held)).map(|v| v / 16.0), p, 1e-9);
            }
        }
    }

    #[test]
    fn a_quaternion_is_the_turn_it_was_made_of() {
        for axis in 0..3 {
            for deg in [0.0, 1.0, 90.0, 179.0, 180.0, 200.0, -90.0] {
                for other in [turn(0, 90.0), turn(1, 180.0), turn(2, -30.0)] {
                    let a = mul(&from_quat(turn(axis, deg)), &from_quat(other));
                    let b = from_quat(to_quat(&a).map(|v| v as f32));
                    (0..3).for_each(|r| near(a[r], b[r], 1e-6));
                }
            }
        }
    }

    /// Displays of every kind, turned and stretched at random.
    fn any(rng: &mut fastrand::Rng, name: &str) -> Synced {
        let block = name.starts_with("block:");
        let mut d = display(if block { ty::BLOCK_DISPLAY } else { ty::ITEM_DISPLAY });
        if block {
            d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(1);
        } else {
            d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item(name);
        }
        change(rng, &mut d);
        d
    }

    fn change(rng: &mut fastrand::Rng, d: &mut Synced) {
        let mut number = |by: f32| (rng.f32() * 2.0 - 1.0) * by;
        let mut quat = || {
            let q = [number(1.0), number(1.0), number(1.0), number(1.0)];
            let len = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-3);
            Value::Quat(q.map(|v| v / len))
        };
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = quat();
        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = quat();
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([number(3.0).abs() + 0.1, number(3.0).abs() + 0.1, number(3.0).abs() + 0.1]);
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([number(4.0), number(4.0), number(4.0)]);
    }

    fn item_of(name: &str) -> Value {
        item(name)
    }

    const THINGS: [&str; 6] = ["diamond", "iron_sword", "stick", "fishing_rod", "stone", "block:stone"];

    /// Where Java draws a point of what a display shows.
    fn wanted(d: &Synced, yaw: f32, pitch: f32, p: [f64; 3]) -> [f64; 3] {
        if d.ty == ty::ITEM_DISPLAY { java(d, yaw, pitch, &rot_y(180.0), p) } else { java(d, yaw, pitch, &ONE, add(p, [0.5; 3])) }
    }

    #[test]
    fn things_are_drawn_where_java_draws_them() {
        let mut rng = fastrand::Rng::with_seed(7);
        for name in THINGS {
            for _ in 0..40 {
                let mut d = any(&mut rng, name);
                let (yaw, pitch) = (rng.f32() * 400.0 - 200.0, rng.f32() * 180.0 - 90.0);
                let actor = [0; 3].map(|_| rng.f64() * 4.0 - 2.0);
                let mut c = Client::new(&Told::new(&d, yaw, pitch, actor).unwrap());
                c.frame(3.0);
                for p in points() {
                    near(add(actor, c.point(p)), wanted(&d, yaw, pitch, p), 2e-3);
                }
                // Turned to its viewer, its own way or half.
                for (billboard, by_eye) in [(1, [false, true]), (2, [true, false]), (3, [true, true])] {
                    d.vals[m::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS as usize] = Value::Byte(billboard);
                    c.go(&d, [0.0; 3], (yaw, pitch), (0.0, 0.0), 0.0);
                    c.hand.eye = [rng.f64() * 180.0 - 90.0, rng.f64() * 360.0 - 180.0];
                    c.frame(4.0);
                    let eye = c.hand.eye.map(|v| v as f32);
                    let (pitch, yaw) = (if by_eye[0] { eye[0] } else { pitch }, if by_eye[1] { eye[1] } else { yaw });
                    for p in points() {
                        near(c.point(p), wanted(&d, yaw, pitch, p), 2e-3);
                    }
                }
            }
        }
    }

    /// The way of the Java client from one transformation to another (`Transformation`'s parts
    /// each by themselves, the turns by JOML's `slerp`).
    fn between(a: &Synced, b: &Synced, way: f32) -> Synced {
        let mut d = b.clone();
        for id in [m::DISPLAY_SCALE, m::DISPLAY_TRANSLATION] {
            let (x, y) = (vec3(a, id, [0.0; 3]), vec3(b, id, [0.0; 3]));
            d.vals[id as usize] = Value::Vec3(std::array::from_fn(|i| x[i] + (y[i] - x[i]) * way));
        }
        for id in [m::DISPLAY_LEFT_ROTATION, m::DISPLAY_RIGHT_ROTATION] {
            let (Value::Quat(x), Value::Quat(y)) = (a.get(id), b.get(id)) else { panic!() };
            let dot: f32 = (0..4).map(|i| x[i] * y[i]).sum();
            let arc = dot.abs().min(1.0).acos();
            let (old, new) = if arc > 1e-3 { (((1.0 - way) * arc).sin() / arc.sin(), (way * arc).sin() / arc.sin()) } else { (1.0 - way, way) };
            d.vals[id as usize] = Value::Quat(std::array::from_fn(|i| x[i] * old + y[i] * new * dot.signum()));
        }
        d
    }

    #[test]
    fn a_display_changes_as_it_does_on_java() {
        let mut rng = fastrand::Rng::with_seed(11);
        for name in THINGS {
            for _ in 0..25 {
                let a = any(&mut rng, name);
                let mut b = a.clone();
                change(&mut rng, &mut b);
                let mut c = Client::new(&Told::new(&a, 170.0, 10.0, [1.0, 0.0, 0.0]).unwrap());
                c.frame(1.0);
                // A new shape in two seconds that start half a second on, a turn in one.
                c.go(&b, [0.0, 0.0, 2.0], (-150.0, 30.0), (0.5, 2.0), 1.0);
                for (life, way, round) in [(5.0, 0.0, 0.0), (5.5, 0.0, 0.5), (6.0, 0.25, 1.0), (6.75, 0.625, 1.0), (7.5, 1.0, 1.0), (60.0, 1.0, 1.0)] {
                    c.frame(life);
                    let d = between(&a, &b, way);
                    for p in points() {
                        near(add([0.0, 0.0, 2.0], c.point(p)), wanted(&d, 170.0 + 40.0 * round, 10.0 + 20.0 * round, p), 6e-3);
                    }
                }
                // Another change on the way goes on from there; one without a time is there.
                let to = any(&mut rng, name);
                c.go(&a, [0.0; 3], (0.0, 0.0), (0.0, 1.0), 0.0);
                c.frame(70.0);
                c.frame(70.5);
                let half = between(&b, &a, 0.5);
                near(c.point([0.0; 3]), wanted(&half, 0.0, 0.0, [0.0; 3]), 6e-3);
                c.go(&to, [0.0; 3], (0.0, 0.0), (0.0, 1.0), 0.0);
                c.frame(70.5);
                near(c.point([0.0; 3]), wanted(&half, 0.0, 0.0, [0.0; 3]), 6e-3);
                c.go(&b, [0.0; 3], (0.0, 0.0), (0.0, 0.0), 0.0);
                c.frame(70.6);
                points().for_each(|p| near(c.point(p), wanted(&b, 0.0, 0.0, p), 3e-3));
            }
        }
    }

    /// A display of something that a resource pack draws of boxes: each corner is where Java has it.
    #[test]
    fn what_packs_make_of_boxes_stands_where_java_has_it() {
        use crate::game::mob::decor::display::ITEM_CONTEXTS;
        use crate::plugin::content::{Declared, Registry, check, get, tests::with_content};
        use crate::plugin::{PackEdition, PackFile, zip};
        let (from, to, origin) = ([2.0, 0.0, 4.0], [6.0, 10.0, 15.0], [8.0, 6.0, 1.0]);
        let (turned, off, sizes) = ([10.0, 20.0, 30.0], [1.0, 2.0, 3.0], [0.5, 0.75, 1.25]);
        let model = json!({
            "textures": { "all": "cool:item/chair" },
            "display": { "fixed": { "rotation": turned, "translation": off, "scale": sizes } },
            "elements": [{ "from": from, "to": to, "rotation": { "origin": origin, "axis": "y", "angle": 22.5 }, "faces": { "up": { "texture": "#all" } } }],
        });
        let other = json!({ "textures": { "all": "cool:item/chair" }, "elements": [{ "from": from, "to": to, "faces": { "up": { "texture": "#all" } } }] });
        let item = |name: &str| json!({ "model": { "type": "model", "model": format!("cool:item/{name}") } }).to_string().into_bytes();
        let files = [
            ("items/chair.json", item("chair")),
            ("items/table.json", item("table")),
            ("models/item/chair.json", model.to_string().into_bytes()),
            ("models/item/table.json", other.to_string().into_bytes()),
            ("textures/item/chair.png", crate::skin::image::Image::new(16, 16).encode_png()),
        ];
        let files = files.map(|(path, contents)| ("cool".to_string(), PackFile { edition: PackEdition::Java, path: format!("cool/{path}"), contents }));
        let _content = with_content(Registry::build(check(Declared { pack_files: files.into(), ..Default::default() }), 900).unwrap());
        let pack: Vec<(String, Vec<u8>)> = zip::read(&get().unwrap().bedrock_pack().unwrap().zip);
        assert_eq!(crate::plugin::item_looks::things(), 2);
        let Some(Tag::List(10, list)) = property_definitions(Some(2)).get("properties").cloned() else { panic!() };
        assert_eq!((list.len(), WHICH > PROPERTIES[30]), (32, true));

        let shown = |name: &str| Value::Item(crate::command::args::item_stack(&format!("stick[item_model=\"cool:{name}\"]")).unwrap());
        let mut rng = fastrand::Rng::with_seed(3);
        for context in ["none", "fixed"] {
            for _ in 0..20 {
                let mut d = display(ty::ITEM_DISPLAY);
                change(&mut rng, &mut d);
                d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = shown("chair");
                d.vals[m::ITEM_DISPLAY_ITEM_DISPLAY as usize] = Value::Byte(ITEM_CONTEXTS.iter().position(|c| *c == context).unwrap() as u8);
                let (yaw, pitch) = (rng.f32() * 400.0 - 200.0, rng.f32() * 180.0 - 90.0);
                let (now, next) = (Told::new(&d, yaw, pitch, [0.0; 3]).unwrap(), (0.0, 0.0));
                assert_eq!((super::super::display::form(&d, yaw, pitch), now.actor(), now.holds()), (super::super::display::Form::Thing, LOOK, None));
                let mut c = Client::with(&pack, &now);
                c.frame(1.0);
                for n in 0..8 {
                    let end = [n & 1 != 0, n & 2 != 0, n & 4 != 0];
                    let p: [f64; 3] = std::array::from_fn(|i| if end[i] { to[i] } else { from[i] } - origin[i]);
                    let p = add(origin, apply(&rot_y(22.5), p)).map(|v| v / 16.0 - 0.5);
                    let p = if context == "fixed" {
                        let turn = mul(&mul(&rot_x(turned[0]), &rot_y(turned[1])), &rot_z(turned[2]));
                        add(off.map(|v| v / 16.0), apply(&turn, std::array::from_fn(|i| p[i] * sizes[i])))
                    } else {
                        p
                    };
                    near(c.corner(end), wanted(&d, yaw, pitch, p), 3e-3);
                }
                // Something else in its place is the same entity.
                d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = shown("table");
                let other = Told::new(&d, yaw, pitch, [0.0; 3]).unwrap().after(&now, next, 0.0);
                assert!(other.moved(&now) && other.which != now.which && other.actor() == LOOK);
                d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item_of("stick");
                assert_eq!(super::super::display::form(&d, yaw, pitch), super::super::display::Form::Held);
            }
        }
    }

    #[test]
    fn a_client_is_told_what_changed() {
        let mut d = any(&mut fastrand::Rng::with_seed(1), "stone");
        let first = Told::new(&d, 0.0, 0.0, [0.0; 3]).unwrap();
        let mut b = Vec::new();
        first.write(&mut b, None);
        assert!(b.len() < 150, "{}", b.len());
        let same = Told::new(&d, 0.0, 0.0, [0.0; 3]).unwrap().after(&first, (0.0, 1.0), 0.0);
        assert!(!same.moved(&first) && same == first);
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([9.0, 0.0, 0.0]);
        let mut last = first;
        for n in (1..=MOST).chain([1]) {
            d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([n as f32 / 7.0 + 9.0 * (last.nth[0] == MOST) as u8 as f32, 0.0, 0.0]);
            let new = Told::new(&d, 0.0, 0.0, [0.0; 3]).unwrap().after(&last, (0.0, 1.0), 0.0);
            assert_eq!((new.nth, new.moved(&last)), ([n, 0], true));
            last = new;
        }
        // Only what changed: its number, and one place.
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([5.0, 0.0, 0.0]);
        let new = Told::new(&d, 0.0, 0.0, [0.0; 3]).unwrap().after(&last, (0.0, 1.0), 0.0);
        let mut b = Vec::new();
        new.write(&mut b, Some(&last));
        assert_eq!(b.len(), 1 + 2 + 1 + 5);
        let names = property_definitions(None);
        let Some(Tag::List(10, list)) = names.get("properties") else { panic!() };
        assert_eq!(list.len(), PROPERTIES.len());
        assert!(each_frame().iter().all(|s| s.len() < 1400), "as long as the longest a client is known to have run");
        assert!(PROPERTIES.len() <= 32 && PROPERTIES.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn a_mirrored_thing_is_turned_round_instead() {
        let mut d = display(ty::BLOCK_DISPLAY);
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(1);
        for (size, mirrored) in [([-1.0, 1.0, 2.0], true), ([-1.0, -1.0, 2.0], false), ([-1.0, -1.0, -2.0], true)] {
            d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3(size);
            let mut c = Client::new(&Told::new(&d, 0.0, 0.0, [0.0; 3]).unwrap());
            c.frame(0.0);
            for p in points() {
                near(c.point(p), wanted(&d, 0.0, 0.0, if mirrored { [p[0], p[1], -p[2]] } else { p }), 2e-3);
            }
        }
    }
}
