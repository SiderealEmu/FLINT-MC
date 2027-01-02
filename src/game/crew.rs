//! The threads that help the game's own one with a tick. They wait between jobs, and a job is
//! for all of them at once: `Crew::run` calls the same closure on every thread, the caller's
//! among them, with the thread's number, and comes back when all are done. The closure shares the work out itself (as a
//! rule with a counter: whoever is free takes the next piece), so a thread that wakes late
//! costs nothing: the others have done its part by then.
//!
//! A job may start jobs of its own, and several may be on at once: when levels tick side by side
//! (`sim/apart.rs`), each is a piece of one long job, and the mobs of each are thought ahead in
//! jobs that whoever is free takes part in.
//!
//! Waking a thread takes the one that wakes it and the one that wakes some microseconds each, and a
//! core that slept finds nothing in its cache. So for little work only as many are woken as it is
//! worth (`Crew::run_by`), and always the first ones: they find what they looked at last time.
//!
//! What is left of their time, while the game's thread does what has to be done one after another
//! and until the next tick, goes to work that can be done early (`Crew::later`).

use parking_lot::{Condvar, Mutex, MutexGuard};
use std::any::Any;
use std::cell::Cell;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

type Job = &'static (dyn Fn(usize) + Sync);

/// A job that is on.
struct Slot {
    number: u64,
    /// None: it is over but for those still at work on it.
    job: Option<Job>,
    /// Which thread outside the crew it comes from, in the end.
    family: u64,
    /// Its pieces take long: nobody who waits for something else starts on it.
    long: bool,
    /// Who has taken part, a bit for each thread's number.
    joined: u128,
    /// Helpers at work on it.
    busy: usize,
    panic: Option<Box<dyn Any + Send>>,
}

#[derive(Default)]
struct State {
    slots: Vec<Slot>,
    number: u64,
    /// Work for when there is no job.
    later: VecDeque<Arc<Later>>,
    /// The helpers that wait for work, a bit for each one's number.
    asleep: u128,
}

impl State {
    /// Take part in a job that `me` has not been at.
    fn join(&mut self, me: usize, may: impl Fn(&Slot) -> bool) -> Option<(u64, Job, u64)> {
        let s = self.slots.iter_mut().find(|s| s.job.is_some() && s.joined & 1 << me == 0 && may(s))?;
        s.joined |= 1 << me;
        s.busy += 1;
        Some((s.number, s.job?, s.family))
    }

    /// Up to `most` helpers that are to be woken, those with the lowest numbers.
    fn rouse(&mut self, most: usize) -> u128 {
        let mut left = self.asleep;
        for _ in 0..most {
            left &= left.wrapping_sub(1);
        }
        let woken = self.asleep & !left;
        self.asleep = left;
        woken
    }

    fn slot(&mut self, number: u64) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.number == number)
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// What each helper waits for, by its number less one.
    go: Vec<Condvar>,
    done: Condvar,
}

thread_local! {
    /// This thread's number in the crew: 0 outside of it.
    static ME: Cell<usize> = const { Cell::new(0) };
    /// The thread outside the crew for which this one works (0: not asked yet).
    static FAMILY: Cell<u64> = const { Cell::new(0) };
}

/// Which game this thread works for: the number of the thread that game runs on.
pub fn family() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    if FAMILY.get() == 0 {
        FAMILY.set(NEXT.fetch_add(1, Ordering::Relaxed));
    }
    FAMILY.get()
}

pub struct Crew {
    shared: &'static Shared,
    helpers: usize,
}

impl Crew {
    fn new(helpers: usize) -> Crew {
        let helpers = helpers.min(127);
        let shared: &'static Shared = Box::leak(Box::new(Shared { go: (0..helpers).map(|_| Condvar::new()).collect(), ..Default::default() }));
        // (As much stack as the game's own thread has: they do the same work. Only what is used takes memory.)
        let started = (1..=helpers).take_while(|&i| std::thread::Builder::new().name(format!("flint-tick-{i}")).stack_size(8 << 20).spawn(move || help(shared, i)).is_ok());
        Crew { helpers: started.count(), shared }
    }

    /// How many threads help.
    pub fn helpers(&self) -> usize {
        self.helpers
    }

