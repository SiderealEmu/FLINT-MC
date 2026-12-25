//! Display entities (block, item and text), interaction entities and markers (vanilla
//! `Display`, `Interaction`, `Marker`).
//!
//! None of them does anything on its own: their tick is empty, nothing can hurt or push
//! them, and they pass through everything. So the simulation never runs a base tick for
//! them (`tick.rs` returns before it), and all a display is lives in its entity data, which
//! is exactly what clients are sent: there is no second copy of it to keep in step.
//!
//! - A display shows a block, an item or a text with a transformation (`transform.rs`).
//! - An interaction is an invisible box that remembers the last player to hit it and the
//!   last one to click it (`/execute on attacker` and `on target` read those).
//! - A marker is a position with tags and data for commands; no client ever hears of it.

use super::super::data::{Data, Value};
use super::super::kinds::{Behavior, Interact, Kind};
use super::super::scene::Ent;
use super::super::types_gen::{base, id, meta};
use super::super::{Action, Cx, Damage, Mob};
use super::transform::{self, Transformation};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::nbt::{Compound, Tag};
use crate::text::parts;
use std::sync::Arc;
use uuid::Uuid;

/// `Display.BillboardConstraints`, by id.
pub const BILLBOARDS: [&str; 4] = ["fixed", "vertical", "horizontal", "center"];
/// `ItemDisplayContext`, by id.
pub const ITEM_CONTEXTS: [&str; 10] =
    ["none", "thirdperson_lefthand", "thirdperson_righthand", "firstperson_lefthand", "firstperson_righthand", "head", "gui", "ground", "fixed", "on_shelf"];

/// `TextDisplay` style flags.
pub mod style {
    pub const SHADOW: u8 = 1;
    pub const SEE_THROUGH: u8 = 2;
    pub const DEFAULT_BACKGROUND: u8 = 4;
    pub const ALIGN_LEFT: u8 = 8;
    pub const ALIGN_RIGHT: u8 = 16;
}

/// `TextDisplay.INITIAL_BACKGROUND`: black, a quarter opaque.
pub const DEFAULT_BACKGROUND: i32 = 0x4000_0000;
const DEFAULT_LINE_WIDTH: i32 = 200;

pub fn is_display(m: &Mob) -> bool {
    m.t.is_a(base::DISPLAY)
}

/// Displays, interactions and markers: entities with an empty tick that nothing moves
/// (`getPistonPushReaction` is `IGNORE_ENTITY`) and that press no plate and trip no wire
/// (`isIgnoringBlockTriggers`).
pub fn is_inert(ty: u16, bases: u64) -> bool {
    bases & base::DISPLAY != 0 || ty == id::INTERACTION || ty == id::MARKER
}

fn vec3(m: &Mob, id: u8) -> [f32; 3] {
    match m.data.get(id) {
        Value::Vec3(v) => *v,
        _ => [0.0; 3],
    }
}

fn quat(m: &Mob, id: u8) -> [f32; 4] {
    match m.data.get(id) {
        Value::Quat(q) => *q,
        _ => [0.0, 0.0, 0.0, 1.0],
    }
}

/// `Display.createTransformation`.
pub fn transformation(m: &Mob) -> Transformation {
    Transformation {
        translation: vec3(m, meta::DISPLAY_TRANSLATION),
        left: quat(m, meta::DISPLAY_LEFT_ROTATION),
        scale: vec3(m, meta::DISPLAY_SCALE),
        right: quat(m, meta::DISPLAY_RIGHT_ROTATION),
    }
}

fn set_transformation(m: &mut Mob, t: &Transformation) {
    m.data.set(meta::DISPLAY_TRANSLATION, Value::Vec3(t.translation));
    m.data.set(meta::DISPLAY_LEFT_ROTATION, Value::Quat(t.left));
    m.data.set(meta::DISPLAY_SCALE, Value::Vec3(t.scale));
    m.data.set(meta::DISPLAY_RIGHT_ROTATION, Value::Quat(t.right));
}

