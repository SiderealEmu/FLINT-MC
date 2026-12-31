//! Item displays, and block displays that are turned or stretched, for Bedrock clients without a
//! pack of Flint's (`hand` is for those that have one): they have no such entities, so an
//! invisible fox holds the item, and animations every client has
//! put the item where the Java client draws the display. Map makers do the same with
//! `/playanimation` ("FMBE"); no resource pack is needed.
//!
//! The animations read variables of the entity, and the packet that plays an animation
//! (AnimateEntity) carries an expression that may set them:
//!
//! - `animation.player.sleeping` lays the fox down (`root`),
//! - `animation.creeper.swelling` sizes its body and its head, up and sideways alike,
//! - `animation.warden.move` and `animation.player.attack.rotations` turn its body,
//! - `animation.ender_dragon.neck_head_movement` moves and turns its head.
//!
//! So a point `i` of the held item is drawn at `root (body D (move + head D (HAND + i)) - ROOT)`
//! pixels from the fox, with `D` the sizes. The constants follow from the formulas on
//! <https://wiki.bedrock.dev/commands/display-entities>; the tests check that a pose worked
//! out here comes out where it should by that chain. One axis of an item can have a size of
//! its own, or two the same one: a block with three different sizes gets the nearest shape.
//!
//! What moves or turns all the time cannot be told a new pose each time: a client leaves out most
//! expressions that others follow within a few ticks. So its fox gets one expression for good,
//! which reads the body's angles from numbers of the actor (`Lead`), and then only these are sent.
//!
//! Seen on an Xbox (1.26.71): displays that stand, lie or turn in steps are in their place, and
//! so is one that glided once. Poses sent every tick or two were followed now and then only. One that turns to its viewer (`billboard`) was a little off.
//! (Another way, not seen on a device yet: `hand.rs`.)

use super::display::{M3, billboard, from_quat, mul, quat, rot_x, rot_y, vec3};
use super::packets::{ANIMATE_ENTITY, SET_ACTOR_DATA};
use crate::data::blocks;
use crate::data::items::{self, ITEMS};
use crate::game::ItemStack;
use crate::game::mob::data::{Synced, Value};
use crate::game::mob::types_gen::{id as ty, meta as m};
use crate::net::buf::{Put, Reader};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Where the middle of a block and of a flat item is in the fox's mouth, and the point of
/// its body that stays at the fox's place. In pixels, right-handed (east, up and south of a
/// fox that looks south; Bedrock's models have the last axis the other way round).
const HAND_BLOCK: [f64; 3] = [0.0, -5.0, 8.0];
const HAND_FLAT: [f64; 3] = [0.0776557, -4.0156863, 6.9243666];
const ROOT: [f64; 3] = [0.0, 16.0, -0.125];
/// How large the fox holds a block and a flat item, in blocks.
const SIZE_BLOCK: f64 = 7.0 / 32.0;
const SIZE_FLAT: f64 = 8.0 / 17.0;
/// How far a flat item is turned in its plane, in degrees.
const TILT: f64 = 25.0;

/// The animations that stay on, each on a controller of its own. The first takes the place
/// of the fox's own movements.
const PLAYING: [(&str, &str); 5] = [
    ("animation.player.sleeping", "controller.animation.fox.move"),
    ("animation.creeper.swelling", "flint.scale"),
    ("animation.ender_dragon.neck_head_movement", "flint.head"),
    ("animation.warden.move", "flint.body"),
    ("animation.player.attack.rotations", "flint.turn"),
];
/// One that moves nothing of a fox: it carries the expression that sets the variables.
const SETTER: (&str, &str) = ("animation.player.attack.positions", "flint.set");

/// Glides up to this long (seconds) are steps instead. What moves all the time is told of a new
/// glide before the last is over, and a real client does not follow that: on an Xbox (1.26.71)
/// a block that turned a little every tick, with two ticks to do it in, was not to be seen, and
/// a sword was beside its place. The same without a glide was right, and so was a single glide.
const STEP: f64 = 0.2;

/// Poses that follow each other within this are led by numbers.
const OFTEN: Duration = Duration::from_millis(700);

/// The numbers of an actor that lead its fox: their keys, how an expression reads them, and what
/// the body's angles are when they are 0, as for a client that has not got them.
pub(super) const LED: [(u32, &str, f64); 3] = [(43, "q.mark_variant", 90.0), (104, "q.skin_id", 0.0), (2, "q.variant", -180.0)];
/// After so many rounds of repeats beside its player a client is taken to have the animations, and
/// hears of them in one round of so many (`Told::is_due`).
const SURE: u8 = 12;
const SELDOM: u32 = 12;
/// How many of them are a degree.
pub(super) const FINE: f64 = 100.0;
/// A turn of less than this (in hundredths of a degree) waits for more: a ship on the waves turns
/// a little all the time, and hundreds of blocks would hear of it ten times a second.
const LITTLE: i32 = 10;
/// How fast a led body gets to a new angle: this share of what is left, in a second. (About as
/// fast as clients bring an actor to its new place.)
pub(super) const FOLLOW: f64 = 15.0;

const ONE: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub(super) fn rot_z(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

pub(super) fn transpose(a: &M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| a[c][r]))
}

pub(super) fn apply(a: &M3, v: [f64; 3]) -> [f64; 3] {
    a.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

pub(super) fn diag(v: [f64; 3]) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| if r == c { v[r] } else { 0.0 }))
}

pub(super) fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}

/// A bone's turn by Bedrock's angles.
pub(super) fn bone(r: [f64; 3]) -> M3 {
    mul(&mul(&rot_z(-r[2]), &rot_y(-r[1])), &rot_x(r[0]))
}

/// Bedrock's angles for a turn, of the two ways to write it the one nearer `last`.
pub(super) fn angles(a: &M3, last: Option<[f64; 3]>) -> [f64; 3] {
    let y = a[2][0].clamp(-1.0, 1.0);
    let (x, z) = if y.abs() > 1.0 - 2e-7 {
        // Straight up or down: the other two turn about the same axis.
        (0.0, (-a[0][1]).atan2(a[1][1]))
    } else {
        (a[2][1].atan2(a[2][2]), a[1][0].atan2(a[0][0]))
    };
    let one = [x.to_degrees(), y.asin().to_degrees(), -z.to_degrees()];
    let Some(last) = last else { return one };
    let two = [one[0] + 180.0, 180.0 - one[1], one[2] + 180.0];
    let turn = |a: f64, b: f64| ((a - b).rem_euclid(360.0) - 180.0).abs();
    let near = |v: &[f64; 3]| (0..3).map(|i| 180.0 - turn(v[i], last[i])).sum::<f64>();
    let best = if near(&two) < near(&one) - 1e-6 { two } else { one };
    best.map(|v| (v + 180.0).rem_euclid(360.0) - 180.0)
}

/// How the fox lies.
fn root() -> M3 {
    bone([-90.0, 180.0, 0.0])
}

/// A flat item's own axes (right, up and the front of its picture) in the fox's mouth.
fn flat() -> M3 {
    let (s, c) = TILT.to_radians().sin_cos();
    [[c, -s, 0.0], [0.0, 0.0, 1.0], [-s, -c, 0.0]]
}

/// How the Java client draws an item in a display (`src/assets/item_looks.txt`).
struct Look {
    solid: bool,
    ways: [Option<Way>; 10],
}

/// The turn, place and size of an `item_display` context.
type Way = (M3, [f64; 3], [f64; 3]);

/// The same as a model says it (`display`): round x, y and z, in sixteenths of a block, and how large.
fn way(turn: [f32; 3], place: [f32; 3], size: [f32; 3]) -> Way {
    let turn = turn.map(|v| v as f64);
    let turn = mul(&mul(&rot_x(turn[0]), &rot_y(turn[1])), &rot_z(turn[2]));
    (turn, place.map(|v| v.clamp(-80.0, 80.0) as f64 / 16.0), size.map(|v| v.clamp(-4.0, 4.0) as f64))
}

/// All looks, each item's (what the file does not list is drawn the first way), and the
/// facing its model is drawn with.
struct Looks {
    all: Vec<Look>,
    of: Vec<(u8, Option<&'static str>)>,
}

fn looks() -> &'static Looks {
    static T: OnceLock<Looks> = OnceLock::new();
    T.get_or_init(|| {
        let (mut all, mut of) = (Vec::new(), vec![(0, None); ITEMS.len()]);
        for line in include_str!("../assets/item_looks.txt").lines() {
            let (look, names) = line.split_once(" | ").unwrap_or((line.trim_end_matches(" |"), ""));
            let mut words = look.split(' ');
            let solid = words.next() == Some("solid");
            let mut ways = [None; 10];
            for (context, way) in words.filter_map(|w| w.split_once('=')) {
                let left = context.ends_with("_lefthand");
                let mut v = way.split('/').map(|t| {
                    let mut n = t.split(',').map(|n| n.parse::<f32>().unwrap_or(0.0));
                    [(); 3].map(|_| n.next().unwrap_or(0.0))
                });
                let [mut turn, mut place, size] = [(); 3].map(|_| v.next().unwrap_or_default());
                if left {
                    // The left hand's are mirrored.
                    (turn[1], turn[2], place[0]) = (-turn[1], -turn[2], -place[0]);
                }
                let i = crate::game::mob::decor::display::ITEM_CONTEXTS.iter().position(|c| *c == context);
                if let Some(slot) = i.and_then(|i| ways.get_mut(i)) {
                    *slot = Some(self::way(turn, place, size));
                }
            }
            for name in names.split(' ').filter(|n| !n.is_empty()) {
                let (name, facing) = name.split_once(':').map_or((name, None), |(n, f)| (n, Some(f)));
                if let Some(id) = items::item_id(name) {
                    of[id as usize] = (all.len() as u8, facing);
                }
            }
            all.push(Look { solid, ways });
        }
        Looks { all, of }
    })
}

/// How a block state stands, from one that faces north (or, for logs, stands up).
fn stands(prop: impl Fn(&str) -> Option<&'static str>) -> M3 {
    let mut a = match (prop("facing"), prop("axis")) {
        (Some("east"), _) => rot_y(-90.0),
        (Some("south"), _) => rot_y(180.0),
        (Some("west"), _) => rot_y(90.0),
        (Some("up"), _) => rot_x(90.0),
        (Some("down"), _) => rot_x(-90.0),
        (_, Some("z")) => rot_x(-90.0),
        (_, Some("x")) => mul(&rot_y(-90.0), &rot_x(-90.0)),
        _ => ONE,
    };
    match prop("face") {
        Some("wall") => a = mul(&a, &rot_x(-90.0)),
        Some("ceiling") => a = mul(&a, &rot_x(180.0)),
        _ => {}
    }
    if prop("half") == Some("top") || prop("type") == Some("top") {
        a = mul(&a, &rot_z(180.0));
    }
    a
}

