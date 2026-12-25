//! Work plugins have done on other cores (`server.start-job`), while the game goes on.
//!
//! A job runs in an instance of the plugin made for it alone, on one of a few threads that all
//! plugins share. It has no game to talk to: only what can be read from any thread (`Reads`).
//! What it says comes back over a channel, which the plugin empties at its next tick.

use super::{ChunkBlocks, ChunkChanges, ChunkPos, Dimension, DimensionInfo, ItemStack, Named, ServerInfo};
use parking_lot::{Condvar, Mutex};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

/// Jobs one plugin may have at a time, those that wait included.
pub const JOBS_MAX: usize = 256;
/// What goes into a job and comes out of it may be this big.
pub const DATA_MAX: usize = 64 << 20;
/// News of a plugin's jobs that may be on their way before a job has to wait.
pub const NEWS_MAX: usize = 64;
/// A thread that has had nothing to do for this long ends.
const IDLE: Duration = Duration::from_secs(10);
/// How long the server waits for jobs it has stopped.
const PARTING: Duration = Duration::from_secs(1);

/// What a job can ask of the server, from a thread of its own.
pub trait Reads: Send + Sync {
    fn read_chunk(&self, chunk: ChunkPos) -> Option<ChunkBlocks>;
    /// The columns are `step` blocks apart, and `chunks` counts in chunks as many times as wide.
    fn look_from_afar(&self, dimension: Dimension, chunks: &[ChunkPos], step: u32, stopped: &dyn Fn() -> bool) -> Result<Vec<ChunkBlocks>, String>;
    fn saved_regions(&self, dimension: Dimension) -> Vec<(i32, i32)>;
    fn saved_chunks(&self, dimension: Dimension, region_x: i32, region_z: i32) -> Vec<ChunkPos>;
    fn changed_chunks(&self, dimension: Dimension, since: u64) -> ChunkChanges;
    fn name_of(&self, what: Named, id: &str, language: &str) -> String;
    fn stack_name(&self, item: &ItemStack, language: &str) -> String;
}

/// The server as a job sees it: some of it as it was when the job was started.
#[derive(Clone)]
pub struct Seen {
    pub reads: Arc<dyn Reads>,
    pub info: ServerInfo,
    pub dimensions: Vec<DimensionInfo>,
}

/// Something a job says.
pub enum News {
    Progress(Vec<u8>),
    End(Result<Vec<u8>, String>),
}

/// The jobs of one plugin.
pub struct Jobs {
    next: u32,
    /// Those that are not over, by number: their names, and what stops them.
    under_way: BTreeMap<u32, (String, Arc<AtomicBool>)>,
    news: (SyncSender<(u32, News)>, Receiver<(u32, News)>),
}