/// What `/data merge` does to a display if `patch` only has a transformation, when it starts and
/// how long it takes, without all its data being written down and read again. False, and
/// nothing done, for anything else.
pub fn glide(m: &mut Mob, patch: &Compound) -> bool {
    const KEYS: [&str; 3] = ["transformation", "start_interpolation", "interpolation_duration"];
    if !is_display(m) || !patch.0.iter().all(|(k, _)| KEYS.contains(&k.as_str())) {
        return false;
    }
    if let Some(change) = patch.get("transformation") {
        let Tag::Compound(change) = change else { return false };
        let mut whole = transform::write(&transformation(m));
        for (k, v) in &change.0 {
            // (A turn may be written as a compound, which merges with what is there.)
            if matches!(v, Tag::Compound(_)) {
                return false;
            }
            whole.insert(k, v.clone());
        }
        let Some(t) = transform::read(&Tag::Compound(whole)) else { return false };
        set_transformation(m, &t);
    }
    if patch.get("interpolation_duration").is_some() {
        m.data.set_int(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, int(patch, "interpolation_duration", 0));
    }
    // (Told again each time the data are read: see `load`.)
    m.data.force(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, Value::Int(int(patch, "start_interpolation", 0)));
    true
}

/// Settle whether Java clients are to know it as an item display (`Synced.apart`).
pub fn settle_look(m: &mut Mob) {
    if m.ty == id::BLOCK_DISPLAY {
        let apart = crate::data::java_blocks::is_apart(block_state(m));
        m.data.set_apart(apart);
    }
}

/// The block a block display shows (air: nothing).
pub fn block_state(m: &Mob) -> u16 {
    match m.data.get(meta::BLOCK_DISPLAY_BLOCK_STATE) {
        Value::State(s) => *s,
        _ => 0,
    }
}

/// The item an item display shows.
pub fn item(m: &Mob) -> &ItemStack {
    match m.data.get(meta::ITEM_DISPLAY_ITEM_STACK) {
        Value::Item(i) => i,
        _ => &ItemStack::EMPTY,
    }
}

/// `ItemDisplay`'s slot (`/item replace entity ... contents`).
pub fn set_item(m: &mut Mob, stack: ItemStack) {
    m.data.set(meta::ITEM_DISPLAY_ITEM_STACK, Value::Item(stack));
}

/// The text of a text display, as its component.
pub fn text(m: &Mob) -> Option<&Arc<Tag>> {
    match m.data.get(meta::TEXT_DISPLAY_TEXT) {
        Value::Text(t) => t.as_ref(),
        _ => None,
    }
}

pub fn set_text(m: &mut Mob, t: Tag) {
    // (No text at all is what a display has without being told.)
    let t = Some(stored_text(t)).filter(|t| !matches!(t, Tag::String(s) if s.is_empty()));
    m.data.set(meta::TEXT_DISPLAY_TEXT, Value::Text(t.map(Arc::new)));
}

/// A text component the way vanilla's codec writes it back: a literal with nothing else
/// is a plain string, and a list is its first part with the rest as `extra`.
fn stored_text(t: Tag) -> Tag {
    match t {
        Tag::Compound(mut c) => {
            if c.0.len() == 1 && matches!(c.0.first(), Some((k, Tag::String(_))) if k == "text") {
                return c.0.pop().map_or(Tag::String(String::new()), |(_, v)| v);
            }
            for k in ["extra", "with"] {
                if let Some(t @ Tag::List(..)) = c.get_mut(k) {
                    let Tag::List(_, items) = std::mem::replace(t, Tag::Byte(0)) else { continue };
                    *t = parts(items.into_iter().map(stored_text).collect());
                }
            }
            Tag::Compound(c)
        }
        Tag::List(_, mut items) => {
            if items.is_empty() {
                return Tag::String(String::new());
            }
            let rest: Vec<Tag> = items.drain(1..).map(stored_text).collect();
            let first = stored_text(items.pop().unwrap_or(Tag::String(String::new())));
            let mut c = match first {
                Tag::Compound(c) => c,
                other => {
                    let mut c = Compound::new();
                    c.insert("text", other);
                    c
                }
            };
            let mut extra: Vec<Tag> = match c.remove("extra") {
                Some(Tag::List(_, l)) => l,
                _ => Vec::new(),
            };
            extra.extend(rest);
            if !extra.is_empty() {
                c.insert("extra", parts(extra));
            }
            stored_text(Tag::Compound(c))
        }
        other => other,
    }
}