/// How far a plugin's block that faces north is turned in the fox's mouth: its front is to the east.
/// (Seen on an Xbox: the drills in front of a machine that drove south were on its right, in the
/// west. A block of the game's own with a front has not been looked at.)
const OWN_HELD: f64 = -90.0;

/// Whether an item is a plugin's block.
fn is_plugins(item: &ItemStack) -> bool {
    crate::plugin::content::get().and_then(|c| c.of(item)).is_some_and(|own| own.block.is_some())
}

/// How the block of an item stands in a Bedrock player's hand: the state Mojang's server
/// gives the item. `None` for items that are flat there.
fn stands_in_hand(item: &ItemStack) -> Option<M3> {
    let id = super::item::ids(item).2;
    if id != 0 && is_plugins(item) {
        return Some(rot_y(OWN_HELD));
    }
    let block = ITEMS.get(item.id as usize).map(|i| i.block).filter(|b| *b != items::NONE);
    if id == 0 {
        return None;
    }
    let reg = blocks::registry();
    let Some(block) = block else { return Some(ONE) };
    let def = reg.block_of(block);
    let state = (def.base..def.base + def.state_count()).find(|s| crate::data::bedrock_blocks()[*s as usize] == id);
    Some(state.map_or(ONE, |s| stands(|p| reg.prop(s, p))))
}

/// What a display shows, before the display itself is turned.
#[derive(Clone)]
pub struct Drawn {
    pub item: ItemStack,
    /// A block, not a flat item.
    pub(super) solid: bool,
    /// What it is of Flint's own entity that can be anything made of boxes (`hand::LOOK`).
    pub(super) thing: Option<u16>,
    /// The item's axes, and its middle.
    axes: M3,
    middle: [f64; 3],
    pub(super) steps: Steps,
}

/// The same step by step: the item is sized by `form`, put `place` off, turned by `right`,
/// sized by `size`, turned by `left` and put `at` off.
#[derive(Clone)]
pub(super) struct Steps {
    pub at: [f64; 3],
    pub left: M3,
    pub size: [f64; 3],
    pub right: M3,
    pub place: [f64; 3],
    pub form: [f64; 3],
}

impl Steps {
    fn drawn(self, item: ItemStack, solid: bool) -> Drawn {
        let own = mul(&mul(&self.left, &diag(self.size)), &self.right);
        Drawn { item, solid, thing: None, axes: mul(&own, &diag(self.form)), middle: add(self.at, apply(&own, self.place)), steps: self }
    }
}

/// The item a fox holds for this display, and how. `None`: nothing to hold, or a block that
/// has no item that looks like it.
pub fn drawn(d: &Synced) -> Option<Drawn> {
    let size = vec3(d, m::DISPLAY_SCALE, [1.0; 3]).map(|v| if v.abs() < 1e-3 { 1e-3 } else { v as f64 });
    let (left, own) = (from_quat(quat(d, m::DISPLAY_LEFT_ROTATION)), from_quat(quat(d, m::DISPLAY_RIGHT_ROTATION)));
    let at = vec3(d, m::DISPLAY_TRANSLATION, [0.0; 3]).map(|v| v as f64);
    match d.ty {
        ty::BLOCK_DISPLAY => {
            let Value::State(state) = d.get(m::BLOCK_DISPLAY_BLOCK_STATE) else { return None };
            block(*state, at, left, size, own)
        }
        ty::ITEM_DISPLAY => {
            let Value::Item(item) = d.get(m::ITEM_DISPLAY_ITEM_STACK) else { return None };
            if item.is_empty() {
                return None;
            }
            let (look, facing) = look_of(item);
            // The Java client turns every item display round.
            let mut right = mul(&own, &rot_y(180.0));
            let (mut place, mut form) = ([0.0; 3], [1.0; 3]);
            let context = d.get(m::ITEM_DISPLAY_ITEM_DISPLAY).as_byte().min(9) as usize;
            // A resource pack may have a look of its own for it.
            let own_look = crate::plugin::item_looks::on_display(item);
            let way = match own_look {
                Some(own) => own.ways[context].map(|l| way(l.rotation, l.translation, l.scale)),
                None => look.ways[context],
            };
            if let Some((turn, off, sizes)) = way {
                place = apply(&transpose(&turn), off);
                right = mul(&right, &turn);
                form = sizes;
            }
            if let Some(own) = own_look {
                let drawn = Steps { at, left, size, right, place, form }.drawn(item.clone(), own.thing.is_some());
                return Some(Drawn { thing: own.thing, ..drawn });
            }
            let held = stands_in_hand(item).filter(|_| look.solid);
            if let Some(held) = held.as_ref().filter(|_| facing.is_some() || is_plugins(item)) {
                let round = mul(&stands(|p| if p == "facing" { facing } else { None }), &transpose(held));
                // (Quarter turns: the sizes only change places.)
                form = std::array::from_fn(|c| (0..3).map(|r| round[r][c].abs() * form[r]).sum());
                place = apply(&transpose(&round), place);
                right = mul(&right, &round);
            }
            Some(Steps { at, left, size, right, place, form }.drawn(item.clone(), held.is_some()))
        }
        _ => None,
    }
}

/// A block that is turned and stretched like this and has its corner at `at`.
fn block(state: u16, at: [f64; 3], left: M3, size: [f64; 3], own: M3) -> Option<Drawn> {
    let item = if state == 0 { ItemStack::EMPTY } else { full(state).unwrap_or_else(|| super::mobs::block_item(state)) };
    if item.is_empty() {
        return None;
    }
    let steps = |turn: M3, middle: [f64; 3]| Steps { at, left, size, right: mul(&own, &turn), place: apply(&transpose(&turn), middle), form: [1.0; 3] };
    let reg = blocks::registry();
    match stands_in_hand(&item).filter(|_| look_of(&item).0.solid) {
        Some(held) => {
            let turn = mul(&stands_as(state, |p| reg.prop(state, p)), &transpose(&held));
            Some(steps(turn, [0.5; 3]).drawn(item, true))
        }
        None => plate(state).map(|(turn, middle)| steps(turn, middle).drawn(item, false)),
    }
}

/// Where the middle of a structure's block is from where that is said to be.
const CENTRE: [f64; 3] = [0.0, 0.5, 0.0];

/// A block turned round the middle of its bottom, from where that is.
pub fn standing(state: u16, turn: [f32; 4]) -> Option<Drawn> {
    let turn = from_quat(turn);
    block(state, add(CENTRE, apply(&turn, [-0.5; 3])), turn, [1.0; 3], ONE)
}

/// The item that looks like a slab on top of another.
fn full(state: u16) -> Option<ItemStack> {
    let reg = blocks::registry();
    let name = reg.block_of(state).name.strip_suffix("_slab").filter(|_| reg.prop(state, "type") == Some("double"))?;
    // (`brick` and `bamboo` are things of their own.)
    let mut all = ["", "s", "_planks", "_block"].iter().filter_map(|end| items::item_id(&format!("{name}{end}"))).map(|id| ItemStack::new(id, 1));
    all.find(|item| look_of(item).0.solid)
}

/// How a block stands, also one whose item says more of it than where it faces.
fn stands_as(state: u16, prop: impl Fn(&str) -> Option<&'static str> + Copy) -> M3 {
    let yes = |p: &str| prop(p) == Some("true");
    let name = blocks::registry().block_of(state).name;
    if name.ends_with("_trapdoor") && yes("open") {
        return mul(&stands(|p| if p == "facing" { prop(p) } else { None }), &rot_x(-90.0));
    }
    // (In a hand its bars go from north to south.)
    if name.ends_with("_fence") && (yes("east") || yes("west")) && !(yes("north") || yes("south")) {
        return rot_y(90.0);
    }
    stands(prop)
}

/// A block that is a picture in a hand and looks like that picture in the world too: how that
/// is turned, and where its middle is.
fn plate(state: u16) -> Option<(M3, [f64; 3])> {
    let reg = blocks::registry();
    let (name, prop) = (reg.block_of(state).name, |p: &str| reg.prop(state, p));
    let yes = |p: &str| prop(p) == Some("true");
    let off = |turn: &M3, by: [f64; 3]| add([0.5; 3], apply(turn, by));
    if name == "ladder" || name.ends_with("wall_torch") {
        let turn = stands(prop);
        let by = if name == "ladder" { [0.0, 0.0, 0.46] } else { [0.0, 0.2, 0.3] };
        return Some((turn, off(&turn, by)));
    }
    let turn = if name.ends_with("_pane") || name.ends_with("_bars") {
        if (yes("north") || yes("south")) && !(yes("east") || yes("west")) { rot_y(90.0) } else { ONE }
    } else if name.ends_with("torch") || name.ends_with("lantern") {
        ONE
    } else if name.ends_with("chain") {
        stands(prop)
    } else if name.ends_with("rail") {
        let round = if matches!(prop("shape"), Some("east_west" | "ascending_east" | "ascending_west")) { rot_y(90.0) } else { ONE };
        let turn = mul(&round, &rot_x(-90.0));
        return Some((turn, [0.5, 1.0 / 32.0, 0.5]));
    } else {
        return None;
    };
    Some((turn, [0.5; 3]))
}

fn look_of(item: &ItemStack) -> (&'static Look, Option<&'static str>) {
    let l = looks();
    // A plugin's: its block, a tool in the hand or a flat picture, as its models say it is
    // (`plugin::content`).
    let like = match crate::plugin::content::get().and_then(|c| c.of(item)) {
        Some(own) if own.block.is_some() && own.icon.is_empty() => items::item_id("stone"),
        Some(own) if own.handheld => items::item_id("stick"),
        _ => None,
    };
    let (i, facing) = l.of.get(like.unwrap_or(item.id) as usize).copied().unwrap_or((0, None));
    (&l.all[i as usize], facing)
}

