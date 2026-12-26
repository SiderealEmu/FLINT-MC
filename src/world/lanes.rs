//! Numbers of a few bits, a long full of them at once.
//!
//! Vanilla packs palette indices and light levels into longs, as many side by side as fit (each has a
//! lane of its own). Whoever wants to know something of all 4,096 of a section need not take them out
//! one by one: an addition and a few masks compare all twelve or sixteen of a long, and the compiler
//! makes that several longs at a time. Finding, replacing and laying out blocks is made of this:
//! hidden rock (`buried`), cubes (`bricks`), whatever asks `Blocks::which`.

/// The lowest `wide` bits of every `every` bits.
const fn groups(wide: u32, every: u32) -> u64 {
    let one = if wide >= 64 { u64::MAX } else { (1 << wide) - 1 };
    let (mut all, mut at) = (0, 0);
    while at < 64 {
        all |= one << at;
        at += every;
    }
    all
}

/// All bits that lanes of `B` bits are in.
const fn lanes(b: u32) -> u64 {
    let used = 64 / b * b;
    if used == 64 { u64::MAX } else { (1 << used) - 1 }
}

/// The lowest bit of every lane, and the highest.
const fn lowest(b: u32) -> u64 {
    groups(1, b) & lanes(b)
}
const fn highest(b: u32) -> u64 {
    lowest(b) << (b - 1)
}

/// The highest bit of each lane that holds another number than `v`. (Of the others, and between
/// lanes, nothing is said.)
#[inline(always)]
fn other<const B: u32>(w: u64, v: u64) -> u64 {
    let low = const { groups(B - 1, B) & lanes(B) };
    let x = w ^ v * const { lowest(B) };
    ((x & low) + low) | x
}

/// Every bit of the lanes that have their highest one set in `top`.
#[inline(always)]
fn whole<const B: u32>(top: u64) -> u64 {
    // (The last lane may end where the long does.)
    (top << 1).wrapping_sub(top >> (B - 1)) | top
}

const fn up(w: u64, by: u32) -> u64 {
    if by < 64 { w << by } else { 0 }
}

/// Pieces of `WIDE` bits lie `EVERY` bits apart: every second one goes down, next to the one before.
#[inline(always)]
fn close<const WIDE: u32, const EVERY: u32>(w: u64) -> u64 {
    if EVERY >= 64 {
        return w;
    }
    w & const { groups(WIDE, EVERY * 2) } | w >> (EVERY - WIDE) & const { up(groups(WIDE, EVERY * 2), WIDE) }
}

/// And up again.
#[inline(always)]
fn apart<const WIDE: u32, const EVERY: u32>(w: u64) -> u64 {
    if EVERY >= 64 {
        return w;
    }
    w & const { groups(WIDE, EVERY * 2) } | (w & const { up(groups(WIDE, EVERY * 2), WIDE) }) << (EVERY - WIDE)
}

/// The lowest bit of each lane, side by side.
#[inline(always)]
fn narrow_one<const B: u32>(w: u64) -> u64 {
    let w = w & const { lowest(B) };
    match B {
        2 => close::<16, 32>(close::<8, 16>(close::<4, 8>(close::<2, 4>(close::<1, 2>(w))))),
        4 => close::<8, 32>(close::<4, 16>(close::<2, 8>(close::<1, 4>(w)))),
        5 => close::<8, 40>(close::<4, 20>(close::<2, 10>(close::<1, 5>(w)))),
        6 => close::<8, 48>(close::<4, 24>(close::<2, 12>(close::<1, 6>(w)))),
        8 => close::<4, 32>(close::<2, 16>(close::<1, 8>(w))),
        _ => unreachable!("no lanes of so many bits"),
    }
}

