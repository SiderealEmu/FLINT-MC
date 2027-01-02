//! What the system says about this process: the memory it has in use, and the time it has had on
//! the processor's cores. What the system does not say is left out.

use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
pub struct Process {
    /// Memory in use, in bytes.
    pub memory: Option<u64>,
    /// Time on the cores, all threads together: in the program itself, and in the system for it.
    pub cpu: Option<Duration>,
}

pub fn look() -> Process {
    system::look()
}

#[cfg(unix)]
mod system {
    use super::*;

    pub fn look() -> Process {
        Process { memory: memory(), cpu: cpu() }
    }

    #[allow(clippy::unnecessary_cast)] // (The fields' sizes differ between systems.)
    fn cpu() -> Option<Duration> {
        // SAFETY: `r` is room for the answer, read only if there is one.
        let r = unsafe {
            let mut r = std::mem::zeroed::<libc::rusage>();
            (libc::getrusage(libc::RUSAGE_SELF, &mut r) == 0).then_some(r)?
        };
        let time = |t: libc::timeval| Duration::from_secs(t.tv_sec as u64) + Duration::from_micros(t.tv_usec as u64);
        Some(time(r.ru_utime) + time(r.ru_stime))
    }

    #[cfg(target_os = "linux")]
    fn memory() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
        Some(kb.split_whitespace().next()?.parse::<u64>().ok()? << 10)
    }

    #[cfg(target_os = "macos")]
    fn memory() -> Option<u64> {
        let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
        // SAFETY: `t` is room for the answer, and read only if all of it was filled in.
        unsafe {
            let mut t = std::mem::zeroed::<libc::proc_taskinfo>();
            (libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTASKINFO, 0, (&raw mut t).cast(), size) == size).then_some(t.pti_resident_size)
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn memory() -> Option<u64> {
        None
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::ffi::c_void;

    /// `PROCESS_MEMORY_COUNTERS`.
    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        others: [usize; 6],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(process: *mut c_void, created: *mut u64, ended: *mut u64, system: *mut u64, user: *mut u64) -> i32;
        fn K32GetProcessMemoryInfo(process: *mut c_void, memory: *mut Memory, size: u32) -> i32;
    }

    pub fn look() -> Process {
        let size = std::mem::size_of::<Memory>() as u32;
        let mut m = Memory { size, ..Default::default() };
        let (mut created, mut ended, mut system, mut user) = (0, 0, 0, 0);
        // SAFETY: this process's own handle, which is always good, and room for each answer (a
        // FILETIME is two halves of 64 bits, the lower one first).
        let (memory, cpu) = unsafe {
            let me = GetCurrentProcess();
            (K32GetProcessMemoryInfo(me, &mut m, size) != 0, GetProcessTimes(me, &mut created, &mut ended, &mut system, &mut user) != 0)
        };
        // (In steps of 100 ns.)
        let time = |t: u64| Duration::from_nanos(t.saturating_mul(100));
        Process { memory: memory.then_some(m.working_set as u64), cpu: cpu.then(|| time(user) + time(system)) }
    }
}

#[cfg(not(any(unix, windows)))]
mod system {
    pub fn look() -> super::Process {
        super::Process::default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    #[test]
    fn the_system_knows_this_process() {
        let before = super::look();
        assert!(before.memory.is_some_and(|m| (1 << 20..1 << 40).contains(&m)), "{before:?}");
        // (Work that takes this thread time on a core.)
        let (began, mut n) = (Instant::now(), 0u64);
        while began.elapsed() < Duration::from_millis(200) || super::look().cpu == before.cpu {
            n = std::hint::black_box(n + 1);
            assert!(began.elapsed() < Duration::from_secs(60), "no time passes: {before:?}");
        }
        assert!(super::look().cpu > before.cpu);
    }
}
