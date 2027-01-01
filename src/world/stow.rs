//! Chunks that nobody looks into are stowed away: kept in a quarter of the memory.
//!
//! A player who sees 32 chunks far has 3,700 chunks loaded, and only the 440 around them do
//! anything. The others were sent once and are only there in case somebody goes there, builds
//! or comes to look. Vanilla keeps all of them as they are. Here a chunk that nobody has read
//! for a while is written down in one piece and compressed (LZ4), and is itself again the
//! moment somebody reads it: that takes about as long as sending one packet.
//!
//! Where the game does not go on, one that lay there for a while is told again by somebody who knows
//! what land looks like (`tight`): in a third of that, but it takes ten times as long.
//!
//! One that lay there for a minute will most likely lie there until the player goes elsewhere.
//! It leaves the memory for a file ([`Cold`]), as databases do with what is rarely read. The
//! system keeps what it has room for of that file, so mostly reading it is no slower.
//!
//! Whoever reads a chunk does not notice: `Keep::read` and `Keep::write` unpack it first. What
//! comes out is exactly what went in, down to palette entries that no block uses any more.

use super::bricks::{Bricks, Yard};
use super::chunk::{Blocks, Chunk, Inside, Light, Lit, Packed};
use super::dim::Dim;
use super::extra::Extra;
use super::heights::Heights;
use super::missing::Missing;
use super::region::Raw;
use super::ticks::Fresh;
use super::tight;
use super::veil::Veil;
use super::zoomed::Spot;
use crate::memory::Cold;
use crate::nbt::{self, Compound};
use crate::net::deflate::{inflate, keep_buffer, take_buffer, with_deflater};
use parking_lot::{MappedRwLockReadGuard, MappedRwLockWriteGuard, RwLock, RwLockReadGuard, RwLockUpgradableReadGuard, RwLockWriteGuard};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// A chunk as it was at one moment, open or stowed away.
pub struct AsIs(What);

impl AsIs {
    pub fn open(self) -> Arc<Chunk> {
        match self.0 {
            What::Open(c) => c,
            What::Stowed(s) => Arc::new(s.unpack()),
        }
    }
}

/// A chunk's contents, open or stowed away.
pub(super) struct Keep {
    what: RwLock<What>,
    /// Somebody has looked since `stow` was here last.
    looked: AtomicBool,
}

enum What {
    Open(Arc<Chunk>),
    Stowed(Stowed),
}

impl What {
    fn open(&self) -> Option<&Arc<Chunk>> {
        match self {
            What::Open(c) => Some(c),
            What::Stowed(_) => None,
        }
    }
    fn open_mut(&mut self) -> &mut Arc<Chunk> {
        if let What::Stowed(s) = self {
            *self = What::Open(Arc::new(s.unpack()));
        }
        match self {
            What::Open(c) => c,
            What::Stowed(_) => unreachable!("it was opened"),
        }
    }
}

impl Keep {
    pub fn new(chunk: Arc<Chunk>) -> Keep {
        Keep { what: RwLock::new(What::Open(chunk)), looked: AtomicBool::new(true) }
    }

    /// One that nobody has looked into yet.
    pub(super) fn stowed_away(s: Stowed) -> Keep {
        Keep { what: RwLock::new(What::Stowed(s)), looked: AtomicBool::new(false) }
    }

    /// Somebody needs the chunk where it is, also without reading it.
    #[inline]
    pub fn look(&self) {
        // (Mostly it is set already, and then nothing is written that other threads read.)
        if !self.looked.load(Ordering::Relaxed) {
            self.looked.store(true, Ordering::Relaxed);
        }
    }

