//! Chunk column storage.
//!
//! Blocks are kept in the same packed-palette layout vanilla uses on disk and on the wire
//! (values packed into u64s, no value spans two longs), so memory stays small (a typical
//! terrain section is ~2 KiB instead of 8 KiB) and Java encoding is mostly a copy.
//! Block ids are Java block-state ids; Bedrock ids are derived when encoding.

use super::zoomed::{self, Spot, Zoomed};
use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::data::reloaded::{BlockTag, Reloaded};
use super::bricks::{Bricks, Yard};
use super::extra::Extra;
use super::heights::Heights;
use super::lanes;
use super::slim::{Seen, Slim};
use super::veil::Veil;
use super::missing::{self, Missing};
use super::read;
use crate::nbt::{Compound, NbtError, Tag};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

/// How many sections every chunk has room for (see `world::room`).
#[inline]
pub fn sections() -> usize {
    (super::height() >> 4) as usize
}
/// Light is stored for one extra section below and above the world.
#[inline]
pub fn light_sections() -> usize {
    sections() + 2
}
/// The lowest section there is room for.
#[inline]
pub fn min_section() -> i32 {
    super::min_y() >> 4
}

/// The sections of vanilla's overworld, and the light sections.
const USUAL: usize = 24;
const USUAL_LIGHT: usize = USUAL + 2;

/// What a chunk has one of per section, from the bottom up.
///
/// Most of them say the same: the air above the land, the open sky, the dark of the rock. One by one they
/// were 1.1 KB a chunk, beside 5 KB for all that is in it. So each of the first `N` places (all there are,
/// unless a data pack's dimension reaches beyond the heights of vanilla's overworld) has only the number of
/// what is there, and what is alike is there once ([`Stack::gather`]). Whoever writes to a place gets it
/// for that place alone first. The first `K` different ones lie in the chunk itself, and those
/// that do not fit lie elsewhere: reading one is a look at its number more than in a plain row.
#[derive(Clone)]
pub struct Stack<T, const N: usize, const K: usize> {
    /// For each place which it is: one of `few`, or from `K` on of `more`.
    which: [u8; N],
    /// How many places there are beyond `N`.
    tall: u8,
    /// (Those that no place has are `T::nothing`, or what was there last.)
    few: [T; K],
    /// First those of the places beyond `N`, each its own, then what `few` has no room for.
    more: Box<[T]>,
}

/// (As the row it is, so that two that say the same read the same.)
impl<T: Entry + std::fmt::Debug, const N: usize, const K: usize> std::fmt::Debug for Stack<T, N, K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// What can lie in a `Stack`.
pub trait Entry: Clone {
    /// Something that takes no memory elsewhere.
    fn nothing() -> Self;
    /// Whether both are the same number, or the same piece of memory.
    fn same(&self, other: &Self) -> bool;
}

impl Entry for Light {
    fn nothing() -> Self {
        Light::one(0)
    }
    #[inline]
    fn same(&self, other: &Self) -> bool {
        self.0.same(&other.0)
    }
}

impl Entry for Section {
    fn nothing() -> Self {
        Section::empty(0)
    }
    #[inline]
    fn same(&self, other: &Self) -> bool {
        self.blocks.0.same(&other.blocks.0) && self.biomes.0.same(&other.biomes.0) && (self.non_air, self.fluids, self.ticking) == (other.non_air, other.fluids, other.ticking)
    }
}

impl<T: Entry, const N: usize, const K: usize> Stack<T, N, K> {
    /// `n` of them (at least `N`), each made by `f`, which makes the same every time: a number.
    fn new(n: usize, f: impl Fn() -> T) -> Self {
        let tall = u8::try_from(n - N).expect("vanilla has no dimension that is so tall");
        Self { which: [0; N], tall, few: std::array::from_fn(|_| f()), more: (N..n).map(|_| f()).collect() }
    }
    pub fn len(&self) -> usize {
        N + self.tall as usize
    }
    #[inline]
    pub fn get(&self, i: usize) -> Option<&T> {
        (i < self.len()).then(|| &self[i])
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator {
        (0..self.len()).map(|i| &self[i])
    }
    /// Those of `r`, from the bottom up.
    pub fn range(&self, r: std::ops::Range<usize>) -> impl DoubleEndedIterator<Item = &T> + Clone {
        r.map(|i| &self[i])
    }

    /// Where the value of a place lies: in `few`, or `K` further in `more`.
    #[inline]
    fn slot(&self, i: usize) -> usize {
        match self.which.get(i) {
            Some(&w) => w as usize,
            None => {
                assert!(i < self.len(), "there is no section {i}");
                i - N + K
            }
        }
    }

    /// All of them, from the bottom up, each its own from now on.
    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut T> {
        // (In their order: the first `K` places in `few`, the other ones behind the tall ones.)
        let tall = self.tall as usize;
        let own = |i: usize| if i < K { i } else { i + tall };
        if (0..N).any(|i| self.which[i] as usize != own(i)) || self.more.len() != tall + (N - K) {
            let more = self.more[..tall].iter().cloned().chain((K..N).map(|i| self[i].clone())).collect();
            let few = std::array::from_fn(|i| self[i].clone());
            (self.few, self.more) = (few, more);
            self.which = std::array::from_fn(|i| own(i) as u8);
        }
        let (tall, rest) = self.more.split_at_mut(tall);
        self.few.iter_mut().chain(rest).chain(tall)
    }

    /// Those that differ, in some order, and the lowest place that has it. What is changed in one is so in all
    /// places that have it.
    fn each_mut(&mut self) -> impl Iterator<Item = (usize, &mut T)> {
        let (which, tall) = (self.which, self.tall as usize);
        let lowest = move |slot: usize| if (K..K + tall).contains(&slot) { Some(slot - K + N) } else { which.iter().position(|w| *w as usize == slot) };
        self.few.iter_mut().chain(self.more.iter_mut()).enumerate().filter_map(move |(slot, v)| Some((lowest(slot)?, v)))
    }

    /// Keep what is alike only once.
    fn gather(&mut self) {
        let tall = self.tall as usize;
        // Of each place the lowest one that has the same.
        let mut first = [0u8; N];
        let mut n = 0;
        for i in 0..N {
            // (Mostly it is as the one below.)
            let same = (0..i).rev().filter(|&b| first[b] as usize == b).find(|&b| self.which[b] == self.which[i] || self[b].same(&self[i]));
            first[i] = same.unwrap_or(i) as u8;
            n += same.is_none() as usize;
        }
        if n == self.few.len().min(n) + (self.more.len() - tall) {
            return;
        }
        let mut which = [0; N];
        let mut all = Vec::with_capacity(n);
        for i in 0..N {
            which[i] = match first[i] as usize {
                b if b < i => which[b],
                _ => {
                    all.push(std::mem::replace(self.at_mut(self.which[i] as usize), T::nothing()));
                    (if all.len() <= K { all.len() - 1 } else { all.len() - 1 + tall }) as u8
                }
            };
        }
        let mut all = all.into_iter();
        let few = std::array::from_fn(|_| all.next().unwrap_or_else(T::nothing));
        let more = std::mem::take(&mut self.more).into_iter().take(tall).chain(all).collect();
        *self = Self { which, tall: self.tall, few, more };
    }
}

impl<T: Entry, const N: usize, const K: usize> std::ops::Index<usize> for Stack<T, N, K> {
    type Output = T;
    #[inline]
    fn index(&self, i: usize) -> &T {
        let slot = self.slot(i);
        if slot < K { &self.few[slot] } else { &self.more[slot - K] }
    }
}

impl<T: Entry, const N: usize, const K: usize> std::ops::IndexMut<usize> for Stack<T, N, K> {
    #[inline]
    fn index_mut(&mut self, i: usize) -> &mut T {
        let mut slot = self.slot(i);
        if i < N && self.which.iter().filter(|w| **w as usize == slot).count() > 1 {
            slot = self.part(i);
        }
        self.at_mut(slot)
    }
}

impl<T: Entry, const N: usize, const K: usize> Stack<T, N, K> {
    #[inline]
    fn at_mut(&mut self, slot: usize) -> &mut T {
        if slot < K { &mut self.few[slot] } else { &mut self.more[slot - K] }
    }

    /// Give a place its own of what it has together with others. Where it lies now.
    #[cold]
    fn part(&mut self, i: usize) -> usize {
        let own = self[i].clone();
        let tall = self.tall as usize;
        let slot = match (0..K).chain(K + tall..K + self.more.len()).find(|&s| !self.which.contains(&(s as u8))) {
            Some(s) if s < K => {
                self.few[s] = own;
                s
            }
            Some(s) => {
                self.more[s - K] = own;
                s
            }
            None => {
                // (Who writes to one more will write to others: room for some.)
                let more = std::mem::take(&mut self.more);
                let slot = K + more.len();
                let room = (N - K + tall).min(more.len() + 4);
                self.more = more.into_iter().chain([own]).chain(std::iter::repeat_with(T::nothing)).take(room).collect();
                slot
            }
        };
        self.which[i] = slot as u8;
        slot
    }
}

#[inline]
pub fn bits_for(n: usize) -> u8 {
    if n <= 1 { 0 } else { (usize::BITS - (n - 1).leading_zeros()) as u8 }
}

// ---------------------------------------------------------------- packed arrays

/// Numbers of `bits` bits each, as vanilla has them: as many in each long as fit.
#[derive(Clone, Debug)]
pub struct Packed {
    pub bits: u8,
    data: Box<[u64]>,
}

/// The 4096 of a section, to be read. They can be laid out in two ways: as in vanilla, which can
/// be written to, and in cubes (`Bricks`), which take a third of it.
#[derive(Clone, Copy, Debug)]
pub struct Indices<'a> {
    pub bits: u8,
    form: Form<'a>,
}

