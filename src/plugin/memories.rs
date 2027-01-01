//! Where the plugins' memory comes from, and how the part of it that nobody looks at goes to the
//! disk while they run (`memory::Stretch`).
//!
//! A plugin tells once what it brings to the game, and reads its files once. All of what that
//! took stays in its memory, and WebAssembly has no way to give it back: of 100 MB that 28
//! plugins had, 70 were not looked at again. So it is put away as soon as a plugin is done with a step
//! of the start (`step_done`), and once more half a minute later, a little of it in each tick. What
//! they do look at is back at once. From then on it is looked after once a minute: when a plugin has
//! clearly more of its own again than it usually needs, that is put away as well. When the last
//! player has left and the game stops, all of it goes. What the translators in front of plugins for an older
//! plugin API have (`older`) is not even written to the disk: between two calls it holds nothing.

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use linux::*;
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
pub use elsewhere::*;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use crate::memory::Stretch;
    use parking_lot::Mutex;
    use std::cell::RefCell;
    use std::sync::Arc;
    use wasmtime::{Config, LinearMemory, MemoryCreator, MemoryImage, MemoryKind, MemoryRequest};

    /// Ticks from the start to the first time, and between two looks at them. (In the tests it goes on
    /// all the time: no plugin may notice.)
    const FIRST: u64 = if cfg!(test) { 1 } else { 600 };
    const EVERY: u64 = if cfg!(test) { 2 } else { 1200 };
    /// How much goes in one tick: a tenth of a millisecond.
    const AT_ONCE: usize = 256 << 10;
    /// So much more than usual is worth it.
    const WORTH: usize = 1 << 20;

    thread_local! {
        /// The memories an instance gets that this thread is making right now.
        static MADE: RefCell<Option<Vec<Arc<Mutex<Stretch>>>>> = const { RefCell::new(None) };
    }

    struct Makes;

    /// The memory of an instance. The one who runs it can put parts of it away between two calls.
    struct Memory {
        base: usize,
        it: Arc<Mutex<Stretch>>,
    }

    /// Plugins get their memory from here.
    pub fn from_here(cfg: &mut Config) {
        cfg.with_host_memory(Arc::new(Makes));
    }

    // SAFETY: a new range of zeros each time, as large as it is asked for, with nothing to be had
    // behind it.
    unsafe impl MemoryCreator for Makes {
        fn new_memory(&self, r: &MemoryRequest<'_>) -> wasmtime::Result<Box<dyn LinearMemory>> {
            let mut it = Stretch::new(r.minimum(), r.reserved_size_in_bytes(), r.guard_size_in_bytes())?;
            if r.ty().maximum() == Some(crate::plugin::older::MOST_PAGES) {
                it.only_for_a_call();
            }
            let (base, it) = (it.base() as usize, Arc::new(Mutex::new(it)));
            if r.kind() == MemoryKind::LinearMemory {
                MADE.with_borrow_mut(|m| m.iter_mut().for_each(|m| m.push(it.clone())));
            }
            Ok(Box::new(Memory { base, it }))
        }
    }

    // SAFETY: the base never moves, and what is inside `byte_size` can be used.
    unsafe impl LinearMemory for Memory {
        fn byte_size(&self) -> usize {
            self.it.lock().len()
        }
        fn byte_capacity(&self) -> usize {
            self.it.lock().room()
        }
        fn grow_to(&mut self, size: usize) -> wasmtime::Result<()> {
            Ok(self.it.lock().grow(size)?)
        }
        fn as_ptr(&self) -> *mut u8 {
            self.base as *mut u8
        }
        fn init_from_image(&mut self, image: &MemoryImage) -> wasmtime::Result<bool> {
            let at = image.linear_memory_offset()..image.linear_memory_offset() + image.len();
            // SAFETY: inside the memory (it lies within its minimum), which nobody has used yet.
            unsafe { image.map_at(self.base as *mut u8)? };
            self.it.lock().has_image(at);
            Ok(true)
        }
    }

    /// The memories of one plugin.
    pub struct Memories {
        all: Vec<Arc<Mutex<Stretch>>>,
        /// Where the work goes on: in which of them, and at which byte.
        under_way: Option<(usize, usize)>,
        /// The next look at them, and how much was the plugin's own at the first one after they
        /// had been put away.
        due: u64,
        usual: Option<usize>,
        put_away: bool,
    }

    /// What `make` makes, and the memories it got.
    pub fn of<R>(make: impl FnOnce() -> R) -> (R, Memories) {
        MADE.set(Some(Vec::new()));
        let r = make();
        (r, Memories { all: MADE.take().unwrap_or_default(), under_way: None, due: FIRST, usual: None, put_away: false })
    }

    impl Memories {
        /// How much of them takes memory of the server's own.
        #[cfg(test)]
        pub fn own(&self) -> usize {
            self.all.iter().map(|m| m.lock().own().unwrap()).sum()
        }

        /// How much of them is in their files.
        #[cfg(test)]
        pub fn filed(&self) -> usize {
            self.all.iter().map(|m| m.lock().filed()).sum()
        }

        /// All of it at once, while the game stands still.
        ///
        /// # Safety
        /// As for `tick`.
        pub unsafe fn all_away(&mut self) {
            // SAFETY: as the caller says.
            unsafe { self.step_done() };
            (self.under_way, self.usual, self.put_away) = (None, None, true);
        }

        /// All of it, as the plugin is done with a step of its start. What `tick` does later stays as it
        /// is: only then does it show what the plugin needs while the game runs.
        ///
        /// # Safety
        /// As for `tick`.
        pub unsafe fn step_done(&mut self) {
            for m in &self.all {
                let (mut m, mut from) = (m.lock(), Some(0));
                while let Some(at) = from {
                    // SAFETY: as the caller says.
                    from = unsafe { m.put_away(at, 16 * AT_ONCE) };
                }
            }
        }

        /// The same for a plugin that starts while there are players: from the next tick on, a little at
        /// a time.
        pub fn step_done_slowly(&mut self) {
            (self.under_way, self.due, self.usual, self.put_away) = (None, 0, None, false);
        }

        /// In tick `now`, until one of them had something to do: whether these had.
        ///
        /// # Safety
        /// The plugin they belong to does not run meanwhile.
        pub unsafe fn tick(&mut self, now: u64) -> bool {
            if let Some((i, from)) = self.under_way {
                // SAFETY: as the caller says.
                let next = self.all.get(i).map(|m| unsafe { m.lock().put_away(from, AT_ONCE) });
                self.under_way = match next {
                    None => None,
                    Some(None) => Some((i + 1, 0)),
                    Some(Some(at)) => Some((i, at)),
                };
                return true;
            }
            if now < self.due {
                return false;
            }
            self.due = now + EVERY;
            let own = self.all.iter().map(|m| m.lock().own().unwrap_or(0)).sum::<usize>();
            let usual = if self.put_away { *self.usual.get_or_insert(own) } else { 0 };
            if own > usual + usual / 2 + WORTH || !self.put_away || cfg!(test) {
                (self.under_way, self.usual, self.put_away) = (Some((0, 0)), None, true);
            }
            true
        }
    }
}

#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
mod elsewhere {
    /// Elsewhere wasmtime sees to it, and all of it stays.
    pub struct Memories;

    pub fn from_here(_cfg: &mut wasmtime::Config) {}

    pub fn of<R>(make: impl FnOnce() -> R) -> (R, Memories) {
        (make(), Memories)
    }

    impl Memories {
        pub unsafe fn all_away(&mut self) {}

        pub unsafe fn step_done(&mut self) {}

        pub fn step_done_slowly(&mut self) {}

        pub unsafe fn tick(&mut self, _now: u64) -> bool {
            false
        }
    }
}
