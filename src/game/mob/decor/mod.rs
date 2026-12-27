//! Things that hang on a wall: item frames, glow item frames and paintings (vanilla
//! `BlockAttachedEntity`, `HangingEntity`, `ItemFrame`, `GlowItemFrame`, `Painting`).
//!
//! A hanging entity belongs to one block space (`Hang::pos`) and faces away from the block
//! it hangs on. Its position is the middle of the thin box it makes against that wall, so
//! the box is worked out from the block and the direction, never from a width and height.
//! It does no physics at all: its tick only counts to the next look at its wall (every
//! 101st tick), and any hit, push or move breaks it into its item.
//!
//! Item frames hold one item and turn it in eight steps; a comparator behind the frame's
//! block reads the step (see `sim/decor.rs`, which also keeps the map markers of framed
//! maps and finds frames by block without walking every entity).

pub mod cushion;
pub mod display;
pub mod knot;
pub mod mannequin;
pub mod moving;
pub mod plates;
pub mod solid;
pub mod stand;
pub mod transform;

use super::kinds::{Behavior, Interact, Kind};
use super::scene::{Ent, Scene};
use super::types_gen::{base, id, meta};
use super::view::{self, BlockView};
use super::{Action, Cx, Damage, Mob};
use crate::data::reloaded::Reloaded;
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::game::physics::Aabb;
use crate::nbt::{Compound, Tag};

/// `isIgnoringBlockTriggers`: no pressure plate or tripwire feels it.
pub fn presses_nothing(m: &Mob) -> bool {
    display::is_inert(m.ty, m.t.base) || matches!(m.ty, id::BAT | id::OMINOUS_ITEM_SPAWNER) || (m.ty == id::ARMOR_STAND && stand::is_marker(m))
}
use std::sync::OnceLock;

// Directions as vanilla numbers them (`Direction.get3DDataValue`).
pub const DOWN: u8 = 0;
pub const UP: u8 = 1;
pub const NORTH: u8 = 2;
pub const SOUTH: u8 = 3;
pub const WEST: u8 = 4;
pub const EAST: u8 = 5;

pub const STEP: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// `Direction.get2DDataValue`: south 0, west 1, north 2, east 3 (-1 for up and down).
pub fn dir_2d(d: u8) -> i32 {
    match d {
        SOUTH => 0,
        WEST => 1,
        NORTH => 2,
        EAST => 3,
        _ => -1,
    }
}

/// `Direction.from2DDataValue`.
pub fn from_2d(v: i32) -> u8 {
    [SOUTH, WEST, NORTH, EAST][(v % 4).unsigned_abs() as usize]
}

/// `Direction.from3DDataValue`.
pub fn from_3d(v: i32) -> u8 {
    (v % 6).unsigned_abs() as u8
}

pub fn horizontal(d: u8) -> bool {
    d >= NORTH
}

pub fn opposite(d: u8) -> u8 {
    d ^ 1
}

/// `Direction.getCounterClockWise`.
fn counter_clockwise(d: u8) -> u8 {
    match d {
        NORTH => WEST,
        WEST => SOUTH,
        SOUTH => EAST,
        _ => NORTH,
    }
}

/// A hanging entity looks at its wall in the turn after so many.
pub const LOOKS_EVERY: i32 = 100;

/// What every block-attached entity keeps besides its synched data.
#[derive(Clone, Debug)]
pub struct Hang {
    /// The block space it hangs in (`BlockAttachedEntity.pos`).
    pub pos: [i32; 3],
    /// Ticks since it last looked at its wall (`ticksSinceLastCheck`).
    pub since_check: i32,
    /// Item frames: the chance that the item falls out with the frame.
    pub drop_chance: f32,
    /// Item frames: a fixed frame cannot be filled, turned, pushed or broken.
    pub fixed: bool,
    /// Item frames: the block the simulation's frame index has it under.
    pub indexed: Option<[i32; 3]>,
}

