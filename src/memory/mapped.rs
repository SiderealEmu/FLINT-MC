//! Files that are mapped into memory: letting go of what was looked at once.
//!
//! A page of a mapped file counts as the server's memory from the first look at it, and stays
//! until the system runs short. Of the code of its plugins a server runs nearly all while it
//! starts, and a tenth of it afterwards.

use std::path::Path;

/// Lets go of the pages of the files in `folder` that are as the file has them. They come back
/// from the system's copy of the file, or the disk, when somebody looks there again. What was
/// written to stays. `data`: of parts that can be written to as well, which nobody may do
/// meanwhile. The bytes that were given up.
#[cfg(target_os = "linux")]
pub fn let_go(folder: &Path, data: bool) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    let folder = folder.canonicalize()?;
    // (Both files are the system's word on this process alone.)
    let maps = std::fs::read_to_string("/proc/self/maps")?;
    let pages = std::fs::File::open("/proc/self/pagemap")?;
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    let mut gone = 0;
    for line in maps.lines() {
        // 7f10-7f20 r-xp 00001000 fe:00 1234      /path/to it
        let Some((path, mut words)) = line.find('/').map(|i| (&line[i..], line[..i].split(' '))) else { continue };
        let (range, rights) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
        let writes = rights.contains('w');
        if !Path::new(path).starts_with(&folder) || !rights.ends_with('p') || writes && !data {
            continue;
        }
        let Some((from, to)) = range.split_once('-').and_then(|(a, b)| Some((usize::from_str_radix(a, 16).ok()?, usize::from_str_radix(b, 16).ok()?))) else { continue };
        let mut of = vec![0u8; (to - from) / page * 8];
        pages.read_exact_at(&mut of, (from / page * 8) as u64)?;
        // In memory, and still the file's: once written to, a page is this process's own.
        const HERE: u64 = 1 << 63;
        const FILES: u64 = 1 << 61;
        let clean: Vec<bool> = of.chunks_exact(8).map(|e| u64::from_ne_bytes(e.try_into().unwrap()) & (HERE | FILES) == HERE | FILES).collect();
        let mut at = 0;
        for run in clean.chunk_by(|a, b| a == b) {
            let bytes = run.len() * page;
            // SAFETY: these pages of a private mapping are the file's own, so what is read there
            // is the same afterwards. Nobody makes them others meanwhile: the program cannot
            // write there, or the caller sees to it.
            if run[0] && unsafe { libc::madvise((from + at) as *mut libc::c_void, bytes, libc::MADV_DONTNEED) } == 0 {
                gone += bytes;
            }
            at += bytes;
        }
    }
    Ok(gone)
}

#[cfg(not(target_os = "linux"))]
pub fn let_go(_folder: &Path, _data: bool) -> std::io::Result<usize> {
    Ok(0)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// What the file says and what was written over it are both still there afterwards.
    #[test]
    fn what_was_written_stays() {
        use std::os::fd::AsRawFd;
        const PAGES: usize = 64;
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let dir = std::env::temp_dir().join(format!("flint-mapped-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("some code");
        let bytes: Vec<u8> = (0..PAGES * page).map(|i| (i / page + i % 13) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let file = std::fs::File::open(&file).unwrap();
        let map = |rights| {
            let p = unsafe { libc::mmap(std::ptr::null_mut(), bytes.len(), rights, libc::MAP_PRIVATE, file.as_raw_fd(), 0) };
            assert_ne!(p, libc::MAP_FAILED);
            unsafe { std::slice::from_raw_parts_mut(p as *mut u8, bytes.len()) }
        };
        let (code, data) = (map(libc::PROT_READ), map(libc::PROT_READ | libc::PROT_WRITE));
        let mut want = bytes.clone();
        for i in (0..PAGES).step_by(5) {
            data[i * page + 7] = 99;
            want[i * page + 7] = 99;
        }
        assert!(*code == *bytes && *data == *want);
        // (Where the system does not say which pages are whose, nothing is given up.)
        if let Ok(gone) = let_go(&dir, false) {
            assert_eq!(gone, bytes.len());
            assert!(*code == *bytes && *data == *want);
            assert_eq!(let_go(&dir, true).unwrap(), bytes.len() + (PAGES - PAGES.div_ceil(5)) * page);
        }
        assert!(*code == *bytes && *data == *want);
        for m in [code, data] {
            unsafe { libc::munmap(m.as_mut_ptr().cast(), bytes.len()) };
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
