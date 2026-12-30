//! What plugins draw into the world for this Bedrock player (plugin API 0.122, `game/drawing.rs`).
//!
//! The game can draw lines and words of its own (the PrimitiveShapes packet, which Mojang's scripts
//! use to show what they work with). It knows boxes and circles too, but everything is made of lines
//! here, so that it is the same as on Java.

use super::Conn;
use crate::bedrock::display::{
    ANCHOR_OFFSET, BEDROCK_LINE, DATA_NONE, DATA_TEXT, EXTRA_LINE_OFFSET, JAVA_LINE, PRIMITIVE_SHAPES, SHAPE_TEXT, argb, wrap_lines,
};
use crate::bedrock::packets::BedrockPut;
use crate::game::drawing::{Drawn, News, Place};
use crate::game::mob::decor::display::DEFAULT_BACKGROUND;
use crate::net::buf::Put;
use std::collections::BTreeMap;

/// `PrimitiveShapeLine`, `ShapeDataLine`.
const SHAPE_LINE: u8 = 0;
const DATA_LINE: u32 = 4;
/// The numbers of these shapes: those of text displays are the numbers of their entities.
const FIRST: u64 = 1 << 48;
/// How wide Java's words are at most, in the dots of its letters.
const WIDE: i32 = 200;

/// How many shapes each drawing has of those the client was told of, by its number.
#[derive(Default)]
pub(super) struct Drawings(BTreeMap<u32, u32>);

fn number(drawing: u32, shape: u32) -> u64 {
    FIRST | (drawing as u64) << 12 | shape as u64
}

/// A shape's beginning; what is special to its kind follows.
fn shape(b: &mut Vec<u8>, number: u64, kind: u8, at: Place, scale: Option<f64>, color: Option<u32>, dim: i32) {
    b.uvar64(number);
    b.bool(true);
    b.u8(kind);
    b.bool(true);
    b.vec3(at[0] as f32, at[1] as f32, at[2] as f32);
    b.bool(scale.is_some());
    scale.iter().for_each(|s| b.f32_le(*s as f32));
    b.bool(false); // not turned
    b.bool(false); // no time limit
    b.bool(false); // seen from as far away as the world
    b.bool(color.is_some());
    color.iter().for_each(|c| argb(b, 0xff00_0000 | c));
    b.bool(true);
    b.zz32(dim);
    b.bool(false); // fastened to nobody
}

/// No type: the shape goes.
fn no_shape(b: &mut Vec<u8>, number: u64) {
    b.uvar64(number);
    (0..9).for_each(|_| b.bool(false));
    b.uvar(DATA_NONE);
}

/// The packet for a drawing, of which the client has so many shapes.
fn packet(d: &Drawn, had: u32, dim: i32) -> (u32, Vec<u8>) {
    let has = d.lines.len() as u32 + d.words.is_some() as u32;
    let mut b = Vec::with_capacity(16 + 48 * has.max(had) as usize);
    b.uvar(has.max(had));
    for ([from, to], i) in d.lines.iter().zip(0..) {
        shape(&mut b, number(d.number, i), SHAPE_LINE, *from, None, Some(d.color), dim);
        b.uvar(DATA_LINE);
        b.vec3(to[0] as f32, to[1] as f32, to[2] as f32);
    }
    if let Some((at, words)) = &d.words {
        let text = wrap_lines(&crate::text::for_bedrock(words), WIDE);
        let more = text.matches('\n').count() as f64;
        // They stand on the place, as Java's do (`display::place`).
        let up = JAVA_LINE * (more + 1.0) - ANCHOR_OFFSET - EXTRA_LINE_OFFSET * more;
        // (A colour tints those in the text too.)
        let color = (d.color != 0xff_ffff).then_some(d.color);
        shape(&mut b, number(d.number, has - 1), SHAPE_TEXT, [at[0], at[1] + up, at[2]], Some(JAVA_LINE / BEDROCK_LINE), color, dim);
        b.uvar(DATA_TEXT);
        b.str(&text);
        b.bool(false); // it turns to the camera
        b.bool(true);
        argb(&mut b, DEFAULT_BACKGROUND as u32);
        b.f32_le(0.0); // the client's own line gap
        b.bool(!d.through);
        b.bool(true);
        b.bool(true);
    }
    (has..had).for_each(|i| no_shape(&mut b, number(d.number, i)));
    (has, b)
}

impl Conn {
    pub(super) fn draw(&mut self, news: &News) {
        for number in &news.gone {
            self.no_drawing(*number);
        }
        let dim = self.dim.bedrock_id();
        for d in &news.drawn {
            let had = self.drawings.0.get(&d.number).copied().unwrap_or(0);
            let (has, bytes) = packet(d, had, dim);
            self.send(PRIMITIVE_SHAPES, |b| b.extend_from_slice(&bytes));
            self.drawings.0.insert(d.number, has);
        }
    }

    fn no_drawing(&mut self, drawing: u32) {
        let Some(had) = self.drawings.0.remove(&drawing).filter(|n| *n > 0) else { return };
        self.send(PRIMITIVE_SHAPES, |b| {
            b.uvar(had);
            (0..had).for_each(|i| no_shape(b, number(drawing, i)));
        });
    }

    /// The client goes to another dimension.
    pub(super) fn no_drawings(&mut self) {
        while let Some((&drawing, _)) = self.drawings.0.first_key_value() {
            self.no_drawing(drawing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::dim::Dim;

    #[test]
    fn drawings_in_bedrocks_words() {
        let drawn = |lines: Vec<[Place; 2]>, words| Drawn { number: 3, dim: Dim::Overworld, lines, words, color: 0x11_2233, through: false };
        let (has, b) = packet(&drawn(vec![[[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]], None), 2, 0);
        let mut want: Vec<u8> = Vec::new();
        want.uvar(2);
        want.uvar64(FIRST | 3 << 12);
        want.extend([1, SHAPE_LINE, 1]);
        want.vec3(1.0, 2.0, 3.0);
        want.extend([0, 0, 0, 0, 1]);
        // (gophertunnel's `BEARGB`.)
        want.extend([0x33, 0x22, 0x11, 0xff]);
        want.extend([1, 0, 0, DATA_LINE as u8]);
        want.vec3(4.0, 5.0, 6.0);
        // The one that is over.
        want.uvar64(FIRST | 3 << 12 | 1);
        want.extend([0; 9]);
        want.push(DATA_NONE as u8);
        assert_eq!((has, b), (1, want));

        let (has, b) = packet(&drawn(Vec::new(), Some(([0.0, 64.0, 0.0], "One\nTwo".into()))), 0, 1);
        assert_eq!(has, 1);
        assert!(b.windows(8).any(|w| w == b"\x07One\nTwo"));
    }
}
