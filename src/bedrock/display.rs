//! Display and interaction entities on Bedrock, which has neither. Geyser's mapping:
//!
//! - A text display is an armor stand at no size with a text shape (the PrimitiveShapes
//!   packet, Mojang's "debug drawer") fastened to it, placed, scaled and turned the way the
//!   Java client draws the text.
//! - An interaction is an invisible armor stand with the interaction's box, so Bedrock
//!   players can hit and use it.
//! - A block display is a falling block that does not fall, when the block is drawn
//!   unturned but for its yaw and at one size on every axis (Bedrock cannot tip or stretch
//!   it; a yaw moves it round but leaves it square to the world); otherwise it is there at
//!   no size. Item displays are not shown (Geyser does not show them either).
//! - A moving structure's blocks (`mob::decor::moving`) are falling blocks too, each standing
//!   the nearest way to how the structure is turned; its own entity is not shown.
//! - Markers are never sent to any client.
//! - An item display holding a plugin model (plugin API 0.16) is the model's own entity
//!   type, which the plugins' resource pack draws, standing and spinning by its properties
//!   (`plugin::models`).
//!
//! None of this has been seen on a real Bedrock client yet; the packet layouts follow
//! gophertunnel v1.64.1 and the maths Geyser's `TextDisplayEntity`.

use super::packets::*;
use crate::game::mob::data::{Synced, Value};
use crate::game::mob::decor::display::{DEFAULT_BACKGROUND, style};
use crate::game::mob::decor::moving::Piece;
use crate::game::mob::types_gen::{id as ty, meta as m};
use crate::net::buf::Put;
use crate::plugin::models::{Look as ModelLook, Model};

/// PrimitiveShapes (gophertunnel `IDPrimitiveShapes`).
pub const PRIMITIVE_SHAPES: u32 = 328;
/// `PrimitiveShapeText`.
const SHAPE_TEXT: u8 = 4;
/// `ShapeDataText` and `ShapeDataLast` (no data).
const DATA_TEXT: u32 = 2;
const DATA_NONE: u32 = 0;

/// The Java text's line height in blocks (10 font pixels of 0.025), and Bedrock's at scale 1
/// (Geyser measured it).
const JAVA_LINE: f64 = 0.25;
const BEDROCK_LINE: f64 = 0.266071429;
/// Java anchors the text at the bottom of its background, Bedrock its first line a tenth of
/// a line below the top; every further line moves Bedrock's text up this much.
const ANCHOR_OFFSET: f64 = JAVA_LINE * 0.1;
const EXTRA_LINE_OFFSET: f64 = 0.125;

/// How Bedrock gets an entity of one of these types: `None` is not shown at all.
pub fn bedrock_type(java: u16) -> Option<Option<&'static str>> {
    match java {
        ty::TEXT_DISPLAY | ty::INTERACTION => Some(Some("minecraft:armor_stand")),
        ty::BLOCK_DISPLAY => Some(Some("minecraft:falling_block")),
        ty::ITEM_DISPLAY | ty::MARKER => Some(None),
        _ => None,
    }
}

/// Whether Bedrock clients get no actor for this type.
pub fn hidden(java: u16) -> bool {
    matches!(bedrock_type(java), Some(None))
}

/// The plugin model an item display shows, and how it stands and spins.
pub fn model(d: &Synced) -> Option<(&'static Model, ModelLook)> {
    if d.ty != ty::ITEM_DISPLAY {
        return None;
    }
    let Value::Item(item) = d.get(m::ITEM_DISPLAY_ITEM_STACK) else { return None };
    let look = ModelLook::of(item)?;
    Some((crate::plugin::content::get()?.model(&look.model)?, look))
}

/// Whether Bedrock clients get no actor for an entity of this type with this data.
pub fn not_shown(d: &Synced) -> bool {
    hidden(d.ty) && model(d).is_none() || d.piece == Some(Piece::Middle)
}

fn vec3(d: &Synced, id: u8, default: [f32; 3]) -> [f32; 3] {
    match d.get(id) {
        Value::Vec3(v) => *v,
        _ => default,
    }
}