/// The other way: a bit in each lane.
#[inline(always)]
fn widen_one<const B: u32>(w: u64) -> u64 {
    let w = match B {
        4 => apart::<1, 4>(apart::<2, 8>(apart::<4, 16>(apart::<8, 32>(w)))),
        5 => apart::<1, 5>(apart::<2, 10>(apart::<4, 20>(apart::<8, 40>(w)))),
        6 => apart::<1, 6>(apart::<2, 12>(apart::<4, 24>(apart::<8, 48>(w)))),
        _ => unreachable!("no lanes of so many bits"),
    };
    w & const { lanes(B) }
}

/// The lowest two bits of each lane, side by side.
#[inline(always)]
fn narrow_two<const B: u32>(w: u64) -> u64 {
    let w = w & const { groups(2, B) };
    match B {
        4 => close::<16, 32>(close::<8, 16>(close::<4, 8>(close::<2, 4>(w)))),
        8 => close::<8, 32>(close::<4, 16>(close::<2, 8>(w))),
        _ => unreachable!("no lanes of so many bits"),
    }
}

/// The lowest four bits of each lane, side by side.
#[inline(always)]
fn narrow_four<const B: u32>(w: u64) -> u64 {
    let w = w & const { groups(4, B) & lanes(B) };
    match B {
        5 => close::<32, 40>(close::<16, 20>(close::<8, 10>(close::<4, 5>(w)))),
        6 => close::<32, 48>(close::<16, 24>(close::<8, 12>(close::<4, 6>(w)))),
        8 => close::<16, 32>(close::<8, 16>(close::<4, 8>(w))),
        _ => unreachable!("no lanes of so many bits"),
    }
}

