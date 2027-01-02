//! Display and interaction entities on Bedrock, which has neither. Geyser's mapping:
//!
//! - A text display is an armor stand at no size with a text shape (the PrimitiveShapes
//!   packet, Mojang's "debug drawer") fastened to it, placed, scaled and turned the way the
//!   Java client draws the text.
//! - An interaction is an invisible armor stand with the interaction's box, so Bedrock
//!   players can hit and use it.
//! - A block display is a falling block that does not fall (no gravity, and no AI, without
//!   which the client drops it all the same), when the block is drawn unturned and at one
//!   size on every axis. Any other, and an item display, is an entity of Flint's own that
//!   holds the block or the item (`hand`; for a client without Flint's packs an invisible fox:
//!   `held`): Bedrock cannot turn or stretch a falling block. Blocks with no item that looks like them stay falling blocks: a yaw moves them
//!   round but leaves them square to the world, and tipped or stretched ones are there at no
//!   size.
//! - The name of a display or an interaction is an armor stand at no size of its own
//!   (Geyser's way), and so is that of a hidden armor stand that wears something.
//! - A moving structure's blocks (`mob::decor::moving`) are falling blocks too, each standing
//!   the nearest way to how the structure is turned; its own entity is not shown.
//! - Markers are never sent to any client.
//! - An item display holding a plugin model (plugin API 0.16) is the model's own entity
//!   type, which the plugins' resource pack draws, standing and spinning by its properties
//!   (`plugin::models`).
//!
//! None of this has been seen on a real Bedrock client yet; the packet layouts follow
//! gophertunnel v1.64.1 and the maths Geyser's `TextDisplayEntity`.

use super::held;
use super::packets::*;
use crate::game::ItemStack;
use crate::game::mob::data::{Synced, Value, flag};
use crate::game::mob::decor::display::{DEFAULT_BACKGROUND, style};
use crate::game::mob::decor::moving::Piece;
use crate::game::mob::types_gen::{id as ty, meta as m};
use crate::nbt::Tag;
use crate::net::buf::Put;
use crate::plugin::models::{Look as ModelLook, Model, Told};
use std::sync::Arc;

/// PrimitiveShapes (gophertunnel `IDPrimitiveShapes`).
pub const PRIMITIVE_SHAPES: u32 = 328;
/// `PrimitiveShapeText`.
pub(super) const SHAPE_TEXT: u8 = 4;
/// `ShapeDataText` and `ShapeDataLast` (no data).
pub(super) const DATA_TEXT: u32 = 2;
pub(super) const DATA_NONE: u32 = 0;

/// The Java text's line height in blocks (10 font pixels of 0.025), and Bedrock's at scale 1
/// (Geyser measured it).
pub(super) const JAVA_LINE: f64 = 0.25;
pub(super) const BEDROCK_LINE: f64 = 0.266071429;
/// Java anchors the text at the bottom of its background, Bedrock its first line a tenth of
/// a line below the top; every further line moves Bedrock's text up this much.
pub(super) const ANCHOR_OFFSET: f64 = JAVA_LINE * 0.1;
pub(super) const EXTRA_LINE_OFFSET: f64 = 0.125;

/// How a display is shown just now; another way takes another actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// No actor at all.
    Hidden,
    /// The actor of its type (`bedrock_type`), or a plugin model's.
    Own,
    /// Something that holds it: Flint's own `hand`, or a fox.
    Held,
    /// The entity that is itself what a resource pack makes of the item (`hand::LOOK`).
    Thing,
}

/// The item of an item display.
fn stack(d: &Synced) -> Option<&ItemStack> {
    if d.ty != ty::ITEM_DISPLAY {
        return None;
    }
    let Value::Item(item) = d.get(m::ITEM_DISPLAY_ITEM_STACK) else { return None };
    Some(item)
}

/// How Bedrock gets an entity of one of these types.
pub fn bedrock_type(java: u16) -> Option<&'static str> {
    match java {
        ty::TEXT_DISPLAY | ty::INTERACTION => Some("minecraft:armor_stand"),
        ty::BLOCK_DISPLAY => Some("minecraft:falling_block"),
        ty::ITEM_DISPLAY | ty::MARKER => Some("minecraft:fox"),
        _ => None,
    }
}