/// Whether a text component has parts only the server can fill in (`selector`, `score`,
/// `nbt`): those are resolved once, when the display's data is read (`sim/display.rs`).
pub fn needs_resolving(t: &Tag) -> bool {
    match t {
        Tag::Compound(c) => {
            c.0.iter()
                .any(|(k, v)| matches!(k.as_str(), "selector" | "score" | "nbt") || matches!(k.as_str(), "extra" | "with" | "separator" | "fallback" | "hover_event" | "value") && needs_resolving(v))
        }
        Tag::List(_, l) => l.iter().any(needs_resolving),
        _ => false,
    }
}

fn int(c: &Compound, k: &str, default: i32) -> i32 {
    c.int(k).map_or(default, |v| v as i32)
}

fn float(c: &Compound, k: &str, default: f32) -> f32 {
    c.get(k).and_then(Tag::as_f64).map_or(default, |v| v as f32)
}

fn flag(c: &Compound, k: &str) -> bool {
    c.flag(k)
}

fn byte(on: bool) -> Tag {
    Tag::Byte(on as i8)
}

/// `Brightness.CODEC`: block and sky light, each 0 to 15, packed as light coordinates.
fn read_brightness(t: Option<&Tag>) -> i32 {
    let light = |c: &Compound, k: &str| c.int(k).filter(|v| (0..=15).contains(v));
    match t.and_then(Tag::as_compound).and_then(|c| Some((light(c, "block")?, light(c, "sky")?))) {
        Some((block, sky)) => (block << 4 | sky << 20) as i32,
        None => -1,
    }
}

/// `Display.defineSynchedData`: what a new display's data is, which clients know.
pub fn define(d: &mut Data, ty: u16) {
    // Vanilla sends only values that differ from the defaults: the air these
    // entities never use is not one of them.
    d.define(meta::ENTITY_AIR_SUPPLY, Value::Int(300));
    d.define(meta::DISPLAY_SCALE, Value::Vec3([1.0; 3]));
    d.define(meta::DISPLAY_LEFT_ROTATION, Value::Quat([0.0, 0.0, 0.0, 1.0]));
    d.define(meta::DISPLAY_RIGHT_ROTATION, Value::Quat([0.0, 0.0, 0.0, 1.0]));
    d.define(meta::DISPLAY_BRIGHTNESS_OVERRIDE, Value::Int(-1));
    d.define(meta::DISPLAY_VIEW_RANGE, Value::Float(1.0));
    d.define(meta::DISPLAY_SHADOW_STRENGTH, Value::Float(1.0));
    d.define(meta::DISPLAY_GLOW_COLOR_OVERRIDE, Value::Int(-1));
    if ty == id::TEXT_DISPLAY {
        d.define(meta::TEXT_DISPLAY_TEXT, Value::Text(Some(Arc::new(Tag::String(String::new())))));
        d.define(meta::TEXT_DISPLAY_LINE_WIDTH, Value::Int(DEFAULT_LINE_WIDTH));
        d.define(meta::TEXT_DISPLAY_BACKGROUND_COLOR, Value::Int(DEFAULT_BACKGROUND));
        d.define(meta::TEXT_DISPLAY_TEXT_OPACITY, Value::Byte(255));
    }
}

pub struct Display;
pub static DISPLAY: Display = Display;

impl Behavior for Display {
    fn create(&self, m: &mut Mob) {
        m.no_physics = true;
        m.solid = false;
        define(&mut m.data, m.ty);
    }

    fn pushable(&self, _m: &Mob) -> bool {
        false
    }

