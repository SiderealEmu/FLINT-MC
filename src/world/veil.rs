//! The rock of a section, of which hardly anybody asks what it is.
//!
//! Two thirds of what the chunks around players take in memory says which rock is where: a lump of
//! granite here, a vein of iron there. They are read all the time, by searches for places for mobs,
//! by random ticks, by who walks. But those want to know where there is rock and where there is not:
//! granite does for them what stone does. So the shape of the land and what the rock is made of lie
//! apart here, as some voxel engines keep geometry and materials apart. The shape stays in cubes, as
//! if all rock were of one kind, in which it takes a third. What each rock is lies packed beside it
//! (`tight`), in a tenth of the room, until somebody has to know: who digs, a blast. Then it is laid
//! out as it was, until nobody has asked for some time. Who goes over the whole chunk once (it is sent
//! or saved) unpacks a copy.
//!
//! Nothing about a section is another for it: whoever reads a block gets the one that is there.
//! Who only wants to know whether it is of some sort asks with `Blocks::tell`, and is mostly answered
//! by the shape.

use super::bricks::{Bricks, Yard};
use super::{buried, ids, tight};
use crate::data::blocks::{flag, registry};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Palettes with more than this have no veil.
const KINDS: usize = 64;
/// It has to save so many bytes.
const WORTH: usize = 192;

/// Whether a block is one that is seldom asked for by its name. (What this says decides only over what
/// is kept in how much room.) Mobs stand on all of them but bedrock.
fn rock(state: u16) -> bool {
    buried::rock(state) && registry().block_of(state).name != "bedrock"
}

/// Which of a palette are rock here.
fn kinds(palette: &[u16]) -> u64 {
    // (Where there is grass, dirt is asked for all the time.)
    let grass = palette.iter().any(|&s| super::chunk::random_ticks(s) && registry().info(s).has(flag::CONDUCTOR));
    palette.iter().zip(0..).fold(0, |all, (&s, i)| all | ((rock(s) && !(grass && s == ids::DIRT)) as u64) << i)
}

pub struct Veil {
    /// The section with its whole palette, but all rock is of the first kind there is.
    shape: Bricks,
    /// What kind each rock is (`tight::pack_rocks`), and before that how many bytes that takes.
    rocks: Bricks,
    /// The section as it is, laid out since somebody asked for a rock.
    open: OnceLock<Bricks>,
    /// Which places of the palette are rock.
    kinds: u64,
    /// Whether somebody had to know what a rock is since `close`.
    asked: AtomicBool,
}

impl Veil {
    /// Of a section in cubes. None if it would not be much smaller.
    pub fn new(b: &Bricks) -> Option<Veil> {
        let palette = b.palette().0;
        if palette.len() > KINDS { None } else { Self::of(b, kinds(palette)) }
    }

    /// The same where it is known which places of the palette are rock.
    pub fn of(b: &Bricks, kinds: u64) -> Option<Veil> {
        let (palette, bits) = b.palette();
        if kinds.count_ones() < 2 {
            return None;
        }
        let is_rock = |v: u16| kinds >> v & 1 != 0;
        let one = kinds.trailing_zeros() as u16;
        let mut values = [0; 4096];
        b.unpack(&mut values);
        // Of each rock how many kinds of it come before.
        let mut rocks = [0u8; 4096];
        let nth = |v: u16| (kinds & ((1 << v) - 1)).count_ones() as u8;
        // What is no rock counts as one of those around it, which costs least to write down.
        let mut last = 0;
        for cube in 0..64 {
            let from = (cube & 0x30) << 6 | (cube & 0xc) << 4 | (cube & 3) << 2;
            let near = if cube >= 16 { rocks[from - 256] } else { last };
            // (Row by row: four blocks beside each other.)
            let mut fill = |all: &dyn Fn(usize) -> [u8; 4]| (0..16).for_each(|r| rocks[from | (r & 12) << 6 | (r & 3) << 4..][..4].copy_from_slice(&all(r)));
            match b.cube(from) {
                Ok(v) => {
                    last = if is_rock(v) { nth(v) } else { near };
                    fill(&|_| [last; 4]);
                }
                Err(all) => {
                    let mut many = [0u8; KINDS];
                    all.iter().filter(|&&v| is_rock(v)).for_each(|&v| many[nth(v) as usize] += 1);
                    last = match (0..kinds.count_ones() as u8).max_by_key(|&k| (many[k as usize], k == near)) {
                        Some(k) if many[near as usize] == 0 && many[k as usize] > 0 => k,
                        _ => near,
                    };
                    fill(&|r| std::array::from_fn(|i| if is_rock(all[r * 4 + i]) { nth(all[r * 4 + i]) } else { last }));
                }
            }
        }
        values.iter_mut().filter(|v| is_rock(**v)).for_each(|v| *v = one);
        let mut shape = lay(&values, bits)?;
        Bricks::with_palette(palette, bits, &mut shape);
        let packed = tight::pack_rocks(&rocks, kinds.count_ones() as usize);
        let packed = std::iter::once(packed.len() as u16).chain(packed.chunks(2).map(|b| b[0] as u16 | (b.get(1).copied().unwrap_or(0) as u16) << 8));
        let packed: Vec<u16> = packed.collect();
        if (shape.len() + packed.len()) * 2 + size_of::<Veil>() + WORTH > b.raw().len() * 2 {
            return None;
        }
        let mut yard = Yard::new(Yard::room(shape.len()) + Yard::room(packed.len()));
        Some(Veil { shape: yard.put(shape.into_iter()), rocks: yard.put(packed.into_iter()), open: OnceLock::new(), kinds, asked: AtomicBool::new(false) })
    }