fn quat(d: &Synced, id: u8) -> [f32; 4] {
    match d.get(id) {
        Value::Quat(q) => *q,
        _ => [0.0, 0.0, 0.0, 1.0],
    }
}

fn billboard_fixed(d: &Synced) -> bool {
    d.get(m::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS).as_byte() == 0
}

/// A block display's size when Bedrock can draw it (unturned, one size on every axis), else
/// `None`. A display only turned by the entity's own yaw is drawn too, in its right place
/// but square to the world: a moving thing made of blocks stays in sight as it turns.
fn block_size(d: &Synced, pitch: f32) -> Option<f32> {
    let unturned = |q: [f32; 4]| q[3].abs() > 1.0 - 1e-5;
    let s = vec3(d, m::DISPLAY_SCALE, [1.0; 3]);
    let level = |a: f32| (a.rem_euclid(360.0) < 1e-3) || (360.0 - a.rem_euclid(360.0) < 1e-3);
    let ok = unturned(quat(d, m::DISPLAY_LEFT_ROTATION))
        && unturned(quat(d, m::DISPLAY_RIGHT_ROTATION))
        && billboard_fixed(d)
        && level(pitch)
        && s[0] > 0.0
        && (s[0] - s[1]).abs() < 1e-4
        && (s[0] - s[2]).abs() < 1e-4;
    ok.then_some(s[0])
}

