//! The console on a real terminal: this test program starts itself once more on a
//! pseudo-terminal, or a pseudo console on Windows, and types there.
//! (`tools/console_bot.py` does more of it with a whole server, but not on Windows.)

use super::*;
use std::sync::Arc;
use std::time::Instant;

/// Where the program that is typed to keeps its files, if this is it.
const FOLDER: &str = "FLINT_TEST_CONSOLE";

/// The other side: repeats what it is told to run, until `stop`.
#[test]
#[ignore = "what `a_line_is_typed_on_a_real_terminal` types to"]
fn whoever_is_typed_to() {
    let Some(folder) = std::env::var_os(FOLDER) else { return };
    std::env::set_current_dir(folder).unwrap();
    let before = tty::settings();
    assert!(tty::usable() && before.is_some());
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let ran = rt.block_on(async {
        colour();
        let say = |what: String| show(&[format!("[00:00:00 WARN] {what}\n")], "", || panic!("the line is gone"));
        let mut lines = start(true, Some("say ".into()), |line| (line == "gamem").then(|| (0, vec!["gamemode".into()])));
        let mut ran = 0;
        while let Some(line) = lines.recv().await {
            if line == "stop" {
                break;
            }
            ran += 1;
            say(format!("<{line}>"));
        }
        ran
    });
    assert_ne!(tty::settings(), before);
    close();
    assert_eq!(tty::settings(), before, "the terminal is as it was");
    // (Not by way of the test program, which would say more.)
    std::process::exit(ran);
}

