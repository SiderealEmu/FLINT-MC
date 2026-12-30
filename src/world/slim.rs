//! A number, something in a box, cubes (`Bricks`) or a `Veil`: in the room of one pointer.
//!
//! A chunk has a hundred places for blocks, biomes and light, and in most of them is one number:
//! the air, the open sky, the dark of the rock. As an `enum` each of them took as much as the
//! largest thing that can be there, 3.4 KB a chunk, which was a third of what all its blocks take.
//! Pointers have bits to spare at their lower end, and those say here what is meant.

use super::bricks::Bricks;
use super::veil::Veil;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;

/// The lowest two bits. (Cubes start at a multiple of four, so theirs are left as they are.)
const TAG: usize = 3;
const CUBES: usize = 0;
const PLAIN: usize = 1;
const NUMBER: usize = 2;
const CELLS: usize = 3;
/// With `NUMBER`: it is none, but the place of a box with a `Veil`. (That of a number is not set.)
const VEIL: usize = 4;

pub struct Slim<T>(NonNull<u8>, PhantomData<(Box<T>, Bricks, Box<Veil>)>);

/// SAFETY: it is one of the five, and is as they are.
unsafe impl<T: Send> Send for Slim<T> {}
unsafe impl<T: Sync> Sync for Slim<T> {}