    /// The chunk as it is now.
    #[inline]
    pub fn read(&self) -> MappedRwLockReadGuard<'_, Arc<Chunk>> {
        self.look();
        match RwLockReadGuard::try_map(self.what.read(), What::open) {
            Ok(g) => g,
            Err(g) => {
                drop(g);
                self.unpacked()
            }
        }
    }

    #[cold]
    fn unpacked(&self) -> MappedRwLockReadGuard<'_, Arc<Chunk>> {
        let mut g = self.what.write();
        g.open_mut();
        RwLockReadGuard::map(RwLockWriteGuard::downgrade(g), |w| w.open().expect("it was opened"))
    }

    pub fn write(&self) -> MappedRwLockWriteGuard<'_, Arc<Chunk>> {
        self.look();
        RwLockWriteGuard::map(self.what.write(), What::open_mut)
    }

    /// The chunk for someone who only passes by (saving): a stowed one stays stowed.
    pub fn glance(&self) -> Arc<Chunk> {
        match &*self.what.read() {
            What::Open(c) => c.clone(),
            What::Stowed(s) => Arc::new(s.unpack()),
        }
    }

    /// `glance` where others are about to look into the chunk too: only the first has to unpack one
    /// that was packed harder.
    pub fn glance_first(&self) -> Arc<Chunk> {
        match &*self.what.read() {
            What::Open(c) => c.clone(),
            What::Stowed(s) => Arc::new(s.read(&s.body.unpack_first())),
        }
    }

    /// How many sections there are up to the highest with a block in it, without unpacking one that is
    /// stowed away.
    pub fn filled(&self) -> usize {
        match &*self.what.read() {
            What::Open(c) => filled(c),
            What::Stowed(s) => s.filled as usize,
        }
    }

    /// The chunk as it is now, stowed away whether this one is or not.
    pub fn stowed(&self) -> Made {
        let open = match &*self.what.read() {
            What::Stowed(s) => return Made::Stowed(s.clone()),
            What::Open(c) => c.clone(),
        };
        Stowed::pack(&open).map_or_else(|| Made::new(Arc::unwrap_or_clone(open)), Made::Stowed)
    }

    /// The chunk as it is now, at no cost: a stowed one is unpacked by whoever wants to see it.
    pub fn as_is(&self) -> AsIs {
        AsIs(match &*self.what.read() {
            What::Open(c) => What::Open(c.clone()),
            What::Stowed(s) => What::Stowed(s.clone()),
        })
    }

    /// Whether this is the chunk as it is now. (Whoever asks has it in their hands, so it has
    /// not been stowed since they got it.)
    pub fn is(&self, chunk: &Arc<Chunk>) -> bool {
        self.what.read().open().is_some_and(|c| Arc::ptr_eq(c, chunk))
    }

    /// Stow the chunk away if nobody has looked into it since the last time this was called
    /// and nobody has it in their hands (many chunks can be one and the same: a superflat
    /// world's). Whether it was stowed now.
    pub fn stow(&self) -> bool {
        !self.looked.swap(false, Ordering::Relaxed) && self.put_away()
    }

    /// Stow the chunk away now, unless somebody has it in their hands.
    pub fn put_away(&self) -> bool {
        let Some(mut g) = self.what.try_write() else { return false };
        let What::Open(c) = &mut *g else { return false };
        if Arc::strong_count(c) > 1 {
            return false;
        }
        let Some(s) = Stowed::pack(c) else { return false };
        *g = What::Stowed(s);
        true
    }

    /// Pack a chunk that is stowed away into a third of the room, for one that will stay so, and put it out
    /// of memory if it can be `away`. Whether something of that was done now.
    pub fn harden(&self, away: bool) -> bool {
        // (Meanwhile others may glance at it, but not unpack it.)
        match &*self.what.read() {
            What::Stowed(s) => s.body.harden(away),
            What::Open(_) => false,
        }
    }

    /// What is left of it in memory if it lies on the disk, and that is all there is to it.
    pub(super) fn left(&self) -> Option<Left> {
        match &*self.what.read() {
            What::Stowed(s) if s.missing.is_none() && s.fresh.is_none() => match &*s.body.0.body.read() {
                Body::Away(c) if c.is_light() => Some(Left { body: c.clone(), dim: s.dim, sections: s.body.0.sections, filled: s.filled }),
                _ => None,
            },
            _ => None,
        }
    }

    /// To be called every five seconds. For how many times the chunk was stowed away and nobody had
    /// looked into it since the time before (up to `RESTED`).
    pub fn rests(&self) -> u8 {
        match &*self.what.read() {
            What::Stowed(s) => s.body.rests(),
            What::Open(_) => 0,
        }
    }

    /// Bring a chunk back that `harden` put out of memory: somebody will read it soon, who may not
    /// wait for a disk. If they will do so very `soon` it is as quick to unpack as it was before
    /// `harden`. Whether anything was done now.
    pub fn fetch(&self, soon: bool) -> bool {
        let body = match &*self.what.read() {
            What::Stowed(s) => s.body.clone(),
            What::Open(_) => return false,
        };
        body.fetch(soon)
    }

    /// Make what was written to since the last time small again, if nobody has the chunk in
    /// their hands. Whether it is so now. (One that is stowed away may be as plain as it was
    /// when it was read.)
    pub fn settle(&self, at: Spot) -> bool {
        let Some(mut g) = self.what.try_write() else { return false };
        match &mut *g {
            What::Open(c) => Arc::get_mut(c).map(|c| c.settle(Some(at))).is_some(),
            What::Stowed(_) => false,
        }
    }

    /// Pack what the rock of a chunk is made of that stays open (`Chunk::veil`), or if that was done, let go of
    /// what was looked up in it but is not asked for any more. False if somebody has the chunk in their hands.
    pub fn veil(&self, at: Spot, done: bool) -> bool {
        let Some(mut g) = self.what.try_write() else { return false };
        match &mut *g {
            What::Open(c) => Arc::get_mut(c).map(|c| if done { c.close_veils() } else { c.veil(at) }).is_some(),
            What::Stowed(_) => true,
        }
    }

    /// For one that stays open and as it is (`Chunk::close_up`), unless somebody has it in their hands.
    pub fn close_up(&self) -> bool {
        let Some(mut g) = self.what.try_write() else { return false };
        match &mut *g {
            What::Open(c) => Arc::get_mut(c).is_some_and(Chunk::close_up),
            What::Stowed(_) => false,
        }
    }

    #[cfg(test)]
    pub fn is_stowed(&self) -> bool {
        self.what.read().open().is_none()
    }
    #[cfg(test)]
    pub fn is_hard(&self) -> bool {
        matches!(&*self.what.read(), What::Stowed(s) if matches!(&*s.body.0.body.read(), Body::Hard(_)))
    }
}

/// A chunk the generator still needs for its neighbours: small while it waits for them.
pub enum Made {
    Open(Box<Chunk>),
    Stowed(Stowed),
    /// As its region file has it. Most of the chunks looked up at the edge of explored land are
    /// never looked into: that they are there is all the generator needs to know.
    Filed(Raw),
}