/// The turn and the three sizes nearest a display's axes. (Bedrock cannot mirror.)
fn turn_and_sizes(axes: &M3) -> (M3, [f64; 3]) {
    let mut a = *axes;
    let det = |a: &M3| {
        a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
    };
    if det(&a) < 0.0 {
        // The front of a flat item is much like its back.
        a.iter_mut().for_each(|r| r[2] = -r[2]);
    }
    let col = |a: &M3, c: usize| [a[0][c], a[1][c], a[2][c]];
    let dot = |x: [f64; 3], y: [f64; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let len = |c: usize| dot(col(&a, c), col(&a, c)).sqrt().max(1e-9);
    let mut u: M3 = std::array::from_fn(|r| std::array::from_fn(|c| a[r][c] / len(c)));
    let slanted = [(0, 1), (0, 2), (1, 2)].iter().any(|&(x, y)| dot(col(&u, x), col(&u, y)).abs() > 1e-4);
    if slanted {
        // The nearest turn (the polar decomposition by Newton's iteration).
        u = a;
        for _ in 0..40 {
            let d = det(&u);
            let inv_t: M3 = std::array::from_fn(|r| {
                std::array::from_fn(|c| {
                    let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
                    (u[r1][c1] * u[r2][c2] - u[r1][c2] * u[r2][c1]) / d
                })
            });
            u = std::array::from_fn(|r| std::array::from_fn(|c| (u[r][c] + inv_t[r][c]) / 2.0));
        }
    }
    let sizes = std::array::from_fn(|c| dot(col(&u, c), col(&a, c)).max(1e-3));
    (u, sizes)
}

/// A display's way of being shown, as the variables of the fox say it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    /// Bedrock's angles of the body and the head.
    body: [f64; 3],
    head: [f64; 3],
    /// How large the body and the head are sideways, and up.
    size: [f64; 2],
    /// From the body's fixed point to the item's middle, and what the head's own size and
    /// turn take off it (pixels).
    way: [f64; 3],
    hand: [f64; 3],
    /// The display turns to the viewer: up and down, round.
    eye: [bool; 2],
    /// The item's axis that is stretched.
    stretched: usize,
}

/// The turn of a display, round and up and down, by itself (`eye`: by its viewer instead).
fn own_turn(d: &Synced, yaw: f32, pitch: f32) -> ([bool; 2], [f64; 2]) {
    let eye = match billboard(d) {
        1 => [false, true],
        2 => [true, false],
        3 => [true, true],
        _ => [false; 2],
    };
    (eye, [if eye[0] { 0.0 } else { pitch as f64 }, if eye[1] { 0.0 } else { yaw as f64 }])
}

/// The quarter turn that has this axis of an item up, where the head's own size stretches it.
fn raised(stretched: usize) -> M3 {
    match stretched {
        0 => rot_z(90.0),
        2 => rot_x(-90.0),
        _ => ONE,
    }
}

impl Drawn {
    /// Where the item's middle is from the display's place; for a display that turns to its
    /// viewer the actor stays at the display's own place.
    pub fn at(&self, d: &Synced, yaw: f32, pitch: f32) -> [f64; 3] {
        let (eye, [pitch, yaw]) = own_turn(d, yaw, pitch);
        if eye != [false; 2] { [0.0; 3] } else { apply(&mul(&rot_y(-yaw), &rot_x(pitch)), self.middle) }
    }

    /// The pose of a fox that stands `actor` from the display's place.
    pub fn pose(&self, d: &Synced, yaw: f32, pitch: f32, actor: [f64; 3], last: Option<&Pose>) -> Pose {
        let (eye, turned) = own_turn(d, yaw, pitch);
        self.pose_as(eye, turned, actor, last)
    }

    /// How a thing of the item's kind lies in the fox's mouth, and where its middle is.
    fn mouth(&self) -> (M3, [f64; 3]) {
        if self.solid { (ONE, HAND_BLOCK) } else { (flat(), HAND_FLAT) }
    }

    /// The item's turn, its axis that is stretched, and the sizes of the body and the head.
    fn fit(&self, turns: bool, last: Option<&Pose>) -> (M3, usize, [f64; 2]) {
        let (turn, sizes) = turn_and_sizes(&self.axes);
        let unit = if self.solid { SIZE_BLOCK } else { SIZE_FLAT };
        let ln = sizes.map(f64::ln);
        // A flat item's thickness counts for little.
        let weight = if self.solid { [1.0; 3] } else { [1.0, 1.0, 0.02] };
        // The head's size stretches the item up in the fox's mouth, the body's what the head
        // has turned up.
        let up = if self.solid { 1 } else { 2 };
        let fit = |v: usize| {
            let n: [f64; 3] = std::array::from_fn(|i| (i == up) as u8 as f64 + (i == v) as u8 as f64);
            let sum = |f: &dyn Fn(usize) -> f64| (0..3).map(|i| weight[i] * f(i)).sum::<f64>();
            let (w, wn, wnn) = (sum(&|_| 1.0), sum(&|i| n[i]), sum(&|i| n[i] * n[i]));
            let (wa, wna) = (sum(&|i| ln[i]), sum(&|i| n[i] * ln[i]));
            let h = (w * wna - wn * wa) / (w * wnn - wn * wn);
            let g = (wa - wn * h) / w;
            (sum(&|i| (ln[i] - g - n[i] * h).powi(2)), g, h)
        };
        let (stretched, g, h) = if turns {
            // (Its body turns by the viewer's angles alone, so it has one size.)
            let w: f64 = weight.iter().sum();
            (up, (0..3).map(|i| weight[i] * ln[i]).sum::<f64>() / w, 0.0)
        } else {
            // As it was last, if that is as good: a glide from one to the other turns the item over.
            let order = [last.map_or(up, |l| l.stretched), up, 0, 1, 2];
            let mut best = (f64::INFINITY, up, 0.0, 0.0);
            for v in order {
                let (off, g, h) = fit(v);
                if off < best.0 - 1e-3 {
                    best = (off, v, g, h);
                }
            }
            (best.1, best.2, best.3)
        };
        let side = (g.exp() / unit).sqrt();
        (turn, stretched, [side, side * h.exp()])
    }

    /// The pose of a fox that is led. It turns the item round a point `centre` from the display's
    /// place, which is `up` from the fox. All of it but the body's angles stays as it is while
    /// only the display turns (`outer`), or its left rotation too (`by_left`): the head has the
    /// rest of the item's turn. (A stretched item's head cannot, so there the body has it all.)
    fn lead(&self, outer: &M3, by_left: bool, centre: [f64; 3], up: [f64; 3], last: Option<&Pose>) -> Pose {
        let (turn, stretched, size) = self.fit(false, last);
        let (held, hand) = self.mouth();
        let all = [size[0], size[1], size[0]];
        let (carried, own) = if (size[1] / size[0] - 1.0).abs() > 1e-3 {
            let raised = raised(stretched);
            (mul(&turn, &transpose(&raised)), raised)
        } else if by_left {
            (self.steps.left, mul(&transpose(&self.steps.left), &turn))
        } else {
            (ONE, turn)
        };
        let head = mul(&own, &transpose(&held));
        let lies = transpose(&root());
        let body = mul(&lies, &mul(outer, &carried));
        let hand = apply(&head, std::array::from_fn(|i| hand[i] * all[i]));
        // (How far the item is from that point turns with the body.)
        let off = add(apply(outer, self.middle), centre.map(|v| -v));
        let off = apply(&transpose(&mul(outer, &carried)), off);
        let hand = std::array::from_fn(|i| hand[i] - 16.0 * off[i] / all[i]);
        Pose { body: angles(&body, last.map(|l| l.body)), head: angles(&head, last.map(|l| l.head)), size, way: add(ROOT, apply(&lies, up.map(|v| v * 16.0))), hand, eye: [false; 2], stretched }
    }

    fn pose_as(&self, eye: [bool; 2], [pitch, yaw]: [f64; 2], actor: [f64; 3], last: Option<&Pose>) -> Pose {
        let turns = eye != [false; 2];
        let (turn, stretched, size) = self.fit(turns, last);
        let (held, hand) = self.mouth();
        let all = [size[0], size[1], size[0]];
        // What the head turns the item by, before the body turns it.
        let raised = if turns { turn } else { raised(stretched) };
        let head = mul(&raised, &transpose(&held));
        let lies = transpose(&root());
        let body = mul(&mul(&mul(&lies, &mul(&rot_y(-yaw), &rot_x(pitch))), &turn), &transpose(&raised));
        let mut hand = apply(&head, std::array::from_fn(|i| hand[i] * all[i]));
        let mut way = ROOT;
        if turns {
            hand = std::array::from_fn(|i| hand[i] - 16.0 * self.middle[i] / all[i]);
        } else {
            let from = add(apply(&mul(&rot_y(-yaw), &rot_x(pitch)), self.middle), actor.map(|v| -v));
            way = add(way, apply(&lies, from.map(|v| v * 16.0)));
        }
        let body = if turns { [90.0 + pitch, 0.0, yaw - 180.0] } else { angles(&body, last.map(|l| l.body)) };
        Pose { body, head: angles(&head, last.map(|l| l.head)), size, way, hand, eye, stretched }
    }
}

/// A number as Molang reads it.
pub(super) fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// A change of pose that takes time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    /// Which change it is, so the client tells a new one from the same one told again.
    pub nth: u32,
    /// Seconds before it starts, and that it takes.
    pub wait: f64,
    pub time: f64,
}

const BODY: [&str; 3] = ["v.body_x_rot", "v.attack_body_rot_y", "v.body_z_rot"];
const HEAD: [&str; 3] = ["v.head_rotation_x", "v.head_rotation_y", "v.head_rotation_z"];
const SIZE: [&str; 2] = ["v.swelling_scale1", "v.swelling_scale2"];
const MOVE: [&str; 3] = ["v.head_position_x", "v.head_position_y", "v.head_position_z"];
const WAY: [&str; 3] = ["v.f_wx", "v.f_wy", "v.f_wz"];
const HAND: [&str; 3] = ["v.f_hx", "v.f_hy", "v.f_hz"];

/// `Pose::moved`, for the client to work out.
const MOVED: &str = concat!(
    "v.f_c=math.cos(v.body_z_rot);v.f_i=math.sin(v.body_z_rot);",
    "v.f_x=v.f_c*v.f_wx-v.f_i*v.f_wy;v.f_y=v.f_i*v.f_wx+v.f_c*v.f_wy;",
    "v.f_c=math.cos(v.attack_body_rot_y);v.f_i=math.sin(v.attack_body_rot_y);",
    "v.f_z=v.f_c*v.f_wz-v.f_i*v.f_x;",
    "v.head_position_x=(v.f_c*v.f_x+v.f_i*v.f_wz)/v.swelling_scale1-v.f_hx;",
    "v.f_c=math.cos(v.body_x_rot);v.f_i=math.sin(v.body_x_rot);",
    "v.head_position_y=(v.f_c*v.f_y+v.f_i*v.f_z)/v.swelling_scale2-v.f_hy;",
    "v.head_position_z=v.f_hz-(v.f_c*v.f_z-v.f_i*v.f_y)/v.swelling_scale1;",
);

