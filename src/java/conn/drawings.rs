//! What plugins draw into the world for this Java player (plugin API 0.122, `game/drawing.rs`).
//!
//! The game has no lines that a server could draw. It has blocks that can be stretched and turned
//! as one likes (block displays): each line is one, a beam a sixteenth of a block thick, lit as if
//! it shone. It takes the colour of the full block that comes closest to the one it is to have. One
//! that is to be seen through blocks gets the outline of glowing things besides, in just that
//! colour. When a line comes to lie elsewhere, its beam moves there.
//!
//! The client draws no entity in a section of the world that it has not looked at itself, such as
//! one deep in the ground, but for those outside of the heights where blocks can be. So the
//! entities stand above the world, and what they show lies as far below them as it has to.
//!
//! Checked against the code of the 26.4.1 client (`LevelExtractor.isEntityVisible`,
//! `Display.updateCulling`, `Display.tick`).

use super::Play;
use super::sparks::{BRIGHT, CENTER, put_byte, put_floats, put_int};
use crate::data::blocks::registry;
use crate::game::drawing::{Drawn, News, Place, length};
use crate::game::mob::types_gen::{id, meta, ser};
use crate::java::packets::{JavaPut, cb};
use crate::net::buf::Put;
use crate::text::Text;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

/// The numbers of these entities: before those of `apart`.
const FIRST: i32 = i32::MIN / 4 * 3;
const NUMBERS: i32 = 1 << 28;
/// How thick a beam is.
const THICK: f64 = 1.0 / 16.0;
/// How far away one is drawn, in 64 blocks: from anywhere.
const FAR: f32 = 64.0;
/// In so many ticks what moves is where it is to be.
const MOVES: i32 = 2;
/// How far to the side of its entity a beam may lie before it gets another one.
const NEAR: f64 = 32.0;
/// `Entity.FLAG_GLOWING`, `TextDisplay.FLAG_SEE_THROUGH`.
const GLOWS: u8 = 1 << 6;
const SEE_THROUGH: u8 = 2;

/// Blocks that have the same colour all over, or nearly, and which.
#[rustfmt::skip]
const COLORS: [(&str, u32); 61] = [
    ("white_concrete", 0xCFD5D6), ("white_wool", 0xEAECED), ("white_terracotta", 0xD2B2A1), ("snow_block", 0xF9FEFE),
    ("orange_concrete", 0xE06101), ("orange_wool", 0xF17614), ("orange_terracotta", 0xA25426), ("orange_concrete_powder", 0xE38420),
    ("magenta_concrete", 0xA9309F), ("magenta_wool", 0xBE45B4), ("magenta_terracotta", 0x96586D), ("light_blue_concrete", 0x2489C7),
    ("light_blue_wool", 0x3AAFD9), ("light_blue_terracotta", 0x716D8A), ("light_blue_concrete_powder", 0x4AB5D5), ("yellow_concrete", 0xF1AF15),
    ("yellow_wool", 0xF9C628), ("yellow_terracotta", 0xBA8523), ("lime_concrete", 0x5EA918), ("lime_wool", 0x70B91A),
    ("lime_terracotta", 0x687635), ("lime_concrete_powder", 0x7DBD2A), ("pink_concrete", 0xD6658F), ("pink_wool", 0xEE8DAC),
    ("pink_terracotta", 0xA24E4F), ("gray_concrete", 0x373A3E), ("gray_terracotta", 0x3A2A24), ("gray_concrete_powder", 0x4D5155),
    ("light_gray_concrete", 0x7D7D73), ("light_gray_wool", 0x8E8E87), ("light_gray_terracotta", 0x876B62), ("light_gray_concrete_powder", 0x9B9B94),
    ("cyan_concrete", 0x157788), ("cyan_wool", 0x158A91), ("cyan_terracotta", 0x575B5B), ("cyan_concrete_powder", 0x25949D),
    ("purple_concrete", 0x64209C), ("purple_wool", 0x7A2AAD), ("purple_terracotta", 0x764656), ("blue_concrete", 0x2D2F8F),
    ("blue_wool", 0x35399D), ("blue_terracotta", 0x4A3C5B), ("blue_concrete_powder", 0x4649A7), ("brown_concrete", 0x603C20),
    ("brown_wool", 0x724829), ("brown_terracotta", 0x4D3324), ("brown_concrete_powder", 0x7E5536), ("green_concrete", 0x495B24),
    ("green_wool", 0x556E1C), ("green_terracotta", 0x4C532A), ("red_concrete", 0x8E2121), ("red_wool", 0xA12723),
    ("red_terracotta", 0x8F3D2F), ("redstone_block", 0xB01905), ("black_concrete", 0x080A0F), ("terracotta", 0x985E44),
    ("lapis_block", 0x1F438C), ("emerald_block", 0x2ACB58), ("diamond_block", 0x62EDE4), ("gold_block", 0xF6D03E),
    ("oxidized_copper", 0x52A385),
];

