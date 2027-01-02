//! What plugins draw into the world for one player (plugin API 0.122, `draw`): lines, arrows, the
//! edges of boxes, circles and words. Here a drawing is taken apart into straight lines, which the
//! connections draw in the way of their edition: a Java client gets a stretched block for each
//! (`java/conn/drawings.rs`), a Bedrock client has lines of its own (`bedrock/conn/drawings.rs`).

use crate::plugin::{Drawing, DrawingShape, Vec3};
use crate::world::dim::Dim;
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::Arc;

/// Longer lines are cut into pieces: a Java client only draws what begins in a chunk it has.
const LONGEST: f64 = 32.0;
/// The most lines one drawing is made of, cut as they are.
pub const MOST_LINES: usize = 2048;
/// How far a drawing may reach from where it is.
const FARTHEST: f64 = 10_000.0;
const LONGEST_TEXT: usize = 1024;

pub type Place = [f64; 3];

/// One drawing, as the connections get it.
#[derive(Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Drawn {
    /// Another one for each name that a plugin draws under.
    pub number: u32,
    pub dim: Dim,
    /// Each from one place to another, none longer than 32 blocks.
    pub lines: Vec<[Place; 2]>,
    /// Words, and the middle of their lower edge.
    pub words: Option<(Place, String)>,
    /// 0xRRGGBB.
    pub color: u32,
    /// It is seen through blocks.
    pub through: bool,
}

/// What a player's client is to draw from now on, and what no longer.
#[derive(Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct News {
    pub drawn: Vec<Arc<Drawn>>,
    pub gone: Vec<u32>,
}

/// One that a player is shown, and the tick when it is over.
pub struct Own {
    pub drawn: Arc<Drawn>,
    pub until: Option<u64>,
}

/// All that plugins have drawn for a player, in whatever dimension.
#[derive(Default)]
pub struct Drawings {
    /// By plugin and the plugin's name for it.
    pub all: BTreeMap<(String, String), Own>,
    /// Counts them, for their numbers.
    pub told: u32,
    /// When the next one is over.
    pub ends: Option<u64>,
}

impl Drawings {
    /// Some have come or gone.
    pub fn look(&mut self) {
        self.ends = self.all.values().filter_map(|o| o.until).min();
    }
}

fn place(v: Vec3) -> Place {
    [v.x, v.y, v.z]
}

/// The points of a circle in the plane of two axes, the first one again at the end. The larger, the
/// more corners it has.
fn circle(middle: Place, radius: f64, [a, b]: [usize; 2]) -> Vec<Place> {
    let corners = ((radius.sqrt() * 16.0) as usize).clamp(12, 96) / 4 * 4;
    let point = |i: usize| {
        let (sin, cos) = (TAU * (i % corners) as f64 / corners as f64).sin_cos();
        let mut p = middle;
        p[a] += cos * radius;
        p[b] += sin * radius;
        p
    };
    (0..=corners).map(point).collect()
}

fn joined(points: &[Place]) -> impl Iterator<Item = [Place; 2]> {
    points.windows(2).map(|w| [w[0], w[1]])
}