    /// Have `piece` called for 0 up to `pieces` by the helpers when they have time.
    /// `Later::finish` sees to it that they are through.
    /// (There is time until the next tick: a few helpers do it, unless it is very much.)
    pub fn later(&self, pieces: usize, piece: impl Fn(usize) + Send + Sync + 'static) -> Arc<Later> {
        self.put_in(pieces, piece, false, pieces.div_ceil(AT_LEISURE))
    }

    /// The same for what will be needed before all the rest of that.
    pub fn soon(&self, pieces: usize, piece: impl Fn(usize) + Send + Sync + 'static) -> Arc<Later> {
        self.soon_by(pieces, pieces, piece)
    }

    /// The same, for no more than so many helpers.
    pub fn soon_by(&self, most: usize, pieces: usize, piece: impl Fn(usize) + Send + Sync + 'static) -> Arc<Later> {
        self.put_in(pieces, piece, true, most.min(pieces))
    }

    fn put_in(&self, pieces: usize, piece: impl Fn(usize) + Send + Sync + 'static, first: bool, wake: usize) -> Arc<Later> {
        let work = Arc::new(Later { piece: Box::new(piece), pieces, next: AtomicUsize::new(0), done: AtomicUsize::new(0), broken: AtomicBool::new(false) });
        if self.helpers > 0 && pieces > 0 {
            let mut s = self.shared.state.lock();
            if first {
                s.later.push_front(work.clone());
            } else {
                s.later.push_back(work.clone());
            }
            let woken = s.rouse(wake);
            drop(s);
            self.shared.wake(woken);
        }
        work
    }

    /// `f` on this thread and on every helper that is free, until all of them are through. Each
    /// is called with its thread's number: 0 for one outside the crew, and up to `helpers`.
    pub fn run(&self, f: &(dyn Fn(usize) + Sync)) {
        self.run_job(f, false, self.helpers);
    }

    /// The same for work that is worth so many threads, this one among them. (Others may take part, if they are awake.)
    pub fn run_by(&self, threads: usize, f: &(dyn Fn(usize) + Sync)) {
        self.run_job(f, false, threads.saturating_sub(1));
    }

    /// The same for few pieces that take long, and have jobs of their own.
    pub fn run_long(&self, f: &(dyn Fn(usize) + Sync)) {
        self.run_job(f, true, self.helpers);
    }

    fn run_job(&self, f: &(dyn Fn(usize) + Sync), long: bool, wake: usize) {
        let me = ME.get();
        if self.helpers == 0 {
            return f(me);
        }
        // SAFETY: others call it only between here and the end of this function: they take it
        // from its slot under the lock, counting themselves in `busy`, and it is taken away again
        // and `busy` waited for before this returns, also when `f` panics.
        let job: Job = unsafe { std::mem::transmute::<&(dyn Fn(usize) + Sync), Job>(f) };
        let family = family();
        let (number, woken) = {
            let mut s = self.shared.state.lock();
            s.number += 1;
            let number = s.number;
            s.slots.push(Slot { number, job: Some(job), family, long, joined: 1 << me, busy: 0, panic: None });
            (number, s.rouse(wake))
        };
        self.shared.wake(woken);
        self.shared.done.notify_all();
        let mine = catch_unwind(AssertUnwindSafe(|| f(me)));
        let mut s = self.shared.state.lock();
        s.slot(number).expect("nobody else takes it out").job = None;
        while s.slot(number).is_some_and(|s| s.busy > 0) {
            // Whoever is still at work on it may have a job that this thread can help with.
            match s.join(me, |j| j.family == family && j.number > number && !j.long) {
                Some(j) => s = self.shared.take_part(s, j, me),
                None => self.shared.done.wait(&mut s),
            }
        }
        let at = s.slots.iter().position(|s| s.number == number).expect("nobody else takes it out");
        let theirs = s.slots.remove(at).panic;
        drop(s);
        if let Err(p) = mine {
            resume_unwind(p);
        }
        if let Some(p) = theirs {
            resume_unwind(p);
        }
    }
}

impl Shared {
    fn wake(&self, mut who: u128) {
        while who != 0 {
            self.go[who.trailing_zeros() as usize - 1].notify_one();
            who &= who - 1;
        }
    }