    /// The section as it is.
    pub fn open(&self) -> &Bricks {
        if !self.asked.load(Ordering::Relaxed) {
            self.asked.store(true, Ordering::Relaxed);
        }
        self.open.get_or_init(|| self.laid_out())
    }

    #[cold]
    fn laid_out(&self) -> Bricks {
        let (palette, bits) = self.shape.palette();
        let mut values = [0; 4096];
        self.shape.unpack(&mut values);
        let [len, packed @ ..] = self.rocks.raw() else { unreachable!("its length is there") };
        let packed: Vec<u8> = packed.iter().flat_map(|v| v.to_le_bytes()).take(*len as usize).collect();
        let rocks = tight::unpack_rocks(&packed, self.kinds.count_ones() as usize);
        let mut places = [0u16; KINDS];
        (0..KINDS as u16).filter(|v| self.kinds >> v & 1 != 0).zip(&mut places).for_each(|(v, to)| *to = v);
        let one = self.one();
        for (v, &rock) in values.iter_mut().zip(&rocks) {
            if *v == one {
                *v = places[rock as usize];
            }
        }
        let mut raw = lay(&values, bits).expect("it was laid out before");
        Bricks::with_palette(palette, bits, &mut raw);
        Yard::new(Yard::room(raw.len())).put(raw.into_iter())
    }

    /// The place in the palette that stands for all rock in the shape.
    #[inline(always)]
    fn one(&self) -> u16 {
        self.kinds.trailing_zeros() as u16
    }

    pub fn palette(&self) -> &[u16] {
        self.shape.palette().0
    }

    #[inline]
    pub fn get(&self, i: usize) -> u16 {
        let v = self.shape.get(i);
        let v = if v == self.one() { self.open().get(i) } else { v };
        self.palette()[v as usize]
    }

    /// `f` of block `i`: which rock it is does not have to be known if it says the same of all.
    #[inline]
    pub fn tell<R: PartialEq>(&self, i: usize, f: impl Fn(u16) -> R) -> R {
        let (v, palette) = (self.shape.get(i), self.palette());
        let r = f(palette[v as usize]);
        if v != self.one() || self.others().all(|v| f(palette[v]) == r) {
            return r;
        }
        f(self.get(i))
    }

    /// The other kinds of rock in the palette.
    #[inline]
    fn others(&self) -> impl Iterator<Item = usize> {
        let mut left = self.kinds & (self.kinds - 1);
        std::iter::from_fn(move || {
            let v = left.trailing_zeros() as usize;
            (left != 0).then(|| {
                left &= left - 1;
                v
            })
        })
    }

    /// The cubes that tell which blocks are `such` (a bit for each place in the palette).
    pub fn for_such(&self, such: u64) -> &Bricks {
        if such & self.kinds == 0 || such & self.kinds == self.kinds { &self.shape } else { self.open() }
    }

    /// The cube of block `i` (`Bricks::cube`) and what its numbers stand for.
    pub fn cube(&self, i: usize) -> Result<u16, [u16; 64]> {
        let one = self.one();
        match self.shape.cube(i) {
            Ok(v) if v != one => Ok(v),
            Err(all) if !all.contains(&one) => Err(all),
            _ => self.open().cube(i),
        }
    }

    /// What it is made of: which places of the palette are rock, and both pieces.
    pub fn parts(&self) -> (u64, [&Bricks; 2]) {
        (self.kinds, [&self.shape, &self.rocks])
    }

    pub fn from_parts(kinds: u64, [shape, rocks]: [Bricks; 2]) -> Veil {
        Veil { shape, rocks, open: OnceLock::new(), kinds, asked: AtomicBool::new(false) }
    }