    /// `hurtServer` is false for everything.
    fn hurt_non_living(&self, _m: &mut Mob, _cx: &mut Cx, _d: Damage, _amount: f32) -> bool {
        false
    }

    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        kill(m, cx);
        true
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let d = &m.data;
        c.insert("transformation", Tag::Compound(transform::write(&transformation(m))));
        c.insert("billboard", Tag::String(BILLBOARDS[(d.byte(meta::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS) as usize).min(3)].into()));
        c.insert("interpolation_duration", Tag::Int(d.int(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION)));
        c.insert("teleport_duration", Tag::Int(d.int(meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION)));
        c.insert("view_range", Tag::Float(d.float(meta::DISPLAY_VIEW_RANGE)));
        c.insert("shadow_radius", Tag::Float(d.float(meta::DISPLAY_SHADOW_RADIUS)));
        c.insert("shadow_strength", Tag::Float(d.float(meta::DISPLAY_SHADOW_STRENGTH)));
        c.insert("width", Tag::Float(d.float(meta::DISPLAY_WIDTH)));
        c.insert("height", Tag::Float(d.float(meta::DISPLAY_HEIGHT)));
        c.insert("glow_color_override", Tag::Int(d.int(meta::DISPLAY_GLOW_COLOR_OVERRIDE)));
        let packed = d.int(meta::DISPLAY_BRIGHTNESS_OVERRIDE);
        if packed != -1 {
            let mut b = Compound::new();
            b.insert("block", Tag::Int(packed >> 4 & 15));
            b.insert("sky", Tag::Int(packed >> 20 & 15));
            c.insert("brightness", Tag::Compound(b));
        }
        match m.ty {
            id::BLOCK_DISPLAY => {
                c.insert("block_state", crate::world::chunk::state_tag(block_state(m)));
                super::moving::save(m, c);
            }
            id::ITEM_DISPLAY => {
                let stack = item(m);
                if !stack.is_empty() {
                    c.insert("item", Tag::Compound(stack.to_nbt()));
                }
                c.insert("item_display", Tag::String(ITEM_CONTEXTS[(d.byte(meta::ITEM_DISPLAY_ITEM_DISPLAY) as usize).min(9)].into()));
            }
            _ => {
                c.insert("text", text(m).map_or_else(|| Tag::String(String::new()), |t| (**t).clone()));
                c.insert("line_width", Tag::Int(d.int(meta::TEXT_DISPLAY_LINE_WIDTH)));
                c.insert("background", Tag::Int(d.int(meta::TEXT_DISPLAY_BACKGROUND_COLOR)));
                c.insert("text_opacity", Tag::Byte(d.byte(meta::TEXT_DISPLAY_TEXT_OPACITY) as i8));
                let f = d.byte(meta::TEXT_DISPLAY_STYLE_FLAGS);
                c.insert("shadow", byte(f & style::SHADOW != 0));
                c.insert("see_through", byte(f & style::SEE_THROUGH != 0));
                c.insert("default_background", byte(f & style::DEFAULT_BACKGROUND != 0));
                let align = if f & style::ALIGN_LEFT != 0 {
                    "left"
                } else if f & style::ALIGN_RIGHT != 0 {
                    "right"
                } else {
                    "center"
                };
                c.insert("alignment", Tag::String(align.into()));
            }
        }
    }

    /// `readAdditionalSaveData`: every field is read anew, a missing one is its default.
    fn load(&self, m: &mut Mob, c: &Compound) {
        let t = c.get("transformation").and_then(transform::read).unwrap_or(transform::IDENTITY);
        set_transformation(m, &t);
        m.data.set_int(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, int(c, "interpolation_duration", 0));
        // The start is sent again whenever it is read, the same value too (`set(.., true)`):
        // that is what restarts an interpolation on clients.
        m.data.force(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, Value::Int(int(c, "start_interpolation", 0)));
        m.data.set_int(meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, int(c, "teleport_duration", 0).clamp(0, 59));
        let billboard = c.str("billboard").and_then(|s| BILLBOARDS.iter().position(|b| *b == s)).unwrap_or(0);
        m.data.set_byte(meta::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS, billboard as u8);
        m.data.set_float(meta::DISPLAY_VIEW_RANGE, float(c, "view_range", 1.0));
        m.data.set_float(meta::DISPLAY_SHADOW_RADIUS, float(c, "shadow_radius", 0.0));
        m.data.set_float(meta::DISPLAY_SHADOW_STRENGTH, float(c, "shadow_strength", 1.0));
        m.data.set_float(meta::DISPLAY_WIDTH, float(c, "width", 0.0));
        m.data.set_float(meta::DISPLAY_HEIGHT, float(c, "height", 0.0));
        m.data.set_int(meta::DISPLAY_GLOW_COLOR_OVERRIDE, int(c, "glow_color_override", -1));
        m.data.set_int(meta::DISPLAY_BRIGHTNESS_OVERRIDE, read_brightness(c.get("brightness")));
        match m.ty {
            id::BLOCK_DISPLAY => {
                let state = c.get("block_state").and_then(crate::world::chunk::state_of).unwrap_or(0);
                m.data.set(meta::BLOCK_DISPLAY_BLOCK_STATE, Value::State(state));
                super::moving::load(m, c);
            }
            id::ITEM_DISPLAY => {
                set_item(m, c.compound("item").map_or(ItemStack::EMPTY, ItemStack::from_nbt));
                let context = c.str("item_display").and_then(|s| ITEM_CONTEXTS.iter().position(|b| *b == s)).unwrap_or(0);
                m.data.set_byte(meta::ITEM_DISPLAY_ITEM_DISPLAY, context as u8);
            }
            _ => {
                m.data.set_int(meta::TEXT_DISPLAY_LINE_WIDTH, int(c, "line_width", DEFAULT_LINE_WIDTH));
                m.data.set_byte(meta::TEXT_DISPLAY_TEXT_OPACITY, int(c, "text_opacity", -1) as u8);
                m.data.set_int(meta::TEXT_DISPLAY_BACKGROUND_COLOR, int(c, "background", DEFAULT_BACKGROUND));
                let mut f = 0;
                for (k, bit) in [("shadow", style::SHADOW), ("see_through", style::SEE_THROUGH), ("default_background", style::DEFAULT_BACKGROUND)] {
                    if flag(c, k) {
                        f |= bit;
                    }
                }
                match c.str("alignment") {
                    Some("left") => f |= style::ALIGN_LEFT,
                    Some("right") => f |= style::ALIGN_RIGHT,
                    _ => {}
                }
                m.data.set_byte(meta::TEXT_DISPLAY_STYLE_FLAGS, f);
                // A missing text leaves the one it has.
                if let Some(t) = c.get("text").and_then(|t| crate::game::component_format::text(t).val) {
                    set_text(m, t);
                }
            }
        }
    }
}