/// Where Bedrock's actor stands for a display at `pos`, relative to it: a falling block is
/// drawn around the middle of its bottom, a Java block display from its corner.
pub fn shift(d: &Synced, yaw: f32, pitch: f32) -> [f64; 3] {
    // A model's geometry stands on the actor's place; the display is the model's middle.
    if d.ty == ty::ITEM_DISPLAY && model(d).is_some() {
        return [0.0, -0.5, 0.0];
    }
    if d.ty != ty::BLOCK_DISPLAY {
        return [0.0; 3];
    }
    if let Some(Piece::Block { at, .. }) = d.piece {
        return at.map(|v| v as f64);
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
    pub gravity: bool,
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    pub variant: Option<i32>,
    /// No name tag (Geyser shows a named display's name with a second entity: not done).
    pub nameless: bool,
}

pub fn look(d: &Synced, pitch: f32) -> Option<Look> {
    if let Some(Piece::Block { state, .. }) = d.piece {
        let block = crate::data::java_to_bedrock()[state as usize] as i32;
        return Some(Look { invisible: false, gravity: false, scale: 1.0, width: 0.0, height: 0.0, variant: Some(block), nameless: true });
    }
    match d.ty {
        // No body, no box: only the text shape shows.
        ty::TEXT_DISPLAY => Some(Look { invisible: false, gravity: false, scale: 0.0, width: 0.0, height: 0.0, variant: None, nameless: true }),
        // Invisible, with the Java box to hit and use (Bedrock dislikes very tall boxes).
        ty::INTERACTION => {
            let (w, h) = (d.get(m::INTERACTION_WIDTH).as_float(), d.get(m::INTERACTION_HEIGHT).as_float());
            Some(Look { invisible: true, gravity: false, scale: 1.0, width: w, height: h.min(64.0), variant: None, nameless: true })
        }
        ty::BLOCK_DISPLAY => {
            let state = match d.get(m::BLOCK_DISPLAY_BLOCK_STATE) {
                Value::State(s) => *s,
                _ => 0,
            };
            let block = crate::data::java_to_bedrock()[state as usize] as i32;
            let scale = if state == 0 { 0.0 } else { block_size(d, pitch).unwrap_or(0.0) };
            Some(Look { invisible: false, gravity: false, scale, width: 0.0, height: 0.0, variant: Some(block), nameless: true })
        }
        ty::ITEM_DISPLAY if model(d).is_some() => {
            Some(Look { invisible: false, gravity: false, scale: 1.0, width: 0.0, height: 0.0, variant: None, nameless: true })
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
fn argb(b: &mut Vec<u8>, c: u32) {
    let (a, r, g, bl) = (c >> 24 & 255, c >> 16 & 255, c >> 8 & 255, c & 255);
    b.extend_from_slice(&(a | r << 8 | g << 16 | bl << 24).to_be_bytes());
}

type M3 = [[f64; 3]; 3];

fn mul(a: &M3, b: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for (r, row) in o.iter_mut().enumerate() {
        for (c, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    o
}

fn rot_y(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn rot_x(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn from_quat(q: [f32; 4]) -> M3 {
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
    fn only_unturned_evenly_sized_blocks_are_drawn() {
        let mut d = data(ty::BLOCK_DISPLAY);
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(1);
        assert_eq!(look(&d, 0.0).unwrap().scale, 1.0);
        assert_eq!(shift(&d, 0.0, 0.0), [0.5, 0.0, 0.5]);
        // Turned by its yaw: drawn square, its middle gone round with the turn.
        assert_eq!(look(&d, 0.0).unwrap().scale, 1.0);
        let s = shift(&d, 90.0, 0.0);
        assert!((s[0] + 0.5).abs() < 1e-9 && s[1] == 0.0 && (s[2] - 0.5).abs() < 1e-9, "{s:?}");
        assert_eq!(look(&d, 30.0).unwrap().scale, 0.0, "tipped by its pitch");
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([2.0; 3]);
        d.vals[m::DISPLAY_TRANSLATION as usize] = Value::Vec3([-1.0, 0.0, -1.0]);
        assert_eq!(look(&d, 0.0).unwrap().scale, 2.0);
        assert_eq!(shift(&d, 0.0, 0.0), [0.0, 0.0, 0.0]);
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([2.0, 1.0, 2.0]);
        assert_eq!(look(&d, 0.0).unwrap().scale, 0.0, "stretched");
        d.vals[m::DISPLAY_SCALE as usize] = Value::Vec3([1.0; 3]);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.70710677, 0.0, 0.70710677]);
        assert_eq!(look(&d, 0.0).unwrap().scale, 0.0, "turned");
        // The same rotation written negated is still none.
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, -1.0]);
        assert_eq!(look(&d, 0.0).unwrap().scale, 1.0);
    }

    #[test]
    fn an_item_display_holding_a_plugin_model_is_the_models_own_actor() {
        let _content = crate::plugin::content::tests::with_test_blocks();
        let reg = crate::plugin::content::get().unwrap();
        let wheel = reg.model("flint_test:wheel").unwrap();
        let mut d = data(ty::ITEM_DISPLAY);
        assert!(not_shown(&d) && model(&d).is_none(), "an empty item display stays hidden");
        let seen = ModelLook { model: wheel.id.clone(), pose: [90.0, 0.0], axis: 2, spin: -4.5 };
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(wheel.stack(reg.carrier, &seen));
        assert!(!not_shown(&d));
        let (shown, read) = model(&d).unwrap();
        assert_eq!((shown.id.as_str(), &read), ("flint_test:wheel", &seen));
        // The geometry stands on the actor: it goes half a block below the model's middle.
        assert_eq!(shift(&d, 0.0, 0.0), [0.0, -0.5, 0.0]);
        let l = look(&d, 0.0).unwrap();
        assert!((l.scale, l.invisible, l.gravity) == (1.0, false, false));
        // Properties as AddActor and SetActorData carry them: the axis, then pose x and y
        // and the spin, by their places in the sorted list.
        let mut b = Vec::new();
        crate::plugin::models::write_properties(&mut b, &read);
        let mut want = vec![1, 0, 4, 3, 1];
        want.extend(90f32.to_le_bytes());
        want.push(2);
        want.extend(0f32.to_le_bytes());
        want.push(3);
        want.extend((-4.5f32).to_le_bytes());
        assert_eq!(b, want);
        // A model no plugin declared is not shown.
        let gone = Model::new("flint_test:gone".into(), &crate::plugin::content::tests::test_model(), Vec::new(), 1);
        d.vals[m::ITEM_DISPLAY_ITEM_STACK as usize] = Value::Item(gone.stack(reg.carrier, &seen));
        assert!(not_shown(&d));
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
