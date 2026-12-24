//! How fast this machine is at what costs a server the most: making new land. It takes a second
//! or two, in a process of its own (`flint --measure` and the first start begin it): so the server
//! starts with none of the threads and memory this needs, and would live through it if anything
//! went wrong here.
//!
//! One thread works for a moment, then one on every core for longer, and that three times. The best
//! of each counts: whatever else the machine is doing can only make it look slower. All cores work
//! for so long because of hosts that promise more cores than they give: such a limit lets a short
//! burst pass, and holds everything back for the rest of each tenth of a second.

use super::Speeds;
use crate::world::worldgen::biome::{self, Source};
use crate::world::worldgen::sampler::keep_buffers;
use crate::world::worldgen::terrain::Generator;
use std::hint::black_box;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const ROUNDS: usize = 3;
const ALONE: Duration = Duration::from_millis(80);
const TOGETHER: Duration = Duration::from_millis(350);

/// Hills, water, caves: chunks that take longer and less long, always in the same order.
const PLACES: [(i32, i32); 6] = [(2, -6), (40, 17), (-33, 5), (300, 41), (-90, 77), (12, -120)];
const SEED: i64 = 12345;

/// Measure with this many threads.
pub fn all(threads: usize) -> Result<Speeds, String> {
    let source = Source::MultiNoise(biome::preset("overworld").ok_or("no overworld")?);
    let g = Generator::new("overworld", source, SEED, -64, 384)?;
    let threads = threads.max(1);
    let begin = Barrier::new(threads);
    // How many work in this round (0: it is over), and for how long.
    let now = AtomicUsize::new(threads);
    let stop = AtomicBool::new(false);
    let work = || {
        keep_buffers(true);
        // (The first one finds what is made once, and an empty cache.)
        make(&g, 0);
    };
    let (mut one, mut together) = (Vec::new(), Vec::new());
    std::thread::scope(|s| {
        let hands: Vec<_> = (1..threads)
            .map(|n| {
                let (begin, now, stop, g, work) = (&begin, &now, &stop, &g, &work);
                s.spawn(move || {
                    work();
                    let mut speeds = Vec::new();
                    loop {
                        begin.wait();
                        if stop.load(Ordering::Acquire) {
                            return speeds;
                        }
                        if n < now.load(Ordering::Acquire) {
                            speeds.push(speed(g, TOGETHER));
                        }
                        begin.wait();
                    }
                })
            })
            .collect();
        work();
        for _ in 0..ROUNDS {
            now.store(1, Ordering::Release);
            begin.wait();
            one.push(speed(&g, ALONE));
            begin.wait();
            now.store(threads, Ordering::Release);
            begin.wait();
            together.push(speed(&g, TOGETHER));
            begin.wait();
        }
        stop.store(true, Ordering::Release);
        begin.wait();
        for h in hands {
            let theirs = h.join().unwrap_or_default();
            together.iter_mut().zip(theirs).for_each(|(sum, n)| *sum += n);
        }
    });
    let best = |of: &[f64]| of.iter().copied().fold(0.0, f64::max);
    Ok(Speeds { one: best(&one), threads, all: best(&together) })
}

fn make(g: &Generator, i: usize) {
    let (x, z) = PLACES[i % PLACES.len()];
    black_box(g.generate(x, z));
}

/// The chunks a second that this thread makes in about this time.
fn speed(g: &Generator, time: Duration) -> f64 {
    let begun = Instant::now();
    let mut n = 0;
    // (Whole turns through the places, for the same mixture each time, unless that takes long.)
    while begun.elapsed() < time || n % PLACES.len() != 0 && begun.elapsed() < time * 2 {
        make(g, n);
        n += 1;
    }
    n as f64 / begun.elapsed().as_secs_f64()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measuring_gives_sensible_numbers() {
        crate::vanilla::ensure().unwrap();
        for threads in [1, 2] {
            let s = all(threads).unwrap();
            assert!(s.sound() && s.threads == threads, "{s:?}");
            // (Tests run side by side: how much faster two are says nothing here.)
            assert!(s.one > 0.1 && s.all > 0.1, "{s:?}");
        }
    }
}