impl Made {
    pub fn new(c: Chunk) -> Made {
        Made::Open(Box::new(c))
    }
    /// The one of a file, once it was read (`Pipeline::unfold`).
    pub fn filed(&mut self) -> Option<Raw> {
        match std::mem::replace(self, Made::Filed(Raw::of(0, Vec::new(), 0))) {
            Made::Filed(raw) => Some(raw),
            other => {
                *self = other;
                None
            }
        }
    }
    pub fn is_open(&self) -> bool {
        matches!(self, Made::Open(_))
    }
    pub fn open(&mut self) -> &mut Chunk {
        if let Made::Stowed(s) = self {
            *self = Made::new(s.unpack());
        }
        match self {
            Made::Open(c) => c,
            Made::Stowed(_) | Made::Filed(_) => unreachable!("it was opened"),
        }
    }
    pub fn copy(&self) -> Chunk {
        match self {
            Made::Open(c) => (**c).clone(),
            Made::Stowed(s) => s.unpack(),
            Made::Filed(_) => unreachable!("it was read"),
        }
    }
    /// What it is stowed away in, unless somebody else keeps that same piece.
    pub(super) fn packed_alone(&self) -> Option<Small> {
        match self {
            Made::Stowed(s) if Arc::strong_count(&s.body.0) == 1 => Some(s.body.clone()),
            _ => None,
        }
    }
    pub fn stow(&mut self) {
        if let Made::Open(c) = self
            && let Some(s) = Stowed::pack(c)
        {
            *self = Made::Stowed(s);
        }
    }
}

/// The level of deflate for what stays stowed away: the next ones take up to twice the time for
/// another twentieth.
const HARD: u32 = 3;

/// For how many rounds of five seconds nobody may have unpacked what is to lie on the disk. (What
/// is read every now and then would be written there each time.)
pub const RESTED: u8 = 12;


/// Bytes in a compressed piece. A copy is the same piece.
#[derive(Clone)]
pub struct Small(Arc<Piece>);

struct Piece {
    body: RwLock<Body>,
    /// How many sections the chunk has that they are. 0: they are something else.
    sections: u8,
    /// For how many rounds nobody has unpacked it.
    rests: AtomicU8,
}

enum Body {
    /// By LZ4, and how many bytes they are unpacked.
    Quick(Box<[u8]>, u32),
    /// Chunks by `tight`, in a third of that, others by deflate, in two thirds.
    Hard(Box<[u8]>),
    /// The same, on the disk as long as there is room.
    Away(Cold),
}

impl Small {
    pub fn new(raw: &[u8]) -> Small {
        Self::of(raw, 0)
    }

    /// `sections`: how many the chunk has that was written down, or 0 for anything else.
    fn of(raw: &[u8], sections: usize) -> Small {
        let sections = u8::try_from(sections).unwrap_or(0);
        Small(Arc::new(Piece { body: RwLock::new(Self::quick(raw)), sections, rests: AtomicU8::new(0) }))
    }

    fn quick(raw: &[u8]) -> Body {
        let mut out = take_buffer();
        out.resize(lz4_flex::block::get_maximum_output_size(raw.len()), 0);
        let n = lz4_flex::block::compress_into(raw, &mut out).expect("there is room for the worst");
        let body = Body::Quick(out[..n].into(), raw.len() as u32);
        keep_buffer(out);
        body
    }

    /// For what will hardly be unpacked again: in less room, for all copies, and on the disk if it
    /// can be `away`. It takes 0.3 ms, and unpacking as long in place of 0.03. Whether something of
    /// that was done now.
    pub fn harden(&self, away: bool) -> bool {
        // (Meanwhile others may unpack it.)
        let g = self.0.body.upgradable_read();
        let packed = match &*g {
            Body::Away(_) => return false,
            Body::Hard(_) if !away => return false,
            Body::Hard(b) => b.clone(),
            Body::Quick(b, len) if self.0.sections > 0 => tight::pack(&unquick(b, *len), self.0.sections as usize, b.len()),
            Body::Quick(b, len) => {
                let mut out = take_buffer();
                with_deflater(HARD, |d| d.raw(&unquick(b, *len), &mut out));
                let body = out.as_slice().into();
                keep_buffer(out);
                body
            }
        };
        let body = if away { Body::Away(Cold::new(packed.into_vec())) } else { Body::Hard(packed) };
        *RwLockUpgradableReadGuard::upgrade(g) = body;
        true
    }

    /// In memory again; if `soon`, as quick to unpack as it was before `harden`. Whether anything was
    /// done now.
    fn fetch(&self, soon: bool) -> bool {
        let g = self.0.body.upgradable_read();
        let body = match &*g {
            Body::Away(c) => c.surely().into(),
            Body::Hard(b) if soon => b.clone(),
            _ => return false,
        };
        let body = if soon { Self::quick(&self.hard(&body)) } else { Body::Hard(body) };
        *RwLockUpgradableReadGuard::upgrade(g) = body;
        self.0.rests.store(0, Ordering::Relaxed);
        true
    }

    /// To be called every five seconds. For how many times nobody had unpacked it since the time
    /// before (up to `RESTED`).
    pub fn rests(&self) -> u8 {
        // (Two calls at once may count as one.)
        let n = self.0.rests.load(Ordering::Relaxed);
        if n < RESTED {
            self.0.rests.store(n + 1, Ordering::Relaxed);
        }
        n
    }

    pub fn unpack(&self) -> Vec<u8> {
        self.0.rests.store(0, Ordering::Relaxed);
        let away = match &*self.0.body.read() {
            Body::Quick(b, len) => return unquick(b, *len),
            Body::Hard(b) => return self.hard(b),
            Body::Away(c) => c.clone(),
        };
        self.hard(&away.surely())
    }

    /// `unpack` for the first of several who look into it now: the others find it as quick to unpack
    /// as it was before `harden`.
    fn unpack_first(&self) -> Vec<u8> {
        let raw = self.unpack();
        if !matches!(*self.0.body.read(), Body::Quick(..)) {
            let quick = Self::quick(&raw);
            *self.0.body.write() = quick;
        }
        raw
    }

