//! How many files and connections this process may have open. Flint keeps one open for every
//! region file in use, every plugin and every player, and a macOS terminal allows a program
//! 256 of them unless it asks for more. Beyond that nothing works any more: no chunk is saved,
//! nobody can join, and no new version can be started for a live update.

use std::sync::atomic::{AtomicUsize, Ordering};

/// How many region files one folder of a world may keep open.
static STORE: AtomicUsize = AtomicUsize::new(MOST_IN_A_STORE);
const MOST_IN_A_STORE: usize = 256;

/// How many region files one folder of a world may keep open. A world has several such folders,
/// two for each dimension: where few files are allowed, they must leave some for the rest.
pub fn for_one_store() -> usize {
    STORE.load(Ordering::Relaxed)
}

fn share_of(limit: u64) -> usize {
    (limit / 16).clamp(8, MOST_IN_A_STORE as u64) as usize
}

/// As many as are ever needed, by far.
#[cfg(unix)]
const WANTED: u64 = 65536;

/// Ask for as many open files as the system lets this user have (the "hard limit"). What
/// Flint starts later, the next version in a live update above all, may have as many.
#[cfg(unix)]
pub fn allow_many() {
    let mut now = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: getrlimit and setrlimit only read and write the struct they are given.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut now) } != 0 {
        return;
    }
    let before = now.rlim_cur;
    STORE.store(share_of(before as u64), Ordering::Relaxed);
    // (macOS says "unlimited", but refuses more than its own limit for a process, and in some
    // versions more than 10240.)
    for most in [WANTED, 10240, 4096] {
        let most = (most as libc::rlim_t).min(now.rlim_max);
        if most <= before {
            break;
        }
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &libc::rlimit { rlim_cur: most, rlim_max: now.rlim_max }) } == 0 {
            STORE.store(share_of(most as u64), Ordering::Relaxed);
            log::debug!("up to {most} open files (it was {before})");
            return;
        }
    }
    if before < 1024 {
        log::warn!("This system allows Flint only {before} open files: a large world, many plugins or many players may need more (ulimit -n)");
    }
}

/// (Windows has no such limit worth mentioning.)
#[cfg(not(unix))]
pub fn allow_many() {}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn as_many_files_as_the_system_allows() {
        let limit = || {
            let mut l = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
            assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) }, 0);
            l
        };
        let before = limit();
        super::allow_many();
        let after = limit();
        assert!(after.rlim_cur >= before.rlim_cur && after.rlim_max == before.rlim_max);
        assert!(after.rlim_cur >= (4096 as libc::rlim_t).min(after.rlim_max));
        super::allow_many();
        assert_eq!(limit().rlim_cur, after.rlim_cur);
        assert_eq!([0, 256, 1024, 4096, 65536, u64::MAX].map(super::share_of), [8, 16, 64, 256, 256, 256]);
    }
}