/// How an entity with this data and turn is shown.
pub fn form(d: &Synced, yaw: f32, pitch: f32) -> Form {
    match d.ty {
        _ if d.piece == Some(Piece::Middle) => Form::Hidden,
        _ if matches!(d.piece, Some(Piece::Held { .. })) => Form::Held,
        ty::MARKER => Form::Hidden,
        ty::ITEM_DISPLAY if model(d).is_some() => Form::Own,
        ty::ITEM_DISPLAY if crate::plugin::item_looks::on_display(stack(d).unwrap_or(&ItemStack::EMPTY)).is_some_and(|l| l.thing.is_some()) => Form::Thing,
        ty::ITEM_DISPLAY if held::drawn(d).is_some() => Form::Held,
        ty::ITEM_DISPLAY => Form::Hidden,
        // (A falling block never glides. One that is to take its time when it moves is held from the start.)
        ty::BLOCK_DISPLAY if d.piece.is_none() && !(block_size(d, pitch).is_some() && level(yaw) && stays(d)) && held::drawn(d).is_some() => Form::Held,
        _ => Form::Own,
    }
}

/// Whether a display is not made to glide.
fn stays(d: &Synced) -> bool {
    d.get(m::DISPLAY_POS_ROT_INTERPOLATION_DURATION).as_int() == 0
}

/// The plugin model an item display shows, and how it stands and spins.
pub fn model(d: &Synced) -> Option<(&'static Model, ModelLook)> {
    let look = ModelLook::of(stack(d)?)?;
    Some((crate::plugin::content::get()?.model(&look.model)?, look))
}

/// The turn of a model's display that its actor does not have: a display that turns at once (it
/// has no `teleport_duration`) does so on Bedrock too, which would glide an actor round.
pub fn model_yaw(d: &Synced, yaw: f32) -> f32 {
    let at_once = d.ty == ty::ITEM_DISPLAY && d.get(m::DISPLAY_POS_ROT_INTERPOLATION_DURATION).as_int() == 0;
    if at_once && model(d).is_some() { yaw } else { 0.0 }
}

/// The properties of a plugin model's actor, which a client first drew at `seen`.
pub fn model_told(d: &Synced, yaw: f32, seen: u64) -> Option<Told> {
    let (model, look) = model(d)?;
    let size = model_size(d);
    let yaw = model_yaw(d, yaw);
    let [x, y, z] = vec3(d, m::DISPLAY_TRANSLATION, [0.0; 3]).map(|v| if size > 0.0 { v * 16.0 / size } else { 0.0 });
    let (sin, cos) = yaw.to_radians().sin_cos();
    Some(Told::new(model.skin, &look, yaw, [x * cos - z * sin, y, x * sin + z * cos], seen))
}

/// How long a display takes to get to its new transformation, in seconds, if that is what
/// changed in its data (`dirty`): the time runs from when it was last told to start.
pub fn glide_time(d: &Synced, dirty: u64) -> f32 {
    let started = dirty & 1 << m::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS != 0;
    if started { d.get(m::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION).as_int() as f32 / 20.0 } else { 0.0 }
}

/// Whether Bedrock clients never hear of an entity. (An empty item display may be given an
/// item later.)
pub fn not_shown(d: &Synced) -> bool {
    d.ty == ty::MARKER || d.piece == Some(Piece::Middle)
}

/// The name shown over a display or an interaction, or over a hidden armor stand that wears
/// something: Java shows one that is always to show, Bedrock none of an invisible actor or
/// one at no size with a text shape. And how far over the entity's place the name's own
/// actor goes.
pub fn name_tag(d: &Synced, form: Form) -> Option<(Arc<Tag>, f64)> {
    let Value::Text(Some(name)) = d.get(m::ENTITY_CUSTOM_NAME) else { return None };
    if !d.get(m::ENTITY_CUSTOM_NAME_VISIBLE).as_bool() || d.piece.is_some() || form == Form::Hidden {
        return None;
    }
    let up = match d.ty {
        ty::BLOCK_DISPLAY | ty::ITEM_DISPLAY | ty::TEXT_DISPLAY => 0.0,
        ty::INTERACTION => d.get(m::INTERACTION_HEIGHT).as_float() as f64,
        ty::ARMOR_STAND if d.dressed && d.get(m::ENTITY_SHARED_FLAGS).as_byte() & flag::INVISIBLE != 0 => super::mobs::stand_height(d),
        _ => return None,
    };
    Some((name.clone(), up))
}

pub(super) fn vec3(d: &Synced, id: u8, default: [f32; 3]) -> [f32; 3] {
    match d.get(id) {
        Value::Vec3(v) => *v,
        _ => default,
    }
}

pub(super) fn quat(d: &Synced, id: u8) -> [f32; 4] {
    match d.get(id) {
        Value::Quat(q) => *q,
        _ => [0.0, 0.0, 0.0, 1.0],
    }
}