    fn take_part<'a>(&'a self, s: MutexGuard<'a, State>, (number, job, _): (u64, Job, u64), me: usize) -> MutexGuard<'a, State> {
        drop(s);
        let r = catch_unwind(AssertUnwindSafe(|| job(me)));
        let mut s = self.state.lock();
        if let Some(slot) = s.slot(number) {
            slot.busy -= 1;
            if let Err(p) = r {
                slot.panic = Some(p);
            }
            if slot.busy == 0 {
                self.done.notify_all();
            }
        }
        s
    }
}

/// So many pieces of what has time a helper does before it is worth waking another.
const AT_LEISURE: usize = 24;

/// Work in pieces that somebody will need later on. The helpers do it whenever there is no job, one
/// piece at a time, so that a job has to wait for a piece at the most.
pub struct Later {
    piece: Box<dyn Fn(usize) + Send + Sync>,
    pieces: usize,
    next: AtomicUsize,
    done: AtomicUsize,
    broken: AtomicBool,
}

impl Later {
    /// Do the next piece: false when they are all taken.
    fn go_on(&self) -> bool {
        if self.next.load(Ordering::Relaxed) >= self.pieces {
            return false;
        }
        let i = self.next.fetch_add(1, Ordering::Relaxed);
        if i >= self.pieces {
            return false;
        }
        if catch_unwind(AssertUnwindSafe(|| (self.piece)(i))).is_err() {
            self.broken.store(true, Ordering::Relaxed);
        }
        self.done.fetch_add(1, Ordering::Release);
        true
    }

    /// Now it is needed: everybody does what is left of it.
    pub fn finish(&self, crew: &Crew) {
        if self.next.load(Ordering::Relaxed) < self.pieces {
            crew.run_by(self.pieces - self.next.load(Ordering::Relaxed).min(self.pieces), &|_| while self.go_on() {});
        }
        // (Somebody may still be at the last pieces.)
        let mut asked = 0;
        while self.done.load(Ordering::Acquire) < self.pieces {
            asked += 1;
            if asked < 200 { std::hint::spin_loop() } else { std::thread::yield_now() }
        }
        assert!(!self.broken.load(Ordering::Relaxed), "work done early has failed");
    }

    /// Nobody needs it any more.
    pub fn give_up(&self) {
        self.next.fetch_max(self.pieces, Ordering::Relaxed);
    }
}