/// Runs a function in wider registers where the processor has them. (The compiler makes of the same
/// code what they can do.)
macro_rules! wide {
    ($(#[$doc:meta])* fn $name:ident<const B: u32>($($a:ident: $t:ty),*) $(-> $r:ty)? $body:block) => {
        $(#[$doc])*
        fn $name<const B: u32>($($a: $t),*) $(-> $r)? {
            #[inline(always)]
            fn run<const B: u32>($($a: $t),*) $(-> $r)? $body
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi1") && is_x86_feature_detected!("popcnt") {
                #[target_feature(enable = "avx2,bmi1,popcnt")]
                fn wide<const B: u32>($($a: $t),*) $(-> $r)? {
                    run::<B>($($a),*)
                }
                // SAFETY: the processor can do it.
                return unsafe { wide::<B>($($a),*) };
            }
            run::<B>($($a),*)
        }
    };
}

/// A bit for each block of a section: a row for each y and z (y << 4 | z), x lowest.
pub type Rows = [u16; 256];

/// The most numbers there may be for `which` and `leave_out`, and the bits these take in vanilla's longs.
pub const KINDS: usize = 64;
/// How many longs of lanes of four bits and more there are at most (six bits: ten in each).
const MOST: usize = 410;

/// What is asked about: the numbers there are fewer of, those that are such or those that are not.
struct Asked {
    is: bool,
    list: [u8; KINDS],
    n: usize,
}

impl Asked {
    fn of(such: u64, kinds: usize) -> Asked {
        let is = such.count_ones() as usize * 2 <= kinds;
        let mut a = Asked { is, list: [0; KINDS], n: 0 };
        for v in (0..kinds).filter(|v| (such >> v & 1 != 0) == is) {
            a.list[a.n] = v as u8;
            a.n += 1;
        }
        a
    }
    /// The highest bit of each lane that is such: `still` has those set that are none in the list.
    #[inline(always)]
    fn told(&self, still: u64) -> u64 {
        if self.is { !still } else { still }
    }
    /// Strikes out the lanes that hold a number of the list.
    #[inline(always)]
    fn ask<const B: u32>(&self, longs: &[u64], still: &mut [u64]) {
        for &v in &self.list[..self.n] {
            for (s, &w) in still.iter_mut().zip(longs) {
                *s &= other::<B>(w, v as u64);
            }
        }
    }
}

wide! {
    fn which_of<const B: u32>(longs: &[u64], asked: &Asked, out: &mut Rows) {
        let mut still = [u64::MAX; MOST];
        let still = &mut still[..longs.len()];
        asked.ask::<B>(longs, still);
        if B == 4 {
            for (o, s) in out.iter_mut().zip(still) {
                *o = narrow_one::<B>(asked.told(*s) >> (B - 1)) as u16;
            }
            return;
        }
        // (Rows do not begin where longs do.)
        let (mut bits, mut have, mut out) = (0u64, 0, out.iter_mut());
        for s in still {
            bits |= narrow_one::<B>(asked.told(*s) >> (B - 1)) << have;
            have += 64 / B;
            if have >= 16 {
                let Some(o) = out.next() else { return };
                *o = bits as u16;
                bits >>= 16;
                have -= 16;
            }
        }
    }
}

wide! {
    fn which_two_of<const B: u32>(longs: &[u64], asked: &Asked, first: usize, out: &mut Rows) {
        // The longs that two rows of a layer are in, of all layers.
        const ALL: usize = 5 * 16;
        let each = if B == 4 { 2 } else { 32usize.div_ceil(64 / B as usize) + 1 };
        let mut some = [0; ALL];
        for (y, to) in some.chunks_exact_mut(each).take(16).enumerate() {
            let from = (y << 8 | first << 4) / (64 / B as usize);
            // (Behind the last long there is nothing that is asked for.)
            let there = &longs[from..longs.len().min(from + each)];
            to[..there.len()].copy_from_slice(there);
        }
        let mut still = [u64::MAX; ALL];
        asked.ask::<B>(&some, &mut still);
        for (y, still) in still.chunks_exact(each).take(16).enumerate() {
            let all = still.iter().rev().fold(0u64, |all, s| all << (64 / B) | narrow_one::<B>(asked.told(*s) >> (B - 1)));
            let all = all >> ((y << 8 | first << 4) % (64 / B as usize));
            (out[y << 4 | first], out[y << 4 | (first + 1)]) = (all as u16, (all >> 16) as u16);
        }
    }
}

/// Which of a section's numbers are such. `longs`: as vanilla has them, with four to six bits for each;
/// all are below `kinds`. `such` has a bit for each number.
pub fn which(bits: u8, longs: &[u64], such: u64, kinds: usize, out: &mut Rows) {
    let asked = Asked::of(such, kinds);
    match bits {
        4 => which_of::<4>(longs, &asked, out),
        5 => which_of::<5>(longs, &asked, out),
        6 => which_of::<6>(longs, &asked, out),
        _ => unreachable!("too many kinds"),
    }
}

/// The same for only two rows of each layer: z = `first` and the next.
pub fn which_two(bits: u8, longs: &[u64], such: u64, kinds: usize, first: usize, out: &mut Rows) {
    let asked = Asked::of(such, kinds);
    match bits {
        4 => which_two_of::<4>(longs, &asked, first, out),
        5 => which_two_of::<5>(longs, &asked, first, out),
        6 => which_two_of::<6>(longs, &asked, first, out),
        _ => unreachable!("too many kinds"),
    }
}

/// A section's blocks, and which of them are hidden: the highest bit of their lanes.
struct Two<'a> {
    longs: &'a [u64],
    hidden: [u64; MOST],
    /// The lanes of the last long that are in use (their highest bits).
    last: u64,
}