impl Pose {
    /// Whether a client would see no difference.
    pub fn is_like(&self, o: &Pose) -> bool {
        let near = |v: f64| v.abs() < 5e-5;
        let turns = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| near((a[i] - b[i] + 180.0).rem_euclid(360.0) - 180.0));
        let sizes = near(self.size[0] - o.size[0]) && near(self.size[1] - o.size[1]);
        let lies = (0..3).all(|i| near(self.way[i] - o.way[i]) && near(self.hand[i] - o.hand[i]));
        self.eye == o.eye && sizes && lies && turns(self.body, o.body) && turns(self.head, o.head)
    }

    /// How far the head moves, for the body's angles as they are.
    fn moved(&self) -> [f64; 3] {
        let w = apply(&transpose(&bone(self.body)), self.way);
        [w[0] / self.size[0] - self.hand[0], w[1] / self.size[1] - self.hand[1], self.hand[2] - w[2] / self.size[0]]
    }

    /// The expression that sets the variables, once and for all.
    fn still(&self) -> String {
        let mut s = String::with_capacity(320);
        let all = [(&BODY[..], &self.body[..]), (&HEAD, &self.head), (&SIZE, &self.size), (&MOVE, &self.moved())];
        for (names, values) in all {
            for (name, v) in names.iter().zip(values) {
                let _ = write!(s, "{name}={};", num(*v));
            }
        }
        s
    }

    /// The numbers that lead the body to its angles.
    fn numbers(&self) -> [i32; 3] {
        std::array::from_fn(|i| {
            let v = ((self.body[i] - LED[i].2) * FINE).round() as i32;
            v.rem_euclid((360.0 * FINE) as i32)
        })
    }

    /// The expression of a fox that is led: the body goes after its numbers, the rest stays.
    fn led(&self) -> String {
        let mut s = String::with_capacity(1000);
        let _ = write!(s, "v.f_k=(v.f_e??0)==1?math.clamp(q.delta_time*{},0.05,1):1;v.f_e=1;", num(FOLLOW));
        for ((name, (_, query, zero)), i) in BODY.iter().zip(LED).zip(0..) {
            let _ = write!(s, "v.f_b{i}=math.lerprotate(v.f_b{i}??0,{query}/{}+({}),v.f_k);{name}=v.f_b{i};", num(FINE), num(zero));
        }
        let all = [(&HEAD[..], &self.head[..]), (&SIZE, &self.size), (&WAY, &self.way), (&HAND, &self.hand)];
        for (names, values) in all {
            for (name, v) in names.iter().zip(values) {
                let _ = write!(s, "{name}={};", num(*v));
            }
        }
        s.push_str(MOVED);
        s
    }

    /// Whether the expression of a led fox does for another pose too.
    fn leads(&self, o: &Pose) -> bool {
        let near = |a: &[f64], b: &[f64], by: f64| a.iter().zip(b).all(|(a, b)| (a - b).abs() < by);
        let (a, b) = (bone(self.head), bone(o.head));
        near(&self.size, &o.size, 1e-3) && near(&self.hand, &o.hand, 0.02) && near(&self.way, &o.way, 0.02) && (0..3).all(|r| near(&a[r], &b[r], 1e-3))
    }

    /// The expression for a pose the client works out itself on every frame: one that glides
    /// from the last, or that turns to the viewer.
    fn live(&self, from: &Pose, glide: Option<Glide>) -> String {
        let mut s = String::with_capacity(1400);
        let vars: [(&str, f64, bool, Option<f64>); 14] = {
            let angle = |n: &'static str, v: f64| (n, v, true, None);
            let size = |i: usize| (SIZE[i], self.size[i], false, None);
            let way = |i: usize| (WAY[i], self.way[i], false, Some(from.way[i]));
            let hand = |i: usize| (HAND[i], self.hand[i], false, Some(from.hand[i]));
            [
                angle(BODY[0], self.body[0]),
                angle(BODY[1], self.body[1]),
                angle(BODY[2], self.body[2]),
                angle(HEAD[0], self.head[0]),
                angle(HEAD[1], self.head[1]),
                angle(HEAD[2], self.head[2]),
                size(0),
                size(1),
                way(0),
                way(1),
                way(2),
                hand(0),
                hand(1),
                hand(2),
            ]
        };
        let by_eye = |i: usize| match i {
            0 if self.eye[0] => Some("90+q.rotation_to_camera(0)"),
            2 if self.eye[1] => Some("q.rotation_to_camera(1)-180"),
            _ => None,
        };
        if let Some(g) = glide {
            // Where everything is when the glide is first heard of, and when that is.
            let _ = write!(s, "v.f_m=(v.f_n??0)=={};", g.nth);
            for (i, (name, _, _, was)) in vars.iter().enumerate().filter(|(i, _)| by_eye(*i).is_none()) {
                let _ = match was {
                    Some(w) => write!(s, "v.f_{i}=v.f_m?v.f_{i}:({name}??({}));", num(*w)),
                    None => write!(s, "v.f_{i}=v.f_m?v.f_{i}:{name};"),
                };
            }
            let _ = write!(s, "v.f_s=v.f_m?v.f_s:(q.life_time+({}));v.f_n={};", num(g.wait), g.nth);
            let _ = write!(s, "v.f_k=math.clamp((q.life_time-v.f_s)/{},0,1);", num(g.time));
        }
        for (i, (name, v, angle, _)) in vars.iter().enumerate() {
            let _ = match (by_eye(i), glide) {
                (Some(e), _) => write!(s, "{name}={e};"),
                (None, None) => write!(s, "{name}={};", num(*v)),
                (None, Some(_)) => write!(s, "{name}=math.{}(v.f_{i},{},v.f_k);", if *angle { "lerprotate" } else { "lerp" }, num(*v)),
            };
        }
        s.push_str(MOVED);
        s
    }
}

/// AnimateEntity: play an animation on a controller of its own, until `until` says something
/// else than 0 (which these never do).
pub(super) fn animate(id: i32, (animation, controller): (&str, &str), until: &str) -> (u32, Vec<u8>) {
    let mut b = Vec::with_capacity(64 + until.len());
    b.str(animation);
    b.str("none");
    b.str(until);
    b.i32_le(1);
    b.str(controller);
    b.f32_le(0.0);
    b.uvar(1);
    b.uvar64(id as u64);
    (ANIMATE_ENTITY, b)
}

/// The same animation for several entities goes in one packet: the blocks of a ship that turns
/// all turn alike, and what turns them is long. (Of two for one entity on one controller the
/// later counts.)
pub fn together(list: &mut Vec<(u32, Vec<u8>)>) {
    if list.iter().filter(|p| p.0 == ANIMATE_ENTITY).count() < 2 {
        return;
    }
    // Where the controller starts and where the entities do.
    let parts = |b: &[u8]| {
        let mut r = Reader::new(b);
        for _ in 0..3 {
            r.str(usize::MAX).ok()?;
        }
        r.i32_le().ok()?;
        let from = b.len() - r.remaining();
        r.str(usize::MAX).ok()?;
        r.f32_le().ok()?;
        let to = b.len() - r.remaining();
        let ids = (0..r.uvar().ok()?).map(|_| r.uvar64().ok()).collect::<Option<Vec<u64>>>()?;
        Some((from, to, ids))
    };
    let mut told: HashSet<(u64, Vec<u8>)> = HashSet::new();
    let mut last: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut ids: Vec<Vec<u64>> = Vec::new();
    // (From the end, so that each comes when all the entities are there.)
    let mut out = Vec::with_capacity(list.len());
    for (pid, body) in std::mem::take(list).into_iter().rev() {
        let Some((from, to, all)) = (pid == ANIMATE_ENTITY).then(|| parts(&body)).flatten() else {
            out.push((pid, body));
            continue;
        };
        let new: Vec<u64> = all.into_iter().rev().filter(|&id| told.insert((id, body[from..to].to_vec()))).collect();
        if new.is_empty() {
            continue;
        }
        let what = body[..to].to_vec();
        if let Some(&n) = last.get(&what) {
            ids[n].extend(new);
            continue;
        }
        last.insert(what.clone(), ids.len());
        out.push((ANIMATE_ENTITY, what));
        ids.push(new);
    }
    let mut ids = ids.into_iter();
    for (_, body) in out.iter_mut().filter(|p| p.0 == ANIMATE_ENTITY) {
        let Some(ids) = ids.next() else { break };
        body.uvar(ids.len() as u32);
        ids.iter().rev().for_each(|&id| body.uvar64(id));
    }
    out.reverse();
    *list = out;
}

/// What a client was told of the fox of one display.
#[derive(Clone, Debug)]
pub struct Told {
    pub pose: Pose,
    /// The pose before, for a client that hears of the glide first.
    from: Pose,
    glide: Option<Glide>,
    /// How many glides there were.
    nth: u32,
    /// It has glided: the next glide starts from variables that a pose has to set as well.
    glided: bool,
    /// Its numbers say how the body is turned; whether that is with its left rotation, and
    /// whether it ever was so.
    led: Option<bool>,
    was_led: bool,
    /// When it last got an expression.
    at: Instant,
    /// How many rounds of repeats it has had with the player beside it (`is_due`).
    beside: u8,
    pub item: ItemStack,
}

/// Whether a change is one the client is to work out by itself (seconds).
pub fn glides(wait: f64, time: f64) -> bool {
    time > if wait > 0.0 { 0.0 } else { STEP }
}

impl Told {
    pub fn new(drawn: &Drawn, pose: Pose) -> Told {
        Told { from: pose.clone(), glided: false, nth: 0, pose, glide: None, led: None, was_led: false, at: Instant::now(), beside: 0, item: drawn.item.clone() }
    }

    /// A block of a structure, whose fox stands in the middle of it, turned as it is by its left
    /// rotation (`standing`).
    pub fn piece(drawn: &Drawn) -> Told {
        let pose = drawn.lead(&ONE, true, CENTRE, CENTRE, None);
        Told { led: Some(true), was_led: true, ..Told::new(drawn, pose) }
    }