fn help(shared: &Shared, me: usize) {
    ME.set(me);
    let mut s = shared.state.lock();
    loop {
        if let Some(j) = s.join(me, |_| true) {
            FAMILY.set(j.2);
            s = shared.take_part(s, j, me);
            continue;
        }
        let Some(work) = s.later.front().cloned() else {
            s.asleep |= 1 << me;
            shared.go[me - 1].wait(&mut s);
            // (It may wake by itself.)
            s.asleep &= !(1 << me);
            continue;
        };
        drop(s);
        let more = work.go_on();
        s = shared.state.lock();
        if !more && s.later.front().is_some_and(|w| Arc::ptr_eq(w, &work)) {
            s.later.pop_front();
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

const LONG: std::time::Duration = std::time::Duration::from_millis(10);

/// What `f` makes of each of `items`, in their order. The crew shares the work, `piece` of them at a
/// time (no more than that: this thread does them alone). Whoever of the crew was at it for long
/// gives back the memory that lies free then.
pub fn map<T: Sync, R: Send>(items: &[T], piece: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.len() <= piece {
        return items.iter().map(f).collect();
    }
    let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    crew().run_by(items.len().div_ceil(piece), &|me| {
        let since = std::time::Instant::now();
        loop {
            let at = next.fetch_add(piece, Ordering::Relaxed);
            if at >= items.len() {
                break;
            }
            let made: Vec<R> = items[at..items.len().min(at + piece)].iter().map(&f).collect();
            done.lock().push((at, made));
        }
        if me > 0 && since.elapsed() > LONG {
            crate::memory::give_up_pages();
        }
    });
    let mut done = done.into_inner();
    done.sort_unstable_by_key(|(at, _)| *at);
    done.into_iter().flat_map(|(_, made)| made).collect()
}

/// More threads than this are not used unless asked for: what is left to do one after another
/// takes longer than what they share by then.
const MOST: usize = 12;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_made_of_many_things_keeps_their_order() {
        let many: Vec<u32> = (0..1000).collect();
        for piece in [1, 7, 1000] {
            assert_eq!(map(&many, piece, |n| n * 2), many.iter().map(|n| n * 2).collect::<Vec<_>>());
        }
        assert!(map(&many[..0], 1, |n| *n).is_empty());
    }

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
    fn work_for_later_is_done_between_jobs() {
        let crew = Crew::new(3);
        for round in 0..500usize {
            let sum = Arc::new(AtomicUsize::new(0));
            let works: Vec<_> = (0..3)
                .map(|_| {
                    let sum = sum.clone();
                    crew.later(50, move |i| _ = sum.fetch_add(i + 1, Ordering::Relaxed))
                })
                .collect();
            let jobs = AtomicUsize::new(0);
            crew.run(&|_| _ = jobs.fetch_add(1, Ordering::Relaxed));
            assert!(jobs.into_inner() >= 1);
            if round % 3 == 0 {
                works[1].give_up();
            }
            works[0].finish(&crew);
            works[2].finish(&crew);
            let least = 2 * 50 * 51 / 2;
            assert!((least..=least + 50 * 51 / 2).contains(&sum.load(Ordering::Relaxed)), "round {round}");
        }
        // They sleep when there is nothing left.
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(crew.shared.state.lock().later.is_empty());
    }

    #[test]
    fn only_as_many_are_woken_as_asked_for() {
        let crew = Crew::new(5);
        let all_asleep = || {
            for _ in 0..5000 {
                if crew.shared.state.lock().asleep == 0b111110 {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            panic!("somebody does not go to sleep");
        };
        all_asleep();
        {
            let mut s = crew.shared.state.lock();
            assert_eq!((s.rouse(0), s.rouse(2), s.rouse(1), s.rouse(9), s.rouse(3)), (0, 0b110, 0b1000, 0b110000, 0));
            s.asleep = 0b111110;
        }
        for threads in 1..=6 {
            all_asleep();
            // Long enough that whoever is woken gets there.
            let seen = AtomicUsize::new(0);
            crew.run_by(threads, &|me| {
                seen.fetch_or(1 << me, Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(20));
            });
            assert_eq!(seen.into_inner() & !((1 << threads) - 1), 0, "more than {threads} were woken");
        }
        // Whatever comes together, all of it is done.
        for round in 0..2000usize {
            let sum = Arc::new(AtomicUsize::new(0));
            let add = |sum: &Arc<AtomicUsize>| {
                let sum = sum.clone();
                move |_| _ = sum.fetch_add(1, Ordering::Relaxed)
            };
            let (late, soon) = (crew.later(round % 60, add(&sum)), crew.soon_by(round % 4, 10, add(&sum)));
            let next = AtomicUsize::new(0);
            crew.run_by(round % 7, &|_| {
                while next.fetch_add(1, Ordering::Relaxed) < 20 {
                    sum.fetch_add(1, Ordering::Relaxed);
                }
            });
            soon.finish(&crew);
            late.finish(&crew);
            assert_eq!(sum.load(Ordering::Relaxed), round % 60 + 10 + 20, "round {round}");
        }
    }

    #[test]
    fn jobs_start_jobs_of_their_own() {
        let crew = Crew::new(3);
        // Several threads outside of the crew at once, each with long pieces that share out more.
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    for round in 0..300 {
                        let (next, total) = (AtomicUsize::new(0), AtomicUsize::new(0));
                        crew.run_long(&|_| {
                            while next.fetch_add(1, Ordering::Relaxed) < 3 {
                                for _ in 0..3 {
                                    let (small, seen) = (AtomicUsize::new(0), Mutex::new([false; 4]));
                                    crew.run(&|me| {
                                        assert!(!std::mem::replace(&mut seen.lock()[me], true), "two threads with one number in a job");
                                        loop {
                                            let i = small.fetch_add(1, Ordering::Relaxed);
                                            if i >= 20 {
                                                break;
                                            }
                                            total.fetch_add(i, Ordering::Relaxed);
                                        }
                                    });
                                }
                            }
                        });
                        assert_eq!(total.into_inner(), 9 * 190, "round {round}");
                    }
                });
            }
        });
        assert!(crew.shared.state.lock().slots.is_empty());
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
