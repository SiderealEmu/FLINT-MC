//! Item displays, and block displays that are turned or stretched, for Bedrock clients, which
//! have no such entities: an invisible fox holds the item, and animations every client has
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
//! Seen on an Xbox (1.26.71): displays that stand, lie or turn in steps are in their place, and
//! so is one that glided once. One that turns to its viewer (`billboard`) was a little off.

use super::display::{M3, billboard, from_quat, mul, quat, rot_x, rot_y, vec3};
use super::packets::ANIMATE_ENTITY;
use crate::data::blocks;
use crate::data::items::{self, ITEMS};
use crate::game::ItemStack;
use crate::game::mob::data::{Synced, Value};
use crate::game::mob::types_gen::{id as ty, meta as m};
use crate::net::buf::Put;
use std::fmt::Write;
use std::sync::OnceLock;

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

const ONE: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub(super) fn rot_z(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn transpose(a: &M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| a[c][r]))
}

fn apply(a: &M3, v: [f64; 3]) -> [f64; 3] {
    a.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

fn diag(v: [f64; 3]) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| if r == c { v[r] } else { 0.0 }))
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}

/// A bone's turn by Bedrock's angles.
fn bone(r: [f64; 3]) -> M3 {
    mul(&mul(&rot_z(-r[2]), &rot_y(-r[1])), &rot_x(r[0]))
}

