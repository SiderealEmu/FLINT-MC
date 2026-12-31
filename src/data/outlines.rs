//! Block outlines (`BlockState.getShape`): what a player aims at and what a cushion rests
//! on, from src/assets/block_outlines.bin (tools/extractor/OutlineDump.java). The registry's
//! `shapes` are collision shapes; the two differ for fences and walls (collision half a
//! block higher), plants and torches (outline only), snow layers, soul sand, cactus and more.

use std::sync::OnceLock;

/// How a block's outline moves with its position (`BlockBehaviour.OffsetType`).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Offset {
    None,
    /// Flowers, bamboo, pointed dripstone: up to `max_h` sideways.
    Xz {
        max_h: f32,
    },
    /// Also up to `max_v` down (vanilla has no block whose outline moves this way today:
    /// short grass and small dripleaf move only their models).
    Xyz {
        max_h: f32,
        max_v: f32,
    },
}

struct Outlines {
    state: Vec<(u16, Offset)>,
    shapes: Vec<Vec<[f32; 6]>>,
}

fn outlines() -> &'static Outlines {
    static O: OnceLock<Outlines> = OnceLock::new();
    O.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../assets/block_outlines.bin");
        let mut out = Vec::new();
        assert!(crate::net::deflate::inflate(false, RAW, &mut out, 1 << 20), "block_outlines.bin");
        let mut i = 0;
        let mut take = |n: usize| {
            i += n;
            &out[i - n..i]
        };
        let u32_of = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap()) as usize;
        let f32_of = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
        let n = u32_of(take(4));
        let mut state = Vec::with_capacity(n);
        for _ in 0..n {
            let shape = u16::from_le_bytes(take(2).try_into().unwrap());
            let offset = match take(1)[0] {
                0 => Offset::None,
                k => {
                    let max_h = f32_of(take(4));
                    let max_v = f32_of(take(4));
                    if k == 1 { Offset::Xz { max_h } } else { Offset::Xyz { max_h, max_v } }
                }
            };
            state.push((shape, offset));
        }
        let count = u32_of(take(4));
        let shapes = (0..count)
            .map(|_| {
                let boxes = u16::from_le_bytes(take(2).try_into().unwrap());
                (0..boxes).map(|_| std::array::from_fn(|_| f32_of(take(4)))).collect()
            })
            .collect();
        // Blocks plugins add have the outline of the block they have the form of.
        super::blocks::registry().extend_forms(&mut state);
        Outlines { state, shapes }
    })
}

/// `BlockState.getOffset(pos)`: how far the outline of `state` at `pos` is moved.
pub fn offset(state: u16, pos: [i32; 3]) -> [f64; 3] {
    offset_of(state, parts(pos))
}

/// The three numbers from 0 to 15 that `getOffset` draws for a position.
pub fn parts(pos: [i32; 3]) -> [usize; 3] {
    let seed = crate::world::worldgen::rand::pos_seed(pos[0], 0, pos[2]);
    [0, 4, 8].map(|bits| ((seed >> bits) & 15) as usize)
}

/// How far the outline of `state` is moved where `parts` are what its position draws.
pub fn offset_of(state: u16, parts: [usize; 3]) -> [f64; 3] {
    let (max_h, max_v) = match outlines().state.get(state as usize).map_or(Offset::None, |s| s.1) {
        Offset::None => return [0.0; 3],
        Offset::Xz { max_h } => (max_h, None),
        Offset::Xyz { max_h, max_v } => (max_h, Some(max_v)),
    };
    let [x, y, z] = parts.map(|p| (p as f32 / 15.0) as f64);
    let h = max_h as f64;
    let side = |part: f64| ((part - 0.5) * 0.5).clamp(-h, h);
    [side(x), max_v.map_or(0.0, |v| (y - 1.0) * v as f64), side(z)]
}

/// The boxes of the outline of `state` where its position does not move it.
pub fn unmoved(state: u16) -> &'static [[f32; 6]] {
    let o = outlines();
    o.state.get(state as usize).map_or(&[], |s| &o.shapes[s.0 as usize])
}

/// The boxes of the outline of `state` at `pos`, relative to the block's low corner
/// (`getShape(level, pos)` without the position added).
pub fn boxes(state: u16, pos: [i32; 3]) -> impl Iterator<Item = [f64; 6]> {
    let o = outlines();
    let shape = o.state.get(state as usize).map_or(&[][..], |s| &o.shapes[s.0 as usize][..]);
    let d = if shape.is_empty() { [0.0; 3] } else { offset(state, pos) };
    shape.iter().map(move |b| std::array::from_fn(|i| b[i] as f64 + d[i % 3]))
}

/// The bounds of the outline of `state` at `pos` (`getShape(...).bounds()`), relative to
/// the block's low corner; None when it has no outline (air, fluids, light blocks).
pub fn bounds(state: u16, pos: [i32; 3]) -> Option<[f64; 6]> {
    boxes(state, pos).reduce(|a, b| std::array::from_fn(|i| if i < 3 { a[i].min(b[i]) } else { a[i].max(b[i]) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;

    fn state(name: &str) -> u16 {
        registry().block(name).unwrap_or_else(|| panic!("{name}")).default
    }

    #[test]
    fn outlines_differ_from_collision_where_vanilla_does() {
        // A fence post's outline stops at the top of the block; its collision is 1.5 high.
        assert_eq!(bounds(state("oak_fence"), [0, 0, 0]), Some([0.375, 0.0, 0.375, 0.625, 1.0, 0.625]));
        // A torch has an outline and no collision; air has neither.
        assert_eq!(bounds(state("torch"), [0, 0, 0]), Some([0.375, 0.0, 0.375, 0.625, 0.625, 0.625]));
        assert_eq!(bounds(state("air"), [0, 0, 0]), None);
        assert_eq!(bounds(state("water"), [0, 0, 0]), None);
        // Soul sand sinks feet but is a full block to aim at; one snow layer is 2/16 high.
        assert_eq!(bounds(state("soul_sand"), [0, 0, 0]), Some([0.0, 0.0, 0.0, 1.0, 1.0, 1.0]));
        assert_eq!(bounds(state("snow"), [0, 0, 0]), Some([0.0, 0.0, 0.0, 1.0, 0.125, 1.0]));
    }

    #[test]
    fn plants_move_with_their_position() {
        // Mth.getSeed(0, 0, 0) is 0: a dandelion at the origin sits a quarter block to the
        // north-west.
        let b = bounds(state("dandelion"), [0, 0, 0]).unwrap();
        assert_eq!([b[0], b[1], b[2]], [0.3125 - 0.25, 0.0, 0.3125 - 0.25]);
        // Short grass has an offset too, but only its model moves: its outline stays put.
        let g = Some([0.125, 0.0, 0.125, 0.875, 0.8125, 0.875]);
        assert_eq!((bounds(state("short_grass"), [0, 0, 0]), bounds(state("short_grass"), [5, 0, 9])), (g, g));
        // Elsewhere the offset stays within its limits.
        for x in -20..20 {
            let d = offset(state("pointed_dripstone"), [x, 64, x * 3]);
            assert!(d[0].abs() <= 0.125 && d[2].abs() <= 0.125 && d[1] == 0.0, "{d:?}");
        }
    }
}