#[derive(Clone, Copy, Debug)]
enum Form<'a> {
    Longs(&'a [u64]),
    Bricks(&'a Bricks),
    /// Biomes, as the cells they come from.
    Cells(Zoomed<'a>),
}

impl Packed {
    /// How many longs `len` values take.
    #[inline]
    pub fn words(bits: u8, len: usize) -> usize {
        len.div_ceil(64 / bits as usize)
    }
    pub fn new(bits: u8, len: usize) -> Self {
        Self::from_words(bits, vec![0u64; Self::words(bits, len)].into())
    }
    pub fn from_words(bits: u8, data: Box<[u64]>) -> Self {
        Self { bits, data }
    }
    pub fn indices(&self) -> Indices<'_> {
        Indices { bits: self.bits, form: Form::Longs(&self.data) }
    }
    pub fn longs(&self) -> &[u64] {
        &self.data
    }
    /// Such rows with one, two or four bits for each value.
    #[inline(always)]
    pub(super) fn narrow(bits: u8, rows: &[u64; 256], mut out: impl FnMut(u64)) {
        match bits {
            1 => {
                for r in rows.as_chunks::<4>().0 {
                    let mut long = 0;
                    for (i, &w) in r.iter().enumerate() {
                        let w = (w | w >> 3) & 0x0303_0303_0303_0303;
                        let w = (w | w >> 6) & 0x000f_000f_000f_000f;
                        let w = (w | w >> 12) & 0x0000_00ff_0000_00ff;
                        long |= ((w | w >> 24) & 0xffff) << (i * 16);
                    }
                    out(long);
                }
            }
            2 => {
                for r in rows.as_chunks::<2>().0 {
                    let mut long = 0;
                    for (i, &w) in r.iter().enumerate() {
                        let w = (w | w >> 2) & 0x0f0f_0f0f_0f0f_0f0f;
                        let w = (w | w >> 4) & 0x00ff_00ff_00ff_00ff;
                        let w = (w | w >> 8) & 0x0000_ffff_0000_ffff;
                        long |= ((w | w >> 16) & 0xffff_ffff) << (i * 32);
                    }
                    out(long);
                }
            }
            4 => rows.iter().for_each(|&w| out(w)),
            _ => unreachable!("not a width that divides a row"),
        }
    }
    #[inline]
    pub fn get(&self, i: usize) -> u32 {
        Self::value(self.bits, &self.data, i)
    }
    #[inline(always)]
    fn value(bits: u8, data: &[u64], i: usize) -> u32 {
        let (word, sh) = Self::place(bits, i);
        (data[word] >> sh & ((1u64 << bits) - 1)) as u32
    }
    /// The word that value `i` is in, and how far up its bits are.
    #[inline]
    fn place(bits: u8, i: usize) -> (usize, usize) {
        // Dividing by the values per word is what would take longest here, so this multiplies
        // by one over it (right for all `i` below 2^26).
        const ONE_OVER: [u64; 33] = {
            let mut a = [0; 33];
            let mut bits = 1;
            while bits <= 32 {
                a[bits] = (1 << 32) / (64 / bits as u64) + 1;
                bits += 1;
            }
            a
        };
        let bits = bits as usize;
        let word = (i as u64 * ONE_OVER[bits] >> 32) as usize;
        (word, (i - word * (64 / bits)) * bits)
    }
    #[inline]
    pub fn set(&mut self, i: usize, v: u32) {
        let mask = (1u64 << self.bits) - 1;
        let (word, sh) = Self::place(self.bits, i);
        let w = &mut self.data[word];
        *w = (*w & !(mask << sh)) | ((v as u64 & mask) << sh);
    }
    /// All of these values, each of which fits in `bits`.
    pub fn pack(bits: u8, values: &[u16]) -> Self {
        Self::from_words(bits, Self::words_of(bits, values).into())
    }
    fn words_of(bits: u8, values: &[u16]) -> Vec<u64> {
        let word = |c: &[u16]| c.iter().rev().fold(0u64, |w, &v| w << bits | v as u64);
        values.chunks(64 / bits as usize).map(word).collect()
    }
    /// The first `out.len()` values.
    pub fn unpack(&self, out: &mut [u16]) {
        Self::values(self.bits, &self.data, out);
    }
    /// The values of some of its longs.
    #[inline]
    fn values(bits: u8, data: &[u64], out: &mut [u16]) {
        // (For the usual widths the compiler gets to see how many values a word has.)
        #[inline(always)]
        fn words(bits: usize, data: &[u64], out: &mut [u16]) {
            let mask = (1u64 << bits) - 1;
            for (o, &w) in out.chunks_mut(64 / bits).zip(data) {
                o.iter_mut().enumerate().for_each(|(i, o)| *o = (w >> (i * bits) & mask) as u16);
            }
        }
        match bits {
            1 => words(1, data, out),
            2 => words(2, data, out),
            3 => words(3, data, out),
            4 => words(4, data, out),
            5 => words(5, data, out),
            6 => words(6, data, out),
            b => words(b as usize, data, out),
        }
    }
    pub fn from_longs(bits: u8, longs: &[i64], len: usize) -> Option<Self> {
        Self::from_saved(bits, read::Longs::Read(longs), len)
    }
    pub(super) fn from_saved(bits: u8, longs: read::Longs, len: usize) -> Option<Self> {
        (longs.len() == Self::words(bits, len)).then(|| Self::from_words(bits, longs.collect()))
    }
}

impl<'a> Indices<'a> {
    pub fn cubes(bits: u8, bricks: &'a Bricks) -> Self {
        Self { bits, form: Form::Bricks(bricks) }
    }
    #[inline]
    pub fn get(&self, i: usize) -> u32 {
        match self.form {
            Form::Longs(d) => Packed::value(self.bits, d, i),
            Form::Bricks(b) => b.get(i) as u32,
            Form::Cells(z) => z.get(i) as u32,
        }
    }
    /// A section's values as rows of sixteen, four bits each, where one, two or four bits are
    /// what they take: with four, these are vanilla's longs.
    pub(super) fn rows(self) -> Option<Cow<'a, [u64; 256]>> {
        if !matches!(self.bits, 1 | 2 | 4) {
            return None;
        }
        match self.form {
            Form::Bricks(b) => Some(Cow::Owned(b.nibbles())),
            Form::Longs(d) if self.bits == 4 => <&[u64; 256]>::try_from(d).ok().map(Cow::Borrowed),
            Form::Longs(d) => Some(Cow::Owned(lanes::rows(self.bits, d))),
            Form::Cells(z) => {
                let mut all = [0; 4096];
                z.unpack(&mut all);
                let rows = all.as_chunks::<16>().0;
                Some(Cow::Owned(std::array::from_fn(|r| rows[r].iter().rev().fold(0, |row, &v| row << 4 | v as u64))))
            }
        }
    }
    /// The longs of vanilla's layout.
    pub fn longs(self) -> Cow<'a, [u64]> {
        match self.form {
            Form::Longs(d) => Cow::Borrowed(d),
            Form::Bricks(b) if matches!(self.bits, 1 | 2 | 4) => {
                let mut longs = Vec::with_capacity(Packed::words(self.bits, 4096));
                Packed::narrow(self.bits, &b.nibbles(), |w| longs.push(w));
                Cow::Owned(longs)
            }
            Form::Bricks(_) | Form::Cells(_) => {
                let mut all = [0; 4096];
                self.unpack(&mut all);
                Cow::Owned(Packed::words_of(self.bits, &all))
            }
        }
    }
    /// Bytes the indices take.
    #[cfg(test)]
    pub fn size(&self) -> usize {
        match self.form {
            Form::Longs(d) => d.len() * 8,
            Form::Bricks(b) => b.size(),
            Form::Cells(z) => z.raw().len() * 2,
        }
    }
    /// Lays them out in cubes (`Bricks::lay`).
    fn lay(self, most: usize, out: &mut Vec<u16>) -> bool {
        match self.form {
            Form::Longs(d) if (5..=8).contains(&self.bits) => Bricks::lay_bytes(&lanes::bytes(self.bits, d), most, out),
            _ => match self.rows() {
                Some(rows) => Bricks::lay_rows(&rows, most, out),
                None => {
                    let mut all = [0; 4096];
                    self.unpack(&mut all);
                    Bricks::lay(&all, most, out)
                }
            },
        }
    }
    /// A byte for each, where they take five to eight bits.
    pub(super) fn bytes(self) -> Option<[u8; 4096]> {
        if !(5..=8).contains(&self.bits) {
            return None;
        }
        Some(match self.form {
            Form::Longs(d) => lanes::bytes(self.bits, d),
            Form::Bricks(_) | Form::Cells(_) => {
                let mut all = [0; 4096];
                self.unpack(&mut all);
                all.map(|v| v as u8)
            }
        })
    }
    pub fn unpack(&self, out: &mut [u16; 4096]) {
        match self.form {
            Form::Longs(d) => Packed::values(self.bits, d, out),
            Form::Bricks(b) => b.unpack(out),
            Form::Cells(z) => z.unpack(out),
        }
    }
    /// The 256 values of layer `y`, which are put somewhere in `room`.
    pub(super) fn layer<'r>(&self, y: usize, room: &'r mut [u16; 320]) -> &'r [u16; 256] {
        let from = match self.form {
            Form::Longs(data) => {
                // (They may begin and end inside a long.)
                let (word, sh) = Packed::place(self.bits, y << 8);
                Packed::values(self.bits, &data[word..], room);
                sh / self.bits as usize
            }
            Form::Bricks(b) => {
                room[..256].iter_mut().enumerate().for_each(|(i, o)| *o = b.get(y << 8 | i));
                0
            }
            Form::Cells(z) => {
                room[..256].iter_mut().enumerate().for_each(|(i, o)| *o = z.get(y << 8 | i));
                0
            }
        };
        room[from..from + 256].as_array().expect("256 of them")
    }
}

// ---------------------------------------------------------------- paletted storage

/// 4096 values (blocks or biomes) as a palette plus packed indices, like vanilla.
/// Blocks use at least 4 bits per index, biomes at least 1. Where all are one value there is
/// only that. What nobody has written to for a while (`Chunk::settle`) is in cubes.
#[derive(Clone)]
pub struct Blocks(Slim<Plain>);

/// A palette and indices that can be written to.
#[derive(Clone)]
struct Plain {
    palette: Vec<u16>,
    idx: Packed,
}

/// How a section's blocks or biomes are made up.
#[derive(Debug)]
pub enum Inside<'a> {
    One(u16),
    Many(&'a [u16], Indices<'a>),
}

pub const BLOCK_MIN_BITS: u8 = 4;
pub const BIOME_MIN_BITS: u8 = 1;

impl std::fmt::Debug for Blocks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.look().fmt(f)
    }
}

