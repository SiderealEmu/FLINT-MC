//! The looks of a block that takes several places (plugin API 0.105; `data::places` tells what
//! such a block is to the game).
//!
//! Java draws all of its model in its first place: a model there may reach a whole block past its
//! own on every side, and the other places are barriers. Bedrock leaves out geometry that is wider
//! than 30 sixteenths of a block, so there each place draws what is in it: `split` cuts the model's
//! boxes along the blocks' edges.
//!
//! Its item is a picture, since a model of that size does not fit in a slot: the plugin's own, or
//! one that Flint draws from the model, seen as the game shows blocks in slots (`icon`).

use super::models::{Element, Face, FaceTex, Model, block_problem};
use crate::skin::image::Image;

/// The boxes of a model by the place they are in: the first one, then each of the others, told from
/// that place's own corner. A box that goes through several is cut at their edges; one that is
/// turned is drawn whole from where its middle is. What reaches past all of them belongs to the
/// nearest.
pub fn split(elements: &[Element], others: &[[i8; 3]]) -> Vec<Vec<Element>> {
    let cells: Vec<[i32; 3]> = std::iter::once([0; 3]).chain(others.iter().map(|p| p.map(i32::from))).collect();
    let mut parts = vec![Vec::new(); cells.len()];
    for piece in elements.iter().flat_map(|e| if e.rotation.is_some() { vec![e.clone()] } else { cut(e) }) {
        let middle: [f32; 3] = std::array::from_fn(|i| (piece.from[i] + piece.to[i]) / 2.0);
        // (Of two that are as near the first one.)
        let away = |cell: &[i32; 3]| -> f32 { (0..3).map(|i| (middle[i] - 8.0 - 16.0 * cell[i] as f32).abs().max(8.0).powi(2)).sum() };
        let at = (0..cells.len()).min_by(|&a, &b| away(&cells[a]).total_cmp(&away(&cells[b]))).unwrap_or(0);
        let told = |p: [f32; 3]| std::array::from_fn(|i| p[i] - 16.0 * cells[at][i] as f32);
        parts[at].push(Element {
            from: told(piece.from),
            to: told(piece.to),
            rotation: piece.rotation.map(|(axis, angle, o)| (axis, angle, told(o))),
            ..piece
        });
    }
    parts
}

/// A box in as many as there are blocks it reaches into. The faces where it is cut are not drawn.
fn cut(e: &Element) -> Vec<Element> {
    let mut out = vec![e.clone()];
    for axis in 0..3 {
        for edge in [0.0, 16.0] {
            out = out.into_iter().flat_map(|e| if e.from[axis] < edge && edge < e.to[axis] { halves(&e, axis, edge).to_vec() } else { vec![e] }).collect();
        }
    }
    out
}

/// A box that says of some faces (`plain`) no more than which picture is on them: each block of
/// the model's space shows the whole picture there, so one that is larger than a block, or lies
/// past the first, is cut into those it goes through. (Java would take what lies next to the picture
/// in its atlas.)
pub fn tiled(e: Element, plain: &[Face]) -> Vec<Element> {
    let inside = |uv: &[f32; 4]| uv.iter().all(|c| (0.0..=16.0).contains(c));
    if e.faces.iter().all(|(face, tex)| !plain.contains(face) || inside(&tex.uv)) {
        return vec![e];
    }
    // (One that is turned stays whole.)
    let mut pieces = if e.rotation.is_some() { vec![e] } else { cut(&e) };
    for piece in &mut pieces {
        let cell: [f32; 3] = std::array::from_fn(|i| ((piece.from[i] + piece.to[i]) / 32.0).floor() * 16.0);
        let told = |p: [f32; 3]| std::array::from_fn(|i| p[i] - cell[i]);
        let (from, to) = (told(piece.from), told(piece.to));
        for (face, tex) in piece.faces.iter_mut().filter(|(face, _)| plain.contains(face)) {
            tex.uv = face.default_uv(from, to).map(|c| c.clamp(0.0, 16.0));
        }
    }
    pieces
}