/// The block that comes closest to a colour.
fn closest(color: u32) -> u16 {
    static STATES: OnceLock<Vec<(u16, u32)>> = OnceLock::new();
    let states = STATES.get_or_init(|| {
        let state = |name: &str| registry().block(name).map(|b| b.default);
        COLORS.iter().filter_map(|&(name, color)| Some((state(name)?, color))).collect()
    });
    // How different two colours look: green counts most, and red and blue as the light in them is
    // warm or cold ("redmean").
    let apart = |other: u32| {
        let part = |c: u32, by: u32| (c >> by & 255) as i64;
        let [r, g, b] = [16, 8, 0].map(|by| part(color, by) - part(other, by));
        let red = (part(color, 16) + part(other, 16)) / 2;
        (512 + red) * r * r + 1024 * g * g + (767 - red) * b * b
    };
    states.iter().min_by_key(|(_, other)| apart(*other)).map_or(0, |(state, _)| *state)
}

/// How a block's cube becomes a beam: turned (`x, y, z, w`), stretched to a length, and moved so
/// that its corner comes to lie there.
#[derive(Debug, PartialEq)]
struct Beam {
    turn: [f32; 4],
    long: f64,
    corner: Place,
}

fn beam([from, to]: [Place; 2]) -> Beam {
    let way = [0, 1, 2].map(|i| to[i] - from[i]);
    let long = length(way);
    let [x, y, z] = if long > 0.0 { way.map(|v| v / long) } else { [0.0, 0.0, 1.0] };
    // The shortest turn from south (+z) to there.
    let turn = if z < -0.999_999 {
        [0.0, 1.0, 0.0, 0.0]
    } else {
        let w = (2.0 * (1.0 + z)).sqrt();
        [-y / w, x / w, 0.0, w / 2.0]
    };
    // Where that takes the cube's corner, which is half a beam off its middle to each side, and
    // before its beginning (so that two that meet at a corner fill it).
    let [a, b, _, w] = turn;
    let h = -THICK / 2.0;
    // v + 2w(q × v) + 2q × (q × v), for v = (h, h, h) and q = (a, b, 0).
    let cross = [b * h, -a * h, a * h - b * h];
    let again = [b * cross[2], -a * cross[2], a * cross[1] - b * cross[0]];
    let corner = [0, 1, 2].map(|i| from[i] + h + 2.0 * w * cross[i] + 2.0 * again[i]);
    Beam { turn: turn.map(|v| v as f32), long: long + THICK, corner }
}

/// The entity for a line or for words, and where it stands.
struct Thing {
    id: i32,
    stands: Place,
}

/// What a client has been told to draw, by its number.
#[derive(Default)]
pub(super) struct Drawings {
    all: BTreeMap<u32, (Arc<Drawn>, Vec<Thing>)>,
    told: i32,
}

impl Drawings {
    /// All entities, for a client that is to forget them.
    pub(super) fn ids(&self) -> impl Iterator<Item = i32> + '_ {
        self.all.values().flat_map(|(_, things)| things.iter().map(|t| t.id))
    }

    /// The client is in another dimension and has forgotten them all.
    pub(super) fn clear(&mut self) {
        self.all.clear();
    }
}