impl Blocks {
    pub const fn one(v: u16) -> Self {
        Self(Slim::number(v))
    }
    pub fn many(palette: Vec<u16>, idx: Packed) -> Self {
        Self(Slim::plain(Plain { palette, idx }))
    }
    /// Cubes that have a palette with them (`Bricks::with_palette`).
    pub fn cubes(b: Bricks) -> Self {
        Self(Slim::cubes(b))
    }
    /// Biomes as the cells they come from (`zoomed::lay`).
    pub fn cells(b: Bricks) -> Self {
        Self(Slim::cells(b))
    }
    #[inline]
    pub fn look(&self) -> Inside<'_> {
        match self.0.see() {
            Seen::Number(v) => Inside::One(v),
            Seen::Plain(p) => Inside::Many(&p.palette, p.idx.indices()),
            Seen::Cubes(b) => {
                let (palette, bits) = b.palette();
                Inside::Many(palette, Indices::cubes(bits, b))
            }
            Seen::Cells(raw) => {
                let z = Zoomed::new(raw);
                let (palette, bits) = z.palette();
                Inside::Many(palette, Indices { bits, form: Form::Cells(z) })
            }
            Seen::Veiled(v) => {
                let b = v.open();
                let (palette, bits) = b.palette();
                Inside::Many(palette, Indices::cubes(bits, b))
            }
        }
    }
    #[cfg(test)]
    pub(super) fn veil_mut(&mut self) -> Option<&mut Veil> {
        self.0.veil_mut()
    }
    /// The cubes, if it is laid out so.
    pub fn bricks(&self) -> Option<&Bricks> {
        match self.0.see() {
            Seen::Cubes(b) => Some(b),
            Seen::Veiled(v) => Some(v.open()),
            _ => None,
        }
    }
    pub fn veil(&self) -> Option<&Veil> {
        match self.0.see() {
            Seen::Veiled(v) => Some(v),
            _ => None,
        }
    }
    pub fn behind(v: Veil) -> Self {
        Blocks(Slim::veiled(Box::new(v)))
    }
    /// The cells they come from, if that is what is kept.
    pub fn zoomed(&self) -> Option<Zoomed<'_>> {
        match self.0.see() {
            Seen::Cells(raw) => Some(Zoomed::new(raw)),
            _ => None,
        }
    }
    /// All values there may be: the palette may still hold some no block uses any more.
    fn kinds<R>(&self, f: impl FnOnce(&[u16]) -> R) -> R {
        if let Seen::Veiled(v) = self.0.see() {
            return f(v.palette());
        }
        match self.look() {
            Inside::One(v) => f(&[v]),
            Inside::Many(palette, _) => f(palette),
        }
    }
    #[inline]
    pub fn get(&self, i: usize) -> u16 {
        match self.0.see() {
            Seen::Number(v) => v,
            Seen::Plain(p) => p.palette[p.idx.get(i) as usize],
            Seen::Cubes(b) => b.palette().0[b.get(i) as usize],
            Seen::Cells(raw) => {
                let z = Zoomed::new(raw);
                z.palette().0[z.get(i) as usize]
            }
            Seen::Veiled(v) => v.get(i),
        }
    }
    /// What `f` says of block `i`. It may be asked about others too, and should not take long: this is
    /// how to find out whether a block is of some sort where nobody needs to know which rock it is (`Veil`).
    #[inline]
    pub fn tell<R: PartialEq>(&self, i: usize, f: impl Fn(u16) -> R) -> R {
        match self.0.see() {
            Seen::Veiled(v) => v.tell(i, f),
            _ => f(self.get(i)),
        }
    }
    /// The 4 x 4 x 4 blocks that block `i` is among.
    pub fn cube(&self, i: usize) -> [u16; 64] {
        match self.0.see() {
            Seen::Number(v) => [v; 64],
            Seen::Plain(p) => {
                let from = i & !0x333;
                std::array::from_fn(|n| p.palette[p.idx.get(from | (n & 0x30) << 4 | (n & 0xc) << 2 | n & 3) as usize])
            }
            Seen::Cubes(b) => {
                let palette = b.palette().0;
                match b.cube(i) {
                    Ok(one) => [palette[one as usize]; 64],
                    Err(all) => all.map(|v| palette[v as usize]),
                }
            }
            Seen::Veiled(v) => match (v.palette(), v.cube(i)) {
                (palette, Ok(one)) => [palette[one as usize]; 64],
                (palette, Err(all)) => all.map(|v| palette[v as usize]),
            },
            Seen::Cells(_) => std::array::from_fn(|n| self.get(i & !0x333 | (n & 0x30) << 4 | (n & 0xc) << 2 | n & 3)),
        }
    }
    /// Its rows of sixteen blocks, four bits each, and what the numbers stand for, if that is how
    /// they lie there.
    #[inline]
    pub(super) fn plain_rows(&self) -> Option<(&[u64; 256], &[u16])> {
        match self.0.see() {
            Seen::Plain(p) if p.idx.bits == 4 => Some((p.idx.data.as_array()?, &p.palette)),
            _ => None,
        }
    }
    /// Layer `y` of a section: a number for each block, and what the numbers stand for (that in
    /// `one`, if there is only one).
    pub(super) fn layer<'a>(&'a self, y: usize, room: &'a mut [u16; 320], one: &'a mut u16) -> (&'a [u16; 256], &'a [u16]) {
        match self.look() {
            Inside::One(v) => {
                room[..256].fill(0);
                *one = v;
                (room[..256].as_array().expect("256 of them"), std::slice::from_ref(one))
            }
            Inside::Many(palette, idx) => (idx.layer(y, room), palette),
        }
    }

    /// Whether any value may pass the test (vanilla `maybeHas`): the palette may still
    /// hold values no block uses any more.
    pub fn may_have(&self, f: impl Fn(u16) -> bool) -> bool {
        self.kinds(|k| k.iter().any(|&s| f(s)))
    }

    /// Which blocks of some layers are such, a bit each: 4 x 64 a layer, x fastest. (Of the
    /// other layers nothing is said.) None if no block is.
    pub fn which(&self, is: impl Fn(u16) -> bool, layers: std::ops::Range<usize>) -> Option<[[u64; 4]; 16]> {
        let mut rows = [0; 256];
        if let Seen::Plain(_) = self.0.see()
            && let Inside::Many(palette, idx) = self.look()
            && layers.len() <= 4
        {
            // (Few are looked at one by one.)
            let such: Vec<bool> = palette.iter().map(|&v| is(v)).collect();
            if !such.contains(&true) {
                return None;
            }
            let mut room = [0; 320];
            for y in layers {
                for (row, idx) in rows[y << 4..].iter_mut().zip(idx.layer(y, &mut room).as_chunks::<16>().0) {
                    *row = idx.iter().rev().fold(0, |all, &i| all << 1 | such[i as usize] as u16);
                }
            }
        } else {
            let of = (layers.start / 4..layers.end.div_ceil(4)).fold(0, |all, y| all | 0xffff << (y * 16));
            match self.which_of(is, of, None, &mut rows) {
                Some(false) => return None,
                Some(true) => return Some([[u64::MAX; 4]; 16]),
                None => {}
            }
        }
        let long = |i: usize| rows[i * 4..i * 4 + 4].iter().rev().fold(0, |all, &r| all << 16 | r as u64);
        Some(std::array::from_fn(|y| std::array::from_fn(|i| long(y * 4 + i))))
    }

    /// Which blocks are such, a bit each: rows (y << 4 | z), x lowest. If all are, or none, that is
    /// the answer, and nothing is written. The section may lie beside what is worked on, so many chunks
    /// away along x and z: then only the two rows or columns at that side are sure to be right.
    pub(super) fn which_beside(&self, is: impl Fn(u16) -> bool, [dx, dz]: [i32; 2], rows: &mut lanes::Rows) -> Option<bool> {
        self.which_of(is, Self::cubes_at([-dx, -dz]), [Some(14), None, Some(0)][(dz + 1) as usize], rows)
    }

    /// The same where only the four rows or columns are sure to be right that lie at the side to such a chunk.
    pub(super) fn which_at(&self, is: impl Fn(u16) -> bool, side: [i32; 2], rows: &mut lanes::Rows) -> Option<bool> {
        self.which_of(is, Self::cubes_at(side), None, rows)
    }

    /// The same where only the rows and columns of a box are sure to be right, from one of its corners to the other.
    pub(super) fn which_in(&self, is: impl Fn(u16) -> bool, from: [i32; 3], to: [i32; 3], rows: &mut lanes::Rows) -> Option<bool> {
        let [x, y, z] = std::array::from_fn(|a| (0xf << (from[a] >> 2) & 0xf >> (3 - (to[a] >> 2))) as u64);
        // (`of` for each bit of `at`, so many bits apart.)
        let spread = |at: u64, of: u64, apart: u64| (0..4).filter(|i| at >> i & 1 != 0).fold(0, |all, i| all | of << (i * apart));
        self.which_of(is, spread(y, spread(z, x, 4), 16), None, rows)
    }

    /// The cubes of a section at the side to the chunk so many chunks away (`Bricks::which`).
    fn cubes_at([dx, dz]: [i32; 2]) -> u64 {
        // Of a layer of them.
        let x: u64 = [0x1111, 0xffff, 0x8888][(dx + 1) as usize];
        let z: u64 = [0x000f, 0xffff, 0xf000][(dz + 1) as usize];
        (x & z) * 0x1_0001_0001_0001
    }

    /// `of`: which cubes are asked for (`Bricks::which`); `two`: that only two rows of each layer are,
    /// from this one on.
    fn which_of(&self, is: impl Fn(u16) -> bool, of: u64, two: Option<usize>, rows: &mut lanes::Rows) -> Option<bool> {
        if let Seen::Veiled(v) = self.0.see() {
            let palette = v.palette();
            let such = palette.iter().rev().fold(0u64, |all, &v| all << 1 | is(v) as u64);
            if such == 0 || such.count_ones() as usize == palette.len() {
                return Some(such != 0);
            }
            v.for_such(such).which(such, of, rows);
            return None;
        }
        let (palette, idx) = match self.look() {
            Inside::One(v) => return Some(is(v)),
            Inside::Many(palette, idx) => (palette, idx),
        };
        if palette.len() > lanes::KINDS || matches!(idx.form, Form::Cells(_)) {
            let such: Vec<bool> = palette.iter().map(|&v| is(v)).collect();
            for (r, row) in rows.iter_mut().enumerate().filter(|(r, _)| of >> (r >> 6 << 4) & 0xffff != 0) {
                *row = (0..16).rev().fold(0, |all, x| all << 1 | such[idx.get(r << 4 | x) as usize] as u16);
            }
            return None;
        }
        let such = palette.iter().rev().fold(0u64, |all, &v| all << 1 | is(v) as u64);
        if such == 0 || such.count_ones() as usize == palette.len() {
            return Some(such != 0);
        }
        match (idx.form, two) {
            (Form::Bricks(b), _) => b.which(such, of, rows),
            (Form::Longs(longs), None) => lanes::which(idx.bits, longs, such, palette.len(), rows),
            (Form::Longs(longs), Some(first)) => lanes::which_two(idx.bits, longs, such, palette.len(), first, rows),
            (Form::Cells(_), _) => unreachable!("these were looked at one by one"),
        }
        None
    }

    /// The section with the commonest of all blocks of `hidden` (as for `which_beside`) in place of each of
    /// them, and which that is. None if there is but one kind of them.
    pub(super) fn leave_out(&self, hidden: &lanes::Rows, min_bits: u8) -> Option<(Blocks, u16)> {
        let Inside::Many(palette, idx) = self.look() else { return None };
        if palette.len() > lanes::KINDS || !(4..=6).contains(&idx.bits) {
            return self.leave_out_slowly(hidden, min_bits);
        }
        let left = lanes::leave_out(idx.bits, &idx.longs(), hidden, palette.len(), min_bits)?;
        let filler = palette[left.filler];
        if left.kinds.count_ones() == 1 {
            return Some((Blocks::one(filler), filler));
        }
        let palette = palette.iter().enumerate().filter(|(i, _)| left.kinds >> i & 1 != 0).map(|(_, &v)| v).collect();
        Some((Blocks::many(palette, Packed::from_words(left.bits, left.longs.into())), filler))
    }

    /// The same block by block, for sections of very many kinds (and for tests).
    pub(super) fn leave_out_slowly(&self, hidden: &lanes::Rows, min_bits: u8) -> Option<(Blocks, u16)> {
        let Inside::Many(palette, idx) = self.look() else { return None };
        let mut at = [0; 4096];
        idx.unpack(&mut at);
        let is_hidden = |i: usize| hidden[i >> 4] >> (i & 15) & 1 != 0;
        // How often each block is there: hidden, and where it can be seen.
        let (mut deep, mut seen) = (vec![0u32; palette.len()], vec![0u32; palette.len()]);
        for (i, &p) in at.iter().enumerate() {
            if is_hidden(i) { deep[p as usize] += 1 } else { seen[p as usize] += 1 }
        }
        if deep.iter().filter(|&&n| n > 0).count() < 2 {
            return None;
        }
        let most = (0..deep.len()).max_by_key(|&p| (deep[p], std::cmp::Reverse(p)))?;
        // (What is not to be seen any more leaves the palette.)
        let (mut place, mut left) = (vec![0u16; palette.len()], Vec::new());
        for (p, &state) in palette.iter().enumerate() {
            if seen[p] > 0 || p == most {
                place[p] = left.len() as u16;
                left.push(state);
            }
        }
        for (i, p) in at.iter_mut().enumerate() {
            *p = place[if is_hidden(i) { most } else { *p as usize }];
        }
        let filler = palette[most];
        Some((if left.len() == 1 { Blocks::one(filler) } else { Blocks::from_compact(left, Some(at.to_vec()), min_bits) }, filler))
    }

    pub fn set(&mut self, i: usize, v: u16, min_bits: u8) -> u16 {
        let old = self.get(i);
        if old == v {
            return old;
        }
        match self.look() {
            Inside::One(_) => *self = Self::many(vec![old], Packed::new(min_bits.max(1), 4096)),
            Inside::Many(palette, idx) if !matches!(idx.form, Form::Longs(_)) => *self = Self::many(palette.to_vec(), Packed::from_words(idx.bits, idx.longs().into())),
            Inside::Many(..) => {}
        }
        let Plain { palette, idx } = self.0.plain_mut().expect("laid out to be written to");
        let p = match palette.iter().position(|&x| x == v) {
            Some(p) => p,
            None => {
                palette.push(v);
                if palette.len() > 1 << idx.bits {
                    let nb = bits_for(palette.len()).max(min_bits);
                    let mut n = Packed::new(nb, 4096);
                    for j in 0..4096 {
                        n.set(j, idx.get(j));
                    }
                    *idx = n;
                }
                palette.len() - 1
            }
        };
        idx.set(i, p as u32);
        old
    }

    /// Palette in first-seen order with indices, dropping unused entries.
    pub fn compact(&self) -> (Vec<u16>, Option<Vec<u16>>) {
        match self.look() {
            Inside::One(v) => (vec![v], None),
            Inside::Many(..) => {
                let mut out = vec![0; 4096];
                let (pal, one) = self.compact_into((&mut out[..]).try_into().unwrap());
                (pal, (!one).then_some(out))
            }
        }
    }

    /// The same with the indices in `out`; the other half says that all is one value (and `out`
    /// is left alone).
    pub(super) fn compact_into(&self, out: &mut [u16; 4096]) -> (Vec<u16>, bool) {
        const NEW: u16 = u16::MAX;
        let (palette, idx) = match self.look() {
            Inside::One(v) => return (vec![v], true),
            Inside::Many(palette, idx) => (palette, idx),
        };
        let mut place = vec![NEW; palette.len()];
        let mut pal = Vec::with_capacity(palette.len());
        idx.unpack(out);
        for v in out.iter_mut() {
            let p = *v as usize;
            if place[p] == NEW {
                place[p] = pal.len() as u16;
                pal.push(palette[p]);
            }
            *v = place[p];
        }
        let one = pal.len() == 1;
        (pal, one)
    }

    pub fn from_compact(pal: Vec<u16>, idx: Option<Vec<u16>>, min_bits: u8) -> Self {
        match idx {
            None => Self::one(pal[0]),
            Some(v) => {
                let idx = Packed::pack(bits_for(pal.len()).max(min_bits), &v);
                Self::many(pal, idx)
            }
        }
    }
}