impl<'a> Two<'a> {
    #[inline(always)]
    fn of<const B: u32>(longs: &'a [u64], rows: &Rows) -> Two<'a> {
        let mut hidden = [0; MOST];
        if B == 4 {
            hidden.iter_mut().zip(rows).for_each(|(h, r)| *h = widen_one::<B>(*r as u64) << (B - 1));
        } else {
            let (mut bits, mut have, mut rows) = (0u64, 0, rows.iter());
            for h in &mut hidden[..longs.len()] {
                if have < 64 / B {
                    bits |= rows.next().map_or(0, |r| *r as u64) << have;
                    have += 16;
                }
                *h = widen_one::<B>(bits & ((1 << (64 / B)) - 1)) << (B - 1);
                bits >>= 64 / B;
                have -= 64 / B;
            }
        }
        let used = (4096 - (longs.len() as u32 - 1) * (64 / B)) * B;
        Two { longs, hidden, last: if used >= 64 { highest(B) } else { highest(B) & ((1 << used) - 1) } }
    }
    /// Does something with each long: its number, what is in it, what is hidden, which lanes are in use.
    #[inline(always)]
    fn each<const B: u32>(&self, mut f: impl FnMut(usize, u64, u64, u64)) {
        let n = self.longs.len() - 1;
        for (i, (&w, &h)) in self.longs[..n].iter().zip(&self.hidden[..n]).enumerate() {
            f(i, w, h, const { highest(B) });
        }
        f(n, self.longs[n], self.hidden[n], self.last);
    }
}

/// What `leave_out` made of a section.
pub struct Left {
    /// The number that stands for all that is hidden, as it was.
    pub filler: usize,
    /// Which numbers there still are, a bit each.
    pub kinds: u64,
    /// What each block is now: the place of its number among those, as vanilla would pack it.
    pub longs: Vec<u64>,
    pub bits: u8,
}

wide! {
    fn leave<const B: u32>(longs: &[u64], rows: &Rows, kinds: usize, least: u8) -> Option<Left> {
        let two = Two::of::<B>(longs, rows);
        // How often each is hidden, and whether it is seen somewhere.
        let (mut deep, mut seen) = ([0; KINDS], 0u64);
        for (v, deep) in deep[..kinds].iter_mut().enumerate() {
            let (mut n, mut any) = (0, 0);
            two.each::<B>(|_, w, hidden, used| {
                let is = !other::<B>(w, v as u64) & used;
                n += (is & hidden).count_ones() as u64;
                any |= is & !hidden;
            });
            *deep = n;
            seen |= ((any != 0) as u64) << v;
        }
        if deep.iter().filter(|n| **n > 0).count() < 2 {
            return None;
        }
        let filler = (0..kinds).max_by_key(|&v| (deep[v], std::cmp::Reverse(v))).expect("there are two");
        // (What is not to be seen any more leaves the palette.)
        let left = seen | 1 << filler;
        let place = |v: usize| (left & ((1 << v) - 1)).count_ones() as u64;
        let bits = super::chunk::bits_for(left.count_ones() as usize).max(least);
        let filled = place(filler) * const { lowest(B) };
        let mut out = vec![0; longs.len()];
        if left.count_ones() as usize == kinds {
            two.each::<B>(|i, w, hidden, _| out[i] = w & !whole::<B>(hidden) | filled & whole::<B>(hidden));
        } else {
            two.each::<B>(|i, _, hidden, _| out[i] = filled & whole::<B>(hidden));
            for v in (0..kinds).filter(|&v| seen >> v & 1 != 0 && place(v) != 0) {
                let is = place(v) * const { lowest(B) };
                two.each::<B>(|i, w, hidden, used| out[i] |= is & whole::<B>(!other::<B>(w, v as u64) & used & !hidden));
            }
        }
        let longs = if bits as u32 == B {
            out
        } else if bits == 4 {
            let mut all = Vec::with_capacity(256 + 1);
            let (mut long, mut have) = (0, 0);
            for w in out {
                let (w, more) = (narrow_four::<B>(w), 64 / B * 4);
                long |= w << have;
                have += more;
                if have >= 64 {
                    all.push(long);
                    have -= 64;
                    long = if have == 0 { 0 } else { w >> (more - have) };
                }
            }
            all.truncate(256);
            all
        } else {
            // (From six to five, or fewer than four, which is seldom.)
            let all: Vec<u16> = (0..4096).map(|i| (out[i / (64 / B as usize)] >> (i as u32 % (64 / B) * B)) as u16 & ((1 << B) - 1)).collect();
            super::chunk::Packed::pack(bits, &all).longs().to_vec()
        };
        Some(Left { filler, kinds: left, longs, bits })
    }
}

/// A section with the commonest of all blocks in `rows` in place of each of them. None if there is but
/// one kind. `longs`, `kinds`: as for `which`; `least`: how many bits a number takes at least.
pub fn leave_out(bits: u8, longs: &[u64], rows: &Rows, kinds: usize, least: u8) -> Option<Left> {
    match bits {
        4 => leave::<4>(longs, rows, kinds, least),
        5 => leave::<5>(longs, rows, kinds, least),
        6 => leave::<6>(longs, rows, kinds, least),
        _ => unreachable!("too many kinds"),
    }
}

/// A section's numbers in four bits each, a row in a long, from longs with one or two bits for each.
pub fn rows(bits: u8, longs: &[u64]) -> [u64; 256] {
    match bits {
        1 => std::array::from_fn(|r| widen_one::<4>(longs[r >> 2] >> ((r & 3) * 16) & 0xffff)),
        2 => std::array::from_fn(|r| apart::<2, 4>(apart::<4, 8>(apart::<8, 16>(apart::<16, 32>(longs[r >> 1] >> ((r & 1) * 32) & 0xffff_ffff))))),
        _ => unreachable!("not a width that divides a row"),
    }
}

/// A section's numbers a byte each, from longs with five to eight bits for each.
pub fn bytes(bits: u8, longs: &[u64]) -> [u8; 4096] {
    #[inline(always)]
    fn all<const B: u32>(longs: &[u64], eight: impl Fn(u64) -> u64) -> [u8; 4096] {
        // (Whole longs are written, also where fewer bytes are meant.)
        let each = 64 / B as usize;
        let mut out = [0; 4096 + 16];
        for (i, &w) in longs.iter().enumerate() {
            let Some(to) = out[i * each..].first_chunk_mut::<16>() else { break };
            to[..8].copy_from_slice(&eight(w).to_le_bytes());
            if each > 8 {
                to[8..].copy_from_slice(&eight(w >> (8 * B)).to_le_bytes());
            }
        }
        *out.first_chunk().expect("there are more")
    }
    match bits {
        5 => all::<5>(longs, |w| apart::<5, 8>(apart::<10, 16>(apart::<20, 32>(w & 0xff_ffff_ffff)))),
        6 => all::<6>(longs, |w| apart::<6, 8>(apart::<12, 16>(apart::<24, 32>(w & 0xffff_ffff_ffff)))),
        7 => all::<7>(longs, |w| apart::<7, 8>(apart::<14, 16>(apart::<28, 32>(w & 0xff_ffff_ffff_ffff)))),
        8 => all::<8>(longs, |w| w),
        _ => unreachable!("not a width for bytes"),
    }
}

/// What a cube of 4 x 4 x 4 numbers is made of.
pub enum Made {
    One(u8),
    /// Two numbers, and a bit for each block: it is the second.
    Two([u8; 2], [u16; 4]),
    More,
}

/// The number in the first of these lanes.
#[inline(always)]
fn first_of<const B: u32, const N: usize>(c: &[u64; N], at: &[u64; N]) -> Option<u64> {
    let i = at.iter().position(|w| *w != 0)?;
    Some(c[i] >> (at[i].trailing_zeros() / B * B) & ((1 << B) - 1))
}

/// The numbers of a cube, x fastest, then z, are of `B` bits: four (and `N` is 4) or eight (8).
#[inline(always)]
pub fn cube<const B: u32, const N: usize>(c: &[u64; N]) -> Made {
    let first = c[0] & ((1 << B) - 1);
    let same = first * const { lowest(B) };
    if c.iter().fold(0, |all, w| all | (w ^ same)) == 0 {
        return Made::One(first as u8);
    }
    let not = |v: u64, of: &[u64; N]| -> [u64; N] { std::array::from_fn(|i| other::<B>(c[i], v) & of[i]) };
    let one = not(first, &[highest(B); N]);
    let second = first_of::<B, N>(c, &one).expect("it is not all one");
    if not(second, &one) != [0; N] {
        return Made::More;
    }
    let half = |i: usize| narrow_one::<B>(one[i] >> (B - 1)) as u16;
    Made::Two([first as u8, second as u8], std::array::from_fn(|i| if B == 4 { half(i) } else { half(i * 2) | half(i * 2 + 1) << 8 }))
}

/// The numbers of a cube, in the order they come.
pub struct Kinds<const B: u32, const N: usize> {
    pub n: usize,
    pub kinds: [u8; 16],
    /// How many blocks each is.
    pub count: [u32; 16],
    /// For each block which of them it is.
    pub which: [u64; N],
    /// Where each is: the highest bits of the lanes.
    at: [[u64; N]; 16],
}

impl<const B: u32, const N: usize> Kinds<B, N> {
    /// A bit for each block that is the `k`-th.
    pub fn those(&self, k: usize) -> u64 {
        self.at[k].iter().rev().fold(0, |all, w| all << (64 / B) | narrow_one::<B>(w >> (B - 1)))
    }
}

/// None: there are more than sixteen.
#[inline(always)]
pub fn kinds<const B: u32, const N: usize>(c: &[u64; N]) -> Option<Kinds<B, N>> {
    let mut k = Kinds { n: 0, kinds: [0; 16], count: [0; 16], which: [0; N], at: [[0; N]; 16] };
    let mut left = [highest(B); N];
    while let Some(v) = first_of::<B, N>(c, &left) {
        if k.n == 16 {
            return None;
        }
        k.kinds[k.n] = v as u8;
        let at = &mut k.at[k.n];
        for i in 0..N {
            at[i] = left[i] & !other::<B>(c[i], v);
            left[i] ^= at[i];
            k.which[i] |= (at[i] >> (B - 1)) * k.n as u64;
        }
        k.count[k.n] = at.iter().map(|w| w.count_ones()).sum();
        k.n += 1;
    }
    Some(k)
}

/// A cube's numbers below four in two bits each.
#[inline(always)]
pub fn two_bits<const B: u32, const N: usize>(c: &[u64; N]) -> [u16; 8] {
    std::array::from_fn(|i| if B == 4 { narrow_two::<B>(c[i / 2]) >> (i % 2 * 16) } else { narrow_two::<B>(c[i]) } as u16)
}

/// A cube's numbers below sixteen in four bits each.
#[inline(always)]
pub fn four_bits<const B: u32, const N: usize>(c: &[u64; N]) -> [u16; 16] {
    std::array::from_fn(|i| if B == 4 { c[i / 4] >> (i % 4 * 16) } else { narrow_four::<B>(c[i / 2]) >> (i % 2 * 16) } as u16)
}

/// Which of 32 numbers of two bits are such (a bit for each number).
#[inline(always)]
pub fn such_pairs(w: u64, such: u64) -> u32 {
    let is = |v: u32| (such >> v & 1).wrapping_neg();
    let (low, high) = (w, w >> 1);
    narrow_one::<2>((is(0) & !low | is(1) & low) & !high | (is(2) & !low | is(3) & low) & high) as u32
}

#[cfg(test)]
mod tests {
    use super::super::chunk::{Blocks, Packed, bits_for};
    use super::*;