    fn hard(&self, body: &[u8]) -> Vec<u8> {
        if self.0.sections > 0 {
            return tight::unpack(body, self.0.sections as usize);
        }
        let mut raw = Vec::new();
        assert!(inflate(false, body, &mut raw, usize::MAX), "it was packed by us");
        raw
    }

    /// How many bytes it takes, in memory or on the disk.
    #[cfg(test)]
    pub fn size(&self) -> usize {
        match &*self.0.body.read() {
            Body::Quick(b, _) | Body::Hard(b) => b.len(),
            Body::Away(c) => c.len(),
        }
    }
    #[cfg(test)]
    pub fn is_away(&self) -> bool {
        matches!(&*self.0.body.read(), Body::Away(_))
    }
}

fn unquick(body: &[u8], len: u32) -> Vec<u8> {
    lz4_flex::block::decompress(body, len as usize).expect("it was packed by us")
}

/// How many sections there are up to the highest with a block in it.
fn filled(c: &Chunk) -> usize {
    c.highest_non_empty_section().map_or(0, |s| s + 1)
}

/// Where a chunk lies on the disk that nobody needs now: a twentieth of what even one that is packed
/// tightly takes of the memory.
pub(super) struct Left {
    body: Cold,
    dim: Dim,
    sections: u8,
    filled: u8,
}

impl Left {
    pub fn stowed(&self) -> Stowed {
        let body = Small(Arc::new(Piece { body: RwLock::new(Body::Away(self.body.clone())), sections: self.sections, rests: AtomicU8::new(0) }));
        Stowed { body, dim: self.dim, filled: self.filled, missing: None, fresh: None }
    }
}

/// A chunk written down in one piece.
#[derive(Clone)]
pub struct Stowed {
    body: Small,
    dim: Dim,
    /// `Keep::filled`.
    filled: u8,
    missing: Option<Box<Missing>>,
    fresh: Option<Arc<Fresh>>,
}

impl Stowed {
    /// None if something in it would not come out as it is.
    pub(super) fn pack(c: &Chunk) -> Option<Stowed> {
        let mut out = take_buffer();
        Self::write(c, &mut out)?;
        let body = Small::of(&out, c.sections.len());
        keep_buffer(out);
        Some(Stowed { body, dim: c.dim, filled: filled(c) as u8, missing: c.missing.clone(), fresh: c.fresh.clone() })
    }

    /// All that is written down. (`tight` reads it part by part.)
    pub(super) fn write(c: &Chunk, out: &mut Vec<u8>) -> Option<()> {
        // First how much room the cubes will need, all in one block.
        let mut cubes = Cubes::default();
        out.extend([0; 4]);
        for s in c.sections.iter() {
            for v in [&s.blocks, &s.biomes] {
                put_with(v, out, &mut cubes);
            }
            [s.non_air, s.fluids, s.ticking].iter().for_each(|v| out.extend(v.to_le_bytes()));
        }
        for l in c.sky.iter().chain(c.block_light.iter()) {
            match l.look() {
                Lit::One(v) => out.extend([0, v]),
                Lit::Array(a) => {
                    out.push(1);
                    out.extend(a);
                }
                Lit::Bricks(b) => {
                    out.push(2);
                    cubes.put(b.raw(), out);
                }
            }
        }
        match &c.heightmaps {
            Heights::Plain(h) => {
                out.push(0);
                h.as_flattened().iter().for_each(|v| out.extend(v.to_le_bytes()));
            }
            Heights::Small(b) => {
                out.push(1);
                cubes.put(b.raw(), out);
            }
        }
        out[..4].copy_from_slice(&(cubes.room as u32).to_le_bytes());
        let at = out.len();
        out.extend([0; 4]);
        c.extra.write(out)?;
        let len = (out.len() - at - 4) as u32;
        out[at..at + 4].copy_from_slice(&len.to_le_bytes());
        out.extend((c.block_entities.len() as u32).to_le_bytes());
        for (at, be) in &c.block_entities {
            out.extend(at.to_le_bytes());
            put(be, out)?;
        }
        Some(())
    }

    pub(super) fn unpack(&self) -> Chunk {
        self.read(&self.body.unpack())
    }

    fn read(&self, raw: &[u8]) -> Chunk {
        let mut r = Reader::new(raw);
        r.yard = Some(r.u32() as usize).filter(|n| *n > 0).map(Yard::new);
        let mut c = Chunk::empty_in(0, self.dim);
        for s in c.sections.iter_mut() {
            for v in [&mut s.blocks, &mut s.biomes] {
                *v = r.blocks();
            }
            [s.non_air, s.fluids, s.ticking] = std::array::from_fn(|_| r.u16());
        }
        for l in c.sky.iter_mut().chain(c.block_light.iter_mut()) {
            *l = match r.u8() {
                0 => Light::one(r.u8()),
                2 => Light::cubes(r.bricks()),
                _ => Light::array(r.array()),
            };
        }
        c.heightmaps = match r.u8() {
            0 => Heights::Plain(Box::new(std::array::from_fn(|_| std::array::from_fn(|_| r.u16())))),
            _ => Heights::Small(r.bricks()),
        };
        let n = r.u32() as usize;
        c.extra = Extra::read(r.take(n));
        for _ in 0..r.u32() {
            c.block_entities.insert(r.u32(), r.compound());
        }
        c.missing = self.missing.clone();
        c.fresh = self.fresh.clone();
        c
    }
}

/// In place of the number of bits: they are in cubes, and those know their palette.
pub(super) const BRICKS: u8 = 0x80;
/// The same of biomes kept as cells.
pub(super) const CELLS: u8 = 0x81;
/// Of blocks whose rock is packed (`Veil`): which places of the palette are rock, then both pieces.
pub(super) const VEILED: u8 = 0x82;

