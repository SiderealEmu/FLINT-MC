//! How many files and connections this process may have open. Flint keeps one open for every
//! region file in use, every plugin and every player, and a macOS terminal allows a program
//! 256 of them unless it asks for more. Beyond that nothing works any more: no chunk is saved,
//! nobody can join, and no new version can be started for a live update.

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
    // (macOS says "unlimited", but refuses more than its own limit for a process, and in some
    // versions more than 10240.)
    for most in [WANTED, 10240, 4096] {
        let most = (most as libc::rlim_t).min(now.rlim_max);
        if most <= before {
            break;
        }
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &libc::rlimit { rlim_cur: most, rlim_max: now.rlim_max }) } == 0 {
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
    }
}