impl Play {
    pub(super) fn draw(&mut self, news: &News) {
        let mut gone: Vec<i32> = Vec::new();
        for number in &news.gone {
            gone.extend(self.drawings.all.remove(number).iter().flat_map(|(_, things)| things.iter().map(|t| t.id)));
        }
        for new in &news.drawn {
            let (was, mut old) = self.drawings.all.remove(&new.number).map_or((None, Vec::new()), |(was, things)| (Some(was), things));
            // (Words are shown by another kind of entity.)
            if was.as_ref().is_some_and(|w| w.words.is_some() != new.words.is_some()) {
                gone.extend(old.drain(..).map(|t| t.id));
            }
            let same = was.as_ref().filter(|w| (w.color, w.through) == (new.color, new.through));
            let mut old = old.into_iter();
            let mut things = Vec::with_capacity(new.lines.len().max(1));
            if new.words.is_some() {
                things.push(self.draw_words(new, old.next()));
            }
            let block = if new.lines.is_empty() { 0 } else { closest(new.color) };
            for (i, line) in new.lines.iter().enumerate() {
                let thing = old.next();
                match thing {
                    Some(t) if same.is_some_and(|w| w.lines.get(i) == Some(line)) => things.push(t),
                    Some(t) if (line[0][0] - t.stands[0]).hypot(line[0][2] - t.stands[2]) <= NEAR => {
                        self.draw_beam(t.id, t.stands, *line, block, new, true);
                        things.push(t);
                    }
                    thing => {
                        gone.extend(thing.map(|t| t.id));
                        let stands = [line[0][0], self.dim.max_y() as f64 + 8.0, line[0][2]];
                        let id = self.drawing_stands(id::BLOCK_DISPLAY, stands);
                        self.draw_beam(id, stands, *line, block, new, false);
                        things.push(Thing { id, stands });
                    }
                }
            }
            gone.extend(old.map(|t| t.id));
            self.drawings.all.insert(new.number, (new.clone(), things));
        }
        if !gone.is_empty() {
            self.c.send(cb::REMOVE_ENTITIES, |b| {
                b.var(gone.len() as i32);
                gone.iter().for_each(|id| b.var(*id));
            });
        }
    }

    /// A new entity.
    fn drawing_stands(&mut self, kind: u16, at: Place) -> i32 {
        let id = FIRST + self.drawings.told;
        self.drawings.told = (self.drawings.told + 1) % NUMBERS;
        self.c.send(cb::ADD_ENTITY, |b| {
            b.var(id);
            b.uuid(&Uuid::new_v4());
            b.var(crate::java::mobs::entity_type(kind));
            at.iter().for_each(|v| b.f64_be(*v));
            b.u8(0); // velocity (LpVec3 zero)
            b.bytes(&[0; 3]); // angles
            b.var(0);
        });
        id
    }