/// `setTransformationInterpolationDelay` tells its number whether it is another one or not, and
/// the game of whoever sees the display then lets it glide from the beginning.
pub fn begin_again(m: &mut Mob) {
    let start = meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS;
    let now = m.data.get(start).clone();
    m.data.force(start, now);
}

/// `/data merge` on one of these keeps the entity its viewers have: only what changed is
/// sent, so that a display glides from its old transformation to the new one (that is how
/// displays are animated). `new` was read from the merged data; it takes over what the
/// viewers of `old` were told.
pub fn carry_over(old: &Mob, new: &mut Mob) {
    let mut data = old.data.clone();
    let fresh = new.data.snapshot();
    for (i, v) in fresh.vals.iter().enumerate() {
        data.set(i as u8, v.clone());
    }
    if is_display(old) {
        let start = meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS;
        data.force(start, fresh.get(start).clone());
    }
    // The size is compared with what the entity had, not with a new entity's.
    if let Some(was) = clicks(old) {
        let sized = was.sized || size(old) != size(new);
        if let Some(c) = clicks_mut(new) {
            c.sized = sized;
        }
    }
    // A moving structure is what it was: its viewers have its blocks.
    if super::moving::of(old).is_some() {
        new.kind = old.kind.clone();
    }
    new.data = data;
    new.tracker = old.tracker.clone();
    new.tracker.force = true; // (`Entity.load`)
    new.age = old.age;
}

/// `Entity.kill`: gone, and sculk hears it.
fn kill(m: &mut Mob, cx: &mut Cx) {
    m.removed = true;
    cx.push(Action::GameEvent { event: GameEvent::EntityDie, pos: m.pos, by: Some(m.id), state: None });
}

/// What an interaction entity remembers (`Interaction.PlayerAction`): who, and the game
/// time it happened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clicks {
    pub attack: Option<(Uuid, i64)>,
    pub interaction: Option<(Uuid, i64)>,
    /// Whether the size has ever changed. Vanilla measures the eye height only then
    /// (`refreshDimensions` from `onSyncedDataUpdated`); until it does, the eyes are at
    /// the feet, as the entity type's empty box has them. Not saved.
    pub sized: bool,
}