// ---------------------------------------------------------------- light

/// The light levels of a section.
#[derive(Clone)]
pub struct Light(Slim<Levels>);

/// Two levels in a byte, as vanilla has them.
#[derive(Clone)]
#[repr(align(8))]
struct Levels([u8; 2048]);

/// How a section's light is made up.
#[derive(Debug)]
pub enum Lit<'a> {
    One(u8),
    Array(&'a [u8; 2048]),
    /// An array nobody has written to for a while (`Chunk::settle`).
    Bricks(&'a Bricks),
}

impl std::fmt::Debug for Light {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.look().fmt(f)
    }
}

impl Light {
    /// The same level everywhere.
    pub const fn one(v: u8) -> Light {
        Light(Slim::number(v as u16))
    }
    /// Two levels in a byte.
    pub fn array(levels: [u8; 2048]) -> Light {
        Light(Slim::plain(Levels(levels)))
    }
    pub fn cubes(b: Bricks) -> Light {
        Light(Slim::cubes(b))
    }
    #[inline]
    pub fn look(&self) -> Lit<'_> {
        match self.0.see() {
            Seen::Number(v) => Lit::One(v as u8),
            Seen::Plain(a) => Lit::Array(&a.0),
            Seen::Cubes(b) => Lit::Bricks(b),
            Seen::Cells(_) | Seen::Veiled(_) => unreachable!("light has no cells and no rock"),
        }
    }
    #[inline]
    pub fn get(&self, i: usize) -> u8 {
        match self.look() {
            Lit::One(v) => v,
            Lit::Array(a) => (a[i >> 1] >> ((i & 1) * 4)) & 15,
            Lit::Bricks(b) => b.get(i) as u8,
        }
    }
    /// All of them, two in a byte, to be written to.
    pub fn array_mut(&mut self) -> &mut [u8; 2048] {
        if !matches!(self.look(), Lit::Array(_)) {
            *self = Self::array(self.levels());
        }
        &mut self.0.plain_mut().expect("just laid out so").0
    }
    #[inline]
    pub fn set(&mut self, i: usize, v: u8) {
        if !matches!(self.look(), Lit::Array(_)) && self.get(i) == v {
            return;
        }
        let a = self.array_mut();
        let sh = (i & 1) * 4;
        a[i >> 1] = (a[i >> 1] & !(15 << sh)) | (v << sh);
    }
    /// Collapse an array that has become uniform.
    pub fn normalize(&mut self) {
        if let Lit::Array(a) = self.look() {
            let b = a[0];
            if (b & 15) == (b >> 4) && a.iter().all(|&x| x == b) {
                *self = Light::one(b & 15);
            }
        }
    }
    /// The one level there is, if it is known that there is no other.
    #[inline]
    pub fn uniform(&self) -> Option<u8> {
        match self.look() {
            Lit::One(v) => Some(v),
            Lit::Array(_) | Lit::Bricks(_) => None,
        }
    }
    /// The one level of the lowest 16x16 blocks, if they are all the same.
    pub fn lowest_layer(&self) -> Option<u8> {
        match self.look() {
            Lit::One(v) => Some(v),
            Lit::Array(a) => (a[0] & 15 == a[0] >> 4 && a[..128].iter().all(|&b| b == a[0])).then_some(a[0] & 15),
            Lit::Bricks(b) => (1..256).all(|i| b.get(i) == b.get(0)).then(|| b.get(0) as u8),
        }
    }
    /// Those of layer `y` along a side of the section (its face: 5 and 4 are the last and first
    /// in x, 3 and 2 those in z), four bits each.
    #[inline]
    pub fn edge(&self, y: usize, side: usize) -> u64 {
        match (self.look(), side) {
            (Lit::One(v), _) => v as u64 * 0x1111_1111_1111_1111,
            (Lit::Array(a), 2 | 3) => u64::from_le_bytes(*a.as_chunks::<8>().0[y * 16 + (side & 1) * 15..].first().expect("a row")),
            (Lit::Array(a), _) => {
                // (The first or the last of each row's eight bytes.)
                let sh = (side & 1) * 4;
                a[y * 128..][..128].as_chunks::<8>().0.iter().rev().fold(0, |all, row| all << 4 | (row[(side & 1) * 7] >> sh & 15) as u64)
            }
            (Lit::Bricks(b), 2 | 3) => b.line(y << 8 | (side & 1) * 0xf0, true),
            (Lit::Bricks(b), _) => b.line(y << 8 | (side & 1) * 15, false),
        }
    }
    /// All of them, two in a byte.
    pub fn levels(&self) -> [u8; 2048] {
        match self.look() {
            Lit::One(v) => [v << 4 | v; 2048],
            Lit::Array(a) => *a,
            Lit::Bricks(b) => {
                let mut a = [0; 2048];
                a.as_chunks_mut::<8>().0.iter_mut().zip(b.nibbles()).for_each(|(a, row)| *a = row.to_le_bytes());
                a
            }
        }
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2048);
        self.write(&mut out);
        out
    }
    pub fn write(&self, out: &mut Vec<u8>) {
        match self.look() {
            Lit::One(v) => out.resize(out.len() + 2048, v | (v << 4)),
            Lit::Array(a) => out.extend_from_slice(a),
            Lit::Bricks(b) => out.extend_from_slice(b.nibbles().map(u64::to_le_bytes).as_flattened()),
        }
    }
}

// ---------------------------------------------------------------- heightmaps

pub const HM_WORLD_SURFACE: usize = 0;
pub const HM_MOTION_BLOCKING: usize = 1;
pub const HM_MOTION_BLOCKING_NO_LEAVES: usize = 2;
pub const HM_OCEAN_FLOOR: usize = 3;
pub const HM_NAMES: [&str; 4] = ["WORLD_SURFACE", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES", "OCEAN_FLOOR"];

/// Per block state, a bit for each height map (`HM_*`) it counts for (`Heightmap.Types`).
fn hm_bits() -> &'static [u8] {
    static T: Reloaded<Vec<u8>> = Reloaded::new();
    T.get_or_init(|| {
        let r = registry();
        let (motion, no_leaves) = (BlockTag::new("blocks_motion_in_heightmap"), BlockTag::new("blocks_motion_in_heightmap_no_leaves"));
        (0..r.info.len() as u16)
            .map(|s| {
                let (i, b) = (r.info(s), r.block_index(s));
                // (The tags do not know the plugins' blocks.)
                let own = r.is_custom(s) && i.has(flag::SOLID);
                let (motion, no_leaves) = (own || motion.has(b), own || no_leaves.has(b));
                let wet = i.has(flag::HAS_FLUID);
                (!i.has(flag::AIR) as u8) << HM_WORLD_SURFACE
                    | ((motion || wet) as u8) << HM_MOTION_BLOCKING
                    | ((no_leaves || wet) as u8) << HM_MOTION_BLOCKING_NO_LEAVES
                    | (motion as u8) << HM_OCEAN_FLOOR
            })
            .collect()
    })
}

/// The blocks of a section, for `tops`.
pub enum Rows<'a> {
    All(u16),
    Each(&'a [u16; 4096]),
    /// They were put in the room.
    Room,
}