fn sub(a: Place, b: Place) -> Place {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn length(v: Place) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// The four lines of an arrow's tip.
fn tip(from: Place, to: Place) -> Vec<[Place; 2]> {
    let way = sub(from, to);
    let long = length(way);
    let back = way.map(|v| v / long);
    // Two directions across it, and across each other.
    let side = if back[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let cross = |a: Place, b: Place| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let first = cross(back, side);
    let first = first.map(|v| v / length(first));
    let second = cross(back, first);
    let size = (long * 0.25).min(0.5);
    let end = |across: Place, s: f64| [0, 1, 2].map(|i| to[i] + back[i] * size + across[i] * s * size * 0.5);
    [end(first, 1.0), end(first, -1.0), end(second, 1.0), end(second, -1.0)].into_iter().map(|p| [to, p]).collect()
}

/// The twelve edges of a box.
fn edges(a: Place, b: Place) -> Vec<[Place; 2]> {
    let corner = |n: usize| [0, 1, 2].map(|i| if n >> i & 1 == 0 { a[i] } else { b[i] });
    let from = |n: usize| (0..3).filter(move |i| n >> i & 1 == 0).map(move |i| [n, n | 1 << i]);
    (0..8).flat_map(from).map(|e| e.map(corner)).collect()
}

/// A drawing in lines. An error says what is wrong with it.
pub fn drawn(d: &Drawing, number: u32, dim: Dim) -> Result<Drawn, String> {
    let at = place(d.at);
    let sound = |p: Place| p.iter().all(|v| v.abs() <= 30_000_000.0) && length(sub(p, at)) <= FARTHEST;
    let other = match &d.shape {
        DrawingShape::Line(to) | DrawingShape::Arrow(to) | DrawingShape::Box(to) => Some(place(*to)),
        _ => None,
    };
    if !sound(at) || other.is_some_and(|p| !sound(p)) {
        return Err(format!("the drawing {:?} is not in the world, or longer than {FARTHEST} blocks", d.name));
    }
    let round = |radius: f32| {
        let radius = radius as f64;
        let fits = radius > 0.0 && radius <= FARTHEST;
        fits.then_some(radius).ok_or_else(|| format!("the drawing {:?} cannot have a radius of {radius}", d.name))
    };
    let mut words = None;
    let whole: Vec<[Place; 2]> = match &d.shape {
        DrawingShape::Line(to) => vec![[at, place(*to)]],
        DrawingShape::Arrow(to) => {
            let to = place(*to);
            let mut all = vec![[at, to]];
            if at != to {
                all.extend(tip(at, to));
            }
            all
        }
        DrawingShape::Box(to) => edges(at, place(*to)),
        DrawingShape::Circle(radius) => joined(&circle(at, round(*radius)?, [0, 2])).collect(),
        DrawingShape::Ball(radius) => {
            let radius = round(*radius)?;
            [[0, 2], [0, 1], [2, 1]].into_iter().flat_map(|plane| joined(&circle(at, radius, plane)).collect::<Vec<_>>()).collect()
        }
        DrawingShape::Text(text) => {
            if text.chars().count() > LONGEST_TEXT {
                return Err(format!("the words of the drawing {:?} are longer than {LONGEST_TEXT} letters", d.name));
            }
            words = Some((at, text.clone()));
            Vec::new()
        }
    };
    let mut lines = Vec::new();
    for [a, b] in whole {
        let way = sub(b, a);
        let pieces = (length(way) / LONGEST).ceil().max(1.0) as usize;
        if lines.len() + pieces > MOST_LINES {
            return Err(format!("the drawing {:?} is too long: it would take more than {MOST_LINES} pieces of {LONGEST} blocks", d.name));
        }
        let point = |i: usize| [0, 1, 2].map(|k| a[k] + way[k] * i as f64 / pieces as f64);
        lines.extend((0..pieces).map(|i| [point(i), point(i + 1)]));
    }
    Ok(Drawn { number, dim, lines, words, color: d.color & 0xff_ffff, through: d.through_blocks })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::Dimension;

    fn made(at: Place, shape: DrawingShape) -> Result<Drawn, String> {
        let at = Vec3 { x: at[0], y: at[1], z: at[2] };
        let d = Drawing { name: "d".into(), dimension: Dimension::Overworld, at, shape, color: 0xff12_3456, through_blocks: false, lasts: None };
        drawn(&d, 1, Dim::Overworld)
    }

    fn v(x: f64, y: f64, z: f64) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn drawings_are_made_of_lines() {
        let line = made([0.0; 3], DrawingShape::Line(v(0.0, 100.0, 0.0))).unwrap();
        assert_eq!((line.lines.len(), line.color), (4, 0x12_3456));
        assert_eq!((line.lines[0][0], line.lines[1], line.lines[3][1]), ([0.0; 3], [[0.0, 25.0, 0.0], [0.0, 50.0, 0.0]], [0.0, 100.0, 0.0]));

        let cube = made([1.0; 3], DrawingShape::Box(v(3.0, 4.0, 5.0))).unwrap().lines;
        assert_eq!(cube.len(), 12);
        assert_eq!(cube.iter().map(|l| length(sub(l[1], l[0]))).sum::<f64>(), 4.0 * (2.0 + 3.0 + 4.0));

        let arrow = made([0.0; 3], DrawingShape::Arrow(v(0.0, -8.0, 0.0))).unwrap().lines;
        assert_eq!(arrow.len(), 5);
        assert!(
            arrow[1..].iter().all(|l| l[0] == [0.0, -8.0, 0.0] && (l[1][1] + 7.5).abs() < 1e-9 && (l[1][0].hypot(l[1][2]) - 0.25).abs() < 1e-9),
            "{arrow:?}"
        );
        // (One that goes nowhere has no tip.)
        assert_eq!(made([0.0; 3], DrawingShape::Arrow(v(0.0, 0.0, 0.0))).unwrap().lines.len(), 1);

        let round = made([0.5, 64.0, 0.5], DrawingShape::Circle(4.0)).unwrap().lines;
        assert!(round.len() == 32 && round[0][0] == round[31][1]);
        assert!(round.iter().flatten().all(|p| p[1] == 64.0 && ((p[0] - 0.5).hypot(p[2] - 0.5) - 4.0).abs() < 1e-9));
        assert_eq!(made([0.0; 3], DrawingShape::Ball(4.0)).unwrap().lines.len(), 96);
        assert_eq!(made([0.0; 3], DrawingShape::Text("§aHere".into())).unwrap().words, Some(([0.0; 3], "§aHere".into())));
    }

    #[test]
    fn what_cannot_be_drawn_is_refused() {
        for shape in [
            DrawingShape::Line(v(f64::NAN, 0.0, 0.0)),
            DrawingShape::Line(v(0.0, f64::INFINITY, 0.0)),
            DrawingShape::Line(v(20_000.0, 0.0, 0.0)),
            DrawingShape::Circle(0.0),
            DrawingShape::Circle(-1.0),
            DrawingShape::Ball(f32::NAN),
            DrawingShape::Ball(1e9),
            DrawingShape::Text("x".repeat(1025)),
        ] {
            assert!(made([0.0; 3], shape.clone()).is_err(), "{shape:?}");
        }
        assert!(made([f64::NAN; 3], DrawingShape::Circle(1.0)).is_err());
        assert!(made([31e6, 0.0, 0.0], DrawingShape::Circle(1.0)).is_err());
        // Eight of its twelve edges are 7,000 blocks long, in 219 pieces each.
        assert!(made([0.0; 3], DrawingShape::Box(v(7000.0, 10.0, 7000.0))).unwrap().lines.len() == 8 * 219 + 4);
    }
}