/// A box in two, cut across an axis.
fn halves(e: &Element, axis: usize, at: f32) -> [Element; 2] {
    let (mut low, mut high) = (e.clone(), e.clone());
    (low.to[axis], high.from[axis]) = (at, at);
    let share = (at - e.from[axis]) / (e.to[axis] - e.from[axis]);
    let ends = [[Face::West, Face::East], [Face::Down, Face::Up], [Face::North, Face::South]][axis];
    low.faces.retain(|(face, _)| *face != ends[1]);
    high.faces.retain(|(face, _)| *face != ends[0]);
    for (half, from, to) in [(&mut low, 0.0, share), (&mut high, share, 1.0)] {
        for (face, tex) in &mut half.faces {
            let across = lies(*face);
            // (How far along the picture that part is, which may run the other way.)
            let along = |back: bool| if back { [1.0 - to, 1.0 - from] } else { [from, to] };
            match across {
                [(a, back), _] if a == axis => *tex = shown(tex, along(back), [0.0, 1.0]),
                [_, (a, back)] if a == axis => *tex = shown(tex, [0.0, 1.0], along(back)),
                _ => {}
            }
        }
    }
    [low, high]
}

/// Which axes a picture goes along on a face, first to its right and then down, and whether it
/// runs against each.
pub(super) fn lies(face: Face) -> [(usize, bool); 2] {
    match face {
        Face::North => [(0, true), (1, true)],
        Face::South => [(0, false), (1, true)],
        Face::West => [(2, false), (1, true)],
        Face::East => [(2, true), (1, true)],
        Face::Up => [(0, false), (2, false)],
        Face::Down => [(0, false), (2, true)],
    }
}

/// The part of a face's picture that shows on a part of the face, from left to right and from top
/// to bottom (0 to 1 each).
fn shown(tex: &FaceTex, [left, right]: [f32; 2], [top, bottom]: [f32; 2]) -> FaceTex {
    let [u1, v1, u2, v2] = tex.uv;
    // (As the picture lies before it is turned.)
    let ([a1, a2], [b1, b2]) = match tex.rotation {
        90 => ([top, bottom], [1.0 - right, 1.0 - left]),
        180 => ([1.0 - right, 1.0 - left], [1.0 - bottom, 1.0 - top]),
        270 => ([1.0 - bottom, 1.0 - top], [left, right]),
        _ => ([left, right], [top, bottom]),
    };
    let (u, v) = (|a: f32| u1 + (u2 - u1) * a, |b: f32| v1 + (v2 - v1) * b);
    FaceTex { uv: [u(a1), v(b1), u(a2), v(b2)], ..tex.clone() }
}

/// Why a block cannot be drawn with these boxes over these places, if it cannot.
pub fn problem(elements: &[Element], others: &[[i8; 3]]) -> Option<String> {
    let parts = split(elements, others);
    let why = |(i, part): (usize, &Vec<Element>)| {
        let [x, y, z] = i.checked_sub(1).map_or([0; 3], |i| others[i]);
        (!part.is_empty()).then(|| block_problem(part))?.map(|why| format!("of what is drawn in its place {x} {y} {z}, {why}"))
    };
    parts.iter().enumerate().find_map(why)
}

/// How wide and high a picture that is drawn of a model is, and how many times as fine it is drawn
/// first.
const SIDE: u32 = 64;
const FINER: u32 = 4;
/// How much of the picture the model fills one way.
const FILLS: f32 = 0.96;

/// A face as it is seen: where its picture's upper left corner is, and how far it goes from there
/// to the right and down. (To the right, up, and towards who looks.)
pub(super) struct Seen<'a> {
    pub corner: [f32; 3],
    pub right: [f32; 3],
    pub down: [f32; 3],
    pub shade: f32,
    pub tex: &'a FaceTex,
}

impl Seen<'_> {
    fn corners(&self) -> [[f32; 3]; 4] {
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(s, t)| std::array::from_fn(|i| self.corner[i] + self.right[i] * s + self.down[i] * t))
    }
}

/// A picture of a model, seen as the game shows blocks in slots: its front to the right, its left
/// side to the left, from a little above.
pub fn icon(m: &Model) -> Vec<u8> {
    let pictures: Vec<Image> = m.textures.iter().map(|png| Image::decode_png(png).unwrap_or_else(|_| Image::new(1, 1))).collect();
    let faces: Vec<Seen> = m.elements.iter().flat_map(|e| e.faces.iter().map(move |(face, tex)| see(e, *face, tex))).collect();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in faces.iter().flat_map(Seen::corners) {
        for i in 0..2 {
            (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
        }
    }
    let wide = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0);
    drawn(faces, &pictures, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], wide / FILLS)
}