/// Something only the simulation can do for a hanging entity (`Action::Decor`).
#[derive(Clone, Debug)]
pub enum Note {
    /// A frame's item or its turn changed (`updateNeighbourForOutputSignal`): comparators
    /// around this block look again.
    Output { pos: [i32; 3] },
    /// A framed map left its frame (`MapItemSavedData.removedFromFrame`).
    MapOut { map: i32, pos: [i32; 3], frame: i32 },
    /// The frame is in another block than the index has it under.
    Index { frame: i32 },
    /// At its look at the wall the entity shared its space with these earlier entities:
    /// it falls if any of them is still there.
    Crowded { frame: i32, by: Vec<i32> },
    /// `Block.popResource`: an item thrown out of a block's middle (what a broken armor
    /// stand wore).
    Pop { pos: [i32; 3], stack: ItemStack },
    /// Bits of a block flying off something that broke (the oak splinters of an armor
    /// stand, the wool of a cushion): ten block particles spread by this much.
    Splinters { pos: [f64; 3], spread: [f32; 3], block: &'static str, bedrock: Option<[f64; 3]> },
    /// A level event only Bedrock players get, exactly there (Java players get a sound).
    BedrockEvent { pos: [f64; 3], id: i32, data: i32 },
    /// A sound of no entity that only Bedrock players get.
    BedrockSound { pos: [f64; 3], name: &'static str, extra: i32 },
    /// A sound tied to the entity `id` that only Bedrock players get.
    BedrockActorSound { id: i32, pos: [f64; 3], name: &'static str },
    /// A player clicked a cushion: they sit down on it, and it is heard if they did.
    Sit { cushion: i32, player: i32 },
    /// A cushion's own sound (it is not silent), where it is.
    Sound { cushion: i32, pos: [f64; 3], java: &'static str },
    /// An armor stand shoves the minecart it stands in out of its way
    /// (`ArmorStand.pushEntities`).
    CartShove { cart: i32, stand: i32 },
    /// `spawnAtLocation` and `setInvulnerableTime`: an item dropped where it is, which
    /// nothing can hurt for this many ticks (what a cushion lightning broke leaves).
    Drop { pos: [f64; 3], stack: ItemStack, invulnerable_time: i32 },
}

pub fn hang(m: &Mob) -> Option<&Hang> {
    match &m.kind {
        Kind::Hanging(h) => Some(h),
        _ => None,
    }
}

pub fn hang_mut(m: &mut Mob) -> Option<&mut Hang> {
    match &mut m.kind {
        Kind::Hanging(h) => Some(h),
        _ => None,
    }
}

pub fn is_frame(ty: u16) -> bool {
    ty == id::ITEM_FRAME || ty == id::GLOW_ITEM_FRAME
}

/// A field of an armour stand or a frame that is saved as yes or no (data packs keep asking for these).
pub fn saved_flag(m: &Mob, name: &str) -> Option<bool> {
    match (&m.kind, name) {
        (Kind::ArmorStand(s), "Invisible") => Some(s.invisible),
        (Kind::ArmorStand(_), "Small") => Some(stand::is_small(m)),
        (_, "Invisible") if is_frame(m.ty) => Some(m.data.flag(meta::ENTITY_SHARED_FLAGS, super::data::flag::INVISIBLE)),
        _ => None,
    }
}

/// Item frames and paintings (not leash knots, which are block-attached but have a
/// plain box).
pub fn is_hanging(m: &Mob) -> bool {
    m.t.is_a(base::HANGINGENTITY)
}

/// The way it faces: away from its wall.
pub fn direction(m: &Mob) -> u8 {
    m.data.int(meta::HANGING_ENTITY_DIRECTION) as u8
}

/// The direction of a hanging entity in the tick's picture, from the rotation
/// `set_direction` gave it.
pub fn ent_direction(e: &Ent) -> u8 {
    if e.pitch <= -45.0 {
        UP
    } else if e.pitch >= 45.0 {
        DOWN
    } else {
        from_2d((e.yaw / 90.0).round() as i32)
    }
}

// ----- item frames: item and turn -----

pub fn item(m: &Mob) -> &ItemStack {
    match m.data.get(meta::ITEM_FRAME_ITEM) {
        super::data::Value::Item(s) => s,
        _ => &ItemStack::EMPTY,
    }
}

/// `ItemFrame.getRotation`: 0 to 7 eighths of a turn.
pub fn rotation(m: &Mob) -> i32 {
    m.data.int(meta::ITEM_FRAME_ROTATION)
}

/// `ItemFrame.getAnalogOutput`: what a comparator reads.
pub fn analog_output(m: &Mob) -> i32 {
    if item(m).is_empty() { 0 } else { rotation(m) % 8 + 1 }
}

/// The map a stack shows (any item with a `map_id`, as vanilla's `hasFramedMap`).
pub fn framed_map(s: &ItemStack) -> Option<i32> {
    if s.is_empty() {
        return None;
    }
    s.component("map_id").and_then(Tag::as_i64).map(|v| v as i32)
}

/// `ItemFrame.setItem(stack, updateNeighbours)`: one of the stack goes in, with the
/// add-item sound; the frame's box grows to a full face for a map.
pub fn set_item(m: &mut Mob, cx: Option<&mut Cx>, mut stack: ItemStack, update_neighbours: bool) {
    if !stack.is_empty() {
        stack.count = 1;
    }
    let filled = !stack.is_empty();
    m.data.set(meta::ITEM_FRAME_ITEM, super::data::Value::Item(stack));
    snap(m);
    let Some(cx) = cx else { return };
    if filled {
        play_frame(m, cx, sound::ADD);
    }
    if update_neighbours && let Some(h) = hang(m) {
        cx.push(Action::Decor(Note::Output { pos: h.pos }));
    }
}

/// `ItemFrame.setRotation`.
fn set_rotation(m: &mut Mob, cx: Option<&mut Cx>, rotation: i32, update_neighbours: bool) {
    m.data.set_int(meta::ITEM_FRAME_ROTATION, rotation % 8);
    if update_neighbours && let (Some(cx), Some(h)) = (cx, hang(m)) {
        cx.push(Action::Decor(Note::Output { pos: h.pos }));
    }
}

mod sound {
    pub const PLACE: usize = 0;
    pub const BREAK: usize = 1;
    pub const ADD: usize = 2;
    pub const REMOVE: usize = 3;
    pub const ROTATE: usize = 4;
}

/// The Java sound names of a frame, by `sound`.
fn frame_sounds(ty: u16) -> [&'static str; 5] {
    if ty == id::GLOW_ITEM_FRAME {
        [
            "entity.glow_item_frame.place",
            "entity.glow_item_frame.break",
            "entity.glow_item_frame.add_item",
            "entity.glow_item_frame.remove_item",
            "entity.glow_item_frame.rotate_item",
        ]
    } else {
        ["entity.item_frame.place", "entity.item_frame.break", "entity.item_frame.add_item", "entity.item_frame.remove_item", "entity.item_frame.rotate_item"]
    }
}

/// `Entity.playSound` for Java players: a neutral sound where the entity is.
fn play(m: &Mob, cx: &mut Cx, java: &'static str) {
    if m.silent {
        return;
    }
    cx.push(Action::Sound { java, bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 6, mob: None, block: 0 });
}

/// A frame's `sound`. On Bedrock a frame is a block, and is placed and broken as one; the
/// rest are level events at the block's corner (BDS 1.26.71).
fn play_frame(m: &Mob, cx: &mut Cx, which: usize) {
    if m.silent {
        return;
    }
    play(m, cx, frame_sounds(m.ty)[which]);
    let Some(h) = hang(m) else { return };
    let corner = h.pos.map(f64::from);
    let center = corner.map(|v| v + 0.5);
    let block = || crate::bedrock::frame_block(m.ty == id::GLOW_ITEM_FRAME, direction(m), framed_map(item(m)).is_some()) as i32;
    cx.push(Action::Decor(match which {
        sound::PLACE => Note::BedrockSound { pos: center, name: "place", extra: block() },
        sound::BREAK => Note::BedrockEvent { pos: center, id: 2001, data: block() },
        sound::ADD => Note::BedrockEvent { pos: corner, id: 1040, data: 0 },
        sound::REMOVE => Note::BedrockEvent { pos: corner, id: 1043, data: 0 },
        _ => Note::BedrockEvent { pos: corner, id: 1044, data: 0 },
    }));
}

/// Data was written into a frame that hangs in the world (`ItemFrame.readAdditionalSaveData`): what
/// is in it sounds as if it were put in anew, whatever the data changed.
pub fn data_read(m: &mut Mob, cx: &mut Cx) {
    if !item(m).is_empty() {
        play_frame(m, cx, sound::ADD);
    }
}

/// The placement sound (`playPlacementSound`). Bedrock's for a painting comes from the
/// block it hangs on.
pub fn play_placed(m: &Mob, cx: &mut Cx) {
    if m.ty != id::PAINTING {
        return play_frame(m, cx, sound::PLACE);
    }
    play(m, cx, "entity.painting.place");
    if let Some(h) = hang(m) {
        let s = STEP[direction(m) as usize];
        let wall = [h.pos[0] - s[0], h.pos[1] - s[1], h.pos[2] - s[2]];
        cx.push(Action::Decor(Note::BedrockEvent { pos: wall.map(f64::from), id: 9817, data: 0 }));
    }
}

/// The hash Bedrock clients know the planks a painting and an armor stand burst into by.
fn planks() -> i32 {
    let state = crate::data::blocks::registry().block("oak_planks").map_or(0, |b| b.default);
    crate::data::java_to_bedrock()[state as usize] as i32
}

// ----- paintings -----

/// A painting variant's width and height in blocks, by network id.
pub fn painting_size(variant: i32) -> (i32, i32) {
    static T: OnceLock<Vec<(i32, i32)>> = OnceLock::new();
    let t = T.get_or_init(|| {
        crate::data::java_registry("painting_variant")
            .iter()
            .map(|n| {
                let j = crate::data::items::datapack_json(&format!("painting_variant/{n}")).unwrap_or_default();
                (j["width"].as_i64().unwrap_or(1) as i32, j["height"].as_i64().unwrap_or(1) as i32)
            })
            .collect()
    });
    t.get(variant as usize).copied().unwrap_or((1, 1))
}

pub fn variant(m: &Mob) -> i32 {
    m.data.int(meta::PAINTING_PAINTING_VARIANT)
}

pub fn set_variant(m: &mut Mob, v: i32) {
    m.data.set_int(meta::PAINTING_PAINTING_VARIANT, v);
    snap(m);
}

pub fn variant_id(name: &str) -> Option<i32> {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    crate::data::java_registry("painting_variant").iter().position(|e| *e == n).map(|i| i as i32)
}

pub fn variant_name(v: i32) -> &'static str {
    crate::data::java_registry("painting_variant").get(v as usize).copied().unwrap_or("kebab")
}

/// The variants a painting item may become (`#minecraft:placeable`), in the tag's order.
pub fn placeable_variants() -> &'static [i32] {
    static T: Reloaded<Vec<i32>> = Reloaded::new();
    T.get_or_init(|| crate::data::start_files::tag_ids("painting_variant", "placeable").unwrap_or_default().iter().filter_map(|v| variant_id(v)).collect())
}

// ----- geometry -----

fn of_size(c: [f64; 3], size: [f64; 3]) -> Aabb {
    Aabb { min: [c[0] - size[0] / 2.0, c[1] - size[1] / 2.0, c[2] - size[2] / 2.0], max: [c[0] + size[0] / 2.0, c[1] + size[1] / 2.0, c[2] + size[2] / 2.0] }
}

/// `Vec3.atCenterOf(pos).relative(direction, distance)`.
fn center_relative(pos: [i32; 3], d: u8, dist: f64) -> [f64; 3] {
    let s = STEP[d as usize];
    [pos[0] as f64 + 0.5 + dist * s[0] as f64, pos[1] as f64 + 0.5 + dist * s[1] as f64, pos[2] as f64 + 0.5 + dist * s[2] as f64]
}

/// `ItemFrame.createBoundingBox`: three quarters of a block's face (all of it with a map),
/// a sixteenth thick, against the wall.
pub fn frame_box(pos: [i32; 3], d: u8, map: bool) -> Aabb {
    let c = center_relative(pos, d, -0.46875);
    let w = if map { 1.0 } else { 0.75 };
    let s = STEP[d as usize];
    of_size(c, [if s[0] != 0 { 0.0625 } else { w }, if s[1] != 0 { 0.0625 } else { w }, if s[2] != 0 { 0.0625 } else { w }])
}

/// `Painting.calculateBoundingBox`: the block is the painting's middle (the lower left of
/// the middle for even sizes).
pub fn painting_box(pos: [i32; 3], d: u8, variant: i32) -> Aabb {
    let (w, h) = painting_size(variant);
    let mut c = center_relative(pos, d, -0.46875);
    let left = STEP[counter_clockwise(d) as usize];
    let (ho, vo) = (if w % 2 == 0 { 0.5 } else { 0.0 }, if h % 2 == 0 { 0.5 } else { 0.0 });
    c = [c[0] + ho * left[0] as f64, c[1] + ho * left[1] as f64, c[2] + ho * left[2] as f64];
    c[1] += vo;
    let s = STEP[d as usize];
    of_size(c, [if s[0] != 0 { 0.0625 } else { w as f64 }, h as f64, if s[2] != 0 { 0.0625 } else { w as f64 }])
}

/// The entity's box (`calculateBoundingBox`).
pub fn bb(m: &Mob) -> Aabb {
    let Some(h) = hang(m) else { return Aabb::at(m.pos, m.t.width as f64, m.t.height as f64) };
    if m.ty == id::PAINTING { painting_box(h.pos, direction(m), variant(m)) } else { frame_box(h.pos, direction(m), framed_map(item(m)).is_some()) }
}

/// `getPopBox`: the space it needs free (a frame's never counts a map).
pub fn pop_box(m: &Mob) -> Aabb {
    let Some(h) = hang(m) else { return bb(m) };
    if m.ty == id::PAINTING { bb(m) } else { frame_box(h.pos, direction(m), false) }
}

/// `recalculateBoundingBox`: the position is the middle of the box.
pub fn snap(m: &mut Mob) {
    let Some(h) = hang(m) else { return };
    if m.ty == id::CUSHION {
        // `Cushion.setPos`: the position stays where it was put.
        return;
    }
    if m.ty == id::LEASH_KNOT {
        // A knot's position is the bottom of its box, low in the fence block.
        m.pos = super::leash::knot_pos(h.pos);
        return;
    }
    let b = bb(m);
    m.pos = [b.min[0] + 0.5 * (b.max[0] - b.min[0]), b.min[1] + 0.5 * (b.max[1] - b.min[1]), b.min[2] + 0.5 * (b.max[2] - b.min[2])];
}

/// What clients are told its position is (`trackingPosition`): the block's corner, from
/// which they work the box out themselves.
pub fn tracking_pos(m: &Mob) -> [f64; 3] {
    if m.ty == id::CUSHION || m.ty == id::LEASH_KNOT {
        // These are sent where they are (they have no `trackingPosition` of their own).
        return m.pos;
    }
    match hang(m) {
        Some(h) => [h.pos[0] as f64, h.pos[1] as f64, h.pos[2] as f64],
        None => m.pos,
    }
}

/// `BlockAttachedEntity.setPos`: moved to wherever (a teleport, a summon), it hangs in the
/// block that holds the spot.
pub fn moved_to(m: &mut Mob) {
    let p = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
    if let Some(h) = hang_mut(m) {
        h.pos = p;
        snap(m);
        m.old_pos = m.pos;
        m.tracker.force = true;
    }
}

/// `positionRider`: put on its seat at `pos`, or, if it hangs, into the block that holds the seat.
pub fn seated(m: &mut Mob, pos: [f64; 3]) {
    m.pos = pos;
    if let Some(h) = hang_mut(m) {
        h.pos = pos.map(|v| v.floor() as i32);
        snap(m);
        let at = tracking_pos(m);
        m.tracker.rides_at(at);
    } else {
        m.tracker.rides_at(pos);
    }
}

/// `setDirection`: frames turn their face any of six ways, paintings only sideways.
pub fn set_direction(m: &mut Mob, d: u8) {
    let d = if m.ty == id::PAINTING && !horizontal(d) { SOUTH } else { d };
    m.data.set_int(meta::HANGING_ENTITY_DIRECTION, d as i32);
    if horizontal(d) {
        if m.ty != id::PAINTING {
            m.pitch = 0.0; // (`ItemFrame.setDirection`; a painting's is never looked at)
        }
        m.yaw = (dir_2d(d) * 90) as f32;
    } else {
        m.pitch = if d == UP { -90.0 } else { 90.0 };
        m.yaw = 0.0;
    }
    m.old_yaw = m.yaw;
    m.head_yaw = m.yaw;
    m.body_yaw = m.yaw;
    snap(m);
}

/// The way a saved painting or frame faces.
pub fn saved_direction(c: &Compound, painting: bool) -> u8 {
    if painting { from_2d(c.whole("facing").unwrap_or(0) as i8 as i32) } else { from_3d(c.whole("Facing").unwrap_or(0) as i8 as i32) }
}

/// Hang a new frame or painting in a block, facing `d` (the items' constructors).
pub fn place(m: &mut Mob, pos: [i32; 3], d: u8) {
    if let Some(h) = hang_mut(m) {
        h.pos = pos;
    }
    set_direction(m, d);
    m.old_pos = m.pos;
}

// ----- staying up -----

fn is_diode(state: u16) -> bool {
    matches!(crate::game::kind::of(state), crate::game::kind::Kind::Repeater | crate::game::kind::Kind::Comparator)
}

/// `HangingEntity.canCoexist` turned around: the other hanging entities in its space that
/// face the same way (or, unless `allow_same_type`, are of its own type). It can only stay
/// while there are none.
fn in_the_way(m: &Mob, scene: &Scene, area: &Aabb, allow_same_type: bool) -> Fit {
    let d = direction(m);
    let mut ids: Vec<i32> = scene
        .touching(area)
        .filter(|e| e.id != m.id && super::types::get(e.ty).is_a(base::HANGINGENTITY) && ((!allow_same_type && e.ty == m.ty) || ent_direction(e) == d))
        .map(|e| e.id)
        .collect();
    if ids.is_empty() {
        return Fit::Hangs;
    }
    ids.sort_unstable();
    Fit::Crowded(ids)
}

/// What the look at its wall found.
pub enum Fit {
    Hangs,
    Falls,
    /// The wall is fine, but these other hanging entities are in its space.
    Crowded(Vec<i32>),
}

/// `survives`: nothing solid in its space, a wall behind it, and no other hanging entity
/// in the way.
pub fn survives(m: &Mob, v: &dyn BlockView, scene: &Scene) -> bool {
    matches!(fit(m, v, scene), Fit::Hangs)
}

pub fn fit(m: &Mob, v: &dyn BlockView, scene: &Scene) -> Fit {
    let Some(h) = hang(m) else { return Fit::Hangs };
    let d = direction(m);
    let pop = pop_box(m);
    // (Scaffolding asks where its middle is: one beside or below hangs in it.)
    let who = crate::game::collide::Who::thing(m.pos[1]);
    if m.ty != id::PAINTING {
        // ItemFrame.survives
        if h.fixed {
            return Fit::Hangs;
        }
        if view::has_collision_for(v, &who, &pop) {
            return Fit::Falls;
        }
        let o = STEP[opposite(d) as usize];
        let wall = v.block(h.pos[0] + o[0], h.pos[1] + o[1], h.pos[2] + o[2]);
        if !(crate::data::behavior::solid(wall) || (horizontal(d) && is_diode(wall))) {
            return Fit::Falls;
        }
        return in_the_way(m, scene, &pop, true);
    }
    // HangingEntity.survives
    if view::has_collision_for(v, &who, &pop) {
        return Fit::Falls;
    }
    // calculateSupportBox: the painting's box half a block into the wall, a hair smaller.
    let s = STEP[d as usize];
    let e = 1.0e-7;
    let sup = Aabb {
        min: [pop.min[0] - 0.5 * s[0] as f64 + e, pop.min[1] + e, pop.min[2] - 0.5 * s[2] as f64 + e],
        max: [pop.max[0] - 0.5 * s[0] as f64 - e, pop.max[1] - e, pop.max[2] - 0.5 * s[2] as f64 - e],
    };
    for x in sup.min[0].floor() as i32..=sup.max[0].floor() as i32 {
        for y in sup.min[1].floor() as i32..=sup.max[1].floor() as i32 {
            for z in sup.min[2].floor() as i32..=sup.max[2].floor() as i32 {
                let state = v.block(x, y, z);
                if !(crate::data::behavior::solid(state) || is_diode(state)) {
                    return Fit::Falls;
                }
            }
        }
    }
    in_the_way(m, scene, &pop, false)
}

/// It comes off the wall and drops as its item (the periodic look found no hold).
pub fn fall(m: &mut Mob, cx: &mut Cx) {
    if m.removed {
        return;
    }
    m.removed = true;
    drop_item(m, cx, None);
}

/// `/data merge` builds the entity anew from its saved form; what is not saved (how long
/// ago it last looked at its wall) carries over.
pub fn carry_over(old: &Mob, new: &mut Mob) {
    if let (Some(o), Some(n)) = (hang(old), hang_mut(new)) {
        n.since_check = o.since_check;
        n.indexed = o.indexed;
    }
}

// ----- breaking -----

/// `HangingEntity.spawnAtLocation`: the item appears a little in front of the wall.
fn spawn_at(m: &Mob, cx: &mut Cx, stack: ItemStack, y_off: f32) {
    if stack.is_empty() {
        return;
    }
    let s = STEP[direction(m) as usize];
    let pos = [m.pos[0] + (s[0] as f32 * 0.15) as f64, m.pos[1] + y_off as f64, m.pos[2] + (s[2] as f32 * 0.15) as f64];
    cx.push(Action::DropItem { pos, stack, vel: None });
}

/// The item of a plugin's painting that no ordinary painting item becomes.
fn rare_painting(m: &Mob) -> Option<ItemStack> {
    let p = crate::plugin::content::get().filter(|_| m.ty == id::PAINTING)?.painting(variant_name(variant(m)))?;
    (!p.common).then(|| p.stack())
}

/// The entity's own item, keeping a custom name.
fn own_item(m: &Mob) -> ItemStack {
    let Some(i) = crate::data::items::item_id(m.t.name) else { return ItemStack::EMPTY };
    let mut stack = rare_painting(m).unwrap_or_else(|| ItemStack::new(i, 1));
    if let Some(name) = &m.custom_name {
        stack.set_component("custom_name", (**name).clone());
    }
    stack
}

fn creative(cx: &Cx, by: Option<i32>) -> bool {
    by.and_then(|a| cx.scene.get(a)).is_some_and(|e| e.player && e.has(Ent::CREATIVE))
}

/// `ItemFrame.removeFramedMap`.
fn map_out(m: &Mob, cx: &mut Cx, stack: &ItemStack) {
    if let (Some(map), Some(h)) = (framed_map(stack), hang(m)) {
        cx.push(Action::Decor(Note::MapOut { map, pos: h.pos, frame: m.id }));
    }
}

/// `ItemFrame.dropItem(level, causedBy, withFrame)`: the item comes out (unless the frame
/// is fixed), and with `with_frame` the frame's own item too.
fn frame_drop(m: &mut Mob, cx: &mut Cx, by: Option<i32>, with_frame: bool) {
    if hang(m).is_none_or(|h| h.fixed) {
        return;
    }
    let stack = item(m).clone();
    set_item(m, Some(&mut *cx), ItemStack::EMPTY, true);
    if !cx.entity_drops {
        if by.is_none() {
            map_out(m, cx, &stack);
        }
    } else if creative(cx, by) {
        map_out(m, cx, &stack);
    } else {
        let y_off = if direction(m) == DOWN { -0.25 } else { 0.0 };
        if with_frame {
            spawn_at(m, cx, own_item(m), y_off);
        }
        if !stack.is_empty() {
            map_out(m, cx, &stack);
            let chance = hang(m).map_or(1.0, |h| h.drop_chance);
            if m.rng.float() < chance {
                spawn_at(m, cx, stack, y_off);
            }
        }
    }
}

/// `Entity.getPickResult`: the item a creative player gets by picking it.
pub fn pick_item(m: &Mob) -> ItemStack {
    if let Some(own) = rare_painting(m) {
        return own;
    }
    let named = |n: &str| crate::data::items::item_id(n).map_or(ItemStack::EMPTY, |i| ItemStack::new(i, 1));
    match m.ty {
        id::ITEM_FRAME | id::GLOW_ITEM_FRAME => {
            let framed = item(m);
            if framed.is_empty() { own_item(m) } else { framed.clone() }
        }
        id::CUSHION => named(&cushion::item_name(cushion::color(m))),
        id::LEASH_KNOT => named("lead"),
        id::SPAWNER_MINECART => named("minecart"),
        id::PAINTING | id::ARMOR_STAND | id::END_CRYSTAL | id::MINECART | id::CHEST_MINECART | id::HOPPER_MINECART | id::FURNACE_MINECART | id::TNT_MINECART | id::COMMAND_BLOCK_MINECART => named(m.t.name),
        _ if m.t.is_a(super::types_gen::base::ABSTRACTBOAT) => named(m.t.name),
        _ => named(&format!("{}_spawn_egg", m.t.name)),
    }
}

/// `dropItem(level, causedBy)`: what is left when it comes off the wall.
pub fn drop_item(m: &mut Mob, cx: &mut Cx, by: Option<i32>) {
    if m.ty == id::LEASH_KNOT {
        // Nothing but the sound of a lead coming off: the leads drop from what was tied.
        cx.push(Action::Sound { java: "item.lead.untied", bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 6, mob: Some((m.ty, false)), block: 0 });
        if let Some(h) = hang(m) {
            cx.push(Action::Decor(Note::BedrockSound { pos: knot::bedrock_pos(h.pos), name: "leashknot.break", extra: -1 }));
        }
        return;
    }
    if m.ty == id::CUSHION {
        cushion::drop_item(m, cx, by);
        return;
    }
    if m.ty == id::PAINTING {
        if cx.entity_drops {
            play(m, cx, "entity.painting.break");
            cx.push(Action::Decor(Note::BedrockEvent { pos: m.pos, id: 9818, data: 0 }));
            cx.push(Action::Decor(Note::BedrockEvent { pos: m.pos, id: 2021, data: planks() }));
            if !creative(cx, by) {
                spawn_at(m, cx, own_item(m), 0.0);
            }
        }
        return;
    }
    play_frame(m, cx, sound::BREAK);
    frame_drop(m, cx, by, true);
    cx.push(Action::GameEvent { event: GameEvent::BlockChange, pos: m.pos, by, state: None });
}

/// `kill`: gone, heard by sculk; a framed map forgets the frame.
fn kill(m: &mut Mob, cx: &mut Cx) {
    if is_frame(m.ty) {
        let stack = item(m).clone();
        map_out(m, cx, &stack);
    }
    m.removed = true;
    cx.push(Action::GameEvent { event: GameEvent::EntityDie, pos: m.pos, by: Some(m.id), state: None });
}

/// `BlockAttachedEntity.move` and `push`: anything that would move it knocks it off the
/// wall (fixed frames stay). Pistons and the push of an explosion end up here.
pub fn knocked_off(m: &mut Mob, cx: &mut Cx) {
    if m.removed || hang(m).is_none_or(|h| h.fixed && is_frame(m.ty)) {
        return;
    }
    kill(m, cx);
    drop_item(m, cx, None);
}

/// `Entity.isInvulnerableToBase`.
fn invulnerable_to(m: &Mob, cx: &Cx, d: &Damage) -> bool {
    m.removed
        || (m.is_invulnerable() && !d.kind.bypasses_invulnerability() && !creative(cx, d.attacker))
        || (d.kind.is_fire() && m.t.has(super::MobType::FIRE_IMMUNE))
        || (d.kind.is_fall() && m.tagged("fall_damage_immune"))
}

/// `BlockAttachedEntity.hurtServer`: any damage at all takes it off the wall.
fn attached_hurt(m: &mut Mob, cx: &mut Cx, d: &Damage) -> bool {
    if invulnerable_to(m, cx, d) {
        return false;
    }
    // Mobs may not grief: `source.getEntity() instanceof Mob`.
    if !cx.mob_griefing && d.attacker.and_then(|a| cx.scene.get(a)).is_some_and(|e| !e.player && e.living()) {
        return false;
    }
    kill(m, cx);
    m.tracker.sync_velocity = true;
    drop_item(m, cx, d.attacker);
    true
}

pub struct Hanging;
pub static HANGING: Hanging = Hanging;

impl Behavior for Hanging {
    fn create(&self, m: &mut Mob) {
        let p = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        m.kind = Kind::Hanging(Hang { pos: p, since_check: 0, drop_chance: 1.0, fixed: false, indexed: None });
        m.solid = false;
        // What reading empty saved data leaves: a frame facing down, a painting south.
        set_direction(m, if m.ty == id::PAINTING { SOUTH } else { DOWN });
        m.old_pos = m.pos;
    }

    fn pushable(&self, _m: &Mob) -> bool {
        false
    }

    /// `BlockAttachedEntity.tick`: falling out of the world aside, every 101st tick it
    /// checks that it can still hang where it is. (The turns between are left out: whatever
    /// else is to happen in one has to be known in `at_rest.rs`.)
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.pos[1] < (cx.dim.min_y - 64) as f64 {
            m.removed = true;
            return;
        }
        if is_frame(m.ty) && hang(m).is_some_and(|h| h.indexed != Some(h.pos)) {
            cx.push(Action::Decor(Note::Index { frame: m.id }));
        }
        let Some(h) = hang_mut(m) else { return };
        let t = h.since_check;
        h.since_check += 1;
        if t >= LOOKS_EVERY {
            h.since_check = 0;
            match fit(m, cx.view, cx.scene) {
                Fit::Hangs => {}
                // Vanilla ticks entities one after another: those before this one that
                // lost their own hold this tick are gone by now, those after it are not.
                // Whether the earlier ones are still there is known once all have ticked.
                Fit::Crowded(by) if by.iter().all(|&o| o < m.id) => cx.push(Action::Decor(Note::Crowded { frame: m.id, by })),
                _ => fall(m, cx),
            }
        }
    }

    /// `BlockAttachedEntity.thunderHit`: lightning does nothing to it.
    fn thunder_hit(&self, _m: &mut Mob, _cx: &mut Cx, _bolt: i32) -> bool {
        true
    }

    /// `ItemFrame.hurtServer`: a hit knocks the item out first, and only an empty frame
    /// (or an explosion) off the wall. Paintings come off at once.
    fn hurt_non_living(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> bool {
        if m.ty == id::PAINTING {
            return attached_hurt(m, cx, &d);
        }
        if hang(m).is_some_and(|h| h.fixed) {
            // canHurtWhenFixed
            return (d.kind.bypasses_invulnerability() || creative(cx, d.attacker)) && attached_hurt(m, cx, &d);
        }
        if invulnerable_to(m, cx, &d) {
            return false;
        }
        if !d.kind.is_explosion() && !item(m).is_empty() {
            frame_drop(m, cx, d.attacker, false);
            cx.push(Action::GameEvent { event: GameEvent::BlockChange, pos: m.pos, by: d.attacker, state: None });
            play_frame(m, cx, sound::REMOVE);
            return true;
        }
        attached_hurt(m, cx, &d)
    }

    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        kill(m, cx);
        true
    }

    /// The spawn packet's data: the way it faces.
    fn spawn_data(&self, m: &Mob) -> i32 {
        direction(m) as i32
    }

    /// `ItemFrame.interact`: an empty frame takes one of the held item, a full one turns
    /// it an eighth.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, held: &ItemStack) -> Interact {
        if !is_frame(m.ty) || hang(m).is_none_or(|h| h.fixed) {
            return Interact::Pass;
        }
        let by = Some(player.id);
        if item(m).is_empty() {
            if held.is_empty() || m.removed {
                return Interact::Pass;
            }
            set_item(m, Some(&mut *cx), held.clone(), true);
            cx.push(Action::GameEvent { event: GameEvent::BlockChange, pos: m.pos, by, state: None });
            let mut left = held.clone();
            left.shrink(1);
            return Interact::Consume(left);
        }
        play_frame(m, cx, sound::ROTATE);
        set_rotation(m, Some(&mut *cx), rotation(m) + 1, true);
        cx.push(Action::GameEvent { event: GameEvent::BlockChange, pos: m.pos, by, state: None });
        Interact::Success
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(h) = hang(m) else { return };
        if m.ty == id::PAINTING {
            c.insert("facing", Tag::Byte(dir_2d(direction(m)) as i8));
            c.insert("block_pos", Tag::IntArray(h.pos.to_vec()));
            c.insert("variant", Tag::String(crate::data::start_files::full(variant_name(variant(m)))));
            return;
        }
        c.insert("block_pos", Tag::IntArray(h.pos.to_vec()));
        if !item(m).is_empty() {
            c.insert("Item", Tag::Compound(item(m).to_nbt()));
        }
        c.insert("ItemRotation", Tag::Byte(rotation(m) as i8));
        c.insert("ItemDropChance", Tag::Float(h.drop_chance));
        c.insert("Facing", Tag::Byte(direction(m) as i8));
        c.insert("Invisible", Tag::Byte(m.data.flag(meta::ENTITY_SHARED_FLAGS, super::data::flag::INVISIBLE) as i8));
        c.insert("Fixed", Tag::Byte(h.fixed as i8));
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        // BlockAttachedEntity: the saved block, unless it is nowhere near the position.
        let at = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
        let stored = c.ints("block_pos");
        let near = |p: [i32; 3]| (0..3).map(|a| ((p[a] - at[a]) as f64).powi(2)).sum::<f64>() < 256.0;
        let pos = stored.filter(|p| near(*p)).unwrap_or(at);
        if let Some(h) = hang_mut(m) {
            h.pos = pos;
        }
        if m.ty == id::PAINTING {
            set_direction(m, saved_direction(c, true));
            if let Some(v) = c.str("variant").and_then(variant_id) {
                set_variant(m, v);
            }
            m.old_pos = m.pos;
            return;
        }
        let stack = c.compound("Item").map(ItemStack::from_nbt).unwrap_or(ItemStack::EMPTY);
        set_item(m, None, stack, false);
        set_rotation(m, None, c.byte("ItemRotation").unwrap_or(0) as i32, false);
        let (chance, fixed) = (c.float("ItemDropChance").map_or(1.0, |v| v as f32), c.flag("Fixed"));
        if let Some(h) = hang_mut(m) {
            h.drop_chance = chance;
            h.fixed = fixed;
        }
        set_direction(m, saved_direction(c, false));
        m.set_shared_flag(super::data::flag::INVISIBLE, c.flag("Invisible"));
        m.old_pos = m.pos;
    }
}