    /// Whether it is to be led from now on, if it is told of a pose once more.
    pub fn is_led(&self) -> bool {
        self.led.is_some() || self.pose.eye == [false; 2] && self.at.elapsed() < OFTEN
    }

    /// It was told of its pose long ago.
    #[cfg(test)]
    pub fn calm(&mut self) {
        self.at -= OFTEN;
    }

    /// Whether the fox has to be told of this pose, for a client to see it.
    pub fn differs(&self, pose: &Pose) -> bool {
        self.led.is_some() || !pose.is_like(&self.pose)
    }

    /// A structure's block is turned like this now.
    pub fn turn_piece(&mut self, id: i32, drawn: &Drawn, out: &mut Vec<(u32, Vec<u8>)>) {
        self.led = Some(true);
        self.follow(id, drawn, &ONE, CENTRE, CENTRE, out);
    }

    /// Lead a display's fox, which stands at the middle of what it holds.
    pub fn turn_display(&mut self, id: i32, drawn: &Drawn, yaw: f32, pitch: f32, out: &mut Vec<(u32, Vec<u8>)>) {
        let outer = mul(&rot_y(-yaw as f64), &rot_x(pitch as f64));
        self.follow(id, drawn, &outer, apply(&outer, drawn.middle), [0.0; 3], out);
    }

    fn follow(&mut self, id: i32, drawn: &Drawn, outer: &M3, centre: [f64; 3], up: [f64; 3], out: &mut Vec<(u32, Vec<u8>)>) {
        let was = self.led;
        let mut by_left = was.unwrap_or(false);
        let mut pose = drawn.lead(outer, by_left, centre, up, Some(&self.pose));
        let mut same = was.is_some() && pose.leads(&self.pose);
        if was == Some(false) && !same {
            // Something else than the display's own yaw and pitch turns it.
            by_left = true;
            pose = drawn.lead(outer, true, centre, up, Some(&self.pose));
            same = pose.leads(&self.pose);
        }
        let old = (was.is_some()).then(|| self.pose.numbers());
        if same && was == Some(by_left) && old.is_some_and(|old| close(old, pose.numbers())) {
            return;
        }
        if same {
            // (What the client has: small differences must not add up.)
            (pose.head, pose.size, pose.way, pose.hand) = (self.pose.head, self.pose.size, self.pose.way, self.pose.hand);
        }
        (self.pose, self.led, self.was_led, self.glide) = (pose, Some(by_left), true, None);
        out.extend(self.numbers(id, old));
        if !same {
            self.at = Instant::now();
            out.push(self.set(id));
        }
    }

    /// SetActorData with the numbers that are not as they were (`old`), if there are any.
    fn numbers(&self, id: i32, old: Option<[i32; 3]>) -> Option<(u32, Vec<u8>)> {
        let now = self.pose.numbers();
        // (By their keys.)
        let new: Vec<usize> = [2, 0, 1].into_iter().filter(|&i| old.is_none_or(|o| o[i] != now[i])).collect();
        if new.is_empty() {
            return None;
        }
        let mut b = Vec::with_capacity(24);
        b.uvar64(id as u64);
        b.uvar(new.len() as u32);
        for i in new {
            super::mobs::meta_int(&mut b, LED[i].0, now[i]);
        }
        b.uvar(0); // no properties
        b.uvar(0);
        b.uvar64(0); // tick
        Some((SET_ACTOR_DATA, b))
    }

    /// A new pose, reached at once or within `time` seconds from `wait` on.
    pub fn go(&mut self, pose: Pose, wait: f64, time: f64) {
        self.from = std::mem::replace(&mut self.pose, pose);
        (self.led, self.at) = (None, Instant::now());
        self.glide = glides(wait, time).then(|| {
            self.nth += 1;
            Glide { nth: self.nth, wait, time }
        });
        self.glided |= self.glide.is_some();
    }

    /// The packet that sets the pose.
    pub fn set(&self, id: i32) -> (u32, Vec<u8>) {
        if self.led.is_some() {
            return animate(id, SETTER, &self.pose.led());
        }
        let mut until = if self.glide.is_some() || self.pose.eye != [false; 2] { self.pose.live(&self.from, self.glide) } else { self.pose.still() };
        if (self.glided || self.was_led) && self.glide.is_none() && self.pose.eye == [false; 2] {
            for (name, v) in WAY.iter().zip(self.pose.way).chain(HAND.iter().zip(self.pose.hand)) {
                let _ = write!(until, "{name}={};", num(v));
            }
        }
        if self.was_led {
            until.push_str("v.f_e=0;");
        }
        animate(id, SETTER, &until)
    }

    /// Everything a client needs that has just got the fox.
    pub fn play(&self, id: i32) -> Vec<(u32, Vec<u8>)> {
        let mut all: Vec<_> = self.again(id).collect();
        if let Some(numbers) = self.led.and_then(|_| self.numbers(id, None)) {
            all.insert(PLAYING.len(), numbers);
        }
        all
    }

    /// The client got the fox anew.
    pub fn came(&mut self) {
        self.beside = 0;
    }

    /// Whether it is played its animations again in this round. A client that has had it beside its
    /// player for long has them, and hundreds of displays with looks of their own share no packets.
    pub fn is_due(&mut self, beside: bool, round: u32) -> bool {
        if self.beside < SURE {
            self.beside += u8::from(beside);
            return true;
        }
        round.is_multiple_of(SELDOM)
    }

    /// What of that a client may have missed: it keeps an actor's numbers, but no animations of
    /// one that it does not draw yet.
    pub fn again(&self, id: i32) -> impl Iterator<Item = (u32, Vec<u8>)> {
        PLAYING.into_iter().map(move |p| animate(id, p, "")).chain([self.set(id)])
    }
}

/// Whether a body led by either numbers looks the same.
pub(super) fn close(a: [i32; 3], b: [i32; 3]) -> bool {
    let round = (360.0 * FINE) as i32;
    a.into_iter().zip(b).all(|(a, b)| ((a - b + round / 2).rem_euclid(round) - round / 2).abs() < LITTLE)
}

/// An armour stand's head turned by this much more than its pose has it.
pub fn turn_head(id: i32, by: [f32; 3]) -> Vec<(u32, Vec<u8>)> {
    let set: String = HEAD.iter().chain(&MOVE).zip(by.into_iter().chain([0.0; 3])).map(|(n, v)| format!("{n}={};", num(v as f64))).collect();
    vec![animate(id, PLAYING[2], &set)]
}

