//! How much room the disk of a world has left (vanilla
//! `LevelStorageSource.LevelStorageAccess.checkForLowDiskSpace`).

use std::path::Path;

/// Less than this, and operators are warned.
const LOW: u64 = 64 << 20;

/// Is there hardly room for the next save? (No, if the system does not say.)
pub fn low(dir: &Path) -> bool {
    free(dir).is_some_and(|n| n < LOW)
}

/// Whether at least so many bytes are left. (Yes, if the system does not say.)
pub fn has(dir: &Path, bytes: u64) -> bool {
    free(dir).is_none_or(|n| n >= bytes)
}

/// The bytes this process may still write.
#[cfg(unix)]
#[allow(clippy::unnecessary_cast)] // (The fields' sizes differ between systems.)
fn free(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let dir = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: `dir` is a C string and `s` is room for the answer, read only if there is one.
    unsafe {
        let mut s = std::mem::zeroed::<libc::statvfs>();
        (libc::statvfs(dir.as_ptr(), &mut s) == 0).then(|| (s.f_bavail as u64).saturating_mul(s.f_frsize as u64))
    }
}

#[cfg(windows)]
fn free(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let dir: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut n = 0u64;
    // SAFETY: `dir` ends with a zero, and the answers that are not wanted may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(n)
}

#[cfg(not(any(unix, windows)))]
fn free(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_disk_says_how_much_room_it_has() {
        assert!(super::free(&std::env::temp_dir()).is_some_and(|n| n > 0));
        assert_eq!(super::free(std::path::Path::new("no such folder/at all")), None);
        assert!(!super::low(std::path::Path::new("no such folder/at all")));
        assert!(super::has(&std::env::temp_dir(), 1) && !super::has(&std::env::temp_dir(), u64::MAX));
    }
}
