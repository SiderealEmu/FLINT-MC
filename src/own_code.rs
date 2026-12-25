//! Flint's own program, in memory before the game needs it.
//!
//! The system reads a program from the disk piece by piece, each as it first runs. After the
//! machine itself has started, a third of Flint is still on the disk when the server is up, and
//! what a tick runs for the first time then keeps the whole game waiting: up to tenths of a
//! second while the disk is busy. So a thread reads the file once from end to end as soon as the
//! server is ready. It lies in the system's cache of files then, which is not memory of this
//! process, and goes when something needs the room.
//!
//! Not earlier: on a slow disk (60 MB/s) reading all of it takes a second, and the start, which
//! needs only a part of it and the world, would take twice as long.
//!
//! Plugins need nothing like it: their code is read whole when its sum is checked
//! (`plugin::compiled`).

use std::io::Read;

/// Have it read, beside everything else. It is no loss when that fails.
pub fn read_ahead() {
    let _ = std::thread::Builder::new().name("own-code".into()).stack_size(128 << 10).spawn(|| read().ok());
}

/// How many bytes it has.
fn read() -> std::io::Result<u64> {
    // (On Linux this is the file that runs, also when another one has taken its place.)
    let path = if cfg!(target_os = "linux") { "/proc/self/exe".into() } else { std::env::current_exe()? };
    let mut file = std::fs::File::open(path)?;
    let mut piece = vec![0; 256 << 10];
    let mut all = 0;
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(all),
            n => all += n as u64,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_of_the_program_is_read() {
        assert_eq!(super::read().unwrap(), std::env::current_exe().unwrap().metadata().unwrap().len());
    }
}