/// The height maps (`HM_*`) of so many sections: how many layers there are up to the highest block
/// that counts, 0 if none does. `section` is asked for the highest first, and may lay it out in the
/// room it is given.
///
/// This goes down layer by layer with those columns that have not met all four kinds yet: the
/// blocks of a layer lie side by side, those of a column far apart.
pub fn tops<'a>(sections: usize, section: impl Fn(usize, &mut [u16; 4096]) -> Rows<'a>) -> [[u16; 256]; 4] {
    let bits = hm_bits();
    let mut out = [[0; 256]; 4];
    let mut columns: [u8; 256] = std::array::from_fn(|i| i as u8);
    let (mut n, mut open) = (256, [0b1111u8; 256]);
    let mut layer = |height: usize, at: &[u16; 256]| {
        let mut left = 0;
        for i in 0..n {
            let c = columns[i] as usize;
            let met = open[c] & bits[at[c] as usize];
            if met != 0 {
                for (kind, tops) in out.iter_mut().enumerate() {
                    if met >> kind & 1 != 0 {
                        tops[c] = height as u16;
                    }
                }
                open[c] &= !met;
            }
            columns[left] = c as u8;
            left += (open[c] != 0) as usize;
        }
        n = left;
        n > 0
    };
    let mut room = [0; 4096];
    for s in (0..sections).rev() {
        let blocks = match section(s, &mut room) {
            Rows::All(b) if bits[b as usize] == 0 => continue,
            // (What its highest layer does not meet the others don't either.)
            Rows::All(b) if layer(s * 16 + 16, &[b; 256]) => continue,
            Rows::All(_) => break,
            Rows::Each(blocks) => blocks,
            Rows::Room => &room,
        };
        if !blocks.as_chunks::<256>().0.iter().enumerate().rev().all(|(y, at)| layer(s * 16 + y + 1, at)) {
            break;
        }
    }
    out
}

/// How many of these blocks are not air.
pub fn not_air(blocks: &[u16; 4096]) -> u16 {
    let bits = hm_bits();
    blocks.iter().map(|&b| (bits[b as usize] >> HM_WORLD_SURFACE & 1) as u16).sum()
}

/// Vanilla `Heightmap.Types.MOTION_BLOCKING`'s test: blocks motion or holds a fluid.
pub fn motion_blocking(s: u16) -> bool {
    hm_test(HM_MOTION_BLOCKING, s)
}
/// Whether a height map (`HM_*`) stops at a block.
#[inline]
pub fn hm_test(kind: usize, s: u16) -> bool {
    hm_bits()[s as usize] >> kind & 1 != 0
}

// ---------------------------------------------------------------- sections & chunk

#[derive(Clone, Debug)]
pub struct Section {
    pub blocks: Blocks,
    /// Biome registry index per block (26.x stores biomes at block resolution).
    pub biomes: Blocks,
    pub non_air: u16,
    pub fluids: u16,
    /// Blocks (and lava) that take random ticks (vanilla `isRandomlyTicking`).
    pub ticking: u16,
}

/// Whether a state takes random ticks: the block itself or its fluid (lava).
#[inline]
pub fn random_ticks(state: u16) -> bool {
    registry().info(state).has(flag::RANDOM_TICKS) || crate::data::behavior::fluid(state).0 == crate::data::behavior::LAVA
}

impl Section {
    pub fn empty(biome: u8) -> Self {
        Self { blocks: Blocks::one(ids::AIR), biomes: Blocks::one(biome as u16), non_air: 0, fluids: 0, ticking: 0 }
    }
    pub fn recount(&mut self) {
        self.count(None);
    }
    /// The same; `known` are the blocks' places in the palette, if they are at hand.
    fn count(&mut self, known: Option<&[u16; 4096]>) {
        // The three numbers beside each other in one, so that a block is one addition.
        const FLUID: u32 = 16;
        const TICKS: u32 = 32;
        let r = registry();
        let what = |&s: &u16| {
            let i = r.info(s);
            !i.has(flag::AIR) as u64 | (i.has(flag::HAS_FLUID) as u64) << FLUID | (random_ticks(s) as u64) << TICKS
        };
        let what: Vec<u64> = self.blocks.kinds(|k| k.iter().map(what).collect());
        let sum: u64 = match self.blocks.look() {
            Inside::Many(_, idx) if what.iter().any(|w| *w != what[0]) => {
                let mut all = [0; 4096];
                let all = known.unwrap_or_else(|| {
                    idx.unpack(&mut all);
                    &all
                });
                all.iter().map(|&i| what[i as usize]).sum()
            }
            // (All count alike, as in most of the rock.)
            _ => what[0] * 4096,
        };
        self.non_air = sum as u16;
        self.fluids = (sum >> FLUID) as u16;
        self.ticking = (sum >> TICKS) as u16;
    }
    pub fn is_empty(&self) -> bool {
        self.non_air == 0
    }
}

#[derive(Clone, Debug)]
pub struct Chunk {
    pub sections: Stack<Section, USUAL, 11>,
    pub sky: Stack<Light, USUAL_LIGHT, 6>,
    pub block_light: Stack<Light, USUAL_LIGHT, 6>,
    /// Per column: (height of the first free block above the top match) - `world::min_y()`
    /// (`top` has the height itself).
    pub heightmaps: Heights,
    /// Keyed by (y - `world::min_y()`) << 8 | z << 4 | x.
    pub block_entities: BTreeMap<u32, Compound>,
    /// Vanilla chunk fields Flint does not interpret, written back unchanged.
    pub extra: Extra,
    /// The scheduled ticks new land came with. The world takes them when it gets the chunk.
    pub fresh: Option<Arc<super::ticks::Fresh>>,
    /// Blocks of plugins that are not here: a stand-in is in their places, and they are
    /// saved as what they were.
    pub missing: Option<Box<Missing>>,
    /// It was read from a file that has no light of it (relit.rs).
    pub unlit: bool,
    /// The dimension the chunk belongs to (its build range inside the storage, sky light).
    pub dim: super::dim::Dim,
}

#[inline]
pub fn be_key(x: i32, y: i32, z: i32) -> u32 {
    (((y - super::min_y()) as u32) << 8) | (((z & 15) as u32) << 4) | (x & 15) as u32
}