/// The cubes written so far.
#[derive(Default)]
struct Cubes<'a> {
    seen: Vec<&'a [u16]>,
    /// What they take together (`Yard::room`).
    room: usize,
}

impl<'a> Cubes<'a> {
    /// Writes how many numbers they are, and the numbers; or 0 and which one of those before it is
    /// the same.
    fn put(&mut self, raw: &'a [u16], out: &mut Vec<u8>) {
        if let Some(i) = self.seen.iter().position(|s| std::ptr::eq(*s, raw)) {
            out.extend([0, 0, i as u8]);
            return;
        }
        self.put_new(raw, out);
    }

    /// The same, all of it whether it was there before or not.
    fn put_new(&mut self, raw: &'a [u16], out: &mut Vec<u8>) {
        self.seen.push(raw);
        self.room += Yard::room(raw.len());
        out.extend((raw.len() as u16).to_le_bytes());
        raw.iter().for_each(|v| out.extend(v.to_le_bytes()));
    }
}

/// Of a chunk that is being made: nothing in it is laid out in cubes.
pub(super) fn put_blocks(v: &Blocks, out: &mut Vec<u8>) {
    let mut none = Cubes::default();
    put_with(v, out, &mut none);
    assert!(none.seen.is_empty(), "there is no yard to read them into");
}

fn put_with<'a>(v: &'a Blocks, out: &mut Vec<u8>, cubes: &mut Cubes<'a>) {
    if let Some(v) = v.veil() {
        out.push(VEILED);
        let (kinds, pieces) = v.parts();
        out.extend(kinds.to_le_bytes());
        return pieces.into_iter().for_each(|b| cubes.put_new(b.raw(), out));
    }
    if let Some(b) = v.bricks() {
        out.push(BRICKS);
        return cubes.put(b.raw(), out);
    }
    if let Some(z) = v.zoomed() {
        out.push(CELLS);
        return cubes.put(z.raw(), out);
    }
    match v.look() {
        Inside::One(v) => {
            out.push(0);
            out.extend(v.to_le_bytes());
        }
        Inside::Many(palette, idx) => {
            out.push(idx.bits);
            out.extend((palette.len() as u16).to_le_bytes());
            palette.iter().for_each(|v| out.extend(v.to_le_bytes()));
            idx.longs().iter().for_each(|v| out.extend(v.to_le_bytes()));
        }
    }
}

/// Write a compound with its length before it. None if it does not come out the same again
/// (deeper than files can be, a text longer than they can hold).
fn put(c: &Compound, out: &mut Vec<u8>) -> Option<()> {
    let at = out.len();
    out.extend([0; 4]);
    nbt::write_root(c, out);
    let len = (out.len() - at - 4) as u32;
    out[at..at + 4].copy_from_slice(&len.to_le_bytes());
    nbt::read_root(&out[at + 4..]).is_ok_and(|back| back == *c).then_some(())
}

/// Reads what `pack` and `put_blocks` wrote.
pub(super) struct Reader<'a> {
    left: &'a [u8],
    /// Where the cubes go, and those that are there.
    yard: Option<Yard>,
    cubes: Vec<Bricks>,
}