/// Which way a display turns to its viewer (`BILLBOARDS`).
pub(super) fn billboard(d: &Synced) -> u8 {
    d.get(m::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS).as_byte()
}

fn billboard_fixed(d: &Synced) -> bool {
    billboard(d) == 0
}

fn level(a: f32) -> bool {
    a.rem_euclid(360.0) < 1e-3 || 360.0 - a.rem_euclid(360.0) < 1e-3
}

/// A block display's size when Bedrock can draw it (unturned, one size on every axis), else
/// `None`. A display only turned by the entity's own yaw is drawn too, in its right place
/// but square to the world: a moving thing made of blocks stays in sight as it turns.
fn block_size(d: &Synced, pitch: f32) -> Option<f32> {
    let unturned = |q: [f32; 4]| q[3].abs() > 1.0 - 1e-5;
    let s = vec3(d, m::DISPLAY_SCALE, [1.0; 3]);
    let ok = unturned(quat(d, m::DISPLAY_LEFT_ROTATION))
        && unturned(quat(d, m::DISPLAY_RIGHT_ROTATION))
        && billboard_fixed(d)
        && level(pitch)
        && s[0] > 0.0
        && (s[0] - s[1]).abs() < 1e-4
        && (s[0] - s[2]).abs() < 1e-4;
    ok.then_some(s[0])
}

/// The size of a display that shows a plugin model. Bedrock draws an actor at one size on
/// every axis, so a stretched one is as large as it is high.
fn model_size(d: &Synced) -> f32 {
    vec3(d, m::DISPLAY_SCALE, [1.0; 3])[1].max(0.0)
}

/// Where Bedrock's actor stands for a display at `pos`, relative to it: a falling block is
/// drawn around the middle of its bottom, a Java block display from its corner.
pub fn shift(d: &Synced, yaw: f32, pitch: f32) -> [f64; 3] {
    // A model's geometry stands on the actor's place; the display is the model's middle.
    if d.ty == ty::ITEM_DISPLAY && model(d).is_some() {
        return [0.0, -0.5 * model_size(d) as f64, 0.0];
    }
    if d.ty == ty::ITEM_DISPLAY {
        return held::drawn(d).map_or([0.0; 3], |h| h.at(d, yaw, pitch));
    }
    if d.ty != ty::BLOCK_DISPLAY {
        return [0.0; 3];
    }
    if let Some(Piece::Block { at, .. }) = d.piece {
        return at.map(|v| v as f64);
    }
    if let Some(Piece::Held { .. }) = d.piece {
        return [0.0; 3];
    }
    if form(d, yaw, pitch) == Form::Held {
        return held::drawn(d).map_or([0.0; 3], |h| h.at(d, yaw, pitch));
    }
    let t = vec3(d, m::DISPLAY_TRANSLATION, [0.0; 3]);
    let half = block_size(d, pitch).unwrap_or(1.0) as f64 / 2.0;
    // The block's middle goes round with the yaw (Java turns the display's own space by
    // -yaw round the vertical), the block itself stays square to the world.
    let (x, z) = (t[0] as f64 + half, t[2] as f64 + half);
    let (sin, cos) = (yaw as f64).to_radians().sin_cos();
    [x * cos - z * sin, t[1] as f64, x * sin + z * cos]
}

/// What the metadata of these types says on Bedrock, put over the generic translation:
/// (invisible flag, gravity flag, scale, width, height, block variant).
pub struct Look {
    pub invisible: bool,
    /// Something else holds it up (`Form::Held`), which alone is why it is invisible.
    pub held: bool,
    pub gravity: bool,
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    pub variant: Option<i32>,
    /// No name tag of its own (`name_tag`).
    pub nameless: bool,
}