/// Bedrock's angles for a turn, of the two ways to write it the one nearer `last`.
fn angles(a: &M3, last: Option<[f64; 3]>) -> [f64; 3] {
    let y = a[2][0].clamp(-1.0, 1.0);
    let (x, z) = if y.abs() > 1.0 - 1e-9 {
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

/// How the Java client draws an item in a display (`assets/item_looks.txt`).
struct Look {
    solid: bool,
    /// The turn, place and size of each `item_display` context.
    ways: [Option<(M3, [f64; 3], [f64; 3])>; 10],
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
        for line in include_str!("../../assets/item_looks.txt").lines() {
            let (look, names) = line.split_once(" | ").unwrap_or((line.trim_end_matches(" |"), ""));
            let mut words = look.split(' ');
            let solid = words.next() == Some("solid");
            let mut ways = [None; 10];
            for (context, way) in words.filter_map(|w| w.split_once('=')) {
                let left = context.ends_with("_lefthand");
                let mut v = way.split('/').map(|t| {
                    let mut n = t.split(',').map(|n| n.parse::<f64>().unwrap_or(0.0));
                    [(); 3].map(|_| n.next().unwrap_or(0.0))
                });
                let [mut turn, mut place, size] = [(); 3].map(|_| v.next().unwrap_or_default());
                if left {
                    // The left hand's are mirrored.
                    (turn[1], turn[2], place[0]) = (-turn[1], -turn[2], -place[0]);
                }
                let turn = mul(&mul(&rot_x(turn[0]), &rot_y(turn[1])), &rot_z(turn[2]));
                let i = crate::game::mob::decor::display::ITEM_CONTEXTS.iter().position(|c| *c == context);
                if let Some(slot) = i.and_then(|i| ways.get_mut(i)) {
                    *slot = Some((turn, place.map(|v| v.clamp(-80.0, 80.0) / 16.0), size.map(|v| v.clamp(-4.0, 4.0))));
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

/// How the block of an item stands in a Bedrock player's hand: the state Mojang's server
/// gives the item. `None` for items that are flat there.
fn stands_in_hand(item: &ItemStack) -> Option<M3> {
    let id = super::item::ids(item).2;
    let block = ITEMS.get(item.id as usize).map(|i| i.block).filter(|b| *b != items::NONE);
    if id == 0 {
        return None;
    }
    let reg = blocks::registry();
    let Some(block) = block else { return Some(ONE) };
    let def = reg.block_of(block);
    let state = (def.base..def.base + def.state_count()).find(|s| crate::data::java_to_bedrock()[*s as usize] == id);
    Some(state.map_or(ONE, |s| stands(|p| reg.prop(s, p))))
}

/// What a display shows, before the display itself is turned.
pub struct Drawn {
    pub item: ItemStack,
    /// A block, not a flat item.
    solid: bool,
    /// The item's axes, and its middle.
    axes: M3,
    middle: [f64; 3],
}

/// The item a fox holds for this display, and how. `None`: nothing to hold, or a block that
/// has no item that looks like it.
pub fn drawn(d: &Synced) -> Option<Drawn> {
    let size = vec3(d, m::DISPLAY_SCALE, [1.0; 3]).map(|v| if v.abs() < 1e-3 { 1e-3 } else { v as f64 });
    let own = mul(&mul(&from_quat(quat(d, m::DISPLAY_LEFT_ROTATION)), &diag(size)), &from_quat(quat(d, m::DISPLAY_RIGHT_ROTATION)));
    let at = vec3(d, m::DISPLAY_TRANSLATION, [0.0; 3]).map(|v| v as f64);
    match d.ty {
        ty::BLOCK_DISPLAY => {
            let Value::State(state) = d.get(m::BLOCK_DISPLAY_BLOCK_STATE) else { return None };
            let item = super::mobs::block_item(*state);
            if *state == 0 || item.is_empty() || !look_of(&item).0.solid {
                return None;
            }
            let held = stands_in_hand(&item)?;
            let reg = blocks::registry();
            let axes = mul(&mul(&own, &stands(|p| reg.prop(*state, p))), &transpose(&held));
            Some(Drawn { item, solid: true, axes, middle: add(at, apply(&own, [0.5; 3])) })
        }
        ty::ITEM_DISPLAY => {
            let Value::Item(item) = d.get(m::ITEM_DISPLAY_ITEM_STACK) else { return None };
            if item.is_empty() {
                return None;
            }
            let (look, facing) = look_of(item);
            // The Java client turns every item display round.
            let mut axes = mul(&own, &rot_y(180.0));
            let mut middle = at;
            if let Some((turn, place, size)) = &look.ways[d.get(m::ITEM_DISPLAY_ITEM_DISPLAY).as_byte().min(9) as usize] {
                middle = add(middle, apply(&axes, *place));
                axes = mul(&mul(&axes, turn), &diag(*size));
            }
            let held = stands_in_hand(item).filter(|_| look.solid);
            if let (Some(held), Some(_)) = (&held, facing) {
                axes = mul(&mul(&axes, &stands(|p| if p == "facing" { facing } else { None })), &transpose(held));
            }
            Some(Drawn { item: item.clone(), solid: held.is_some(), axes, middle })
        }
        _ => None,
    }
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

impl Drawn {
    /// Where the item's middle is from the display's place; for a display that turns to its
    /// viewer the actor stays at the display's own place.
    pub fn at(&self, d: &Synced, yaw: f32, pitch: f32) -> [f64; 3] {
        let (eye, [pitch, yaw]) = own_turn(d, yaw, pitch);
        if eye != [false; 2] { [0.0; 3] } else { apply(&mul(&rot_y(-yaw), &rot_x(pitch)), self.middle) }
    }

    /// The pose of a fox that stands `actor` from the display's place.
    pub fn pose(&self, d: &Synced, yaw: f32, pitch: f32, actor: [f64; 3], last: Option<&Pose>) -> Pose {
        let (eye, [pitch, yaw]) = own_turn(d, yaw, pitch);
        let turns = eye != [false; 2];
        let (turn, sizes) = turn_and_sizes(&self.axes);
        let (held, unit, hand) = if self.solid { (ONE, SIZE_BLOCK, HAND_BLOCK) } else { (flat(), SIZE_FLAT, HAND_FLAT) };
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
        let size = [side, side * h.exp()];
        let all = [size[0], size[1], size[0]];
        // What the head turns the item by, before the body turns it.
        let raised = match stretched {
            _ if turns => turn,
            0 => rot_z(90.0),
            2 => rot_x(-90.0),
            _ => ONE,
        };
        let head = mul(&raised, &transpose(&held));
        let lies = transpose(&root());
        let body = mul(&mul(&mul(&lies, &mul(&rot_y(-yaw), &rot_x(pitch))), &turn), &transpose(&raised));
        let mut hand = apply(&head, std::array::from_fn(|i| hand[i] * all[i]));
        let mut way = ROOT;
        if turns {
            hand = std::array::from_fn(|i| hand[i] - 16.0 * self.middle[i] / all[i]);
        } else {
            let from = add(self.at(d, yaw as f32, pitch as f32), actor.map(|v| -v));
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
        // `moved`, written out.
        s.push_str(concat!(
            "v.f_c=math.cos(v.body_z_rot);v.f_i=math.sin(v.body_z_rot);",
            "v.f_x=v.f_c*v.f_wx-v.f_i*v.f_wy;v.f_y=v.f_i*v.f_wx+v.f_c*v.f_wy;",
            "v.f_c=math.cos(v.attack_body_rot_y);v.f_i=math.sin(v.attack_body_rot_y);",
            "v.f_z=v.f_c*v.f_wz-v.f_i*v.f_x;",
            "v.head_position_x=(v.f_c*v.f_x+v.f_i*v.f_wz)/v.swelling_scale1-v.f_hx;",
            "v.f_c=math.cos(v.body_x_rot);v.f_i=math.sin(v.body_x_rot);",
            "v.head_position_y=(v.f_c*v.f_y+v.f_i*v.f_z)/v.swelling_scale2-v.f_hy;",
            "v.head_position_z=v.f_hz-(v.f_c*v.f_z-v.f_i*v.f_y)/v.swelling_scale1;",
        ));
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
    pub item: ItemStack,
}

impl Told {
    pub fn new(drawn: &Drawn, pose: Pose) -> Told {
        Told { from: pose.clone(), glided: false, nth: 0, pose, glide: None, item: drawn.item.clone() }
    }

    /// A new pose, reached at once or within `time` seconds from `wait` on.
    pub fn go(&mut self, pose: Pose, wait: f64, time: f64) {
        self.from = std::mem::replace(&mut self.pose, pose);
        self.glide = (time > if wait > 0.0 { 0.0 } else { STEP }).then(|| {
            self.nth += 1;
            Glide { nth: self.nth, wait, time }
        });
        self.glided |= self.glide.is_some();
    }

    /// The packet that sets the pose.
    pub fn set(&self, id: i32) -> (u32, Vec<u8>) {
        let mut until = if self.glide.is_some() || self.pose.eye != [false; 2] { self.pose.live(&self.from, self.glide) } else { self.pose.still() };
        if self.glided && self.glide.is_none() && self.pose.eye == [false; 2] {
            for (name, v) in WAY.iter().zip(self.pose.way).chain(HAND.iter().zip(self.pose.hand)) {
                let _ = write!(until, "{name}={};", num(v));
            }
        }
        animate(id, SETTER, &until)
    }

    /// Everything a client needs that has just got the fox.
    pub fn play(&self, id: i32) -> Vec<(u32, Vec<u8>)> {
        PLAYING.iter().map(|p| animate(id, *p, "")).chain([self.set(id)]).collect()
    }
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
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// As much of Molang as the expressions here use.
    struct Molang<'a> {
        s: &'a [u8],
        at: usize,
        vars: &'a mut HashMap<String, f64>,
        /// Seconds the entity has been there, and the way to the viewer (up and down, round).
        life: f64,
        eye: [f64; 2],
    }

    impl Molang<'_> {
        fn eat(&mut self, t: &str) -> bool {
            let yes = self.s[self.at..].starts_with(t.as_bytes());
            self.at += if yes { t.len() } else { 0 };
            yes
        }
        fn need(&mut self, t: &str) {
            assert!(self.eat(t), "{t:?} missing at {:?}", String::from_utf8_lossy(&self.s[self.at..]));
        }
        fn word(&mut self) -> String {
            let from = self.at;
            while self.s.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || b"._".contains(c)) {
                self.at += 1;
            }
            String::from_utf8_lossy(&self.s[from..self.at]).into_owned()
        }
        fn run(&mut self) {
            while self.at < self.s.len() {
                let name = self.word();
                self.need("=");
                let v = self.value().unwrap_or(0.0);
                self.vars.insert(name, v);
                self.need(";");
            }
        }
        /// `None` is a variable nothing has set.
        fn value(&mut self) -> Option<f64> {
            let v = self.or_else();
            if !self.eat("?") {
                return v;
            }
            let a = self.value();
            self.need(":");
            let b = self.value();
            if v.unwrap_or(0.0) != 0.0 { a } else { b }
        }
        fn or_else(&mut self) -> Option<f64> {
            let mut v = self.same();
            while self.eat("??") {
                v = v.or(self.same());
            }
            v
        }
        fn same(&mut self) -> Option<f64> {
            let v = self.sum();
            if self.eat("==") { Some((v.unwrap_or(0.0) == self.sum().unwrap_or(0.0)) as u8 as f64) } else { v }
        }
        fn sum(&mut self) -> Option<f64> {
            let mut v = self.product();
            loop {
                if self.eat("+") {
                    v = Some(v.unwrap_or(0.0) + self.product().unwrap_or(0.0));
                } else if self.eat("-") {
                    v = Some(v.unwrap_or(0.0) - self.product().unwrap_or(0.0));
                } else {
                    return v;
                }
            }
        }
        fn product(&mut self) -> Option<f64> {
            let mut v = self.atom();
            loop {
                if self.eat("*") {
                    v = Some(v.unwrap_or(0.0) * self.atom().unwrap_or(0.0));
                } else if self.eat("/") {
                    v = Some(v.unwrap_or(0.0) / self.atom().unwrap_or(0.0));
                } else {
                    return v;
                }
            }
        }
        fn atom(&mut self) -> Option<f64> {
            if self.eat("-") {
                return Some(-self.atom().unwrap_or(0.0));
            }
            if self.eat("(") {
                let v = self.value();
                self.need(")");
                return v;
            }
            let w = self.word();
            if let Ok(n) = w.parse::<f64>() {
                return Some(n);
            }
            if w == "q.life_time" {
                return Some(self.life);
            }
            if !w.starts_with("math.") && w != "q.rotation_to_camera" {
                return self.vars.get(&w).copied();
            }
            self.need("(");
            let mut a = vec![self.value().unwrap_or(0.0)];
            while self.eat(",") {
                a.push(self.value().unwrap_or(0.0));
            }
            self.need(")");
            Some(match w.as_str() {
                "math.cos" => a[0].to_radians().cos(),
                "math.sin" => a[0].to_radians().sin(),
                "math.clamp" => a[0].clamp(a[1], a[2]),
                "math.lerp" => a[0] + (a[1] - a[0]) * a[2],
                "math.lerprotate" => a[0] + ((a[1] - a[0] + 180.0).rem_euclid(360.0) - 180.0) * a[2],
                "q.rotation_to_camera" => self.eye[a[0] as usize],
                f => panic!("{f}"),
            })
        }
    }

    /// What a client knows of a fox: it plays every frame what it was last told.
    #[derive(Default)]
    struct Client {
        vars: HashMap<String, f64>,
        said: String,
        life: f64,
        eye: [f64; 2],
    }

    impl Client {
        fn tell(&mut self, (pid, body): (u32, Vec<u8>)) {
            assert_eq!(pid, 158);
            let mut r = crate::net::buf::Reader::new(&body);
            let mut word = || r.str(8192).unwrap().to_string();
            let (animation, next, until) = (word(), word(), word());
            assert_eq!((animation.as_str(), next.as_str()), (SETTER.0, "none"));
            self.said = until;
        }
        fn frame(&mut self, life: f64) {
            self.life = life;
            let said = self.said.clone();
            Molang { s: said.as_bytes(), at: 0, vars: &mut self.vars, life, eye: self.eye }.run();
        }
        /// Where a point of the item (from its middle, in blocks) is drawn from the fox: the
        /// chain of bones, with Bedrock's own axes.
        fn point(&self, solid: bool, p: [f64; 3]) -> [f64; 3] {
            let v = |n: &str| self.vars[n];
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

    fn display(t: u16) -> Synced {
        let mut d = Synced::new(t);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d
    }

    fn item(name: &str) -> Value {
        Value::Item(ItemStack::new(items::item_id(name).unwrap(), 1))
    }

    fn turn(axis: usize, deg: f32) -> [f32; 4] {
        let (s, c) = (deg / 2.0).to_radians().sin_cos();
        let mut q = [0.0, 0.0, 0.0, c];
        q[axis] = s;
        q
    }

    #[track_caller]
    fn near(a: [f64; 3], b: [f64; 3], by: f64) {
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < by), "{a:?} is not {b:?}");
    }

    /// The corners and the middle of the item, to be drawn where Java draws them.
    fn points() -> impl Iterator<Item = [f64; 3]> {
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
                c.vars.insert(n.to_string(), v);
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
    fn java(d: &Synced, yaw: f32, pitch: f32, inner: &M3, p: [f64; 3]) -> [f64; 3] {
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
                    c.eye = eye;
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
        for name in ["oak_door", "poppy", "fire"] {
            d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(reg.block(name).unwrap().default);
            assert!(drawn(&d).is_none(), "{name}");
        }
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
    }
}