/// The picture of what is seen round `middle`, so far to each side that it is `wide`.
pub(super) fn drawn(mut faces: Vec<Seen>, pictures: &[Image], middle: [f32; 2], wide: f32) -> Vec<u8> {
    let n = SIDE * FINER;
    let scale = n as f32 / wide;
    // From a point of the picture to one of the model's, as it is seen.
    let point = |i: u32, flip: f32, middle: f32| (i as f32 + 0.5 - n as f32 / 2.0) * flip / scale + middle;
    // The nearest last: what shows through is drawn over what is behind it.
    let depth = |f: &Seen| f.corners().iter().map(|p| p[2]).sum::<f32>();
    faces.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
    let mut colour = vec![[0.0f32; 4]; (n * n) as usize];
    let mut near = vec![f32::MIN; (n * n) as usize];
    for f in &faces {
        let ([rx, ry, rz], [dx, dy, dz]) = (f.right, f.down);
        // (From behind nothing is seen of a face. Down goes down, so this is against the clock.)
        let turn = rx * dy - ry * dx;
        if turn >= -1.0e-6 {
            continue;
        }
        let picture = &pictures[f.tex.key];
        let [u1, v1, u2, v2] = f.tex.uv;
        // (Only as much of the picture as the face covers, and a pixel round it.)
        let covers = |i: usize, flip: f32| {
            let at = f.corners().map(|c| (c[i] - middle[i]) * flip * scale + n as f32 / 2.0);
            let (lo, hi) = at.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            (lo - 1.0).clamp(0.0, n as f32) as u32..(hi + 2.0).clamp(0.0, n as f32) as u32
        };
        for y in covers(1, -1.0) {
            for x in covers(0, 1.0) {
                let (px, py) = (point(x, 1.0, middle[0]) - f.corner[0], point(y, -1.0, middle[1]) - f.corner[1]);
                let (s, t) = ((px * dy - py * dx) / turn, (rx * py - ry * px) / turn);
                if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
                    continue;
                }
                let at = (y * n + x) as usize;
                let z = f.corner[2] + rz * s + dz * t;
                if z < near[at] {
                    continue;
                }
                let (a, b) = match f.tex.rotation {
                    90 => (t, 1.0 - s),
                    180 => (1.0 - s, 1.0 - t),
                    270 => (1.0 - t, s),
                    _ => (s, t),
                };
                let texel = |from: f32, to: f32, by: f32, side: u32| (((from + (to - from) * by) / 16.0 * side as f32) as i32).clamp(0, side as i32 - 1) as u32;
                let [r, g, b, alpha] = picture.get(texel(u1, u2, a, picture.w), texel(v1, v2, b, picture.h)).map(|v| v as f32 / 255.0);
                if alpha < 0.1 {
                    continue;
                }
                if alpha > 0.98 {
                    near[at] = z;
                }
                let over = &mut colour[at];
                for (have, new) in over.iter_mut().zip([r * f.shade * alpha, g * f.shade * alpha, b * f.shade * alpha, alpha]) {
                    *have = new + *have * (1.0 - alpha);
                }
            }
        }
    }
    let mut out = Image::new(SIDE, SIDE);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let mut sum = [0.0f32; 4];
            for i in 0..FINER * FINER {
                let from = colour[((y * FINER + i / FINER) * n + x * FINER + i % FINER) as usize];
                (0..4).for_each(|k| sum[k] += from[k]);
            }
            let [r, g, b, alpha] = sum;
            if alpha > 0.0 {
                let of = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                out.set(x, y, [of(r / alpha), of(g / alpha), of(b / alpha), of(alpha / (FINER * FINER) as f32)]);
            }
        }
    }
    out.encode_png()
}

/// How a face of a box is seen: `block/block`'s turn for slots, 225 degrees about the vertical and
/// then 30 about the horizontal.
fn see<'a>(e: &Element, face: Face, tex: &'a FaceTex) -> Seen<'a> {
    let [(across, back), (along, up)] = lies(face);
    let through = 3 - across - along;
    let far = matches!(face, Face::Up | Face::South | Face::East);
    let mut corner = [0.0; 3];
    corner[through] = if far { e.to[through] } else { e.from[through] };
    corner[across] = if back { e.to[across] } else { e.from[across] };
    corner[along] = if up { e.to[along] } else { e.from[along] };
    let (mut right, mut down, mut out) = ([0.0; 3], [0.0; 3], [0.0; 3]);
    right[across] = (e.to[across] - e.from[across]) * if back { -1.0 } else { 1.0 };
    down[along] = (e.to[along] - e.from[along]) * if up { -1.0 } else { 1.0 };
    out[through] = if far { 1.0 } else { -1.0 };
    if let Some((axis, angle, o)) = e.rotation {
        let (sin, cos) = angle.to_radians().sin_cos();
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let turned = |v: [f32; 3]| {
            let mut to = v;
            (to[a], to[b]) = (v[a] * cos - v[b] * sin, v[a] * sin + v[b] * cos);
            to
        };
        let from_there = turned(std::array::from_fn(|i| corner[i] - o[i]));
        corner = std::array::from_fn(|i| from_there[i] + o[i]);
        (right, down, out) = (turned(right), turned(down), turned(out));
    }
    let [x, y, z] = out.map(|v| v * v);
    let shade = x * 0.6 + z * 0.8 + y * if out[1] > 0.0 { 1.0 } else { 0.5 };
    let from_the_middle = corner.map(|v| v - 8.0);
    Seen { corner: in_a_slot(from_the_middle), right: in_a_slot(right), down: in_a_slot(down), shade, tex }
}