#[test]
fn a_line_is_typed_on_a_real_terminal() {
    let folder = std::env::temp_dir().join(format!("flint-console-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let seen: Arc<Mutex<Vec<u8>>> = Default::default();
    let mut t = real::Terminal::start(&["--ignored", "--exact", "terminal::real_tests::whoever_is_typed_to", "--nocapture"], &folder, seen.clone());
    let shows = |what: &str| {
        let until = Instant::now() + Duration::from_secs(30);
        while !String::from_utf8_lossy(&seen.lock()).contains(what) {
            assert!(Instant::now() < until, "no {what:?} in {:?}", String::from_utf8_lossy(&seen.lock()));
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    shows("> say");
    for (keys, runs) in [
        // Left and right, Backspace; letters of several bytes.
        ("helo\x1b[Dl\r", "say hello"),
        ("aä\x7fö 石\r", "aö 石"),
        ("gamem\t1\r", "gamemode 1"),
        ("\x1b[A\x1b[A\x01x\r", "xaö 石"),
        // Ctrl+W and Ctrl+Y; what is held with an arrow key.
        ("one two\x17\x19\x19\x1b[1;5D\x1b[3~\r", "one wotwo"),
    ] {
        t.types(keys);
        // (The pseudo console draws letters of two columns as it likes.)
        shows(&format!("<{}", runs.split('石').next().unwrap()));
    }
    shows("\x1b[33m");
    t.types("stop\r");
    assert_eq!(t.ends(), 5, "{:?}", String::from_utf8_lossy(&seen.lock()));
    let history = std::fs::read_to_string(folder.join(HISTORY)).unwrap();
    assert_eq!(history.lines().collect::<Vec<_>>(), ["say hello", "aö 石", "gamemode 1", "xaö 石", "one wotwo", "stop"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[cfg(unix)]
mod real {
    use super::*;
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::{FromRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;

    pub struct Terminal {
        keys: File,
        child: std::process::Child,
    }

    impl Terminal {
        pub fn start(args: &[&str], folder: &std::path::Path, seen: Arc<Mutex<Vec<u8>>>) -> Terminal {
            let (mut ours, mut theirs) = (0, 0);
            let mut size = libc::winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 };
            // SAFETY: two descriptors to fill in, and a size; the descriptors are this
            // function's own then.
            let (ours, theirs) = unsafe {
                assert_eq!(libc::openpty(&mut ours, &mut theirs, std::ptr::null_mut(), std::ptr::null_mut(), &mut size), 0);
                for fd in [ours, theirs] {
                    libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                }
                (File::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs))
            };
            let end = || theirs.try_clone().unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args(args).env(FOLDER, folder).env("TERM", "xterm").env_remove("NO_COLOR").stdin(end()).stdout(end()).stderr(end());
            // SAFETY: the two calls may be made between fork and exec.
            unsafe {
                child.pre_exec(|| {
                    libc::setsid();
                    libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                    Ok(())
                });
            }
            let child = child.spawn().unwrap();
            let mut screen = ours.try_clone().unwrap();
            std::thread::spawn(move || {
                let mut some = [0; 4096];
                while let Ok(n @ 1..) = screen.read(&mut some) {
                    seen.lock().extend_from_slice(&some[..n]);
                }
            });
            Terminal { keys: ours, child }
        }

        pub fn types(&mut self, keys: &str) {
            self.keys.write_all(keys.as_bytes()).unwrap();
        }

        pub fn ends(mut self) -> i32 {
            self.child.wait().unwrap().code().unwrap_or(-1)
        }
    }
}

#[cfg(windows)]
mod real {
    use super::*;
    use std::ffi::c_void;
    use std::fs::File;
    use std::io::Read;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use std::ptr::{null, null_mut};

    type Handle = *mut c_void;

    /// STARTUPINFOEXW.
    #[repr(C)]
    struct Startup {
        size: u32,
        _names: [*mut u16; 3],
        _place: [u32; 7],
        flags: u32,
        _show: [u16; 2],
        _more: *mut u8,
        ends: [Handle; 3],
        attributes: *mut c_void,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreatePipe(read: *mut Handle, write: *mut Handle, security: *const c_void, size: u32) -> i32;
        fn CreatePseudoConsole(size: u32, input: Handle, output: Handle, flags: u32, console: *mut Handle) -> i32;
        fn ClosePseudoConsole(console: Handle);
        fn InitializeProcThreadAttributeList(list: *mut c_void, n: u32, flags: u32, size: *mut usize) -> i32;
        fn UpdateProcThreadAttribute(list: *mut c_void, flags: u32, which: usize, value: *const c_void, size: usize, before: *mut c_void, returned: *mut usize) -> i32;
        fn CreateProcessW(exe: *const u16, line: *mut u16, a: *const c_void, b: *const c_void, inherit: i32, flags: u32, env: *const c_void, folder: *const u16, startup: *mut Startup, made: *mut [usize; 3]) -> i32;
        fn WaitForSingleObject(h: Handle, millis: u32) -> u32;
        fn GetExitCodeProcess(h: Handle, code: *mut u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }

    pub struct Terminal {
        keys: File,
        console: Handle,
        process: Handle,
    }

    impl Terminal {
        pub fn start(args: &[&str], folder: &std::path::Path, seen: Arc<Mutex<Vec<u8>>>) -> Terminal {
            const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x80000;
            const PSEUDOCONSOLE: usize = 0x20016;
            const STARTF_USESTDHANDLES: u32 = 0x100;
            // (Taken over by the new process with the rest of the environment. Only this test
            // looks at it.)
            // SAFETY: Windows' own environment functions are safe to call from several threads.
            unsafe { std::env::set_var(FOLDER, folder) };
            let mut line: Vec<u16> = std::ffi::OsString::from(format!("\"{}\" {}", std::env::current_exe().unwrap().display(), args.join(" "))).encode_wide().chain([0]).collect();
            let (mut typed, mut keys, mut screen, mut drawn, mut console) = (null_mut(), null_mut(), null_mut(), null_mut(), null_mut());
            let (mut room, mut made) = ([0u64; 64], [0usize; 3]);
            let nothing = usize::MAX as Handle;
            // SAFETY: every pointer is to something above that lives until the calls are over;
            // `room` is larger than a list of one attribute; the handles are used for nothing else.
            let (keys, mut screen) = unsafe {
                assert_ne!(CreatePipe(&mut typed, &mut keys, null(), 0) & CreatePipe(&mut screen, &mut drawn, null(), 0), 0);
                assert_eq!(CreatePseudoConsole(80 | 24 << 16, typed, drawn, 0, &mut console), 0);
                let mut size = size_of_val(&room);
                assert_ne!(InitializeProcThreadAttributeList(room.as_mut_ptr().cast(), 1, 0, &mut size), 0, "{size}");
                assert_ne!(UpdateProcThreadAttribute(room.as_mut_ptr().cast(), 0, PSEUDOCONSOLE, console, size_of::<Handle>(), null_mut(), null_mut()), 0);
                // (No ends: or the new process would write where this one does.)
                let mut startup =
                    Startup { size: size_of::<Startup>() as u32, _names: [null_mut(); 3], _place: [0; 7], flags: STARTF_USESTDHANDLES, _show: [0; 2], _more: null_mut(), ends: [nothing; 3], attributes: room.as_mut_ptr().cast() };
                let ok = CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 0, EXTENDED_STARTUPINFO_PRESENT, null(), null(), &mut startup, &mut made);
                assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
                CloseHandle(typed);
                CloseHandle(drawn);
                (File::from_raw_handle(keys), File::from_raw_handle(screen))
            };
            std::thread::spawn(move || {
                let mut some = [0; 4096];
                while let Ok(n @ 1..) = screen.read(&mut some) {
                    seen.lock().extend_from_slice(&some[..n]);
                }
            });
            Terminal { keys, console, process: made[0] as Handle }
        }

        pub fn types(&mut self, keys: &str) {
            self.keys.write_all(keys.as_bytes()).unwrap();
        }

        pub fn ends(self) -> i32 {
            let mut code = u32::MAX;
            // SAFETY: both handles are open until here.
            unsafe {
                assert_eq!(WaitForSingleObject(self.process, 30_000), 0, "it still runs");
                GetExitCodeProcess(self.process, &mut code);
                ClosePseudoConsole(self.console);
                CloseHandle(self.process);
            }
            code as i32
        }
    }
}