/// How many degrees apart two turns of a limb are, in Java's angles.
pub fn turned_apart(a: [f32; 3], b: [f32; 3]) -> f64 {
    if a == b {
        return 0.0;
    }
    let turn = |r: [f32; 3]| mul(&mul(&rot_z(r[2] as f64), &rot_y(r[1] as f64)), &rot_x(r[0] as f64));
    let d = mul(&transpose(&turn(a)), &turn(b));
    ((d[0][0] + d[1][1] + d[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0).acos().to_degrees()
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::molang::Actor;
    use super::*;

    /// What a client knows of a fox: it plays every frame what it was last told.
    #[derive(Default)]
    struct Client {
        fox: Actor,
        said: String,
    }

    impl Client {
        fn tell(&mut self, (pid, body): (u32, Vec<u8>)) {
            let mut r = crate::net::buf::Reader::new(&body);
            if pid == SET_ACTOR_DATA {
                r.uvar64().unwrap();
                for _ in 0..r.uvar().unwrap() {
                    let key = r.uvar().unwrap();
                    assert_eq!((r.uvar().unwrap(), r.u8().unwrap()), (2, 2), "a whole number");
                    let name = LED.iter().find(|l| l.0 == key).unwrap().1;
                    self.fox.properties.insert(name.into(), r.zz32().unwrap() as f64);
                }
                return;
            }
            assert_eq!(pid, 158);
            let mut word = || r.str(8192).unwrap().to_string();
            let (animation, next, until) = (word(), word(), word());
            assert_eq!((animation.as_str(), next.as_str()), (SETTER.0, "none"));
            self.said = until;
        }
        fn frame(&mut self, life: f64) {
            self.fox.properties.insert("q.delta_time".into(), life - self.fox.life);
            self.fox.life = life;
            self.fox.run(&self.said);
        }
        /// Where a point of the item (from its middle, in blocks) is drawn from the fox: the
        /// chain of bones, with Bedrock's own axes.
        fn point(&self, solid: bool, p: [f64; 3]) -> [f64; 3] {
            let v = |n: &str| self.fox.vars[n];
            let flip = |v: [f64; 3]| [v[0], v[1], -v[2]];
            // Bones turn about Bedrock's axes: the last is the other way round.
            let turn = |r: [f64; 3], p: [f64; 3]| flip(apply(&mul(&mul(&rot_z(-r[2]), &rot_y(-r[1])), &rot_x(r[0])), flip(p)));
            let size = |p: [f64; 3]| [p[0] * v(SIZE[0]), p[1] * v(SIZE[1]), p[2] * v(SIZE[0])];
            let item = if solid {
                add([0.0, -5.0, -8.0], flip(p).map(|v| v * 3.5))
            } else {
                // A picture lies on its back in the fox's mouth, a little turned.
                let (s, c) = 25f64.to_radians().sin_cos();
                let p = p.map(|v| v * 128.0 / 17.0);
                add([0.0776557, -4.0156863, -6.9243666], [c * p[0] - s * p[1], p[2], s * p[0] + c * p[1]])
            };
            let head = add(MOVE.map(v), turn(HEAD.map(v), size(item)));
            let body = turn(BODY.map(v), size(head));
            flip(turn([-90.0, 180.0, 0.0], add(body, [0.0, -16.0, -0.125]))).map(|v| v / 16.0)
        }
    }

    pub fn display(t: u16) -> Synced {
        let mut d = Synced::new(t);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d
    }

    pub fn item(name: &str) -> Value {
        Value::Item(ItemStack::new(items::item_id(name).unwrap(), 1))
    }

    pub fn turn(axis: usize, deg: f32) -> [f32; 4] {
        let (s, c) = (deg / 2.0).to_radians().sin_cos();
        let mut q = [0.0, 0.0, 0.0, c];
        q[axis] = s;
        q
    }

    #[track_caller]
    pub fn near(a: [f64; 3], b: [f64; 3], by: f64) {
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < by), "{a:?} is not {b:?}");
    }

    /// The corners and the middle of the item, to be drawn where Java draws them.
    pub fn points() -> impl Iterator<Item = [f64; 3]> {
        [[0.0; 3], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 0.5], [0.5, -0.5, 0.5], [-0.5, 0.5, 0.5]].into_iter()
    }

    #[test]
    fn the_chain_is_the_one_the_wikis_formulas_are_for() {
        // Body and head angles, sizes and the head's move that the formulas of the page give
        // for a place (its x is north, its z east of a fox that looks south) and a size.
        let rows: [(bool, f64, [f64; 3], [f64; 11]); 4] = [
            (true, 1.5, [0.0; 3], [40.0, -30.0, -140.0, 0.0, -90.0, 0.0, 2.61861, 2.61861, -17.52374, 10.74322, -4.48129]),
            (false, 1.5, [0.0; 3], [107.24364, -54.34743, 131.85446, 78.85157, -22.52101, 27.22644, 1.78536, 1.78536, 3.81733, 7.81622, -11.67367]),
            (true, 0.5, [-3.0, 2.0, -1.0], [75.0, 20.0, -70.0, 0.0, -90.0, 0.0, 1.51186, 1.51186, 5.32, 15.387, -32.98418]),
            (false, 0.5, [-3.0, 2.0, -1.0], [65.54653, -4.35176, -131.39692, 78.85157, -22.52101, 27.22644, 1.03078, 1.03078, -28.6336, 17.98361, -46.10248]),
        ];
        for (solid, size, at, row) in rows {
            let mut c = Client::default();
            for (n, v) in BODY.iter().chain(&HEAD).chain(&SIZE).chain(&MOVE).zip(row) {
                c.fox.vars.insert(n.to_string(), v);
            }
            let middle = c.point(solid, [0.0; 3]);
            near(middle, at, 1e-3);
            for p in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
                let to = add(c.point(solid, p), middle.map(|v| -v));
                assert!((to.iter().map(|v| v * v).sum::<f64>().sqrt() - size).abs() < 1e-3, "{to:?}");
            }
        }
    }

    /// Where the Java client draws a point of a display's model.
    pub fn java(d: &Synced, yaw: f32, pitch: f32, inner: &M3, p: [f64; 3]) -> [f64; 3] {
        let s = vec3(d, m::DISPLAY_SCALE, [1.0; 3]).map(|v| v as f64);
        let p = apply(&from_quat(quat(d, m::DISPLAY_RIGHT_ROTATION)), apply(inner, p));
        let p = apply(&from_quat(quat(d, m::DISPLAY_LEFT_ROTATION)), std::array::from_fn(|i| p[i] * s[i]));
        let p = add(p, vec3(d, m::DISPLAY_TRANSLATION, [0.0; 3]).map(|v| v as f64));
        apply(&mul(&rot_y(-yaw as f64), &rot_x(pitch as f64)), p)
    }

    #[test]
    fn items_are_drawn_where_java_draws_them() {
        let half = |v: [f64; 3]| add(v, [0.5; 3]);
        for (yaw, pitch) in [(0.0, 0.0), (90.0, 0.0), (-37.0, 20.0), (200.0, -90.0)] {
            for (left, right) in [(turn(0, 0.0), turn(1, 0.0)), (turn(0, 90.0), turn(1, 30.0)), (turn(2, -50.0), turn(0, 180.0))] {
                for size in [1.0, 0.25, 3.0] {
                    for (kind, name) in [(ty::ITEM_DISPLAY, "diamond"), (ty::ITEM_DISPLAY, "stone"), (ty::BLOCK_DISPLAY, "stone")] {
                        let mut d = display(kind);
                        let solid = name == "stone";
                        if kind == ty::ITEM_DISPLAY {
                            d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item(name);
                        } else {
                            d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(1);
                        }
                        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat(left);
                        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat(right);
                        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([size; 3]);
                        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.5, -1.0, 2.0]);
                        let shown = drawn(&d).unwrap();
                        assert_eq!(shown.solid, solid);
                        let at = shown.at(&d, yaw, pitch);
                        // The fox need not stand just at the item.
                        for actor in [at, add(at, [1.0, 0.5, -0.25])] {
                            let told = Told::new(&shown, shown.pose(&d, yaw, pitch, actor, None));
                            assert!(!told.glided);
                            let mut c = Client::default();
                            c.tell(told.set(1));
                            c.frame(0.0);
                            for p in points() {
                                let want = if kind == ty::ITEM_DISPLAY { java(&d, yaw, pitch, &rot_y(180.0), p) } else { java(&d, yaw, pitch, &ONE, half(p)) };
                                near(add(actor, c.point(solid, p)), want, 2e-3 * (1.0 + size as f64));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn stretched_blocks_keep_their_sizes() {
        let half = |v: [f64; 3]| add(v, [0.5; 3]);
        // One axis of its own, or two alike, is exact; a flat item's thickness is not looked at.
        for size in [[1.0, 0.1, 1.0], [2.0, 0.5, 0.5], [0.5, 0.5, 2.0], [0.1, 1.0, 1.0], [1.0, 1.0, 0.1], [1.0, 4.0, 1.0], [-1.0, 1.0, 1.0]] {
            let mut d = display(ty::BLOCK_DISPLAY);
            d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(1);
            d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3(size);
            d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat(turn(1, 25.0));
            let shown = drawn(&d).unwrap();
            let at = shown.at(&d, 10.0, 0.0);
            let mut c = Client::default();
            c.tell(Told::new(&shown, shown.pose(&d, 10.0, 0.0, at, None)).set(1));
            c.frame(0.0);
            // (What is mirrored is turned round instead: the same corners, not the same ones.)
            let mirrored = size.iter().any(|s| *s < 0.0);
            for p in points() {
                let want = java(&d, 10.0, 0.0, &ONE, half(if mirrored { [p[0], p[1], -p[2]] } else { p }));
                near(add(at, c.point(true, p)), want, 5e-3);
            }
        }
        let mut d = display(ty::ITEM_DISPLAY);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item("paper");
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([3.0, 0.5, 1.0]);
        let shown = drawn(&d).unwrap();
        let mut c = Client::default();
        c.tell(Told::new(&shown, shown.pose(&d, 0.0, 0.0, [0.0; 3], None)).set(1));
        c.frame(0.0);
        near(c.point(false, [0.5, 0.0, 0.0]), [-1.5, 0.0, 0.0], 0.05);
        near(c.point(false, [0.0, 0.5, 0.0]), [0.0, 0.25, 0.0], 0.05);
        // Three sizes: the nearest shape, about the same middle.
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item("stone");
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0, 0.1, 0.8]);
        let shown = drawn(&d).unwrap();
        c.tell(Told::new(&shown, shown.pose(&d, 0.0, 0.0, [0.0; 3], None)).set(1));
        c.frame(0.0);
        near(c.point(true, [0.0; 3]), [0.0; 3], 1e-3);
        near(c.point(true, [0.0, 0.5, 0.0]), [0.0, 0.05, 0.0], 5e-3);
        near(c.point(true, [0.5, 0.0, 0.0]), [-0.447, 0.0, 0.0], 5e-3);
    }

    #[test]
    fn a_display_glides_to_its_new_place_on_the_client() {
        let mut d = display(ty::ITEM_DISPLAY);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item("stone");
        let shown = drawn(&d).unwrap();
        let mut told = Told::new(&shown, shown.pose(&d, 0.0, 0.0, [0.0; 3], None));
        let mut c = Client::default();
        c.tell(told.set(1));
        c.frame(1.0);
        let go = |told: &mut Told, c: &mut Client, d: &Synced, wait: f64, time: f64| {
            let shown = drawn(d).unwrap();
            told.go(shown.pose(d, 0.0, 0.0, [0.0; 3], Some(&told.pose)), wait, time);
            c.tell(told.set(1));
        };
        // Up by one and a quarter round, in a second that starts half a second on.
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 1.0, 0.0]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat(turn(1, 90.0));
        go(&mut told, &mut c, &d, 0.5, 1.0);
        for (life, way) in [(2.0, 0.0), (2.5, 0.0), (3.0, 0.5), (3.25, 0.75), (3.5, 1.0), (9.0, 1.0)] {
            c.frame(life);
            near(c.point(true, [0.0; 3]), [0.0, way, 0.0], 2e-3);
            let (s, co) = (way * 90.0).to_radians().sin_cos();
            near(c.point(true, [0.5, 0.0, 0.0]), [-0.5 * co, way, 0.5 * s], 2e-3);
        }
        // Told the same again, it does not start again.
        c.tell(told.set(1));
        c.frame(9.1);
        near(c.point(true, [0.0; 3]), [0.0, 1.0, 0.0], 2e-3);
        // Another before the first is done goes on from where it is.
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 3.0, 0.0]);
        go(&mut told, &mut c, &d, 0.0, 1.0);
        c.frame(10.0);
        c.frame(10.5);
        near(c.point(true, [0.0; 3]), [0.0, 2.0, 0.0], 2e-3);
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 0.0, 0.0]);
        go(&mut told, &mut c, &d, 0.0, 1.0);
        c.frame(10.5);
        c.frame(11.0);
        near(c.point(true, [0.0; 3]), [0.0, 1.0, 0.0], 2e-3);
        // At once, and for a client that has seen nothing of all this.
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([2.0, 0.0, 0.0]);
        go(&mut told, &mut c, &d, 0.0, 0.0);
        c.frame(11.1);
        near(c.point(true, [0.0; 3]), [2.0, 0.0, 0.0], 2e-3);
        // And one that glides on from there.
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 0.0, 0.0]);
        go(&mut told, &mut c, &d, 0.0, 1.0);
        c.frame(12.0);
        c.frame(12.5);
        near(c.point(true, [0.0; 3]), [1.0, 0.0, 0.0], 2e-3);
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([2.0, 0.0, 0.0]);
        go(&mut told, &mut c, &d, 0.0, 0.0);
        let mut late = Client::default();
        late.tell(told.set(1));
        late.frame(0.0);
        late.frame(0.1);
        near(late.point(true, [0.0; 3]), [2.0, 0.0, 0.0], 2e-3);
    }

    /// What turns a little all the time does so in steps, which real clients follow.
    #[test]
    fn short_glides_are_steps() {
        let mut d = display(ty::ITEM_DISPLAY);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item("stone");
        let shown = drawn(&d).unwrap();
        let mut told = Told::new(&shown, shown.pose(&d, 0.0, 0.0, [0.0; 3], None));
        let said = |told: &Told| String::from_utf8_lossy(&told.set(1).1).into_owned();
        for (yaw, ticks) in [(6.0, 1.0), (12.0, 2.0), (18.0, 4.0)] {
            told.go(shown.pose(&d, yaw, 0.0, [0.0; 3], Some(&told.pose)), 0.0, ticks / 20.0);
            assert!(!said(&told).contains("q.life_time") && !said(&told).contains("v.f_"), "{ticks}");
        }
        told.go(shown.pose(&d, 90.0, 0.0, [0.0; 3], Some(&told.pose)), 0.0, 0.5);
        assert!(said(&told).contains("q.life_time"));
        told.go(shown.pose(&d, 96.0, 0.0, [0.0; 3], Some(&told.pose)), 0.0, 0.1);
        assert!(!said(&told).contains("q.life_time") && said(&told).contains("v.f_wx="));
    }

    /// A structure's block that turns any way: one expression, then numbers, and it is drawn where
    /// Java draws it, in between too.
    #[test]
    fn a_led_block_turns_with_its_structure() {
        let reg = blocks::registry();
        let block = |name: &str, props: &[(&str, &'static str)]| reg.block(name).unwrap().state(|p| props.iter().find(|x| x.0 == p).map(|x| x.1));
        let states = [block("stone", &[]), block("oak_log", &[("axis", "z")]), block("oak_log", &[("axis", "x")]), block("furnace", &[("facing", "east")]), block("ladder", &[("facing", "west")])];
        for state in states {
            let turned = |yaw: f64, pitch: f64, roll: f64| {
                let half = |d: f64| (d / 2.0).to_radians().sin_cos();
                let ((ys, yc), (ps, pc), (rs, rc)) = (half(yaw), half(pitch), half(roll));
                // (Round, then over, then to the side.)
                let (x, y, z, w) = (yc * ps, ys * pc, -ys * ps, yc * pc);
                [x * rc + y * rs, y * rc - x * rs, z * rc + w * rs, w * rc - z * rs].map(|v| v as f32)
            };
            let still = standing(state, turned(0.0, 0.0, 0.0)).unwrap();
            let mut c = Client::default();
            Told::piece(&still).play(1).into_iter().skip(PLAYING.len()).for_each(|p| c.tell(p));
            let mut told = Told::piece(&still);
            c.frame(0.0);
            let rest: Vec<_> = points().map(|p| c.point(still.solid, p)).collect();
            let (mut life, mut said) = (0.0, 0);
            for step in 0..400 {
                let t = step as f64;
                // Round and round, then rolling and pitching as on waves, then over and over.
                let (yaw, pitch, roll) = match step {
                    0..150 => (t * 5.0, 0.0, 0.0),
                    150..280 => (t * 5.0, 12.0 * (t / 9.0).sin(), 9.0 * (t / 7.0).cos()),
                    _ => (20.0, t * 7.0, 0.0),
                };
                let q = turned(yaw, pitch, roll);
                let mut out = Vec::new();
                told.turn_piece(1, &standing(state, q).unwrap(), &mut out);
                said += out.iter().filter(|p| p.0 == ANIMATE_ENTITY).count();
                assert!(out.iter().map(|p| p.1.len()).sum::<usize>() < 32, "few bytes each time");
                out.into_iter().for_each(|p| c.tell(p));
                let before = c.point(still.solid, [0.5; 3]);
                for _ in 0..6 {
                    life += 1.0 / 60.0;
                    c.frame(life);
                }
                // (No faster than it is turned, but for the leap in between: never the long way round.)
                let after = c.point(still.solid, [0.5; 3]);
                assert!((280..295).contains(&step) || (0..3).all(|i| (before[i] - after[i]).abs() < 0.45), "{step}: {before:?} {after:?}");
                if step % 10 == 9 {
                    for _ in 0..60 {
                        life += 1.0 / 60.0;
                        c.frame(life);
                    }
                    for (p, rest) in points().zip(&rest) {
                        let want = add(CENTRE, apply(&from_quat(q), add(*rest, CENTRE.map(|v| -v))));
                        near(c.point(still.solid, p), want, 3e-3);
                    }
                }
            }
            assert_eq!(said, 0, "only numbers");
            // Without the numbers for tilts it stands level.
            c.fox.properties.retain(|k, _| k == "q.variant");
            let mut out = Vec::new();
            told.turn_piece(1, &standing(state, turned(70.0, 30.0, 0.0)).unwrap(), &mut out);
            c.fox.properties.insert("q.variant".into(), told.pose.numbers()[2] as f64);
            (0..90).for_each(|i| c.frame(life + i as f64 / 60.0));
            for (p, rest) in points().zip(&rest) {
                near(c.point(still.solid, p), add(CENTRE, apply(&from_quat(turned(70.0, 0.0, 0.0)), add(*rest, CENTRE.map(|v| -v)))), 3e-3);
            }
        }
    }

    /// Displays that turn all the time, by themselves or by their left rotation, stretched ones too.
    #[test]
    fn a_led_display_is_drawn_where_java_draws_it() {
        for (name, size, by_left) in [("stone", [1.0; 3], false), ("stone", [0.5; 3], true), ("paper", [2.0; 3], false), ("stone", [1.0, 0.25, 1.0], false), ("stone", [1.0, 0.25, 1.0], true)] {
            let solid = name == "stone";
            let mut d = display(ty::ITEM_DISPLAY);
            d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item(name);
            d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3(size);
            d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.5, 1.0, -2.0]);
            d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat(turn(1, 30.0));
            d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat(turn(2, 20.0));
            let shown = drawn(&d).unwrap();
            let mut told = Told::new(&shown, shown.pose(&d, 0.0, 0.0, shown.at(&d, 0.0, 0.0), None));
            assert!(told.is_led(), "it was told of a pose just now");
            let mut c = Client::default();
            c.tell(told.set(1));
            c.frame(0.0);
            let (mut said, mut life) = (0, 0.0);
            for step in 1..100 {
                let turned = step as f32 * 6.0;
                if by_left {
                    d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat(turn(1, turned));
                }
                let yaw = if by_left { 15.0 } else { turned };
                let shown = drawn(&d).unwrap();
                let mut out = Vec::new();
                told.turn_display(1, &shown, yaw, 10.0, &mut out);
                said += out.iter().filter(|p| p.0 == ANIMATE_ENTITY).count();
                out.into_iter().for_each(|p| c.tell(p));
                for _ in 0..60 {
                    life += 1.0 / 60.0;
                    c.frame(life);
                }
                let at = shown.at(&d, yaw, 10.0);
                for p in points().filter(|p| solid || p[2] == 0.0) {
                    near(add(at, c.point(solid, p)), java(&d, yaw, 10.0, &rot_y(180.0), p), 5e-3);
                }
            }
            assert!(said <= 2, "{said} expressions");
            // A long glide the client works out from there, and back.
            told.go(shown.pose(&d, 40.0, 0.0, [0.0; 3], Some(&told.pose)), 0.0, 1.0);
            c.tell(told.set(1));
            c.frame(life);
            c.frame(life + 1.0);
            let mut out = Vec::new();
            told.turn_display(1, &shown, 90.0, 0.0, &mut out);
            out.into_iter().for_each(|p| c.tell(p));
            c.frame(life + 1.1);
            d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat(turn(2, 20.0));
            for p in points().filter(|p| solid || p[2] == 0.0) {
                near(add(shown.at(&d, 90.0, 0.0), c.point(solid, p)), java(&d, 90.0, 0.0, &rot_y(180.0), p), 5e-3);
            }
        }
    }

    #[test]
    fn a_billboard_turns_to_its_viewer() {
        for (billboard, by_eye) in [(1, [false, true]), (2, [true, false]), (3, [true, true])] {
            for name in ["stone", "diamond"] {
                let solid = name == "stone";
                let mut d = display(ty::ITEM_DISPLAY);
                d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item(name);
                d.vals[m::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS as usize] = Value::Byte(billboard);
                d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat(turn(2, 45.0));
                d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 0.5, 1.0]);
                let shown = drawn(&d).unwrap();
                assert_eq!(shown.at(&d, 70.0, 10.0), [0.0; 3]);
                let mut c = Client::default();
                c.tell(Told::new(&shown, shown.pose(&d, 70.0, 10.0, [0.0; 3], None)).set(1));
                for eye in [[0.0, 0.0], [30.0, 120.0], [-60.0, -10.0]] {
                    c.fox.eye = eye;
                    c.frame(1.0);
                    let (pitch, yaw) = (if by_eye[0] { eye[0] } else { 10.0 }, if by_eye[1] { eye[1] } else { 70.0 });
                    for p in points() {
                        near(c.point(solid, p), java(&d, yaw as f32, pitch as f32, &rot_y(180.0), p), 3e-3);
                    }
                }
            }
        }
    }

    #[test]
    fn a_turned_block_shows_the_side_java_shows() {
        let reg = blocks::registry();
        // Where a side of a block that faces some way is, when Java shows it: a furnace is
        // held with its front to the south, a barrel lies face down, a log stands up.
        for (name, props, front, own) in [
            ("furnace", vec![("facing", "north")], [0.0, 0.0, -0.5], [0.0, 0.0, 0.5]),
            ("furnace", vec![("facing", "east")], [0.5, 0.0, 0.0], [0.0, 0.0, 0.5]),
            ("barrel", vec![("facing", "up")], [0.0, 0.5, 0.0], [0.0, -0.5, 0.0]),
            ("barrel", vec![("facing", "west")], [-0.5, 0.0, 0.0], [0.0, -0.5, 0.0]),
            ("oak_log", vec![("axis", "x")], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0]),
            ("chest", vec![("facing", "south")], [0.0, 0.0, 0.5], [0.0, 0.0, -0.5]),
        ] {
            let state = reg.block(name).unwrap().state(|p| props.iter().find(|x| x.0 == p).map(|x| x.1));
            let mut d = display(ty::BLOCK_DISPLAY);
            d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(state);
            let shown = drawn(&d).unwrap();
            let mut c = Client::default();
            c.tell(Told::new(&shown, shown.pose(&d, 0.0, 0.0, shown.at(&d, 0.0, 0.0), None)).set(1));
            c.frame(0.0);
            let got = c.point(true, own);
            let either = name == "oak_log" && got[0] < 0.0;
            near(if either { got.map(|v| -v) } else { got }, front, 2e-3);
        }
        // An item's front is where its own model has it: a furnace's to the north, which the
        // display turns round.
        let mut d = display(ty::ITEM_DISPLAY);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item("furnace");
        let shown = drawn(&d).unwrap();
        let mut c = Client::default();
        c.tell(Told::new(&shown, shown.pose(&d, 0.0, 0.0, [0.0; 3], None)).set(1));
        c.frame(0.0);
        near(c.point(true, [0.0, 0.0, 0.5]), [0.0, 0.0, 0.5], 2e-3);
        // Doors and flowers are pictures in a hand: no block looks like them.
        d = display(ty::BLOCK_DISPLAY);
        for name in ["oak_door", "poppy", "fire", "oak_sign"] {
            d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(reg.block(name).unwrap().default);
            assert!(drawn(&d).is_none(), "{name}");
        }
    }

    /// Blocks that turn alike are told in one packet, after they came, and each only what it is
    /// told last.
    #[test]
    fn those_that_turn_alike_are_told_together() {
        let set = |id: i32, what: &str| animate(id, SETTER, what);
        let mut list = vec![(1, vec![7]), set(8, "a"), set(9, "a"), animate(9, PLAYING[0], ""), (1, vec![8]), set(10, "a"), set(8, "b")];
        together(&mut list);
        let many = |ids: &[u64], (_, body): (u32, Vec<u8>)| {
            let mut b = body[..body.len() - 2].to_vec();
            b.uvar(ids.len() as u32);
            ids.iter().for_each(|&id| b.uvar64(id));
            (ANIMATE_ENTITY, b)
        };
        assert_eq!(list, [(1, vec![7]), animate(9, PLAYING[0], ""), (1, vec![8]), many(&[9, 10], set(1, "a")), set(8, "b")]);
        let same = list.clone();
        together(&mut list);
        assert_eq!(list, same);
    }

    /// Animations are repeated until the client is sure to have them, and seldom from then on.
    #[test]
    fn repeats_get_seldom() {
        let mut told = Told::piece(&standing(blocks::registry().block("stone").unwrap().default, turn(1, 0.0)).unwrap());
        assert!((0..100).all(|n| told.is_due(false, n)) && (0..12).all(|n| told.is_due(true, n)));
        assert_eq!((0..24).filter(|&n| told.is_due(true, n)).count(), 2);
        told.came();
        assert!((1..12).all(|n| told.is_due(true, n)));
    }

    /// A block of a structure is drawn round the middle of its bottom, however it is turned.
    #[test]
    fn a_structures_block_is_drawn_where_it_stands() {
        let reg = blocks::registry();
        let state = |name: &str, props: &[(&str, &'static str)]| reg.block(name).unwrap().state(|p| props.iter().find(|x| x.0 == p).map(|x| x.1));
        let drawn_at = |state: u16, turn: [f32; 4], p: [f64; 3]| {
            let shown = standing(state, turn).unwrap();
            let mut c = Client::default();
            Told::piece(&shown).play(1).into_iter().skip(PLAYING.len()).for_each(|p| c.tell(p));
            c.frame(0.0);
            c.point(shown.solid, p)
        };
        for q in [turn(1, 0.0), turn(1, 37.0), turn(0, 90.0), turn(2, -20.0)] {
            let m = from_quat(q);
            for p in points() {
                near(drawn_at(state("stone", &[]), q, p), add([0.0, 0.5, 0.0], apply(&m, p)), 2e-3);
            }
            // A ladder hangs on the block behind it, and a rail lies on the one below.
            near(drawn_at(state("ladder", &[("facing", "north")]), q, [0.0; 3]), add([0.0, 0.5, 0.0], apply(&m, [0.0, 0.0, 0.46])), 2e-3);
            near(drawn_at(state("ladder", &[("facing", "east")]), q, [0.0, 0.5, 0.0]), add([0.0, 0.5, 0.0], apply(&m, [-0.46, 0.5, 0.0])), 2e-3);
            near(drawn_at(state("rail", &[("shape", "north_south")]), q, [0.0; 3]), add([0.0, 0.5, 0.0], apply(&m, [0.0, -0.46875, 0.0])), 2e-3);
        }
        // A little turn waits until it is worth telling, and is told whole then.
        let mut told = Told::piece(&standing(state("stone", &[]), turn(1, 0.0)).unwrap());
        let mut tell = |deg: f32| {
            let mut out = Vec::new();
            told.turn_piece(1, &standing(state("stone", &[]), turn(1, deg)).unwrap(), &mut out);
            (out.len(), told.pose.numbers()[2])
        };
        let first = tell(0.0).1;
        assert_eq!([0.04, 0.08].map(|d| tell(d)), [(0, first); 2]);
        let (n, now) = tell(0.12);
        assert!(n == 1 && matches!((now - first).rem_euclid(36000), 11..=13 | 35987..=35989), "{n}: {first} to {now}");
        // An open trap door stands on the side it hangs from: its lower side goes there.
        let hinge = drawn_at(state("oak_trapdoor", &[("facing", "north"), ("half", "bottom"), ("open", "true")]), turn(1, 0.0), [0.0, -0.5, 0.0]);
        near(hinge, [0.0, 0.5, 0.5], 2e-3);
        // A slab on a slab is a whole block; torches on a wall have an item too.
        let item = |name: &str, props: &[(&str, &'static str)]| ITEMS[standing(state(name, props), turn(1, 0.0)).unwrap().item.id as usize].name;
        assert_eq!(item("oak_slab", &[("type", "double")]), "oak_planks");
        assert_eq!(item("stone_brick_slab", &[("type", "double")]), "stone_bricks");
        for (slab, whole) in [("brick", "bricks"), ("nether_brick", "nether_bricks"), ("resin_brick", "resin_bricks"), ("quartz", "quartz_block"), ("bamboo", "bamboo_planks")] {
            assert_eq!(item(&format!("{slab}_slab"), &[("type", "double")]), whole);
        }
        assert_eq!(item("oak_slab", &[("type", "top")]), "oak_slab");
        assert_eq!(item("wall_torch", &[("facing", "east")]), "torch");
        assert_eq!(item("glass_pane", &[("north", "true")]), "glass_pane");
        assert!(standing(state("oak_door", &[]), turn(1, 0.0)).is_none() && standing(0, turn(1, 0.0)).is_none());
    }

    #[test]
    fn items_have_the_looks_of_their_contexts() {
        let mut d = display(ty::ITEM_DISPLAY);
        let mut middle = |name: &str, context: &str| {
            d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = item(name);
            let i = crate::game::mob::decor::display::ITEM_CONTEXTS.iter().position(|c| *c == context).unwrap();
            d.vals[m::ITEM_DISPLAY_ITEM_DISPLAY as usize] = Value::Byte(i as u8);
            let shown = drawn(&d).unwrap();
            (shown.middle, turn_and_sizes(&shown.axes).1)
        };
        // On the ground: a block a quarter as large and 3 pixels up, a flat item half as large
        // and 2 up.
        let (at, size) = middle("stone", "ground");
        near(at, [0.0, 0.1875, 0.0], 1e-6);
        near(size, [0.25; 3], 1e-6);
        let (at, size) = middle("diamond", "ground");
        near(at, [0.0, 0.125, 0.0], 1e-6);
        near(size, [0.5; 3], 1e-6);
        // On a head: before the face, which is behind the display (it is turned round).
        near(middle("diamond", "head").0, [0.0, 0.8125, -0.4375], 1e-6);
        // The left hand mirrors the right.
        let (l, r) = (middle("diamond", "firstperson_lefthand").0, middle("diamond", "firstperson_righthand").0);
        near(l, [-r[0], r[1], r[2]], 1e-6);
        assert_eq!(middle("diamond", "gui"), ([0.0; 3], middle("diamond", "none").1));
    }

    /// A plugin's items are one vanilla item underneath, but its blocks are drawn as blocks.
    #[test]
    fn a_plugins_blocks_are_drawn_as_blocks() {
        let _plugin = crate::plugin::content::tests::with_test_blocks();
        let c = crate::plugin::content::get().unwrap();
        let on_the_ground = |id: &str| {
            let mut d = display(ty::ITEM_DISPLAY);
            d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(c.stack(c.item(id).unwrap(), 1));
            let i = crate::game::mob::decor::display::ITEM_CONTEXTS.iter().position(|c| *c == "ground").unwrap();
            d.vals[m::ITEM_DISPLAY_ITEM_DISPLAY as usize] = Value::Byte(i as u8);
            let shown = drawn(&d).unwrap();
            (shown.solid, shown.middle)
        };
        assert_eq!(on_the_ground("flint_test:glow_stone"), (true, [0.0, 0.1875, 0.0]));
        assert_eq!(on_the_ground("flint_test:shard"), (false, [0.0, 0.125, 0.0]));
        // One in the world, turned: held up as well, as a falling block cannot be.
        let mut d = display(ty::BLOCK_DISPLAY);
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(crate::data::blocks::registry().block("flint_test:glow_stone").unwrap().default);
        assert!(drawn(&d).is_some_and(|shown| shown.solid && crate::plugin::content::item_id_of(&shown.item) == Some("flint_test:glow_stone")));
        // One that faces some way, as a block and aboard something that moves. In the fox's mouth
        // the front of any of them is to the east.
        let front = |shown: &Drawn, d: &Synced| {
            let mut c = Client::default();
            c.tell(Told::new(shown, shown.pose(d, 0.0, 0.0, [0.0; 3], None)).set(1));
            c.frame(0.0);
            let middle = c.point(true, [0.0; 3]);
            add(c.point(true, [0.5, 0.0, 0.0]), middle.map(|v| -v))
        };
        let reg = crate::data::blocks::registry();
        let bin = reg.block(crate::data::blocks::TEST_BIN).unwrap().default;
        for (way, to) in [("north", [0.0, 0.0, -0.5]), ("east", [0.5, 0.0, 0.0]), ("south", [0.0, 0.0, 0.5]), ("west", [-0.5, 0.0, 0.0])] {
            let state = reg.with_prop(bin, "facing", way);
            assert_eq!(reg.prop(state, "facing"), Some(way));
            let mut d = display(ty::BLOCK_DISPLAY);
            d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(state);
            near(front(&drawn(&d).unwrap(), &d), to, 2e-3);
            near(front(&standing(state, [0.0, 0.0, 0.0, 1.0]).unwrap(), &d), to, 2e-3);
        }
        // Java turns an item display round: the front of the item is to the south.
        let mut d = display(ty::ITEM_DISPLAY);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(c.stack(c.item(crate::data::blocks::TEST_BIN).unwrap(), 1));
        near(front(&drawn(&d).unwrap(), &d), [0.0, 0.0, 0.5], 2e-3);
    }
}