    /// A section of so many kinds, in lumps, as land is; not every kind has to be there.
    fn section(rng: &mut fastrand::Rng, kinds: usize) -> Vec<u16> {
        let lump = [1, 2, 4, 8][rng.usize(..4)];
        let some: Vec<u16> = (0..97).map(|_| if rng.bool() { rng.u16(..kinds as u16) } else { rng.u16(..kinds.min(3) as u16) }).collect();
        (0..4096).map(|i| if rng.u8(..40) == 0 { rng.u16(..kinds as u16) } else { some[((i & 15) / lump * 7 + (i >> 8) / lump * 13 + (i >> 4 & 15) / lump * 29) % 97] }).collect()
    }

    #[test]
    fn finds_what_is_asked_for() {
        let mut rng = fastrand::Rng::with_seed(11);
        for round in 0..400 {
            let kinds = rng.usize(2..=KINDS);
            let bits = bits_for(kinds).max(4);
            let v = section(&mut rng, kinds);
            let longs = Packed::pack(bits, &v);
            let such = [rng.u64(..), 1 << rng.usize(..kinds), !(1 << rng.usize(..kinds))][round % 3] & (u64::MAX >> (64 - kinds));
            let is = |r: usize| (0..16).fold(0, |all, x| all | ((such >> v[r << 4 | x] & 1) as u16) << x);
            let mut out = [0; 256];
            which(bits, longs.longs(), such, kinds, &mut out);
            assert!((0..256).all(|r| out[r] == is(r)), "{kinds} kinds");
            let first = rng.usize(..15);
            let mut out = [0; 256];
            which_two(bits, longs.longs(), such, kinds, first, &mut out);
            assert!((0..256).all(|r| out[r] == if (first..first + 2).contains(&(r & 15)) { is(r) } else { 0 }), "{kinds} kinds, from {first}");
        }
    }

