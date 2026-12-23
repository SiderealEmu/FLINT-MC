//! The threads that help the game's own one with a tick. They wait between jobs, and a job is
//! for all of them at once: `Crew::run` calls the same closure on every thread, the caller's
//! among them, with the thread's number, and comes back when all are done. The closure shares the work out itself (as a
//! rule with a counter: whoever is free takes the next piece), so a thread that wakes late
//! costs nothing: the others have done its part by then.

use parking_lot::{Condvar, Mutex};
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

type Job = &'static (dyn Fn(usize) + Sync);

#[derive(Default)]
struct State {
    /// What there is to do, while somebody may still join in, and its number.
    job: Option<Job>,
    number: u64,
    /// Helpers at work on it.
    busy: usize,
    panic: Option<Box<dyn Any + Send>>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    go: Condvar,
    done: Condvar,
}

pub struct Crew {
    shared: &'static Shared,
    helpers: usize,
    /// Held during a job: there is one at a time.
    one: Mutex<()>,
}

impl Crew {
    fn new(helpers: usize) -> Crew {
        let shared: &'static Shared = Box::leak(Box::default());
        let started = (1..=helpers).take_while(|&i| std::thread::Builder::new().name(format!("flint-tick-{i}")).spawn(move || help(shared, i)).is_ok());
        Crew { helpers: started.count(), shared, one: Mutex::new(()) }
    }

    /// How many threads help.
    pub fn helpers(&self) -> usize {
        self.helpers
    }

    /// `f` on this thread (number 0) and on every helper that is free, until all of them are
    /// through.
    pub fn run(&self, f: &(dyn Fn(usize) + Sync)) {
        // (Another level, or another test, has them: alone then.)
        let Some(_one) = self.one.try_lock().filter(|_| self.helpers > 0) else { return f(0) };
        // SAFETY: helpers call it only between here and the end of this function: they take it
        // from `state` under the lock, counting themselves in `busy`, and it is taken away again
        // and `busy` waited for before this returns, also when `f` panics.
        let job: Job = unsafe { std::mem::transmute::<&(dyn Fn(usize) + Sync), Job>(f) };
        {
            let mut s = self.shared.state.lock();
            s.job = Some(job);
            s.number += 1;
        }
        self.shared.go.notify_all();
        let mine = catch_unwind(AssertUnwindSafe(|| f(0)));
        let mut s = self.shared.state.lock();
        s.job = None;
        while s.busy > 0 {
            self.shared.done.wait(&mut s);
        }
        let theirs = s.panic.take();
        drop(s);
        if let Err(p) = mine {
            resume_unwind(p);
        }
        if let Some(p) = theirs {
            resume_unwind(p);
        }
    }
}

fn help(shared: &Shared, number: usize) {
    let mut last = 0;
    let mut s = shared.state.lock();
    loop {
        let Some(job) = s.job.filter(|_| s.number != last) else {
            shared.go.wait(&mut s);
            continue;
        };
        last = s.number;
        s.busy += 1;
        drop(s);
        let r = catch_unwind(AssertUnwindSafe(|| job(number)));
        s = shared.state.lock();
        if let Err(p) = r {
            s.panic = Some(p);
        }
        s.busy -= 1;
        if s.busy == 0 {
            shared.done.notify_one();
        }
    }
}

/// Which thread looks after an entity, as a rule: always the same, so that it finds it in its
/// own cache.
#[inline]
pub fn home(id: i32, threads: usize) -> usize {
    (id >> PIECE_BITS) as u32 as usize % threads
}

/// A thread takes entities with ids that are the same but for so many bits at a time.
const PIECE_BITS: u32 = 4;

/// Work on many entities shared out: each thread does those it looks after, and then helps the
/// others.
pub struct Shares<'a, T> {
    pieces: Vec<Vec<Mutex<&'a mut [T]>>>,
    next: Vec<AtomicUsize>,
}