    fn draw_beam(&mut self, id: i32, stands: Place, line: [Place; 2], block: u16, of: &Drawn, moves: bool) {
        let beam = beam(line);
        self.c.send(cb::SET_ENTITY_DATA, |b| {
            b.var(id);
            if moves {
                put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, 0);
                put_int(b, meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, MOVES);
            }
            put_floats(b, meta::DISPLAY_TRANSLATION, ser::VECTOR3, &[0, 1, 2].map(|i| (beam.corner[i] - stands[i]) as f32));
            put_floats(b, meta::DISPLAY_SCALE, ser::VECTOR3, &[THICK as f32, THICK as f32, beam.long as f32]);
            put_floats(b, meta::DISPLAY_LEFT_ROTATION, ser::QUATERNION, &beam.turn);
            put_int(b, meta::DISPLAY_BRIGHTNESS_OVERRIDE, BRIGHT);
            put_floats(b, meta::DISPLAY_VIEW_RANGE, ser::FLOAT, &[FAR]);
            b.u8(meta::BLOCK_DISPLAY_BLOCK_STATE);
            b.var(ser::BLOCK_STATE);
            b.var(block as i32);
            put_byte(b, meta::ENTITY_SHARED_FLAGS, if of.through { GLOWS } else { 0 });
            put_int(b, meta::DISPLAY_GLOW_COLOR_OVERRIDE, of.color as i32);
            b.u8(0xff);
        });
    }

    /// Words turn to whoever looks around the place where their entity stands: that is where they are.
    fn draw_words(&mut self, of: &Drawn, old: Option<Thing>) -> Thing {
        let (at, words) = of.words.as_ref().map_or(([0.0; 3], ""), |(at, words)| (*at, words));
        let id = old.map(|t| t.id).unwrap_or_else(|| self.drawing_stands(id::TEXT_DISPLAY, at));
        self.c.send(cb::SET_ENTITY_DATA, |b| {
            b.var(id);
            put_int(b, meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, MOVES);
            put_byte(b, meta::DISPLAY_BILLBOARD_RENDER_CONSTRAINTS, CENTER);
            put_int(b, meta::DISPLAY_BRIGHTNESS_OVERRIDE, BRIGHT);
            put_floats(b, meta::DISPLAY_VIEW_RANGE, ser::FLOAT, &[FAR]);
            b.u8(meta::TEXT_DISPLAY_TEXT);
            b.var(ser::COMPONENT);
            Text::plain(words).color(&format!("#{:06x}", of.color)).write_java(b);
            put_byte(b, meta::TEXT_DISPLAY_STYLE_FLAGS, if of.through { SEE_THROUGH } else { 0 });
            b.u8(0xff);
        });
        self.c.send(cb::ENTITY_POSITION_SYNC, |b| {
            b.var(id);
            b.var(0); // PositionPath::Linear
            at.iter().for_each(|v| b.f64_be(*v));
            (0..3).for_each(|_| b.f32_be(0.0));
            b.bool(false); // not on the ground
        });
        Thing { id, stands: at }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a point of the block's cube comes to lie.
    fn lies(b: &Beam, cube: Place) -> Place {
        let v = [cube[0] * THICK, cube[1] * THICK, cube[2] * b.long];
        let [x, y, z, w] = b.turn.map(|v| v as f64);
        let cross = |a: Place, b: Place| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let c = cross([x, y, z], v);
        let d = cross([x, y, z], c);
        [0, 1, 2].map(|i| b.corner[i] + v[i] + 2.0 * w * c[i] + 2.0 * d[i])
    }

    #[test]
    fn beams_lie_along_their_lines() {
        let near = |a: Place, b: Place| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5);
        for to in [[5.0, 0.0, 0.0], [-5.0, 0.0, 0.0], [0.0, 7.0, 0.0], [0.0, -7.0, 0.0], [0.0, 0.0, 3.0], [0.0, 0.0, -3.0], [1.0, 2.0, -3.0], [-4.0, 1.0, 0.01]]
        {
            let from = [10.0, 64.0, -20.0];
            let end = [0, 1, 2].map(|i| from[i] + to[i]);
            let b = beam([from, end]);
            let long = length(to);
            assert!((b.long - long - THICK).abs() < 1e-9 && (b.turn.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-6);
            // Its middle goes from half its thickness before the one end to as much behind the other.
            let half = THICK / 2.0 / b.long;
            assert!(near(lies(&b, [0.5, 0.5, half]), from) && near(lies(&b, [0.5, 0.5, 1.0 - half]), end), "{to:?}: {b:?}");
        }
        // A line without a length is a dot.
        assert_eq!(beam([[1.0; 3]; 2]), Beam { turn: [0.0, 0.0, 0.0, 1.0], long: THICK, corner: [1.0 - THICK / 2.0; 3] });
    }

    #[test]
    fn each_colour_has_a_block() {
        let name = |color: u32| registry().block_of(closest(color)).name.to_string();
        assert!(COLORS.iter().all(|&(block, color)| name(color).trim_start_matches("minecraft:") == block));
        assert_eq!(
            [0xffffff, 0xff0000, 0x000000, 0x00ff00, 0x55ffff].map(|c| name(c).trim_start_matches("minecraft:").to_string()),
            ["snow_block", "redstone_block", "black_concrete", "emerald_block", "diamond_block"]
        );
    }
}