impl Default for Jobs {
    fn default() -> Self {
        Jobs { next: 1, under_way: BTreeMap::new(), news: sync_channel(NEWS_MAX) }
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl Jobs {
    pub fn is_empty(&self) -> bool {
        self.under_way.is_empty()
    }

    /// Start one: `work` gets the line it says things on.
    pub fn start(
        &mut self,
        pool: &Arc<Pool>,
        plugin: &str,
        name: String,
        work: impl FnOnce(&Line) -> Result<Vec<u8>, String> + Send + 'static,
    ) -> Result<u32, String> {
        if self.under_way.len() >= JOBS_MAX {
            return Err(format!("{JOBS_MAX} jobs are under way already: wait for one to end"));
        }
        let number = self.next;
        self.next = number.wrapping_add(1).max(1);
        let stop = Arc::new(AtomicBool::new(false));
        let line = Line { number, stop: stop.clone(), news: self.news.0.clone() };
        pool.give(Work { plugin: plugin.to_string(), line, run: Box::new(work) })?;
        self.under_way.insert(number, (name, stop));
        Ok(number)
    }

    pub fn cancel(&mut self, number: u32) -> bool {
        self.under_way.remove(&number).map(|(_, stop)| stop.store(true, Ordering::Relaxed)).is_some()
    }

    pub fn stop_all(&mut self) {
        std::mem::take(&mut self.under_way).into_values().for_each(|(_, stop)| stop.store(true, Ordering::Relaxed));
    }

    /// The next thing a job has to say: its number, its name and what it is.
    pub fn next(&mut self) -> Option<(u32, String, News)> {
        loop {
            let (number, news) = self.news.1.try_recv().ok()?;
            // (One that was cancelled may have said something before.)
            let name = match news {
                News::Progress(_) => self.under_way.get(&number).map(|j| j.0.clone()),
                News::End(_) => self.under_way.remove(&number).map(|j| j.0),
            };
            if let Some(name) = name {
                return Some((number, name, news));
            }
        }
    }
}

/// What a running job talks to its plugin over.
#[derive(Clone)]
pub struct Line {
    number: u32,
    stop: Arc<AtomicBool>,
    news: SyncSender<(u32, News)>,
}

impl Line {
    /// Nobody wants it any more.
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Say something, once there is room for it. False when it is not wanted any more, or when
    /// there was none by `until`.
    pub fn say(&self, news: News, until: Option<Instant>) -> bool {
        let mut news = (self.number, news);
        while !self.stopped() {
            match self.news.try_send(news) {
                Ok(()) => return true,
                Err(TrySendError::Full(back)) => news = back,
                Err(TrySendError::Disconnected(_)) => return false,
            }
            if until.is_some_and(|t| Instant::now() >= t) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

struct Work {
    plugin: String,
    line: Line,
    run: Box<dyn FnOnce(&Line) -> Result<Vec<u8>, String> + Send>,
}

/// The threads that do the plugins' jobs. They are started when there is work, and end when there
/// has been none for a while.
pub struct Pool {
    /// How many at most.
    most: usize,
    now: Mutex<Now>,
    /// There is something to do.
    more: Condvar,
    /// A job is over.
    less: Condvar,
}

#[derive(Default)]
struct Now {
    waiting: VecDeque<Work>,
    /// Whose jobs are running.
    running: Vec<String>,
    threads: usize,
    idle: usize,
}

impl Now {
    /// The next job: of the plugins that have some, one with the fewest running, so that a plugin
    /// with many does not keep the others waiting.
    fn next(&mut self) -> Option<Work> {
        self.waiting.retain(|w| !w.line.stopped());
        let busy = |w: &Work| self.running.iter().filter(|p| **p == w.plugin).count();
        let at = (0..self.waiting.len()).min_by_key(|&i| busy(&self.waiting[i]))?;
        self.waiting.remove(at)
    }
}

impl Pool {
    /// `threads` of them; 0: as many as half the machine's cores.
    pub fn new(threads: u32) -> Arc<Pool> {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let most = if threads == 0 { (cores / 2).clamp(1, 16) } else { threads.min(256) as usize };
        Arc::new(Pool { most, now: Mutex::default(), more: Condvar::new(), less: Condvar::new() })
    }

    fn give(self: &Arc<Self>, work: Work) -> Result<(), String> {
        let mut now = self.now.lock();
        now.waiting.push_back(work);
        if now.idle >= now.waiting.len() || now.threads >= self.most {
            self.more.notify_one();
            return Ok(());
        }
        let pool = self.clone();
        match std::thread::Builder::new().name("plugin-job".into()).stack_size(4 << 20).spawn(move || pool.work()) {
            Ok(_) => now.threads += 1,
            Err(e) if now.threads == 0 => {
                now.waiting.pop_back();
                return Err(format!("no thread for it: {e}"));
            }
            Err(_) => {}
        }
        Ok(())
    }

    /// What one of the threads does.
    fn work(&self) {
        step_back();
        let mut now = self.now.lock();
        loop {
            let Some(work) = now.next() else {
                now.idle += 1;
                // (What a job used is given back before a longer rest.)
                parking_lot::MutexGuard::unlocked(&mut now, crate::memory::rest);
                let late = now.waiting.is_empty() && self.more.wait_for(&mut now, IDLE).timed_out();
                now.idle -= 1;
                if late && now.waiting.is_empty() {
                    now.threads -= 1;
                    return;
                }
                continue;
            };
            let Work { plugin, line, run } = work;
            now.running.push(plugin.clone());
            parking_lot::MutexGuard::unlocked(&mut now, || {
                let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&line))).unwrap_or_else(|_| Err("the server failed in it".into()));
                line.say(News::End(end), None);
            });
            if let Some(at) = now.running.iter().position(|p| *p == plugin) {
                now.running.swap_remove(at);
            }
            self.less.notify_all();
        }
    }

    /// Wait until no jobs of these plugins run any more, for a while. (Whoever calls this has
    /// stopped them.)
    pub fn part(&self, whose: impl Fn(&str) -> bool) {
        let until = Instant::now() + PARTING;
        let mut now = self.now.lock();
        now.waiting.retain(|w| !w.line.stopped());
        while now.running.iter().any(|p| whose(p)) && !self.less.wait_until(&mut now, until).timed_out() {}
    }
}

/// The game goes first: a job, and what makes land for it, gets what it leaves of the processor.
/// For the calling thread alone. (Threads it starts are like it on Linux, and not elsewhere.)
pub fn step_back() {
    #[cfg(target_os = "linux")]
    // SAFETY: changes nothing but the calling thread (0), which Linux gives a priority of its own.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    // (Not "background": such threads stay on the slow cores of an Apple processor even when the
    // fast ones have nothing to do.)
    #[cfg(target_os = "macos")]
    // SAFETY: changes nothing but the calling thread.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn SetThreadPriority(thread: isize, priority: i32) -> i32;
        }
        const BELOW_NORMAL: i32 = -1;
        // SAFETY: what stands for the calling thread needs no closing.
        unsafe {
            SetThreadPriority(GetCurrentThread(), BELOW_NORMAL);
        }
    }
}

#[cfg(test)]
mod tests {
    /// How far the calling thread stands back, in the system's own numbers.
    #[cfg(target_os = "linux")]
    fn standing() -> i32 {
        // SAFETY: only asks, for the calling thread.
        unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) }
    }

    #[cfg(target_os = "macos")]
    fn standing() -> i32 {
        let (mut class, mut within) = (libc::qos_class_t::QOS_CLASS_UNSPECIFIED, 0);
        // SAFETY: only asks, for the calling thread, and has room for both answers.
        assert_eq!(unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut within) }, 0);
        class as i32
    }

    #[cfg(windows)]
    fn standing() -> i32 {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn GetThreadPriority(thread: isize) -> i32;
        }
        // SAFETY: only asks, for the calling thread.
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    /// The thread that steps back does, and the one beside it does not.
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn who_works_for_plugins_steps_back() {
        let before = standing();
        let back = std::thread::spawn(|| {
            super::step_back();
            standing()
        });
        let expected = if cfg!(target_os = "linux") {
            10
        } else if cfg!(target_os = "macos") {
            0x11
        } else {
            -1
        };
        assert_eq!(back.join().unwrap(), expected);
        assert_eq!(standing(), before);
    }
}