impl<'a, T> Shares<'a, T> {
    /// `all` in the order of their ids.
    pub fn new(threads: usize, all: &'a mut [T], id: impl Fn(&T) -> i32) -> Self {
        let mut pieces: Vec<Vec<_>> = (0..threads).map(|_| Vec::new()).collect();
        for piece in all.chunk_by_mut(|a, b| id(a) >> PIECE_BITS == id(b) >> PIECE_BITS) {
            pieces[home(id(&piece[0]), threads)].push(Mutex::new(piece));
        }
        Shares { next: pieces.iter().map(|_| AtomicUsize::new(0)).collect(), pieces }
    }

    /// The part of thread `me`: `f` gets whose they are, as a rule, and some of them.
    pub fn work(&self, me: usize, mut f: impl FnMut(usize, &mut [T])) {
        let threads = self.pieces.len();
        for h in (me..threads).chain(0..me) {
            while let Some(piece) = self.pieces[h].get(self.next[h].fetch_add(1, Ordering::Relaxed)) {
                f(h, &mut piece.lock());
            }
        }
    }
}

/// Ask the processor to bring something here, for a use in a moment: what another core wrote
/// last takes as long as a few hundred steps of work to come, but many can come at once.
#[inline]
pub fn fetch<T>(t: &T) {
    let at = std::ptr::from_ref(t).cast::<u8>();
    (0..size_of::<T>()).step_by(64).for_each(|line| fetch_at(at.wrapping_add(line)));
}

/// The same for the 64 bytes around an address. It is only a hint: any address will do.
#[inline]
pub fn fetch_at(at: *const u8) {
    // SAFETY: a prefetch reads nothing and faults nowhere.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
        _mm_prefetch::<_MM_HINT_T0>(at.cast());
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        std::arch::asm!("prfm pldl1keep, [{0}]", in(reg) at, options(nostack, readonly, preserves_flags));
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let _ = at;
}

static WANTED: AtomicUsize = AtomicUsize::new(0);

/// How many threads a tick may use, the game's own among them (0: one for each core). Counts
/// only before the first tick.
pub fn set_threads(n: usize) {
    WANTED.store(n, Ordering::Relaxed);
}

/// The server's crew, made when first asked for.
pub fn crew() -> &'static Crew {
    static CREW: OnceLock<Crew> = OnceLock::new();
    CREW.get_or_init(|| {
        let threads = match WANTED.load(Ordering::Relaxed) {
            0 => std::thread::available_parallelism().map_or(1, |n| n.get()).min(MOST),
            n => n,
        };
        Crew::new(threads - 1)
    })
}

/// More threads than this are not used unless asked for: what is left to do one after another
/// takes longer than what they share by then.
const MOST: usize = 12;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_works_and_nobody_works_on() {
        let crew = Crew::new(3);
        let mut sum = 0;
        for round in 0..2000u64 {
            let (next, total) = (AtomicUsize::new(0), AtomicUsize::new(0));
            crew.run(&|_| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= 40 {
                        break;
                    }
                    total.fetch_add(i, Ordering::Relaxed);
                }
            });
            assert_eq!(total.into_inner(), 780, "round {round}");
            sum += 1;
        }
        assert_eq!(sum, 2000);
    }

    #[test]
    fn a_panic_comes_out_and_the_crew_goes_on() {
        let crew = Crew::new(2);
        let next = AtomicUsize::new(0);
        let r = catch_unwind(AssertUnwindSafe(|| {
            crew.run(&|_| {
                while next.fetch_add(1, Ordering::Relaxed) < 100 {
                    std::thread::sleep(std::time::Duration::from_micros(200));
                    if next.load(Ordering::Relaxed) > 50 {
                        panic!("on purpose");
                    }
                }
            })
        }));
        assert!(r.is_err());
        let done = AtomicUsize::new(0);
        crew.run(&|_| _ = done.fetch_add(1, Ordering::Relaxed));
        assert!(done.into_inner() >= 1);
    }
}