pub fn look(d: &Synced, yaw: f32, pitch: f32) -> Option<Look> {
    if let Some(Piece::Block { state, tall, .. }) = d.piece {
        let block = crate::data::java_to_bedrock()[state as usize] as i32;
        return Some(Look { held: false, invisible: false, gravity: false, scale: 1.0, width: if tall > 0.0 { 1.0 } else { 0.0 }, height: tall, variant: Some(block), nameless: true });
    }
    if let Some(Piece::Held { tall, .. }) = d.piece {
        return Some(Look { held: true, invisible: true, gravity: false, scale: 1.0, width: if tall > 0.0 { 1.0 } else { 0.0 }, height: tall, variant: None, nameless: true });
    }
    match d.ty {
        // Not to be seen or hit; what it holds is to show all the same.
        ty::BLOCK_DISPLAY | ty::ITEM_DISPLAY if form(d, yaw, pitch) == Form::Held => {
            Some(Look { held: true, invisible: true, gravity: false, scale: 1.0, width: 0.0, height: 0.0, variant: None, nameless: true })
        }
        ty::ITEM_DISPLAY if form(d, yaw, pitch) == Form::Thing => {
            Some(Look { held: false, invisible: false, gravity: false, scale: 1.0, width: 0.0, height: 0.0, variant: None, nameless: true })
        }
        // No body, no box: only the text shape shows.
        ty::TEXT_DISPLAY => Some(Look { held: false, invisible: false, gravity: false, scale: 0.0, width: 0.0, height: 0.0, variant: None, nameless: true }),
        // Invisible, with the Java box to hit and use (Bedrock dislikes very tall boxes).
        ty::INTERACTION => {
            let (w, h) = (d.get(m::INTERACTION_WIDTH).as_float(), d.get(m::INTERACTION_HEIGHT).as_float());
            Some(Look { held: false, invisible: true, gravity: false, scale: 1.0, width: w, height: h.min(64.0), variant: None, nameless: true })
        }
        ty::BLOCK_DISPLAY => {
            let state = match d.get(m::BLOCK_DISPLAY_BLOCK_STATE) {
                Value::State(s) => *s,
                _ => 0,
            };
            let block = crate::data::java_to_bedrock()[state as usize] as i32;
            let scale = if state == 0 { 0.0 } else { block_size(d, pitch).unwrap_or(0.0) };
            Some(Look { held: false, invisible: false, gravity: false, scale, width: 0.0, height: 0.0, variant: Some(block), nameless: true })
        }
        ty::ITEM_DISPLAY if model(d).is_some() => {
            Some(Look { held: false, invisible: false, gravity: false, scale: model_size(d), width: 0.0, height: 0.0, variant: None, nameless: true })
        }
        _ => None,
    }
}

/// The PrimitiveShapes packet that shows a text display's text, fastened to its actor.
pub fn text_shape(id: i32, d: &Synced, yaw: f32, pitch: f32, dim: i32) -> Vec<u8> {
    let raw = match d.get(m::TEXT_DISPLAY_TEXT) {
        Value::Text(Some(t)) => crate::text::Text((**t).clone()).to_bedrock(),
        _ => String::new(),
    };
    let raw = raw.strip_prefix("§r").unwrap_or(&raw).to_string();
    let width = match d.get(m::TEXT_DISPLAY_LINE_WIDTH) {
        Value::Int(w) => *w,
        _ => 200,
    };
    let text = wrap_lines(&raw, width);
    let lines = text.split('\n').count().max(1);
    let flags = d.get(m::TEXT_DISPLAY_STYLE_FLAGS).as_byte();
    let opacity = d.get(m::TEXT_DISPLAY_TEXT_OPACITY).as_byte() as i8;
    let background = if flags & style::DEFAULT_BACKGROUND != 0 {
        DEFAULT_BACKGROUND
    } else {
        match d.get(m::TEXT_DISPLAY_BACKGROUND_COLOR) {
            Value::Int(c) => *c,
            _ => DEFAULT_BACKGROUND,
        }
    };
    let fixed = billboard_fixed(d);
    let (location, scale, rotation) = place(d, yaw, if fixed { pitch } else { 0.0 }, lines);
    let range = d.get(m::DISPLAY_VIEW_RANGE).as_float();
    let mut b = Vec::with_capacity(64 + text.len());
    b.uvar(1);
    b.uvar64(id as u64);
    b.bool(true);
    b.u8(SHAPE_TEXT);
    b.bool(true);
    b.vec3(location[0], location[1], location[2]);
    b.bool(true);
    b.f32_le(scale);
    b.bool(true);
    b.vec3(rotation[0], rotation[1], rotation[2]);
    b.bool(false); // no time limit
    b.bool(true);
    b.f32_le(if range < 0.0 { 0.0 } else { range * 64.0 });
    // The text's own colours are in its formatting codes; opacity tints it white (Geyser).
    if opacity != -1 {
        b.bool(true);
        argb(&mut b, (opacity as u8 as u32) << 24 | 0x00ff_ffff);
    } else {
        b.bool(false);
    }
    b.bool(true);
    b.zz32(dim);
    b.bool(true);
    b.zz64(id as i64);
    b.uvar(DATA_TEXT);
    b.str(&text);
    b.bool(fixed); // Bedrock turns other text to the camera on both axes
    b.bool(true);
    argb(&mut b, background as u32);
    b.f32_le(0.0); // the client's own line gap
    b.bool(flags & style::SEE_THROUGH == 0);
    b.bool(true);
    b.bool(true);
    b
}