impl<'a> Reader<'a> {
    pub fn new(raw: &'a [u8]) -> Self {
        Reader { left: raw, yard: None, cubes: Vec::new() }
    }
    pub fn take(&mut self, n: usize) -> &'a [u8] {
        let (a, b) = self.left.split_at(n);
        self.left = b;
        a
    }
    fn array<const N: usize>(&mut self) -> [u8; N] {
        self.take(N).try_into().expect("as many as asked for")
    }
    fn u8(&mut self) -> u8 {
        self.array::<1>()[0]
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.array())
    }
    pub fn blocks(&mut self) -> Blocks {
        let bits = self.u8();
        if bits == BRICKS {
            return Blocks::cubes(self.bricks());
        }
        if bits == CELLS {
            return Blocks::cells(self.bricks());
        }
        if bits == VEILED {
            let kinds = u64::from_le_bytes(self.array());
            return Blocks::behind(Veil::from_parts(kinds, [self.bricks(), self.bricks()]));
        }
        let n = self.u16();
        if bits == 0 {
            return Blocks::one(n);
        }
        let palette = self.take(n as usize * 2).as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let data = self.take(Packed::words(bits, 4096) * 8).as_chunks().0.iter().map(|b| u64::from_le_bytes(*b)).collect();
        Blocks::many(palette, Packed::from_words(bits, data))
    }
    fn bricks(&mut self) -> Bricks {
        let n = self.u16() as usize;
        if n == 0 {
            let same = self.u8() as usize;
            return self.cubes[same].clone();
        }
        let raw = self.take(n * 2).as_chunks().0.iter().map(|b| u16::from_le_bytes(*b));
        let b = self.yard.as_mut().expect("room for all of them").put(raw);
        self.cubes.push(b.clone());
        b
    }
    pub fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.array())
    }
    fn compound(&mut self) -> Compound {
        let n = self.u32() as usize;
        let mut c = nbt::read_root(self.take(n)).expect("it was read when it was stowed");
        c.fit();
        c
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    /// All of a chunk, down to what no block uses any more.
    fn whole(c: &Chunk) -> String {
        format!("{c:?}")
    }

    fn mixed_up(rng: &mut fastrand::Rng, dim: Dim) -> Chunk {
        let mut c = Chunk::empty_in(rng.u8(..40), dim);
        let states = registry().state_count() as u16;
        for _ in 0..rng.usize(..12) {
            // A few sections with few or many different blocks each, some taken out again.
            let (sy, kinds) = (rng.i32(0..c.sections.len() as i32), rng.u16(1..400));
            let first = rng.u16(..states - kinds);
            for _ in 0..rng.usize(1..3000) {
                let (x, y, z) = (rng.i32(0..16), sy * 16 + rng.i32(0..16), rng.i32(0..16));
                c.set(x, y, z, if rng.u8(..4) == 0 { 0 } else { first + rng.u16(..kinds) });
            }
            for i in 0..rng.usize(..2000) {
                c.sections[sy as usize].biomes.set(i, rng.u16(..3), chunk::BIOME_MIN_BITS);
            }
        }
        for _ in 0..rng.usize(..10) {
            let i = rng.usize(..c.sky.len());
            let l = Light::array(std::array::from_fn(|_| rng.u8(..)));
            if rng.bool() { c.sky[i] = l } else { c.block_light[i] = l }
        }
        for _ in 0..rng.usize(..5) {
            let mut be = Compound::new();
            be.insert("id", Tag::String("minecraft:chest".into()));
            be.insert("CustomName", Tag::String("Kiste \u{1F4E6} \0".into()));
            be.insert("Items", Tag::List(10, vec![Tag::Compound(Compound::new()); rng.usize(1..3)]));
            c.block_entities.insert(rng.u32(..98304), be);
        }
        c.extra.open().insert("InhabitedTime", Tag::Long(rng.i64(..)));
        c.extra.open().insert("PostProcessing", Tag::List(9, vec![Tag::List(2, vec![Tag::Short(5)]), Tag::List(0, vec![])]));
        c
    }

    /// There are hundreds around each player.
    #[test]
    fn a_chunk_without_its_blocks_is_small() {
        assert!(size_of::<Chunk>() <= 1152, "{}", size_of::<Chunk>());
        // What lies in the yard is there once for all copies, and most have the same `extra`.
        let mut c = mixed_up(&mut fastrand::Rng::with_seed(3), Dim::Overworld);
        c.extra = chunk::flat_template().extra;
        c.extra.open().insert("structures", Tag::Compound(Compound::of(vec![("starts".into(), Tag::Compound(Compound::new())), ("References".into(), Tag::Compound(Compound::new()))])));
        // (Land is seldom as steep as a heap of random blocks, whose heights may not fit in bytes.)
        *c.heightmaps.plain() = [std::array::from_fn(|col| 100 + col as u16 % 40); 4];
        c.settle(None);
        let back = Stowed::pack(&c).unwrap().unpack();
        assert!(std::ptr::eq(c.extra.see().0.as_ptr(), back.extra.see().0.as_ptr()), "one for both");
        assert_eq!(whole(&back), whole(&c));
        assert!(c.heightmaps.small().is_some());
    }

    /// What is stowed away comes out exactly as it was, and much smaller things are kept.
    #[test]
    fn stowed_chunks_come_out_the_same() {
        let mut rng = fastrand::Rng::with_seed(7);
        for i in 0..150 {
            let c = mixed_up(&mut rng, [Dim::Overworld, Dim::Nether, Dim::End][i % 3]);
            let s = Stowed::pack(&c).expect("nothing in it that files could not hold");
            assert_eq!(whole(&s.unpack()), whole(&c));
            assert_eq!(s.filled as usize, c.highest_non_empty_section().map_or(0, |s| s + 1));
            // Also when it is packed harder, and by the first of several who look into it then.
            let hard = Stowed::pack(&c).unwrap();
            assert!(hard.body.harden(false) && matches!(*hard.body.0.body.read(), Body::Hard(_)));
            assert_eq!(whole(&hard.read(&hard.body.unpack_first())), whole(&c));
            assert!(matches!(*hard.body.0.body.read(), Body::Quick(..)));
            assert_eq!(whole(&hard.unpack()), whole(&c));
            let (copy, quick) = (s.clone(), s.body.size());
            assert!(s.body.harden(false) && !copy.body.harden(false), "it is one piece");
            assert!(!copy.body.is_away() && copy.body.size() <= quick + 64);
            assert_eq!(whole(&copy.unpack()), whole(&c));
            // And on the disk.
            assert!(s.body.harden(true) && !copy.body.harden(true) && copy.body.is_away());
            assert_eq!(whole(&copy.unpack()), whole(&c));
        }
    }

    /// A chunk laid out in cubes is saved, sent, stowed away and written to as it was before.
    #[test]
    fn settled_chunks_are_the_same() {
        let mut rng = fastrand::Rng::with_seed(11);
        let (mut smaller, mut cells) = (0, 0);
        for i in 0..60 {
            let mut plain = mixed_up(&mut rng, [Dim::Overworld, Dim::Nether, Dim::End][i % 3]);
            // (Land is where it is, and has biomes with ragged borders.)
            let at = (i % 4 != 0).then(|| Spot { seed: rng.i64(..), cx: rng.i32(-999..999), cz: rng.i32(-999..999) });
            for (s, section) in plain.sections.iter_mut().zip(chunk::min_section()..) {
                if let (Some(at), true) = (at, rng.bool()) {
                    let (palette, values) = zoomed::tests::land(&mut rng, at, section);
                    s.biomes = Blocks::from_compact(palette, Some(values.to_vec()), chunk::BIOME_MIN_BITS);
                }
            }
            let mut settled = plain.clone();
            for _ in 0..3 {
                settled.settle(at);
                cells += settled.sections.iter().filter(|s| s.biomes.zoomed().is_some()).count();
                smaller += settled.sections.iter().filter(|s| s.blocks.bricks().is_some()).count();
                let stowed = Stowed::pack(&settled).unwrap().unpack();
                let mut moved = settled.clone();
                moved.move_close();
                assert_eq!(whole(&stowed), whole(&settled));
                assert_eq!(whole(&moved), whole(&settled));
                for c in [&settled, &stowed, &moved] {
                    assert_eq!(format!("{:?}", c.to_nbt(3, -4)), format!("{:?}", plain.to_nbt(3, -4)));
                    assert_eq!(encode::java_tail(c), encode::java_tail(&plain));
                    for (a, b) in c.sections.iter().zip(plain.sections.iter()) {
                        assert!((0..4096).all(|i| a.blocks.get(i) == b.blocks.get(i) && a.biomes.get(i) == b.biomes.get(i)));
                    }
                    for (a, b) in c.sky.iter().chain(c.block_light.iter()).zip(plain.sky.iter().chain(plain.block_light.iter())) {
                        assert!((0..4096).all(|i| a.get(i) == b.get(i)) && a.lowest_layer() == b.lowest_layer() && a.to_bytes() == b.to_bytes());
                    }
                }
                // What has not changed stays in cubes, the rest is written to.
                for _ in 0..rng.usize(..40) {
                    let (x, y, z) = (rng.i32(0..16), rng.i32(0..plain.sections.len() as i32 * 16), rng.i32(0..16));
                    let (state, level, at) = (rng.u16(..300), rng.u8(..16), rng.usize(..4096));
                    let light = rng.usize(..plain.sky.len());
                    let biome = (rng.u8(..20) == 0).then(|| rng.u16(..40));
                    for c in [&mut settled, &mut plain] {
                        c.set(x, y, z, state);
                        if let Some(biome) = biome {
                            c.sections[y as usize >> 4].biomes.set(at, biome, chunk::BIOME_MIN_BITS);
                        }
                        c.sky[light].set(at, level);
                        c.block_light[light].set(at, level);
                    }
                }
            }
        }
        assert!(smaller > 100 && cells > 300, "{smaller} {cells}");
    }

    /// A chunk nobody looks into is stowed away the second time around, and is there again for
    /// whoever reads it. One that somebody holds on to stays.
    #[test]
    fn a_chunk_is_stowed_when_nobody_looks() {
        let c = Arc::new(mixed_up(&mut fastrand::Rng::with_seed(9), Dim::Overworld));
        let was = whole(&c);
        let k = Keep::new(c.clone());
        assert!(!k.stow(), "it is new");
        assert!(!k.stow() && k.is(&c), "somebody holds it");
        drop(c);
        assert!(k.stow() && k.is_stowed());
        assert!(!k.stow(), "it is already");
        assert_eq!(whole(&k.glance()), was);
        assert!(k.is_stowed(), "a glance leaves it stowed");
        assert!(k.harden(false) && !k.harden(false), "once is enough");
        assert_eq!(whole(&k.glance()), was);
        assert!(k.fetch(true) && !k.fetch(true) && k.harden(true) && !k.harden(true) && !k.harden(false));
        assert_eq!(whole(&k.glance()), was);
        assert!(k.fetch(false) && !k.fetch(false) && k.fetch(true) && !k.fetch(true) && k.is_stowed());
        assert_eq!(whole(&k.glance()), was);
        assert!(k.harden(true));
        assert_eq!(whole(&k.read()), was);
        assert!(!k.is_stowed() && !k.harden(true) && !k.fetch(true) && !k.stow(), "somebody has just looked");
        assert!(k.stow());
        Arc::make_mut(&mut *k.write()).set(1, 70, 1, 1);
        assert_eq!(k.read().get(1, 70, 1), 1);
        // As new chunks have it.
        Arc::make_mut(&mut *k.write()).extra.open().insert("entities", Tag::List(10, vec![]));
        assert!(!k.stow() && k.stow());
        // Something that files could not hold stays as it is.
        let mut deep = Tag::Int(1);
        for _ in 0..600 {
            let mut c = Compound::new();
            c.insert("a", deep);
            deep = Tag::Compound(c);
        }
        Arc::make_mut(&mut *k.write()).extra.open().insert("deep", deep);
        k.stow();
        assert!(!k.stow() && !k.is_stowed());
    }

    /// What nobody unpacks for a minute leaves the memory, and what is unpacked now and then stays.
    #[test]
    fn what_rests_leaves_the_memory() {
        let raw: Vec<u8> = (0..20_000u32).flat_map(|i| (i * i % 97).to_le_bytes()).collect();
        let (a, b) = (Small::new(&raw), Small::new(&raw));
        for i in 0..RESTED {
            assert!(a.rests() != RESTED && b.rests() != RESTED);
            if i == 5 {
                assert!(b.unpack() == raw);
            }
        }
        assert!(a.rests() == RESTED && a.harden(true) && b.rests() != RESTED);
        assert!(a.is_away() && !b.is_away() && a.unpack() == raw && b.unpack() == raw);
        // What was needed again stays for another minute.
        assert!((0..RESTED).all(|_| b.rests() != RESTED) && b.rests() == RESTED);
        assert!((0..RESTED).all(|_| a.rests() != RESTED) && a.rests() == RESTED && a.fetch(false) && a.rests() != RESTED);
    }

    /// It can be unpacked by many while it is hardened.
    #[test]
    fn many_unpack_what_is_hardened() {
        let mut rng = fastrand::Rng::with_seed(5);
        for _ in 0..40 {
            let raw: Vec<u8> = (0..rng.usize(3000..60_000)).map(|i| (i / 7) as u8 & rng.u8(..)).collect();
            let s = Small::new(&raw);
            std::thread::scope(|scope| {
                for i in 0..4 {
                    let (s, raw) = (s.clone(), &raw);
                    scope.spawn(move || {
                        for n in 0..10 {
                            assert!(s.unpack() == *raw);
                            if n == i * 2 {
                                s.harden(i % 2 == 0);
                            } else if n == i * 2 + 1 {
                                s.fetch(true);
                            }
                        }
                    });
                }
            });
            s.harden(true);
            assert!(s.is_away() && s.unpack() == raw);
        }
    }

    /// The world goes on as if nothing were stowed: reading, building (light reaches the
    /// chunks next door), sending and saving.
    #[test]
    fn a_world_of_stowed_chunks() {
        let dir = std::env::temp_dir().join(format!("flint-stow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let w = World::open(&dir, 6, 256).unwrap();
        let at = ChunkPos { x: 3, z: 3 };
        let lamp = registry().state("glowstone", |_| None).unwrap();
        let next = ChunkPos { x: at.x + 1, z: at.z };
        assert!(w.load_if_ready(at) && w.load_if_ready(next));
        for i in 0..8 {
            w.set_block(at.x * 16 + 15, 80 + i, at.z * 16 + i, lamp);
        }
        let mut sign = Compound::new();
        sign.insert("lock", Tag::String("key".into()));
        w.set_block(50, 80, 50, registry().state("chest", |_| None).unwrap());
        w.set_block_entity(50, 80, 50, "minecraft:chest", sign);
        let light = w.block_light(next.x * 16, 80, next.z * 16);
        assert!(light > 10);
        let body = w.java_chunk(at);
        w.stow_idle();
        assert!(w.stow_idle() >= 2, "the chunk and those its light reaches");
        let live = |p: ChunkPos| w.loaded(p).unwrap();
        assert!(live(at).chunk.is_stowed() && live(next).chunk.is_stowed());

        // Saved and sent without being unpacked.
        assert!(w.save_all() >= 2);
        *live(at).java.write() = None;
        let again = w.java_chunk(at);
        assert_eq!((again.spliced.len, again.spliced.adler), (body.spliced.len, body.spliced.adler));
        assert!(live(at).chunk.is_stowed());

        // While somebody looks in again and again it stays open, and small all the same.
        let cubes = || {
            let k = &live(at).chunk;
            let n = k.read().sections.iter().filter(|s| s.blocks.bricks().is_some()).count();
            (n, k.read().sections.iter().filter(|s| matches!(s.blocks.look(), Inside::Many(..))).count())
        };
        assert_eq!(cubes().0, 0);
        for _ in 0..3 {
            w.stow_idle();
            assert!(cubes().1 > 0);
        }
        assert_eq!(cubes().0, cubes().1, "all of it is in cubes");
        let again = w.java_chunk(at);
        assert_eq!((again.spliced.len, again.spliced.adler), (body.spliced.len, body.spliced.adler));

        // Built in: the light next door is right.
        assert_eq!(w.get_block(at.x * 16 + 15, 80, at.z * 16), lamp);
        assert!(!live(at).chunk.is_stowed() && live(next).chunk.is_stowed());
        for i in 0..8 {
            w.set_block(at.x * 16 + 15, 80 + i, at.z * 16 + i, 0);
        }
        assert_eq!(w.block_light(next.x * 16, 80, next.z * 16), 0);
        assert_eq!(w.block_entity(50, 80, 50).unwrap().str("lock"), Some("key"));

        // What is on the disk is what was there.
        w.stow_idle();
        w.stow_idle();
        w.save_all();
        drop(w);
        let w = World::open(&dir, 6, 256).unwrap();
        assert_eq!(w.block_entity(50, 80, 50).unwrap().str("lock"), Some("key"));
        assert_eq!((w.get_block(63, 80, 48), w.block_light(64, 80, 48)), (0, 0));
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// Only chunks the game stays away from are packed hard, and they are quick to unpack again
    /// before it gets there.
    #[test]
    fn chunks_are_packed_hard_where_nobody_comes() {
        let dir = std::env::temp_dir().join(format!("flint_stow_hard_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let w = World::open(&dir, 6, 256).unwrap();
        w.goes_on_within(1);
        let mut v = view::Viewer::default();
        let at = |x: i32| ChunkPos { x, z: 0 };
        v.look(&w, at(0), 8);
        let block = |x: i32, i: i32| (x * 16 + i % 16, 70 + i / 5, i * 7 % 16);
        for (x, i) in (-8..=8).flat_map(|x| (0..60).map(move |i| (x, i))) {
            let (bx, y, bz) = block(x, i);
            w.set_block(bx, y, bz, (1 + (x + 8) * 60 + i) as u16);
        }
        let whole = |x: i32| whole(&w.loaded(at(x)).unwrap().chunk.glance());
        let hard = || (-8..=8).filter(|&x| w.loaded(at(x)).unwrap().chunk.is_hard()).collect::<Vec<i32>>();
        w.stow_idle();
        w.stow_idle();
        let was: Vec<String> = (-8..=8).map(whole).collect();
        for _ in 0..LEFT_ALONE {
            w.stow_idle();
            assert!(hard().is_empty());
        }
        w.stow_idle();
        assert_eq!(hard(), [-8, -7, -6, -5, 5, 6, 7, 8]);
        assert!((-8..=8).map(whole).eq(was.iter().cloned()));
        w.fetch_around(at(3));
        assert_eq!(hard(), [-8, -7, -6, -5, 7, 8]);
        assert!((-8..=8).map(whole).eq(was));
        for (x, i) in (-8..=8).flat_map(|x| (0..60).map(move |i| (x, i))) {
            let (bx, y, bz) = block(x, i);
            assert_eq!(w.get_block(bx, y, bz), (1 + (x + 8) * 60 + i) as u16);
        }
        drop((v, w));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