    /// The section as it is, for somebody who only passes by: nothing of it stays here.
    pub fn glance(&self) -> Bricks {
        self.open.get().cloned().unwrap_or_else(|| self.laid_out())
    }

    /// Both pieces, to be moved to another place in memory.
    pub fn pieces(&mut self) -> [&mut Bricks; 2] {
        [&mut self.shape, &mut self.rocks]
    }

    /// Nobody holds on to it: if nobody asked for a rock since the last time, that is packed only.
    pub fn close(&mut self) {
        if !std::mem::take(self.asked.get_mut()) {
            self.open = OnceLock::new();
        }
    }

    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open.get().is_some()
    }
}

impl Clone for Veil {
    fn clone(&self) -> Veil {
        Veil { shape: self.shape.clone(), rocks: self.rocks.clone(), open: self.open.clone(), kinds: self.kinds, asked: AtomicBool::new(self.asked.load(Ordering::Relaxed)) }
    }
}

/// In cubes, as they are laid out from longs with as many `bits` for each (`Indices::lay`).
fn lay(values: &[u16; 4096], bits: u8) -> Option<Vec<u16>> {
    let mut out = Vec::new();
    let done = if (5..=8).contains(&bits) { Bricks::lay_bytes(&values.map(|v| v as u8), usize::MAX, &mut out) } else { Bricks::lay(values, usize::MAX, &mut out) };
    done.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::super::chunk::{BLOCK_MIN_BITS, Blocks, Chunk, random_ticks};
    use super::super::stow::Stowed;
    use super::super::wire_bench::view;
    use super::super::zoomed::Spot;
    use super::super::{dim::Dim, encode, lanes};
    use super::*;
    use crate::data::behavior;
    use std::sync::Arc;

    const AT: Spot = Spot { seed: 5, cx: 3, cz: -4 };

    /// Everything anybody can find out about a chunk is the same of `veiled` as of `plain`. (What only looks at
    /// the shape comes first: then most rock is still packed.)
    fn nobody_sees_a_difference(rng: &mut fastrand::Rng, plain: &Chunk, veiled: &Chunk) {
        let tests: [fn(u16) -> bool; 6] = [
            |s| registry().info(s).has(flag::CONDUCTOR),
            |s| registry().info(s).has(flag::AIR),
            random_ticks,
            behavior::full_block_shape,
            |s| registry().block_of(s).name.ends_with("_ore"),
            |s| s % 3 == 0,
        ];
        for (n, is) in tests.into_iter().enumerate() {
            for (a, b) in plain.sections.iter().zip(veiled.sections.iter()) {
                let (a, b) = (&a.blocks, &b.blocks);
                assert_eq!(a.may_have(is), b.may_have(is));
                assert_eq!(a.which(is, 0..16), b.which(is, 0..16), "test {n}");
                let side = [rng.i32(-1..2), rng.i32(-1..2)];
                let (mut x, mut y): (lanes::Rows, lanes::Rows) = ([0; 256], [0; 256]);
                assert_eq!(a.which_beside(is, side, &mut x), b.which_beside(is, side, &mut y));
                assert_eq!(x, y);
                assert!((0..4096).step_by(5).all(|i| a.tell(i, is) == is(a.get(i)) && b.tell(i, is) == is(a.get(i))));
            }
        }
        let copy = veiled.clone();
        for (a, b) in plain.sections.iter().zip(copy.sections.iter()) {
            assert!((0..4096).step_by(64).all(|i| a.blocks.cube(i) == b.blocks.cube(i)));
            assert!((0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i)));
        }
        assert_eq!(encode::java_tail(veiled), encode::java_tail(plain));
        assert_eq!(format!("{:?}", veiled.to_nbt(3, -4)), format!("{:?}", plain.to_nbt(3, -4)));
        // Down to the cubes, also after it was stowed away.
        assert_eq!(format!("{veiled:?}"), format!("{plain:?}"));
        let raw = |c: &Chunk| {
            let mut out = Vec::new();
            Stowed::write(c, &mut out).unwrap();
            out
        };
        assert_eq!(raw(&Arc::new(veiled.clone()).unveiled()), raw(plain));
        // It is stowed away as it is, also the tight way.
        let as_is = raw(veiled);
        assert!(as_is.len() <= raw(plain).len());
        assert!(tight::unpack(&tight::pack(&as_is, veiled.sections.len(), usize::MAX), veiled.sections.len()) == as_is);
        let mut back = Stowed::pack(veiled).unwrap().unpack();
        assert_eq!(veils(&mut back).len(), veils(&mut veiled.clone()).len());
        assert_eq!(format!("{back:?}"), format!("{plain:?}"));
    }

    fn veils(c: &mut Chunk) -> Vec<&mut Veil> {
        c.sections.iter_mut().filter_map(|s| s.blocks.veil_mut()).collect()
    }

    /// Land whose rock is packed is the land it was, in much less room.
    #[test]
    fn land_is_the_same_behind_a_veil() {
        let mut rng = fastrand::Rng::with_seed(3);
        for (dim, less) in [("overworld", 15), ("nether", 0), ("end", 0)] {
            let (mut was, mut is, mut many) = (0, 0, 0);
            for mut plain in view(dim, 31, 2).into_values() {
                plain.settle(None);
                let mut veiled = plain.clone();
                veiled.veil(AT);
                for (a, b) in plain.sections.iter().zip(veiled.sections.iter_mut()) {
                    let size = a.blocks.bricks().map_or(0, |b| b.size());
                    was += size;
                    is += b.blocks.veil_mut().map_or(size, |v| v.pieces().map(|p| p.size()).iter().sum::<usize>() + size_of::<Veil>());
                }
                many += veils(&mut veiled).len();
                nobody_sees_a_difference(&mut rng, &plain, &veiled);
                // It is written to as before, and what is veiled beside that stays so.
                for _ in 0..rng.usize(..3) {
                    let (x, y, z, state) = (rng.i32(0..16), rng.i32(0..100), rng.i32(0..16), rng.u16(..90));
                    let old = [&mut plain, &mut veiled].map(|c| c.set(x, y, z, state));
                    assert_eq!(old[0], old[1]);
                }
                plain.settle(None);
                veiled.settle(None);
                nobody_sees_a_difference(&mut rng, &plain, &veiled);
                veiled.veil(AT);
                nobody_sees_a_difference(&mut rng, &plain, &veiled);
            }
            assert!(is * 100 <= was * (100 - less), "{dim}: {was} bytes, then {is}");
            assert!(less == 0 || many > 60, "{dim}: {many}");
        }
    }

    /// Any sections, with few kinds of rock and with many, whatever they are saved with.
    #[test]
    fn anything_is_the_same_behind_a_veil() {
        let mut rng = fastrand::Rng::with_seed(8);
        let rocks: Vec<u16> = (0..registry().state_count() as u16).filter(|&s| rock(s)).collect();
        let mut many = 0;
        for _ in 0..60 {
            let mut plain = Chunk::empty_in(1, Dim::Overworld);
            for s in 0..6 {
                let kinds: Vec<u16> = (0..rng.usize(2..70)).map(|_| if rng.u8(..5) == 0 { rng.u16(..2000) } else { rocks[rng.usize(..rocks.len())] }).collect();
                let mut values = [0u16; 4096];
                let mut last = 0;
                for (i, v) in values.iter_mut().enumerate() {
                    if i % 4 == 0 && rng.u8(..3) == 0 {
                        last = rng.u16(..kinds.len() as u16);
                    }
                    *v = last;
                }
                plain.sections[s].blocks = Blocks::from_compact(kinds, Some(values.to_vec()), rng.u8(1..7).max(BLOCK_MIN_BITS));
                plain.sections[s].recount();
            }
            plain.settle(None);
            let mut veiled = plain.clone();
            veiled.veil(AT);
            many += veils(&mut veiled).len();
            nobody_sees_a_difference(&mut rng, &plain, &veiled);
        }
        assert!(many > 100, "{many}");
    }

    /// What somebody had to look up is packed again once nobody asks for it any more.
    #[test]
    fn a_veil_closes() {
        let mut c = view("overworld", 31, 1).remove(&(0, 0)).unwrap();
        c.settle(None);
        c.veil(AT);
        let open = |c: &mut Chunk| veils(c).iter().filter(|v| v.is_open()).count();
        let conducts = |s: u16| registry().info(s).has(flag::CONDUCTOR);
        for s in c.sections.iter() {
            assert!((0..4096).filter(|&i| s.blocks.tell(i, conducts)).count() < 5000);
            _ = s.blocks.which(conducts, 0..16);
        }
        assert_eq!(open(&mut c), 0, "nobody had to know");
        c.close_veils();
        let all = veils(&mut c).len();
        c.sections.iter().for_each(|s| assert!((0..4096).filter(|&i| s.blocks.get(i) == 1).count() < 5000));
        assert!(all > 3 && open(&mut c) == all);
        c.close_veils();
        assert_eq!(open(&mut c), all, "somebody asked just now");
        c.close_veils();
        assert_eq!(open(&mut c), 0);
    }
}