/// An interaction entity's width and height.
fn size(m: &Mob) -> (f32, f32) {
    (m.data.float(meta::INTERACTION_WIDTH), m.data.float(meta::INTERACTION_HEIGHT))
}

pub fn clicks(m: &Mob) -> Option<&Clicks> {
    match &m.kind {
        Kind::Interaction(c) => Some(c),
        _ => None,
    }
}

pub fn clicks_mut(m: &mut Mob) -> Option<&mut Clicks> {
    match &mut m.kind {
        Kind::Interaction(c) => Some(c),
        _ => None,
    }
}

/// `Interaction.getResponse`: a click or hit swings the player's arm.
pub fn responds(m: &Mob) -> bool {
    m.data.bool(meta::INTERACTION_RESPONSE)
}

fn write_action(c: &mut Compound, key: &str, a: Option<(Uuid, i64)>) {
    if let Some((player, time)) = a {
        let mut o = Compound::new();
        o.insert("player", super::super::save::uuid_tag(player));
        o.insert("timestamp", Tag::Long(time));
        c.insert(key, Tag::Compound(o));
    }
}

fn read_action(c: &Compound, key: &str) -> Option<(Uuid, i64)> {
    let o = c.compound(key)?;
    Some((o.get("player").and_then(super::super::save::uuid_of)?, o.get("timestamp")?.as_i64()?))
}

pub struct Interaction;
pub static INTERACTION: Interaction = Interaction;

impl Behavior for Interaction {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Interaction(Box::default());
        m.no_physics = true;
        m.solid = false;
        // Vanilla sends only values that differ from the defaults: the air these
        // entities never use is not one of them.
        m.data.define(meta::ENTITY_AIR_SUPPLY, Value::Int(300));
        m.data.define(meta::INTERACTION_WIDTH, Value::Float(1.0));
        m.data.define(meta::INTERACTION_HEIGHT, Value::Float(1.0));
    }

    /// `EntityDimensions.scalable(width, height)`: the box is the entity's data.
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        let (w, h) = size(m);
        (w, h, if clicks(m).is_some_and(|c| c.sized) { h * 0.85 } else { 0.0 })
    }

    /// Who sits on one sits at its feet, until it was given another size than the usual one:
    /// only then does vanilla look at the size again (`refreshDimensions`).
    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        if clicks(m).is_some_and(|c| c.sized) { crate::game::mob::ride::default_seat(m, index) } else { [0.0; 3] }
    }

    fn pushable(&self, _m: &Mob) -> bool {
        false
    }

    fn hurt_non_living(&self, _m: &mut Mob, _cx: &mut Cx, _d: Damage, _amount: f32) -> bool {
        false
    }

    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        kill(m, cx);
        true
    }

    /// `Interaction.interact`: remember who clicked. The click is used up either way;
    /// whether the arm swings is the client's to show (`sim/display.rs` does it for
    /// Bedrock players).
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, _held: &ItemStack) -> Interact {
        let now = cx.tick as i64;
        if let Some(c) = clicks_mut(m) {
            c.interaction = Some((player.uuid, now));
        }
        Interact::Silent
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("width", Tag::Float(m.data.float(meta::INTERACTION_WIDTH)));
        c.insert("height", Tag::Float(m.data.float(meta::INTERACTION_HEIGHT)));
        if let Some(k) = clicks(m) {
            write_action(c, "attack", k.attack);
            write_action(c, "interaction", k.interaction);
        }
        c.insert("response", byte(responds(m)));
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        let before = size(m);
        m.data.set_float(meta::INTERACTION_WIDTH, float(c, "width", 1.0));
        m.data.set_float(meta::INTERACTION_HEIGHT, float(c, "height", 1.0));
        m.data.set_bool(meta::INTERACTION_RESPONSE, flag(c, "response"));
        let sized = clicks(m).is_some_and(|k| k.sized) || before != size(m);
        let k = Clicks { attack: read_action(c, "attack"), interaction: read_action(c, "interaction"), sized };
        if let Some(mine) = clicks_mut(m) {
            *mine = k;
        }
    }
}

pub struct Marker;
pub static MARKER: Marker = Marker;