fn in_a_slot([x, y, z]: [f32; 3]) -> [f32; 3] {
    let (sin, cos) = 225f32.to_radians().sin_cos();
    let (x, z) = (x * cos + z * sin, z * cos - x * sin);
    let (sin, cos) = 30f32.to_radians().sin_cos();
    [x, y * cos - z * sin, y * sin + z * cos]
}

#[cfg(test)]
mod tests {
    use super::super::models::box_elements;
    use super::*;

    /// Boxes are cut where one block ends, with their pictures, and put together they are the
    /// whole again.
    #[test]
    fn a_model_is_cut_along_the_blocks_edges() {
        // Two blocks long, a little past both.
        let long = box_elements([-2.0, 0.0, 4.0], [32.0, 8.0, 12.0]);
        let parts = split(&long, &[[1, 0, 0]]);
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1], "what is past the first is its own");
        let first: Vec<_> = parts[0].iter().map(|e| (e.from, e.to)).collect();
        assert_eq!(first, [([-2.0, 0.0, 4.0], [0.0, 8.0, 12.0]), ([0.0, 0.0, 4.0], [16.0, 8.0, 12.0])]);
        assert_eq!((parts[1][0].from, parts[1][0].to), ([0.0, 0.0, 4.0], [16.0, 8.0, 12.0]));
        let faces = |e: &Element| e.faces.iter().map(|(f, _)| *f).collect::<Vec<_>>();
        assert!(!faces(&parts[0][1]).contains(&Face::East) && !faces(&parts[1][0]).contains(&Face::West), "nothing is drawn inside");
        assert!(faces(&parts[1][0]).contains(&Face::East));
        // The picture goes on over the cut.
        let uv = |e: &Element, face: Face| e.faces.iter().find(|(f, _)| *f == face).unwrap().1.uv;
        let whole = [uv(&long[0], Face::South), uv(&long[0], Face::North)];
        let [pieces, there] = [Face::South, Face::North].map(|f| [uv(&parts[0][0], f), uv(&parts[0][1], f), uv(&parts[1][0], f)]).map(|p| (p[0], p));
        assert_eq!((pieces.0[0], pieces.1[2][2]), (whole[0][0], whole[0][2]));
        assert!((pieces.1[0][2] - pieces.1[1][0]).abs() < 1.0e-4 && (pieces.1[1][2] - pieces.1[2][0]).abs() < 1.0e-4);
        // (From the north it runs the other way.)
        assert!((there.1[0][0] - there.1[1][2]).abs() < 1.0e-4 && (there.1[1][0] - there.1[2][2]).abs() < 1.0e-4);
        assert_eq!((there.1[2][0], there.1[0][2]), (whole[1][0], whole[1][2]));
    }

    /// Of a picture that is turned the right part is shown.
    #[test]
    fn a_picture_shows_again_in_every_block() {
        let one = |from, to| box_elements(from, to).swap_remove(0);
        let all = [Face::Down, Face::Up, Face::North, Face::South, Face::West, Face::East];
        // Within its block nothing changes.
        let small = one([2.0, 0.0, 2.0], [14.0, 8.0, 14.0]);
        assert_eq!(tiled(small.clone(), &all), [small]);
        // A table top two blocks long, high over the ground, that lies partly before its place.
        let long = one([-4.0, 20.0, 0.0], [20.0, 24.0, 16.0]);
        let of = |e: &Element, face| e.faces.iter().find(|(f, _)| *f == face).map(|(_, tex)| tex.uv);
        let pieces = tiled(long.clone(), &all);
        assert_eq!(pieces.iter().map(|e| (e.from[0], e.to[0])).collect::<Vec<_>>(), [(-4.0, 0.0), (0.0, 16.0), (16.0, 20.0)]);
        assert_eq!(
            pieces.iter().map(|e| of(e, Face::Up)).collect::<Vec<_>>(),
            [[12.0, 0.0, 16.0, 16.0], [0.0, 0.0, 16.0, 16.0], [0.0, 0.0, 4.0, 16.0]].map(Some)
        );
        assert_eq!(of(&pieces[1], Face::South), Some([0.0, 8.0, 16.0, 12.0]));
        assert_eq!((of(&pieces[0], Face::East), of(&pieces[2], Face::East)), (None, Some([0.0, 8.0, 16.0, 12.0])));
        // A face that says which part of the picture it shows is cut, and shows that all the same.
        let mut told = long;
        let up = told.faces.iter_mut().find(|(f, _)| *f == Face::Up).unwrap();
        up.1.uv = [0.0, 0.0, 12.0, 8.0];
        let rest: Vec<Face> = all.into_iter().filter(|f| *f != Face::Up).collect();
        let pieces = tiled(told, &rest);
        assert_eq!(pieces.iter().map(|e| of(e, Face::Up)).collect::<Vec<_>>(), [[0.0, 0.0, 2.0, 8.0], [2.0, 0.0, 10.0, 8.0], [10.0, 0.0, 12.0, 8.0]].map(Some));
    }

    #[test]
    fn a_turned_picture_is_cut_as_it_lies() {
        let tex = |rotation| FaceTex { key: 0, uv: [0.0, 0.0, 16.0, 8.0], rotation };
        let left = |rotation| shown(&tex(rotation), [0.0, 0.25], [0.0, 1.0]).uv;
        assert_eq!(left(0), [0.0, 0.0, 4.0, 8.0]);
        // Turned to the right, what was at its foot is on the left.
        assert_eq!(left(90), [0.0, 6.0, 16.0, 8.0]);
        assert_eq!(left(180), [12.0, 0.0, 16.0, 8.0]);
        assert_eq!(left(270), [0.0, 0.0, 16.0, 2.0]);
    }

    /// What Bedrock would not draw is found, place by place.
    #[test]
    fn a_model_too_large_for_its_places_is_refused() {
        let wardrobe = box_elements([0.0, 0.0, 0.0], [32.0, 32.0, 16.0]);
        assert_eq!(problem(&wardrobe, &[[1, 0, 0], [0, 1, 0], [1, 1, 0]]), None);
        assert!(problem(&wardrobe, &[]).unwrap().contains("in its place 0 0 0"));
        assert!(problem(&wardrobe, &[[1, 0, 0]]).is_some(), "32 high");
        let [mut turned] = <[Element; 1]>::try_from(box_elements([14.0, 0.0, 0.0], [20.0, 8.0, 8.0])).unwrap();
        turned.rotation = Some((1, 45.0, [16.0, 0.0, 8.0]));
        assert_eq!(split(&[turned], &[[1, 0, 0]]).iter().map(Vec::len).collect::<Vec<_>>(), [0, 1], "drawn from where its middle is");
    }

    /// The picture of a cube: its top, its left side and its front, each in its own shade.
    #[test]
    fn a_picture_shows_the_model_as_in_a_slot() {
        let sides = [[250, 0, 0, 255], [0, 250, 0, 255], [0, 0, 250, 255], [90, 90, 90, 255], [250, 250, 0, 255], [0, 250, 250, 255]];
        let one = |rgba: [u8; 4]| {
            let mut img = Image::new(16, 16);
            (0..256).for_each(|i| img.set(i % 16, i / 16, rgba));
            img.encode_png()
        };
        let m = Model {
            id: "flint_test:cube".into(),
            elements: box_elements([0.0; 3], [16.0; 3]),
            keys: super::super::models::BOX_KEYS.map(String::from).to_vec(),
            textures: sides.map(one).to_vec(),
            rid: 0, actor: String::new(), skin: 0, reach: 2 };
        let img = Image::decode_png(&icon(&m)).unwrap();
        assert_eq!((img.w, img.h), (64, 64));
        // The top, then the front on the right and the left side on the left.
        assert_eq!(img.get(32, 16), [250, 0, 0, 255]);
        assert_eq!(img.get(46, 40), [0, 0, 200, 255]);
        assert_eq!(img.get(18, 40), [150, 150, 0, 255]);
        assert_eq!((img.get(0, 0)[3], img.get(63, 63)[3]), (0, 0), "nothing beside it");
        assert!((0..64).any(|y| img.get(3, y)[3] > 0) || (0..64).any(|x| img.get(x, 2)[3] > 0), "it fills the picture");
    }
}