/// Some of a chunk's values (`Chunk::settle`).
enum Laid<'a> {
    Blocks(&'a mut Blocks),
    /// (And of which section, the lowest there is being 0.)
    Biomes(&'a mut Blocks, i32),
    Light(&'a mut Light),
    Heights(&'a mut Heights),
    /// One of the two of a `Veil`.
    Piece(&'a mut Bricks),
}

impl Laid<'_> {
    /// What it is in the yard, if it lies there, and whether that is the cells of biomes.
    fn raw(&self) -> Option<(&[u16], bool)> {
        if let Laid::Biomes(b, _) = self
            && let Some(z) = b.zoomed()
        {
            return Some((z.raw(), true));
        }
        self.bricks().map(|b| (b.raw(), false))
    }
    /// The cubes, or bytes of heights, if it lies in the yard.
    fn bricks(&self) -> Option<&Bricks> {
        match self {
            Laid::Blocks(b) | Laid::Biomes(b, _) => b.bricks(),
            Laid::Light(l) => match l.look() {
                Lit::Bricks(b) => Some(b),
                _ => None,
            },
            Laid::Heights(h) => h.small(),
            Laid::Piece(b) => Some(&**b),
        }
    }
    /// Writes them behind `out` as they will lie in the yard (`Yard::put`), unless they are
    /// smaller as they are. `at`: where the chunk is, if that is known. Whether what is there now is
    /// the cells of biomes.
    fn lay(&self, at: Option<Spot>, out: &mut Vec<u16>) -> bool {
        if let Some((raw, cells)) = self.raw() {
            out.extend_from_slice(raw);
            return cells;
        }
        match self {
            Laid::Blocks(b) | Laid::Biomes(b, _) => {
                let Inside::Many(palette, idx) = b.look() else { return false };
                if let (Laid::Biomes(_, section), Some(at)) = (self, at) {
                    let mut all = [0; 4096];
                    idx.unpack(&mut all);
                    if zoomed::lay(&all, palette, idx.bits, at, min_section() + section, out) {
                        return true;
                    }
                }
                if idx.lay(Packed::words(idx.bits, 4096) * 8 - 1, out) {
                    Bricks::with_palette(palette, idx.bits, out);
                }
            }
            Laid::Light(l) => {
                let Lit::Array(a) = l.look() else { return false };
                let eight = a.as_chunks::<8>().0;
                Bricks::lay_rows(&std::array::from_fn(|r| u64::from_le_bytes(eight[r])), 2047, out);
            }
            Laid::Heights(h) => h.lay(out),
            Laid::Piece(_) => unreachable!("it lies there"),
        }
        false
    }
    fn set(self, new: Bricks, cells: bool) {
        match self {
            Laid::Biomes(b, _) if cells => *b = Blocks::cells(new),
            Laid::Blocks(b) | Laid::Biomes(b, _) => *b = Blocks::cubes(new),
            Laid::Light(l) => *l = Light::cubes(new),
            Laid::Heights(h) => *h = Heights::Small(new),
            Laid::Piece(b) => *b = new,
        }
    }
}

impl Chunk {
    /// Lay everything out in cubes (`Bricks`) that has not been, since it was made or written
    /// to last, and the height maps in bytes: one block of memory for all of them. Nothing about
    /// the chunk is another for it. Whoever knows where the chunk is says so: then biomes are kept
    /// as the cells they come from.
    pub fn settle(&mut self, at: Option<Spot>) {
        self.extra.settle();
        if self.values().any(|v| v.raw().is_none()) {
            self.move_together(at, Yard::new);
        }
        self.gather();
    }

    /// Keep once what is alike in several sections.
    pub(super) fn gather(&mut self) {
        self.sections.gather();
        self.sky.gather();
        self.block_light.gather();
    }

    /// Of a chunk around which the game goes on, but in which nobody has changed anything for a while:
    /// what its rock is made of goes behind a `Veil`. Nothing about the chunk is another for it.
    pub fn veil(&mut self, at: Spot) {
        let mut new = false;
        for (_, s) in self.sections.each_mut() {
            if let Seen::Cubes(b) = s.blocks.0.see()
                && let Some(v) = Veil::new(b)
            {
                s.blocks = Blocks::behind(v);
                new = true;
            }
        }
        if new {
            self.move_together(Some(at), Yard::close_by);
            self.gather();
        }
    }

    /// The same chunk without any `Veil`, for who goes over all of it once: the chunk itself stays as it is.
    pub fn unveiled(self: Arc<Self>) -> Arc<Self> {
        if !self.sections.iter().any(|s| s.blocks.veil().is_some()) {
            return self;
        }
        let mut c = Arc::unwrap_or_clone(self);
        for (_, s) in c.sections.each_mut() {
            if let Some(v) = s.blocks.veil() {
                s.blocks = Blocks::cubes(v.glance());
            }
        }
        Arc::new(c)
    }

    /// Which rock somebody had to know is only packed again, if nobody has asked for it since the last time.
    pub fn close_veils(&mut self) {
        self.sections.each_mut().filter_map(|(_, s)| s.blocks.0.veil_mut()).for_each(Veil::close);
    }

    /// Of a chunk that has been as it is for a while, and will most likely stay so: if much of the memory around
    /// it is not used, it is copied to where all of it is. Whether it was.
    pub fn close_up(&mut self) -> bool {
        // (All of it lies in one block, or it was not settled.)
        let loose = self.values().find_map(|v| v.bricks().map(Bricks::lies_loosely)) == Some(true);
        if loose {
            self.move_together(None, Yard::close_by);
        }
        loose
    }

    /// `close_up` wherever it lies.
    #[cfg(test)]
    pub fn move_close(&mut self) {
        self.move_together(None, Yard::close_by);
    }

    /// Lay all that can be laid out in cubes into one block of memory, a `new` one, whether it lay in one before or not.
    fn move_together(&mut self, at: Option<Spot>, new: impl FnOnce(usize) -> Yard) {
        thread_local!(static ROOM: RefCell<(Vec<u16>, Vec<(Range<usize>, bool)>)> = const { RefCell::new((Vec::new(), Vec::new())) });
        ROOM.with_borrow_mut(|(out, places)| {
            out.clear();
            places.clear();
            let mut room = 0;
            for v in self.values() {
                let from = out.len();
                let cells = v.lay(at, out);
                // (Nothing of it: it is smaller as it is.) The light of the sections of a hill, and
                // their biomes, are often the same.
                let now = &out[from..];
                let place = match places.iter().find(|(p, c)| *c == cells && p.len() == now.len() && out[p.start..p.end] == *now).cloned() {
                    Some(same) => {
                        out.truncate(from);
                        same
                    }
                    None => {
                        room += if now.is_empty() { 0 } else { Yard::room(now.len()) };
                        (from..out.len(), cells)
                    }
                };
                places.push(place);
            }
            if out.is_empty() {
                return;
            }
            let mut yard = new(room);
            let mut done: Vec<(usize, Bricks)> = Vec::with_capacity(places.len());
            for (v, (place, cells)) in self.values().zip(places.iter()).filter(|(_, (p, _))| !p.is_empty()) {
                let bricks = match done.iter().find(|(at, _)| *at == place.start) {
                    Some((_, b)) => b.clone(),
                    None => {
                        let b = yard.put(out[place.clone()].iter().copied());
                        done.push((place.start, b.clone()));
                        b
                    }
                };
                v.set(bricks, *cells);
            }
        });
    }

    /// All there is of a chunk that can be laid out in cubes, or is. (What several sections have, once.)
    fn values(&mut self) -> impl Iterator<Item = Laid<'_>> {
        let many = |v: &Laid| !matches!(v, Laid::Blocks(b) | Laid::Biomes(b, _) if matches!(b.look(), Inside::One(_)));
        let blocks_and_biomes = self.sections.each_mut().flat_map(|(i, s)| {
            let blocks = if matches!(s.blocks.0.see(), Seen::Veiled(_)) {
                s.blocks.0.veil_mut().expect("it is one").pieces().map(|b| Some(Laid::Piece(b)))
            } else {
                [Some(Laid::Blocks(&mut s.blocks)), None]
            };
            blocks.into_iter().flatten().chain([Laid::Biomes(&mut s.biomes, i as i32)])
        });
        let blocks_and_biomes = blocks_and_biomes.filter(many);
        let light = self.sky.each_mut().chain(self.block_light.each_mut()).map(|(_, l)| l).filter(|l| l.uniform().is_none());
        blocks_and_biomes.chain(light.map(Laid::Light)).chain([Laid::Heights(&mut self.heightmaps)])
    }

    pub fn empty(biome: u8) -> Self {
        Self {
            sections: Stack::new(sections(), || Section::empty(biome)),
            sky: Stack::new(light_sections(), || Light::one(15)),
            block_light: Stack::new(light_sections(), || Light::one(0)),
            heightmaps: Heights::new(),
            block_entities: BTreeMap::new(),
            extra: Extra::default(),
            fresh: None,
            missing: None,
            unlit: false,
            dim: super::dim::Dim::Overworld,
        }
    }

    /// An empty chunk of a dimension (no sky light where the dimension has none).
    pub fn empty_in(biome: u8, dim: super::dim::Dim) -> Self {
        let mut c = Self::empty(biome);
        c.dim = dim;
        if !dim.has_skylight() {
            c.sky = Stack::new(light_sections(), || Light::one(0));
        }
        c
    }

    /// `y` counts from `world::min_y()`.
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u16 {
        self.sections[(y >> 4) as usize].blocks.get(((y as usize & 15) << 8) | (((z & 15) as usize) << 4) | (x & 15) as usize)
    }

    /// What `f` says of the block at height `y` (`Blocks::tell`).
    #[inline]
    pub fn tell<R: PartialEq>(&self, x: i32, y: i32, z: i32, f: impl Fn(u16) -> R) -> R {
        let y = y - super::min_y();
        if !(0..super::height()).contains(&y) {
            return f(ids::AIR);
        }
        self.sections[(y >> 4) as usize].blocks.tell(((y as usize & 15) << 8) | (((z & 15) as usize) << 4) | (x & 15) as usize, f)
    }

    /// The 4 x 4 x 4 blocks this one is among (in the order of `Bricks::cube`).
    pub fn cube(&self, x: i32, y: i32, z: i32) -> [u16; 64] {
        let cube = self.sections[(y >> 4) as usize].blocks.cube(((y as usize & 15) << 8) | (((z & 15) as usize) << 4) | (x & 15) as usize);
        #[cfg(test)]
        assert!((0..64).all(|i| cube[i as usize] == self.get(x & !3 | i & 3, y & !3 | i >> 4, z & !3 | i >> 2 & 3)), "the cube of {x} {y} {z}");
        cube
    }

    /// The block at height `y` (air where chunks have no room).
    #[inline]
    pub fn at(&self, x: i32, y: i32, z: i32) -> u16 {
        let y = y - super::min_y();
        if (0..super::height()).contains(&y) { self.get(x, y, z) } else { ids::AIR }
    }

    /// The height of the first free block above the column's top match of heightmap `kind`, the
    /// bottom of the dimension if there is none.
    #[inline]
    pub fn top(&self, kind: usize, x: i32, z: i32) -> i32 {
        (self.heightmaps.get(kind, (((z & 15) << 4) | (x & 15)) as usize) as i32 + super::min_y()).max(self.dim.min_y())
    }

    /// Set a block (y as for `get`); keeps counts and heightmaps current.
    /// Returns the previous state.
    pub fn set(&mut self, x: i32, y: i32, z: i32, v: u16) -> u16 {
        let (x, z) = (x & 15, z & 15);
        let s = &mut self.sections[(y >> 4) as usize];
        let old = s.blocks.set(((y as usize & 15) << 8) | ((z as usize) << 4) | x as usize, v, BLOCK_MIN_BITS);
        if old == v {
            return old;
        }
        let r = registry();
        let (oi, ni) = (r.info(old), r.info(v));
        if !oi.has(flag::AIR) {
            s.non_air -= 1;
        }
        if !ni.has(flag::AIR) {
            s.non_air += 1;
        }
        if oi.has(flag::HAS_FLUID) {
            s.fluids -= 1;
        }
        if ni.has(flag::HAS_FLUID) {
            s.fluids += 1;
        }
        if random_ticks(old) {
            s.ticking -= 1;
        }
        if random_ticks(v) {
            s.ticking += 1;
        }
        let col = (z * 16 + x) as usize;
        for kind in 0..4 {
            let h = self.heightmaps.get(kind, col) as i32;
            if hm_test(kind, v) {
                if y + 1 > h {
                    self.heightmaps.plain()[kind][col] = (y + 1) as u16;
                }
            } else if y + 1 == h {
                let mut ny = y - 1;
                while ny >= 0 && !hm_test(kind, self.get(x, ny, z)) {
                    ny -= 1;
                }
                self.heightmaps.plain()[kind][col] = (ny + 1) as u16;
            }
        }
        old
    }

    pub fn recompute_heightmaps(&mut self) {
        let sections = &self.sections;
        let heights = tops(self.highest_non_empty_section().map_or(0, |s| s + 1), |s, room| match sections[s].blocks.look() {
            Inside::One(b) => Rows::All(b),
            Inside::Many(palette, which) => {
                which.unpack(room);
                room.iter_mut().for_each(|b| *b = palette[*b as usize]);
                Rows::Room
            }
        });
        *self.heightmaps.plain() = heights;
    }

    /// Take the columns that a coarse chunk (this one), whose own are `1 << shift` blocks apart, has in
    /// the chunk `of` it: the one at `cx`, `cz` of those in it.
    pub fn take_columns(&mut self, of: &Chunk, shift: u32, cx: usize, cz: usize) {
        let (n, step) = (16 >> shift, 1 << shift);
        let columns: Vec<(usize, usize)> = (0..n * n)
            .map(|i| (i % n, i / n))
            .map(|(x, z)| (cz * n + z << 4 | cx * n + x, z * step << 4 | x * step))
            .collect();
        for (s, (to, from)) in self.sections.iter_mut().zip(of.sections.iter()).enumerate() {
            let same = |a: &Blocks, b: &Blocks| matches!((a.look(), b.look()), (Inside::One(a), Inside::One(b)) if a == b);
            let light = [(&mut self.sky[s + 1], &of.sky[s + 1]), (&mut self.block_light[s + 1], &of.block_light[s + 1])];
            for (to, from) in light {
                if to.uniform().is_none() || to.uniform() != from.uniform() {
                    columns.iter().flat_map(|c| (0..16).map(move |y| (y << 8 | c.0, y << 8 | c.1))).for_each(|(a, b)| to.set(a, from.get(b)));
                }
            }
            for (to, from, bits) in [(&mut to.blocks, &from.blocks, BLOCK_MIN_BITS), (&mut to.biomes, &from.biomes, BIOME_MIN_BITS)] {
                if !same(to, from) {
                    columns.iter().flat_map(|c| (0..16).map(move |y| (y << 8 | c.0, y << 8 | c.1))).for_each(|(a, b)| {
                        to.set(a, from.get(b), bits);
                    });
                }
            }
            to.recount();
        }
        let heights: Vec<[u16; 4]> = columns.iter().map(|c| std::array::from_fn(|kind| of.heightmaps.get(kind, c.1))).collect();
        let plain = self.heightmaps.plain();
        for ((to, _), h) in columns.iter().zip(heights) {
            (0..4).for_each(|kind| plain[kind][*to] = h[kind]);
        }
    }

    pub fn highest_non_empty_section(&self) -> Option<usize> {
        (0..self.sections.len()).rev().find(|&s| !self.sections[s].is_empty())
    }

    /// Highest non-air absolute Y, or the world bottom.
    pub fn top_y(&self) -> i32 {
        let m = self.heightmaps.of(HM_WORLD_SURFACE).into_iter().max().unwrap_or(0) as i32;
        m - 1 + super::min_y()
    }

    /// The biome at height `y`: below and above the dimension that of its lowest and highest
    /// block (`ChunkAccess.getNoiseBiome`).
    pub fn biome(&self, x: i32, y: i32, z: i32) -> u8 {
        let y = y.clamp(self.dim.min_y(), self.dim.max_y() - 1) - super::min_y();
        self.sections[(y >> 4) as usize].biomes.get((((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize) as u8
    }

    // ------------------------------------------------------------ NBT (vanilla format)

    pub fn from_nbt(c: &Compound) -> Result<Self, &'static str> {
        Self::from_nbt_in(c, super::dim::Dim::Overworld)
    }

    /// A saved chunk of dimension `dim` (sections outside its range are ignored).
    pub fn from_nbt_in(c: &Compound, dim: super::dim::Dim) -> Result<Self, &'static str> {
        let mut ch = Self::read_nbt(c, dim)?;
        ch.extra = Compound::of(c.0.iter().filter(|(k, _)| is_extra(k)).cloned().collect()).into();
        Ok(ch)
    }

    /// The same without what the server only keeps for it (`extra`): see `take_extra`.
    pub fn read_nbt(c: &Compound, dim: super::dim::Dim) -> Result<Self, &'static str> {
        Self::read(c, &read::sections_of(c), dim)
    }

    /// The same with the sections by themselves (`read::chunk`).
    pub(super) fn read<'a>(c: &Compound, saved: &[read::Section<'a>], dim: super::dim::Dim) -> Result<Self, &'static str> {
        let r = registry();
        let plains = r.biome("plains").unwrap_or(0);
        let mut ch = Chunk::empty_in(plains, dim);
        let (secs, lights) = (dim.section_range(), dim.light_range());
        let mut sky: Vec<Option<Light>> = vec![None; light_sections()];
        let mut any_sky = false;
        let mut missing = Missing::default();
        let (mut blocks, mut biomes) = (read::Known::new(), read::Known::new());
        for st in saved {
            let y = st.y;
            let li = (y - min_section() + 1) as usize;
            if let Some(b) = st.block_light {
                if lights.contains(&li) && b.len() == 2048 {
                    let mut l = Light::array(b.try_into().unwrap());
                    l.normalize();
                    ch.block_light[li] = l;
                }
            }
            if let Some(b) = st.sky_light {
                if dim.has_skylight() && lights.contains(&li) && b.len() == 2048 {
                    let mut l = Light::array(b.try_into().unwrap());
                    l.normalize();
                    sky[li] = Some(l);
                    any_sky = true;
                }
            }
            let si = y - min_section();
            if si < 0 || !secs.contains(&(si as usize)) {
                continue;
            }
            let sec = &mut ch.sections[si as usize];
            let mut all = [0; 4096];
            let mut unpacked = false;
            if let Some(bs) = &st.blocks {
                // The entries nobody here knows: their places in the palette, and their
                // numbers among what the chunk keeps.
                let mut strange: Vec<(usize, u16)> = Vec::new();
                let mut read = |(k, &e): (usize, &read::Entry<'a>)| -> Result<u16, NbtError> {
                    if let Some(state) = blocks.get(e, palette_entry)? {
                        return Ok(state);
                    }
                    let e = e.tag()?;
                    Ok(match missing::stranger(unwrap_elem(&e)) {
                        Some(_) => {
                            strange.push((k, missing.keep(unwrap_elem(&e))));
                            missing::STAND_IN
                        }
                        None => ids::AIR,
                    })
                };
                let pal: Vec<u16> = bs.palette.iter().enumerate().map(&mut read).collect::<Result<_, _>>().map_err(|e| e.0)?;
                if pal.is_empty() {
                    return Err("empty block palette");
                }
                sec.blocks = match bs.data {
                    Some(d) if pal.len() > 1 => {
                        let bits = bits_for(pal.len()).max(4);
                        let idx = Packed::from_saved(bits, d, 4096).ok_or("bad block data length")?;
                        idx.unpack(&mut all);
                        unpacked = true;
                        if all.iter().fold(0, |most, &i| most.max(i)) as usize >= pal.len() {
                            return Err("a block that is not in its palette");
                        }
                        if !strange.is_empty() {
                            for i in 0..4096 {
                                if let Some(&(_, k)) = strange.iter().find(|(p, _)| *p == all[i] as usize) {
                                    missing.at(si as usize, i, k);
                                }
                            }
                        }
                        Blocks::many(pal, idx)
                    }
                    _ => {
                        if let Some(&(0, k)) = strange.first() {
                            (0..4096).for_each(|i| missing.at(si as usize, i, k));
                        }
                        Blocks::one(pal[0])
                    }
                };
            }
            if let Some(bm) = &st.biomes {
                let named = |e: &Tag| Some(unwrap_elem(e).as_str().and_then(|n| r.biome(n)).unwrap_or(plains) as u16);
                let pal: Vec<u16> = bm.palette.iter().filter_map(|&e| biomes.get(e, named).transpose()).collect::<Result<_, _>>().map_err(|e| e.0)?;
                if pal.len() == 1 {
                    sec.biomes = Blocks::one(pal[0]);
                } else if let (Some(d), true) = (bm.data, pal.len() > 1) {
                    let bits = bits_for(pal.len());
                    let clamp = |v: u32| (v as usize).min(pal.len() - 1) as u16;
                    if let Some(idx) = Packed::from_saved(bits, d, 4096).filter(|_| pal.len() == 1 << bits && bits >= BIOME_MIN_BITS) {
                        // (No number can be past the end of the palette.)
                        sec.biomes = Blocks::many(pal, idx);
                    } else if let Some(p) = Packed::from_saved(bits, d, 4096) {
                        let mut all = vec![0; 4096];
                        p.unpack(&mut all);
                        all.iter_mut().for_each(|v| *v = clamp(*v as u32));
                        sec.biomes = Blocks::from_compact(pal, Some(all), BIOME_MIN_BITS);
                    } else if let Some(p) = Packed::from_saved(bits, d, 64) {
                        // Pre-26 worlds: one biome per 4x4x4 cell.
                        let idx = (0..4096usize).map(|i| clamp(p.get(((i >> 10) << 4) | (((i >> 6) & 3) << 2) | ((i >> 2) & 3)))).collect();
                        sec.biomes = Blocks::from_compact(pal.clone(), Some(idx), BIOME_MIN_BITS);
                    }
                }
            }
            sec.count(unpacked.then_some(&all));
        }
        // Sections without stored sky light inherit the bottom layer of the section above
        // (fully lit above the terrain), as vanilla's light storage does.
        // (Flint leaves out all light that is so: a chunk of its own may have none left.)
        let lit = c.flag("isLightOn") || c.get("flint:light").is_some();
        let sky_known = any_sky || dim.has_skylight() && c.get("flint:light").is_some();
        if sky_known {
            let mut above = Light::one(15);
            for li in (0..light_sections()).rev() {
                let l = match sky[li].take() {
                    Some(l) => l,
                    None => match above.lowest_layer() {
                        Some(v) => Light::one(v),
                        None => {
                            let mut l = Light::one(0);
                            for z in 0..16 {
                                for x in 0..16 {
                                    let v = above.get((z << 4) | x);
                                    for y in 0..16 {
                                        l.set((y << 8) | (z << 4) | x, v);
                                    }
                                }
                            }
                            l.normalize();
                            l
                        }
                    },
                };
                above = l.clone();
                ch.sky[li] = l;
            }
        }
        let mut have = 0;
        let off = dim.heightmap_offset();
        if let Some(hm) = c.compound("Heightmaps") {
            for (k, name) in HM_NAMES.iter().enumerate() {
                if let Some(p) = hm.long_array(name).and_then(|d| Packed::from_longs(dim.heightmap_bits(), d, 256)) {
                    let to = &mut ch.heightmaps.plain()[k];
                    to.iter_mut().enumerate().for_each(|(i, to)| *to = p.get(i) as u16 + off);
                    have += 1;
                }
            }
        }
        if have < HM_NAMES.len() {
            ch.recompute_heightmaps();
        }
        for be in c.list("block_entities").unwrap_or(&[]) {
            if let Some(be) = be.as_compound() {
                let (x, y, z) = (be.int("x").unwrap_or(0) as i32, be.int("y").unwrap_or(0) as i32, be.int("z").unwrap_or(0) as i32);
                if dim.contains_y(y) {
                    let mut be = be.clone();
                    be.remove("keepPacked"); // a mark of the file, no data of the block's
                    ch.block_entities.insert(be_key(x, y, z), be);
                }
            }
        }
        if !missing.is_empty() {
            ch.missing = Some(Box::new(missing));
        }
        // Light written by vanilla (isLightOn) or by Flint itself is trusted.
        if !lit || (dim.has_skylight() && !sky_known) {
            super::light::relight_chunk_standalone(&mut ch);
            ch.unlit = true;
        }
        Ok(ch)
    }

    /// Keep what `read_nbt` left of a saved chunk.
    pub fn take_extra(&mut self, mut c: Compound) {
        // (`frame_nbt` writes this time if there is none.)
        c.0.retain(|(k, v)| is_extra(k) && !(k == "LastUpdate" && *v == Tag::Long(0)));
        c.fit();
        self.extra = c.into();
    }

    /// The chunk as a region file has it.
    pub fn to_nbt(&self, cx: i32, cz: i32) -> Compound {
        let mut out = Vec::with_capacity(128 * 1024);
        self.write_nbt(&self.frame_nbt(cx, cz), &mut out, |_| {});
        crate::nbt::read_root(&out).expect("what was just written")
    }

    /// The same without what is in the sections, for [`Chunk::write_nbt`].
    pub fn frame_nbt(&self, cx: i32, cz: i32) -> Compound {
        let mut c = self.extra.see().into_owned();
        c.insert("DataVersion", Tag::Int(ids::DATA_VERSION));
        c.insert("xPos", Tag::Int(cx));
        c.insert("zPos", Tag::Int(cz));
        let dim = self.dim;
        if let Some(f) = &self.fresh {
            f.save(cx, cz, dim, &mut c);
        }
        c.insert("yPos", Tag::Int(dim.min_y() >> 4));
        if c.get("status").is_none() {
            c.insert("status", Tag::String("minecraft:full".into()));
        }
        for (k, v) in [("LastUpdate", 0i64), ("InhabitedTime", 0)] {
            if c.get(k).is_none() {
                c.insert(k, Tag::Long(v));
            }
        }
        c.insert(super::written::SECTIONS, Tag::List(10, Vec::new()));
        let mut hm = Compound::new();
        for (k, name) in HM_NAMES.iter().enumerate() {
            let mut of = self.heightmaps.of(k);
            of.iter_mut().for_each(|h| *h = h.saturating_sub(dim.heightmap_offset()));
            let p = Packed::pack(dim.heightmap_bits(), &of);
            hm.insert(*name, Tag::LongArray(p.longs().iter().map(|&l| l as i64).collect()));
        }
        c.insert("Heightmaps", Tag::Compound(hm));
        c.insert("block_entities", Tag::List(10, self.block_entities.values().cloned().map(Tag::Compound).collect()));
        // Vanilla recomputes light for chunks marked unlit; Flint trusts its own marker.
        c.insert("isLightOn", Tag::Byte(0));
        c.insert("flint:light", Tag::Byte(1));
        c
    }
}