impl Behavior for Marker {
    fn create(&self, m: &mut Mob) {
        m.no_physics = true;
        m.solid = false;
        // Vanilla sends only values that differ from the defaults: the air these
        // entities never use is not one of them.
        m.data.define(meta::ENTITY_AIR_SUPPLY, Value::Int(300));
    }

    fn pushable(&self, _m: &Mob) -> bool {
        false
    }

    fn could_accept_passenger(&self, _m: &Mob) -> bool {
        false
    }

    fn can_add_passenger(&self, _m: &Mob) -> bool {
        false
    }

    fn hurt_non_living(&self, _m: &mut Mob, _cx: &mut Cx, _d: Damage, _amount: f32) -> bool {
        false
    }

    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        kill(m, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::{save, types};

    fn fresh(name: &str) -> Mob {
        Mob::new(types::by_name(name).unwrap(), 7, [0.5, 64.0, 0.5], crate::game::mob::SpawnReason::Command)
    }

    #[test]
    fn a_new_display_saves_vanilla_defaults_and_tells_clients_nothing() {
        let m = fresh("text_display");
        assert_eq!(m.data.snapshot().set >> 8, 0, "its own defaults are what clients assume");
        let c = save::save(&m);
        assert_eq!(c.get("text"), Some(&Tag::String(String::new())));
        assert_eq!(c.int("line_width"), Some(200));
        assert_eq!(c.int("background"), Some(1073741824));
        assert_eq!(c.get("text_opacity"), Some(&Tag::Byte(-1)));
        assert_eq!(c.str("alignment"), Some("center"));
        assert_eq!(c.str("billboard"), Some("fixed"));
        assert_eq!(c.float("view_range"), Some(1.0));
        assert_eq!(c.float("shadow_strength"), Some(1.0));
        assert_eq!(c.int("glow_color_override"), Some(-1));
        assert!(c.get("brightness").is_none());
        let t = c.compound("transformation").unwrap();
        assert_eq!(t.get("scale"), Some(&Tag::List(5, vec![Tag::Float(1.0); 3])));
        assert_eq!(t.list("left_rotation").map(|l| l.len()), Some(4));
    }

    /// The short way to move a display does what `/data merge` does.
    #[test]
    fn a_display_glides_as_if_its_data_were_merged() {
        let text = "{start_interpolation:0,interpolation_duration:12,transformation:{translation:[0f,2.5f,0f],scale:[4f,4f,4f]}}";
        let patch = |s: &str| crate::command::snbt::parse_compound(&mut crate::command::reader::Reader::new(s)).unwrap_or_default();
        let mut long = fresh("item_display");
        let mut root = save::save(&long);
        for (k, v) in patch(text).0 {
            match (root.get(&k).cloned(), v) {
                (Some(Tag::Compound(mut was)), Tag::Compound(new)) => {
                    new.0.into_iter().for_each(|(k, v)| was.insert(k, v));
                    root.insert(k, Tag::Compound(was));
                }
                (_, v) => root.insert(k, v),
            }
        }
        let mut short = fresh("item_display");
        assert!(glide(&mut short, &patch(text)));
        Display.load(&mut long, &root);
        assert_eq!(format!("{:?}", short.data.snapshot().vals), format!("{:?}", long.data.snapshot().vals));
        // Anything else is for the long way, and so is what is no display.
        assert!(!glide(&mut short, &patch("{billboard:\"center\",interpolation_duration:3}")));
        assert!(!glide(&mut short, &patch("{transformation:{left_rotation:{angle:1f,axis:[0f,1f,0f]}}}")));
        assert!(!glide(&mut fresh("pig"), &patch(text)));
        assert_eq!(short.data.int(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION), 12);
    }

    #[test]
    fn a_display_reads_its_data_back() {
        let mut m = fresh("block_display");
        let mut c = save::save(&m);
        let mut t = transform::write(&transform::IDENTITY);
        t.insert("scale", Tag::List(5, vec![Tag::Float(0.0); 3]));
        c.insert("transformation", Tag::Compound(t));
        c.insert("billboard", Tag::String("center".into()));
        c.insert("teleport_duration", Tag::Int(100));
        let mut b = Compound::new();
        b.insert("block", Tag::Int(3));
        b.insert("sky", Tag::Int(15));
        c.insert("brightness", Tag::Compound(b));
        let stone = crate::data::blocks::registry().block("stone").unwrap().default;
        c.insert("block_state", Tag::Compound(crate::world::chunk::state_nbt(stone)));
        DISPLAY.load(&mut m, &c);
        assert_eq!(block_state(&m), stone);
        // A scale of nothing is a change clients must hear of, though it is all zeros.
        assert_ne!(m.data.snapshot().set & 1 << meta::DISPLAY_SCALE, 0);
        let c = save::save(&m);
        assert_eq!(c.str("billboard"), Some("center"));
        assert_eq!(c.int("teleport_duration"), Some(59), "clamped");
        assert_eq!(c.compound("brightness").and_then(|b| b.int("sky")), Some(15));
        assert_eq!(c.compound("brightness").and_then(|b| b.int("block")), Some(3));
        assert_eq!(c.compound("transformation").and_then(|t| t.get("scale").cloned()), Some(Tag::List(5, vec![Tag::Float(0.0); 3])));
        // Taken from a matrix the second rotation is of -0, and that is not what it was.
        let mut m = fresh("block_display");
        let mut c = save::save(&m);
        c.insert("transformation", Tag::List(5, (0..16).map(|i| Tag::Float((i % 5 == 0) as u8 as f32)).collect()));
        DISPLAY.load(&mut m, &c);
        assert_eq!(m.data.snapshot().set >> 8, 1 << (meta::DISPLAY_RIGHT_ROTATION - 8));
    }

    #[test]
    fn text_is_stored_the_way_vanilla_writes_it() {
        let lit = |s: &str| {
            let mut c = Compound::new();
            c.insert("text", Tag::String(s.into()));
            Tag::Compound(c)
        };
        assert_eq!(stored_text(lit("Hi")), Tag::String("Hi".into()));
        let mut red = Compound::new();
        red.insert("text", Tag::String("Hi".into()));
        red.insert("color", Tag::String("red".into()));
        assert_eq!(stored_text(Tag::Compound(red.clone())), Tag::Compound(red));
        let Tag::Compound(c) = stored_text(Tag::List(8, vec![Tag::String("a".into()), Tag::String("b".into())])) else { panic!("a compound") };
        assert_eq!(c.str("text"), Some("a"));
        assert_eq!(c.get("extra"), Some(&Tag::List(8, vec![Tag::String("b".into())])));
        let with = Compound::of(vec![("translate".into(), Tag::String("a.b".into())), ("with".into(), Tag::List(10, vec![lit(""), Tag::Int(3)]))]);
        let Tag::Compound(c) = stored_text(Tag::Compound(with)) else { panic!("a compound") };
        assert_eq!(c.list("with"), Some(&[Tag::String("".into()), Tag::Int(3)][..]));
        let mut sel = Compound::new();
        sel.insert("selector", Tag::String("@p".into()));
        assert!(needs_resolving(&Tag::Compound(sel)));
        assert!(!needs_resolving(&lit("plain")));
    }

    #[test]
    fn an_interaction_keeps_its_box_and_its_clicks() {
        let mut m = fresh("interaction");
        assert_eq!((m.width(), m.height()), (1.0, 1.0));
        let mut c = save::save(&m);
        assert!(c.get("attack").is_none() && c.get("interaction").is_none());
        c.insert("width", Tag::Float(2.0));
        c.insert("height", Tag::Float(3.0));
        c.insert("response", Tag::Byte(1));
        let who = Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
        let mut a = Compound::new();
        a.insert("player", save::uuid_tag(who));
        a.insert("timestamp", Tag::Long(77));
        c.insert("attack", Tag::Compound(a));
        INTERACTION.load(&mut m, &c);
        assert_eq!((m.width(), m.height()), (2.0, 3.0));
        assert!(responds(&m));
        assert_eq!(clicks(&m).unwrap().attack, Some((who, 77)));
        let c = save::save(&m);
        assert_eq!(c.compound("attack").and_then(|a| a.long("timestamp")), Some(77));
        assert_eq!(c.get("response"), Some(&Tag::Byte(1)));
    }
}