    #[test]
    fn leaves_out_as_one_would_block_by_block() {
        let mut rng = fastrand::Rng::with_seed(12);
        let (mut nothing, mut widths) = (0, [[0; 7]; 7]);
        for round in 0..600 {
            let kinds = rng.usize(2..=[5, 16, 20, 34, KINDS][round % 5]);
            let bits = bits_for(kinds).max(4);
            let palette: Vec<u16> = (0..kinds as u16).map(|k| k * 3 + 1).collect();
            let b = Blocks::many(palette, Packed::pack(bits, &section(&mut rng, kinds)));
            let hidden: Rows = match round / 5 % 5 {
                0 => [0xffff; 256],
                1 => std::array::from_fn(|r| if r > 90 { 0 } else { 0xffff }),
                2 => std::array::from_fn(|_| rng.u16(..)),
                3 => std::array::from_fn(|r| if r == 77 { 0 } else { 0xffff }),
                _ => std::array::from_fn(|r| if r == 77 { 0xfe1 } else { 0 }),
            };
            match (b.leave_out(&hidden, 4), b.leave_out_slowly(&hidden, 4)) {
                (None, None) => nothing += 1,
                (Some((a, f)), Some((b, g))) => {
                    assert!(f == g && format!("{a:?}") == format!("{b:?}"), "{kinds} kinds");
                    if let super::super::chunk::Inside::Many(_, idx) = a.look() {
                        widths[bits as usize][idx.bits as usize] += 1;
                    }
                }
                _ => panic!("only one of the two did something"),
            }
        }
        // Every way from one width to another was gone.
        assert!(nothing > 0 && [(4, 4), (5, 4), (5, 5), (6, 4), (6, 5), (6, 6)].iter().all(|&(a, b)| widths[a][b] > 0), "{nothing} {widths:?}");
    }

    #[test]
    fn numbers_come_out_as_they_went_in() {
        let mut rng = fastrand::Rng::with_seed(13);
        for bits in 1..=8u8 {
            let v: Vec<u16> = (0..4096).map(|_| rng.u16(..1 << bits)).collect();
            let longs = Packed::pack(bits, &v);
            if bits <= 2 {
                let rows = rows(bits, longs.longs());
                assert!((0..4096).all(|i| (rows[i >> 4] >> ((i & 15) * 4) & 15) as u16 == v[i]), "{bits} bits");
            } else if bits >= 5 {
                assert!(bytes(bits, longs.longs()).iter().zip(&v).all(|(a, b)| *a as u16 == *b), "{bits} bits");
            }
        }
    }
}