/// Whether an entry of a saved chunk is none of those `Chunk` has fields for, or that `frame_nbt`
/// writes anyway.
fn is_extra(k: &str) -> bool {
    !["sections", "Heightmaps", "block_entities", "isLightOn", "DataVersion", "flint:light", "xPos", "yPos", "zPos"].contains(&k)
}

/// The biome of every 4x4x4 blocks in a saved section of any version, by y, z and x.
pub fn biome_cells(b: &Compound) -> Option<[u8; 64]> {
    let r = registry();
    let plains = r.biome("plains").unwrap_or(0);
    let pal: Vec<u8> = b.list("palette")?.iter().map(|e| unwrap_elem(e).as_str().and_then(|n| r.biome(n)).unwrap_or(plains)).collect();
    let mut out = [*pal.first()?; 64];
    if let (Some(d), true) = (b.long_array("data"), pal.len() > 1) {
        let bits = bits_for(pal.len());
        let at = |v: u32| pal[(v as usize).min(pal.len() - 1)];
        if let Some(p) = Packed::from_longs(bits, d, 4096) {
            for (i, o) in out.iter_mut().enumerate() {
                *o = at(p.get((i >> 4) << 10 | ((i >> 2) & 3) << 6 | (i & 3) << 2));
            }
        } else {
            let p = Packed::from_longs(bits, d, 64)?;
            out.iter_mut().enumerate().for_each(|(i, o)| *o = at(p.get(i)));
        }
    }
    Some(out)
}