/// PrimitiveShapes that takes a text display's shape away.
pub fn clear_shape(id: i32) -> Vec<u8> {
    let mut b = Vec::with_capacity(16);
    b.uvar(1);
    b.uvar64(id as u64);
    for _ in 0..9 {
        b.bool(false); // no type clears it; nothing else set
    }
    b.uvar(DATA_NONE);
    b
}

/// gophertunnel `BEARGB`: the colour as a big-endian int of A | R<<8 | G<<16 | B<<24.
pub(super) fn argb(b: &mut Vec<u8>, c: u32) {
    let (a, r, g, bl) = (c >> 24 & 255, c >> 16 & 255, c >> 8 & 255, c & 255);
    b.extend_from_slice(&(a | r << 8 | g << 16 | bl << 24).to_be_bytes());
}

pub(super) type M3 = [[f64; 3]; 3];

pub(super) fn mul(a: &M3, b: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for (r, row) in o.iter_mut().enumerate() {
        for (c, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    o
}

pub(super) fn rot_y(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

pub(super) fn rot_x(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

pub(super) fn from_quat(q: [f32; 4]) -> M3 {
    let [x, y, z, w] = q.map(|v| v as f64);
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Geyser's `applyTransformation`: where the text goes relative to the actor, its scale
/// and its turn (degrees about x, y, z), for the Java transform Ry(-yaw) Rx(pitch) L S R
/// Ry(180).
fn place(d: &Synced, yaw: f32, pitch: f32, lines: usize) -> ([f32; 3], f32, [f32; 3]) {
    let s = vec3(d, m::DISPLAY_SCALE, [1.0; 3]);
    let scale: M3 = [[s[0] as f64, 0.0, 0.0], [0.0, s[1] as f64, 0.0], [0.0, 0.0, s[2] as f64]];
    let lsr = mul(&mul(&from_quat(quat(d, m::DISPLAY_LEFT_ROTATION)), &scale), &from_quat(quat(d, m::DISPLAY_RIGHT_ROTATION)));
    let mx = mul(&mul(&mul(&rot_y(-yaw as f64), &rot_x(pitch as f64)), &lsr), &rot_y(180.0));
    let col = |c: usize| (mx[0][c] * mx[0][c] + mx[1][c] * mx[1][c] + mx[2][c] * mx[2][c]).sqrt();
    let (sx, sy, sz) = (col(0), col(1), col(2));
    let shown = if sx == 0.0 || sy == 0.0 { 0.0 } else { ((sx + sy) / 2.0 * (JAVA_LINE / BEDROCK_LINE)) as f32 };
    let inv = |v: f64| if v == 0.0 { 0.0 } else { 1.0 / v };
    let (ix, iy, iz) = (inv(sx), inv(sy), inv(sz));
    let (r00, r10, r20) = (mx[0][0] * ix, mx[1][0] * ix, mx[2][0] * ix);
    let (r21, r22) = (mx[2][1] * iy, mx[2][2] * iz);
    let rx = r21.atan2(r22);
    let ry = (-r20).atan2(r00.hypot(r10));
    let rz = r10.atan2(r00);
    let up = JAVA_LINE * lines as f64 - ANCHOR_OFFSET;
    let anchor = [mx[0][1] * up, mx[1][1] * up - EXTRA_LINE_OFFSET * (lines as f64 - 1.0), mx[2][1] * up];
    let t = vec3(d, m::DISPLAY_TRANSLATION, [0.0; 3]);
    let at = [(anchor[0] + t[0] as f64) as f32, (anchor[1] + t[1] as f64) as f32, (anchor[2] + t[2] as f64) as f32];
    (at, shown, [rx.to_degrees() as f32, ry.to_degrees() as f32, rz.to_degrees() as f32])
}

/// Geyser's `MessageTranslator.wrapLines`: break the text where the Java client would at
/// `width` font pixels, carrying the formatting codes over to each new line (Bedrock keeps
/// only colours across a line break).
pub fn wrap_lines(text: &str, width: i32) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut lines = Vec::new();
    let mut formatting = String::new();
    for line in text.split('\n') {
        formatting = wrap_line(&formatting, line, width.max(1) as u32, &mut lines);
    }
    lines.join("\n")
}

fn wrap_line(prefix: &str, line: &str, width: u32, lines: &mut Vec<String>) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut prefix = prefix.to_string();
    let mut formatting = prefix.clone();
    let mut bold = prefix.contains("§l");
    let (mut start, mut line_width, mut last_space) = (0usize, 0u32, None::<usize>);
    let (mut fmt_at_space, mut bold_at_space) = (String::new(), false);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '§' && i + 1 < chars.len() {
            i += 1;
            let code = chars[i].to_ascii_lowercase();
            if code == 'r' {
                formatting.clear();
                bold = false;
            } else if code.is_ascii_hexdigit() {
                formatting = format!("§{code}");
                bold = false;
            } else {
                formatting.push('§');
                formatting.push(code);
                bold |= code == 'l';
            }
            i += 1;
            continue;
        }
        if c == ' ' {
            last_space = Some(i);
            fmt_at_space = formatting.clone();
            bold_at_space = bold;
        }
        let w = crate::game::blockfx::char_width(c) + bold as u32;
        if line_width > 0 && line_width + w > width {
            match last_space.filter(|&s| s > start) {
                // Break at the last space, which Java drops.
                Some(s) => {
                    add_line(format!("{prefix}{}", chars[start..s].iter().collect::<String>()), lines);
                    start = s + 1;
                    formatting = fmt_at_space.clone();
                    bold = bold_at_space;
                }
                None => {
                    add_line(format!("{prefix}{}", chars[start..i].iter().collect::<String>()), lines);
                    start = i;
                }
            }
            prefix = formatting.clone();
            line_width = 0;
            last_space = None;
            // Measure the new line from its start.
            i = start;
            continue;
        }
        line_width += w;
        i += 1;
    }
    add_line(format!("{prefix}{}", chars[start..].iter().collect::<String>()), lines);
    formatting
}

/// Bedrock drops empty lines and lines of formatting codes alone: they get a space.
fn add_line(line: String, lines: &mut Vec<String>) {
    let mut it = line.chars();
    while let Some(c) = it.next() {
        if c != '§' || it.next().is_none() {
            lines.push(line);
            return;
        }
    }
    lines.push(line + " ");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::data::Synced;

    fn data(t: u16) -> Synced {
        let mut d = Synced::new(t);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::DISPLAY_RIGHT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.vals[m::DISPLAY_VIEW_RANGE as usize] = Value::Float(1.0);
        d
    }

    #[test]
    fn long_text_breaks_where_java_would() {
        // 200 pixels of six-pixel letters is 33 of them; the break is at the last space.
        let words = "abcdefghij ".repeat(5);
        let out = wrap_lines(words.trim_end(), 200);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines.len(), 2, "{out:?}");
        assert_eq!(lines[0], "abcdefghij abcdefghij abcdefghij");
        // Formatting carries over to the next line; empty lines get a space.
        assert_eq!(wrap_lines("§cred text\n\nend", 20), "§cred\n§ctext\n§c \n§cend");
        // One long word is cut where it no longer fits.
        assert_eq!(wrap_lines("aaaaaaaa", 24), "aaaa\naaaa");
    }

    #[test]
    fn a_plain_text_display_sits_where_java_draws_it() {
        let d = data(ty::TEXT_DISPLAY);
        // One line, facing south (yaw 0): Java's Ry(180) turns the text to face the viewer.
        let (at, scale, rot) = place(&d, 0.0, 0.0, 1);
        assert!((scale - (JAVA_LINE / BEDROCK_LINE) as f32).abs() < 1e-6);
        assert!(at[0].abs() < 1e-6 && (at[1] - 0.225).abs() < 1e-6 && at[2].abs() < 1e-6, "{at:?}");
        assert!((rot[1].abs() - 180.0).abs() < 1e-3 || (rot[0].abs() - 180.0).abs() < 1e-3, "{rot:?}");
        // Twice as big, two lines, moved up by one: the anchor follows.
        let mut big = data(ty::TEXT_DISPLAY);
        big.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([2.0; 3]);
        big.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0, 1.0, 0.0]);
        let (at, scale, _) = place(&big, 0.0, 0.0, 2);
        assert!((scale - 2.0 * (JAVA_LINE / BEDROCK_LINE) as f32).abs() < 1e-5);
        assert!((at[1] as f64 - (1.0 + 2.0 * (0.5 - ANCHOR_OFFSET) - EXTRA_LINE_OFFSET)).abs() < 1e-5, "{at:?}");
    }

    #[test]
    fn straight_blocks_fall_not_and_others_are_held() {
        let near = |a: [f64; 3], b: [f64; 3]| assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-6), "{a:?} is not {b:?}");
        let mut d = data(ty::BLOCK_DISPLAY);
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(1);
        assert_eq!((form(&d, 0.0, 0.0), look(&d, 0.0, 0.0).unwrap().scale), (Form::Own, 1.0));
        near(shift(&d, 0.0, 0.0), [0.5, 0.0, 0.5]);
        // Turned by its yaw, tipped by its pitch: a fox holds it by its middle.
        for (yaw, pitch, at) in [(90.0, 0.0, [-0.5, 0.5, 0.5]), (0.0, 90.0, [0.5, -0.5, 0.5])] {
            assert_eq!(form(&d, yaw, pitch), Form::Held);
            assert!(look(&d, yaw, pitch).is_some_and(|l| l.invisible && l.scale == 1.0 && l.width == 0.0));
            near(shift(&d, yaw, pitch), at);
        }
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([2.0; 3]);
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([-1.0, 0.0, -1.0]);
        assert_eq!((form(&d, 0.0, 0.0), look(&d, 0.0, 0.0).unwrap().scale), (Form::Own, 2.0));
        near(shift(&d, 0.0, 0.0), [0.0; 3]);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([2.0, 1.0, 2.0]);
        assert_eq!(form(&d, 0.0, 0.0), Form::Held, "stretched");
        near(shift(&d, 0.0, 0.0), [0.0, 0.5, 0.0]);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.70710677, 0.0, 0.70710677]);
        assert_eq!(form(&d, 0.0, 0.0), Form::Held, "turned");
        // The same rotation written negated is still none.
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, -1.0]);
        assert_eq!(form(&d, 0.0, 0.0), Form::Own);
        // Fire has no item: drawn square to the world, and not at all when tipped.
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(crate::data::blocks::registry().block("fire").unwrap().default);
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0; 3]);
        assert_eq!((form(&d, 90.0, 0.0), look(&d, 90.0, 0.0).unwrap().scale), (Form::Own, 1.0));
        near(shift(&d, 90.0, 0.0), [-0.5, 0.0, 0.5]);
        assert_eq!(look(&d, 0.0, 30.0).unwrap().scale, 0.0);
    }

    /// A block that is to take its time when it is moved (the helm of an airship) is held by what glides, also while it
    /// stands straight: a falling block would jump along.
    #[test]
    fn a_block_that_is_made_to_glide_is_held() {
        let mut d = Synced::new(ty::BLOCK_DISPLAY);
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(crate::data::blocks::registry().block("stone").unwrap().default);
        for (key, v) in [(m::DISPLAY_SCALE, Value::Vec3([1.0; 3])), (m::DISPLAY_LEFT_ROTATION, Value::Quat([0.0, 0.0, 0.0, 1.0])), (m::DISPLAY_RIGHT_ROTATION, Value::Quat([0.0, 0.0, 0.0, 1.0]))] {
            d.vals[key as usize] = v;
        }
        assert_eq!((form(&d, 0.0, 0.0), form(&d, 30.0, 0.0)), (Form::Own, Form::Held));
        d.vals[m::DISPLAY_POS_ROT_INTERPOLATION_DURATION as usize] = Value::Int(4);
        assert_eq!((form(&d, 0.0, 0.0), form(&d, 30.0, 0.0)), (Form::Held, Form::Held));
    }

    #[test]
    fn an_item_display_holding_a_plugin_model_is_the_models_own_actor() {
        let _content = crate::plugin::content::tests::with_test_blocks();
        let reg = crate::plugin::content::get().unwrap();
        let wheel = reg.model("flint_test:wheel").unwrap();
        let mut d = data(ty::ITEM_DISPLAY);
        assert!(form(&d, 0.0, 0.0) == Form::Hidden && model(&d).is_none(), "an empty item display stays hidden");
        let seen = ModelLook { model: wheel.id.clone(), pose: [90.0, 0.0], axis: 2, spin: -4.5 };
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(wheel.stack(reg.carrier, &seen));
        assert_eq!(form(&d, 0.0, 0.0), Form::Own);
        let (shown, read) = model(&d).unwrap();
        assert_eq!((shown.id.as_str(), &read), ("flint_test:wheel", &seen));
        // The geometry stands on the actor: it goes half a block below the model's middle.
        assert_eq!(shift(&d, 0.0, 0.0), [0.0, -0.5, 0.0]);
        let l = look(&d, 0.0, 0.0).unwrap();
        assert!((l.scale, l.invisible, l.gravity) == (1.0, false, false));
        // One shown larger stands so much lower, to have its middle in the same place.
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([4.0; 3]);
        assert_eq!((shift(&d, 0.0, 0.0), look(&d, 0.0, 0.0).unwrap().scale), ([0.0, -2.0, 0.0], 4.0));
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        // Properties as AddActor carries them. The phase is where the clock stood when the
        // client first drew the model.
        let props = |seen: u64| {
            let mut b = Vec::new();
            model_told(&d, 0.0, seen).unwrap().write(&mut b, None);
            b
        };
        let want = |phase: f32| {
            // The axis (2), no move and the first skin, by their places in the sorted list.
            let mut want = vec![3, 0, 4, 5, 0, 9, 0, 8];
            for (k, v) in [(1, 0.0f32), (2, 0.0), (3, 0.0), (4, 0.0), (6, phase), (7, 90.0), (8, 0.0), (10, -4.5)] {
                want.push(k);
                want.extend(v.to_le_bytes());
            }
            want
        };
        assert_eq!(props(0), want(0.0));
        // 10 ticks at -4.5 a tick: 45 degrees back.
        assert_eq!(props(10), want(315.0));
        // A model first drawn a minute later stands where the first one has got to then.
        assert_eq!(props(1210), want(crate::plugin::models::clock_angle(-4.5, 1210)));
        // One put off its place goes there on the client, in sixteenths of its own size, with
        // Bedrock's z the other way round.
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([4.0; 3]);
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([1.0, 2.0, 3.0]);
        let there = model_told(&d, 0.0, 0).unwrap();
        assert_eq!(there, Told::new(0, &seen, 0.0, [4.0, 8.0, 12.0], 0));
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([1.0, 4.0, 3.0]);
        let mut b = Vec::new();
        model_told(&d, 0.0, 0).unwrap().after(&there, 0.5).write(&mut b, Some(&there));
        // Only what is new: the number of the move, the time it takes and the height.
        let mut new = vec![1, 5, 6, 2, 1];
        new.extend(0.5f32.to_le_bytes());
        new.push(3);
        new.extend(16f32.to_le_bytes());
        assert_eq!(b, new);
        // The first move of one that came at its display's place has a number of its own (2), which
        // the one above, shown elsewhere before (1), must not get.
        let mut b = Vec::new();
        there.after(&Told::new(0, &seen, 0.0, [0.0; 3], 0), 0.5).write(&mut b, None);
        assert_eq!(b[3..5], [5, 4]);
        // A display that turns at once has its yaw in the pose, and its way off goes round too.
        let mut b = Vec::new();
        model_told(&d, 90.0, 0).unwrap().write(&mut b, None);
        let part = |k: usize| f32::from_le_bytes(b[9 + 5 * k..13 + 5 * k].try_into().unwrap()).round();
        assert_eq!([1, 2, 3, 6].map(part), [-12.0, 16.0, -4.0, 90.0]);
        d.vals[m::DISPLAY_POS_ROT_INTERPOLATION_DURATION as usize] = Value::Int(3);
        assert_eq!((model_yaw(&d, 90.0), model_told(&d, 90.0, 0)), (0.0, model_told(&d, 0.0, 0)));
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([0.0; 3]);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        // A model no plugin declared is the item that carries it.
        let gone = Model::new("flint_test:gone".into(), &crate::plugin::content::tests::test_model(), Vec::new(), 1);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(gone.stack(reg.carrier, &seen));
        assert_eq!(form(&d, 0.0, 0.0), Form::Held);
    }

    #[test]
    fn a_text_shape_is_laid_out_as_gophertunnel_reads_it() {
        let mut d = data(ty::TEXT_DISPLAY);
        d.vals[m::TEXT_DISPLAY_TEXT as usize] = Value::Text(Some(std::sync::Arc::new(crate::nbt::Tag::String("Hi".into()))));
        d.vals[m::TEXT_DISPLAY_LINE_WIDTH as usize] = Value::Int(200);
        d.vals[m::TEXT_DISPLAY_BACKGROUND_COLOR as usize] = Value::Int(DEFAULT_BACKGROUND);
        d.vals[m::TEXT_DISPLAY_TEXT_OPACITY as usize] = Value::Byte(255);
        let b = text_shape(7, &d, 0.0, 0.0, 0);
        // One shape, id 7, type text.
        assert_eq!(&b[..4], &[1, 7, 1, SHAPE_TEXT]);
        // ... ends with the text, rotation used, the background (B, G, R, A on the wire),
        // the line gap and three flags.
        let tail = &b[b.len() - 17..];
        assert_eq!(&tail[..4], &[2, 2, b'H', b'i']);
        assert_eq!(&tail[4..10], &[1, 1, 0, 0, 0, 0x40]);
        assert_eq!(&tail[10..], &[0, 0, 0, 0, 1, 1, 1]);
        assert_eq!(clear_shape(7), [1, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
}