/// What is there.
pub enum Seen<'a, T> {
    Number(u16),
    Plain(&'a T),
    Cubes(&'a Bricks),
    /// What `zoomed::lay` wrote.
    Cells(&'a [u16]),
    Veiled(&'a Veil),
}

impl<T> Slim<T> {
    pub const fn number(v: u16) -> Self {
        let bits = (v as usize) << 8 | NUMBER;
        // SAFETY: the tag is not 0. Nobody follows a pointer with this one.
        Slim(unsafe { NonNull::new_unchecked(std::ptr::without_provenance_mut(bits)) }, PhantomData)
    }

    /// Whether both are the same number, or the same place in memory.
    #[inline(always)]
    pub fn same(&self, other: &Self) -> bool {
        self.0 == other.0
    }

    pub fn plain(v: T) -> Self {
        const { assert!(align_of::<T>() > TAG, "the tag needs these bits") };
        let p = Box::into_raw(Box::new(v)).cast::<u8>();
        // SAFETY: a box is never null.
        Slim(unsafe { NonNull::new_unchecked(p.map_addr(|a| a | PLAIN)) }, PhantomData)
    }

    pub fn cubes(b: Bricks) -> Self {
        const { assert!(size_of::<Bricks>() == size_of::<Self>() && align_of::<Bricks>() == align_of::<Self>()) };
        // SAFETY: `Bricks` is a pointer to a multiple of four and nothing else, so its tag is 0.
        unsafe { std::mem::transmute_copy(&ManuallyDrop::new(b)) }
    }

    /// Something that lies where cubes lie, but is none (`zoomed`).
    pub fn cells(b: Bricks) -> Self {
        let mut s = Self::cubes(b);
        s.0 = s.0.map_addr(|a| a | CELLS);
        s
    }

    pub fn veiled(v: Box<Veil>) -> Self {
        const { assert!(align_of::<Veil>() > (TAG | VEIL), "the tag needs these bits") };
        let p = Box::into_raw(v).cast::<u8>();
        // SAFETY: a box is never null.
        Slim(unsafe { NonNull::new_unchecked(p.map_addr(|a| a | NUMBER | VEIL)) }, PhantomData)
    }

    /// The box with a `Veil`, if there is one.
    #[inline(always)]
    fn veil(&self) -> Option<*mut Veil> {
        let p = self.0.as_ptr();
        (p.addr() & (TAG | VEIL) == NUMBER | VEIL).then(|| p.map_addr(|a| a & !(TAG | VEIL)).cast())
    }

    pub fn veil_mut(&mut self) -> Option<&mut Veil> {
        // SAFETY: `veiled` got it from a box, which this owns, and nobody else has it while this is borrowed.
        self.veil().map(|v| unsafe { &mut *v })
    }

    /// The place in memory of `cells`.
    fn place(&self) -> ManuallyDrop<Bricks> {
        debug_assert_eq!(self.tag(), CELLS);
        // SAFETY: `cells` got it from a `Bricks`, whose own tag is 0. What this owns is not let go of here.
        unsafe { std::mem::transmute(self.0.as_ptr().map_addr(|a| a & !TAG)) }
    }

    #[inline(always)]
    fn tag(&self) -> usize {
        self.0.as_ptr().addr() & TAG
    }

    /// The box, if there is one.
    #[inline(always)]
    fn boxed(&self) -> *mut T {
        self.0.as_ptr().map_addr(|a| a & !TAG).cast()
    }

    #[inline(always)]
    pub fn see(&self) -> Seen<'_, T> {
        match self.tag() {
            // SAFETY: `cubes` put a `Bricks` here, unchanged.
            CUBES => Seen::Cubes(unsafe { &*(&raw const *self).cast::<Bricks>() }),
            // SAFETY: `plain` got it from a box, which this owns.
            PLAIN => Seen::Plain(unsafe { &*self.boxed() }),
            // SAFETY: it stays there for as long as this does.
            CELLS => Seen::Cells(unsafe { &*(self.place().raw() as *const [u16]) }),
            _ => match self.veil() {
                None => Seen::Number((self.0.as_ptr().addr() >> 8) as u16),
                // SAFETY: `veiled` got it from a box, which this owns.
                Some(v) => Seen::Veiled(unsafe { &*v }),
            },
        }
    }

    /// What is in the box, to be written to.
    #[inline]
    pub fn plain_mut(&mut self) -> Option<&mut T> {
        // SAFETY: as in `see`, and nobody else has it while this is borrowed.
        (self.tag() == PLAIN).then(|| unsafe { &mut *self.boxed() })
    }
}

impl<T> Drop for Slim<T> {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: it is not used again.
        match self.tag() {
            CUBES => unsafe { (&raw mut *self).cast::<Bricks>().drop_in_place() },
            PLAIN => drop(unsafe { Box::from_raw(self.boxed()) }),
            CELLS => drop(ManuallyDrop::into_inner(self.place())),
            _ => {
                if let Some(v) = self.veil() {
                    drop(unsafe { Box::from_raw(v) });
                }
            }
        }
    }
}

impl<T: Clone> Clone for Slim<T> {
    fn clone(&self) -> Self {
        match self.see() {
            Seen::Number(v) => Self::number(v),
            Seen::Plain(v) => Self::plain(v.clone()),
            Seen::Cubes(b) => Self::cubes(b.clone()),
            Seen::Cells(_) => Self::cells(Bricks::clone(&self.place())),
            Seen::Veiled(v) => Self::veiled(Box::new(v.clone())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// What was put in comes out, copies stand for themselves, and everything is let go of once.
    #[test]
    fn it_is_what_was_put_in() {
        assert_eq!(size_of::<Slim<Vec<u8>>>(), size_of::<usize>());
        for v in [0, 1, 255, 256, u16::MAX] {
            assert!(matches!(Slim::<u64>::number(v).clone().see(), Seen::Number(n) if n == v));
        }
        let there = Arc::new(5u8);
        let mut a = Slim::plain(vec![there.clone()]);
        let b = a.clone();
        a.plain_mut().unwrap().push(there.clone());
        assert!(matches!((a.see(), b.see()), (Seen::Plain(a), Seen::Plain(b)) if a.len() == 2 && b.len() == 1));
        assert_eq!(Arc::strong_count(&there), 4);
        a = Slim::number(3);
        assert!(a.plain_mut().is_none());
        drop(b);
        assert_eq!(Arc::strong_count(&there), 1);

        let mut all = [7; 4096];
        all[100] = 9;
        let cubes = Bricks::new(&all, 8192).unwrap();
        let mut c = Slim::<u64>::cubes(cubes.clone());
        let d = c.clone();
        assert!(c.plain_mut().is_none());
        drop((c, cubes));
        assert!(matches!(d.see(), Seen::Cubes(b) if b.get(100) == 9 && b.get(99) == 7));

        let cells = Bricks::new(&all, 8192).unwrap();
        let mut c = Slim::<u64>::cells(cells.clone());
        let d = c.clone();
        assert!(c.plain_mut().is_none());
        assert!(matches!(c.see(), Seen::Cells(raw) if std::ptr::eq(raw, cells.raw())));
        drop((c, cells));
        let Seen::Cells(raw) = d.see() else { panic!() };
        assert_eq!(raw, Bricks::new(&all, 8192).unwrap().raw());
    }
}