/// Heterogeneous lists (26.x) wrap non-compound elements as {"": value}.
fn unwrap_elem(t: &Tag) -> &Tag {
    if let Tag::Compound(c) = t {
        if c.0.len() == 1 && c.0[0].0.is_empty() {
            return &c.0[0].1;
        }
    }
    t
}

pub fn palette_entry(t: &Tag) -> Option<u16> {
    let r = registry();
    match unwrap_elem(t) {
        Tag::String(name) => r.block(name).map(|b| b.default),
        Tag::Compound(c) => {
            let name = c.str("id").or_else(|| c.str("Name"))?;
            let props = c.compound("properties").or_else(|| c.compound("Properties"));
            r.state(name, |k| props.and_then(|p| p.str(k)))
        }
        _ => None,
    }
}

/// `BlockState.CODEC` (26.x) read back, as entities and block entities hold a block. (A property
/// that does not fit is as the block has it by default.)
pub fn state_of(t: &Tag) -> Option<u16> {
    let r = registry();
    match t {
        Tag::String(name) => r.block(name).map(|b| b.default),
        Tag::Compound(c) => {
            let props = c.compound("properties");
            r.state(c.str("id")?, |k| props.and_then(|p| p.str(k)))
        }
        _ => None,
    }
}

/// `BlockState.CODEC` (26.x), as entities and block entities save a block: its name for the
/// default state, else `{id, properties}`.
pub fn state_tag(s: u16) -> Tag {
    let b = registry().block_of(s);
    if s == b.default { Tag::String(b.id().into_owned()) } else { Tag::Compound(state_nbt(s)) }
}

/// A block state in full (`{id, properties}`), as chunk palettes hold it.
pub fn state_nbt(s: u16) -> Compound {
    let r = registry();
    let b = r.block_of(s);
    let mut c = Compound::new();
    c.insert("id", Tag::String(b.id().into_owned()));
    if s != b.default && !b.props.is_empty() {
        let mut p = Compound::new();
        for (k, v) in r.props(s) {
            p.insert(k, Tag::String(v.to_string()));
        }
        c.insert("properties", Tag::Compound(p));
    }
    c
}

/// The superflat preset: bedrock, two dirt, grass (y = -64..=-61).
pub fn flat_template() -> Chunk {
    let r = registry();
    let mut c = Chunk::empty(r.biome("plains").unwrap_or(0));
    let layers = [ids::BEDROCK, ids::DIRT, ids::DIRT, ids::GRASS_BLOCK];
    // Build section 0 directly in vanilla's palette order (bottom-up first occurrence).
    let mut idx = vec![3u16; 4096];
    for (y, _) in layers.iter().enumerate() {
        let p = match y {
            0 => 0,
            1 | 2 => 1,
            _ => 2,
        };
        for i in 0..256 {
            idx[(y << 8) | i] = p;
        }
    }
    c.sections[0].blocks = Blocks::from_compact(vec![ids::BEDROCK, ids::DIRT, ids::GRASS_BLOCK, ids::AIR], Some(idx), BLOCK_MIN_BITS);
    c.sections[0].recount();
    c.extra.open().insert("status", Tag::String("minecraft:full".into()));
    c.recompute_heightmaps();
    super::light::relight_chunk_standalone(&mut c);
    c
}

#[cfg(test)]
mod ticking_tests {
    use super::*;

    #[test]
    fn packed_values_are_found_without_dividing() {
        for bits in 1..=32u8 {
            let per = 64 / bits as usize;
            for i in (0..70_000).chain((1 << 26) - 1000..1 << 26) {
                assert_eq!(Packed::place(bits, i), (i / per, i % per * bits as usize), "{bits} bits, value {i}");
            }
        }
    }

    /// Vanilla marks each block entity in the file; `/data` never shows the mark.
    #[test]
    fn marks_of_the_file_stay_out_of_block_entities() {
        let mut c = Chunk::empty(0);
        let mut be = Compound::new();
        be.insert("id", Tag::String("minecraft:bell".into()));
        for (k, v) in [("x", 1), ("y", 64), ("z", 2)] {
            be.insert(k, Tag::Int(v));
        }
        let plain = be.clone();
        be.insert("keepPacked", Tag::Byte(0));
        c.block_entities.insert(be_key(1, 64, 2), be);
        let back = Chunk::from_nbt(&c.to_nbt(0, 0)).unwrap();
        assert_eq!(back.block_entities.get(&be_key(1, 64, 2)), Some(&plain));
    }

    #[test]
    fn ticking_blocks_are_counted() {
        let r = registry();
        let by = |n: &str| r.state(n, |_| None).unwrap();
        let states = [ids::AIR, by("stone"), by("grass_block"), by("wheat"), by("lava"), by("water"), by("dirt")];
        let mut rng = fastrand::Rng::with_seed(3);
        for _ in 0..20 {
            let mut c = Chunk::empty(0);
            for step in 0..600 {
                c.set(rng.i32(0..16), 32 + rng.i32(0..16), rng.i32(0..16), states[rng.usize(..states.len())]);
                if step % 150 == 0 {
                    c.sections[2].recount();
                }
                if step % 50 != 0 {
                    continue;
                }
                let s = &c.sections[2];
                assert_eq!(s.ticking as usize, (0..4096).filter(|&i| random_ticks(s.blocks.get(i))).count());
            }
        }
    }

    /// A `Stack` is a plain row to everybody, whatever it keeps once, and what is alike it does keep once.
    #[test]
    fn a_stack_is_a_row() {
        let mut rng = fastrand::Rng::with_seed(23);
        for tall in [0, 1, 8, 230] {
            for round in 0..60 {
                let n = 26 + tall;
                let mut stack = Stack::<Light, 26, 5>::new(n, || Light::one(3));
                let mut row = vec![3u8; n];
                // (Few kinds, so that they fit in place, or many.)
                let kinds = if round % 2 == 0 { 4 } else { 16 };
                let mut before = None;
                for _ in 0..200 {
                    let i = rng.usize(..n);
                    match rng.u32(..20) {
                        0 => {
                            stack.gather();
                            let mut of: Vec<_> = row[..26].to_vec();
                            of.sort_unstable();
                            of.dedup();
                            // (Unless it would be no smaller.)
                            assert!(stack.more.len() - tall <= of.len().saturating_sub(5), "{of:?} {stack:?}");
                        }
                        1 => {
                            stack.iter_mut().zip(&mut row).enumerate().filter(|(j, _)| j % 7 == i % 7).for_each(|(_, (a, b))| {
                                assert_eq!(a.uniform(), Some(*b));
                                *b = (*b + 1) % kinds;
                                *a = Light::one(*b);
                            });
                        }
                        2 => {
                            // Every value once or more often, and never one that no place has.
                            let mut seen = vec![];
                            for (j, l) in stack.each_mut() {
                                assert_eq!(l.uniform(), Some(row[j]));
                                *l = Light::one((row[j] + 1) % kinds);
                                seen.push(row[j]);
                            }
                            assert!(row.iter().all(|v| seen.contains(v)));
                            row.iter_mut().for_each(|v| *v = (*v + 1) % kinds);
                        }
                        3 => before = Some((stack.clone(), row.clone())),
                        _ => {
                            row[i] = rng.u8(..kinds);
                            stack[i] = Light::one(row[i]);
                        }
                    }
                    let all = |s: &Stack<Light, 26, 5>| s.iter().map(|l| l.uniform().unwrap()).collect::<Vec<_>>();
                    assert_eq!(all(&stack), row);
                    assert_eq!((stack.len(), stack.get(n).is_none()), (n, true));
                    // What was written since is not in a copy.
                    if let Some((stack, row)) = &before {
                        assert_eq!(all(stack), *row);
                    }
                }
            }
        }
    }

    /// Writing to one of several sections that share their memory changes that one only.
    #[test]
    fn sections_that_are_alike_are_there_once() {
        let mut c = Chunk::empty(2);
        c.settle(None);
        let kept = |c: &Chunk| c.sections.which.iter().collect::<std::collections::BTreeSet<_>>().len();
        assert_eq!((kept(&c), c.sections.more.len(), c.sky.more.len()), (1, c.sections.tall as usize, c.sky.tall as usize));
        c.set(3, 100, 4, ids::STONE);
        assert_eq!((kept(&c), c.sections[6].non_air), (2, 1));
        for y in 0..super::super::height() {
            assert_eq!(c.get(3, y, 4), if y == 100 { ids::STONE } else { ids::AIR }, "{y}");
        }
        let copy = c.clone();
        c.set(3, 100, 4, ids::AIR);
        c.block_light[9].set(77, 5);
        assert_eq!((copy.get(3, 100, 4), c.get(3, 100, 4)), (ids::STONE, ids::AIR));
        assert_eq!((c.block_light[9].get(77), c.block_light[8].get(77), copy.block_light[9].get(77)), (5, 0, 0));
        // Many of them, each another, and all alike again.
        for y in 0..20 {
            c.set(0, y * 16, 0, ids::STONE + y as u16);
        }
        c.settle(None);
        assert_eq!(kept(&c), 21);
        (0..20).for_each(|y| assert_eq!(c.get(0, y * 16, 0), ids::STONE + y as u16));
    }
}
