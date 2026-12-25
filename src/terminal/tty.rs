//! The terminal itself: its keys one by one instead of whole lines, and how wide it is.

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

/// What came from the terminal.
pub enum Came {
    Keys(Vec<u8>),
    /// Its size is another one. (Elsewhere a signal says so.)
    #[cfg_attr(unix, allow(dead_code))]
    Resized,
    /// `wake` was called, or it took too long.
    Nothing,
    /// There is no terminal any more.
    Gone,
}

#[cfg(unix)]
mod unix {
    use super::Came;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Whether the terminal knows colours.
    pub fn colours() -> bool {
        true
    }

    /// How the terminal was before.
    static BEFORE: OnceLock<libc::termios> = OnceLock::new();
    static CHANGED: AtomicBool = AtomicBool::new(false);
    /// Whoever writes into the second one wakes the thread that waits for keys.
    static PIPE: OnceLock<[libc::c_int; 2]> = OnceLock::new();

    /// Whether somebody sits at a terminal that can do more than print lines.
    pub fn usable() -> bool {
        let kind = std::env::var("TERM").unwrap_or_default();
        // SAFETY: both only look at a descriptor. (A terminal without a size is one that a
        // program pretends to be, such as a hosting panel's.)
        !kind.is_empty() && kind != "dumb" && unsafe { libc::isatty(0) == 1 && libc::isatty(2) == 1 } && width().is_some()
    }

    /// Whether this process is the one the terminal's keys are for (not `flint &`). A terminal
    /// that no shell shares out (`setsid flint`, some containers) says nobody is.
    pub fn in_front() -> bool {
        // SAFETY: no pointers.
        let front = unsafe { libc::tcgetpgrp(0) };
        front <= 0 || front == unsafe { libc::getpgrp() }
    }

    /// How the terminal is set.
    #[cfg(test)]
    pub fn settings() -> Option<[u64; 3]> {
        // SAFETY: a termios is plain numbers, filled in by tcgetattr.
        unsafe {
            let mut now = std::mem::zeroed::<libc::termios>();
            (libc::tcgetattr(0, &mut now) == 0).then_some([now.c_lflag as u64, now.c_iflag as u64, now.c_oflag as u64])
        }
    }

    /// Reading from a terminal that is another program's is an error from now on. Otherwise the
    /// system would stop the whole server then.
    pub fn never_stopped() {
        // SAFETY: the two signals are only left aside.
        unsafe {
            libc::signal(libc::SIGTTIN, libc::SIG_IGN);
            libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        }
    }

    /// Before anything else: what `wake` and `wait` need.
    pub fn prepare() -> bool {
        let mut ends = [0; 2];
        // SAFETY: two descriptors to fill in, which stay open for as long as the process runs.
        unsafe {
            if libc::pipe(ends.as_mut_ptr()) != 0 {
                return false;
            }
            for end in ends {
                libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC);
                libc::fcntl(end, libc::F_SETFL, libc::O_NONBLOCK);
            }
        }
        PIPE.set(ends).is_ok()
    }

    /// Keys come at once and are not shown by the terminal. Ctrl+C still asks to stop.
    pub fn take() -> bool {
        // SAFETY: a termios is plain numbers, filled in by tcgetattr.
        unsafe {
            let mut now = std::mem::zeroed::<libc::termios>();
            if libc::tcgetattr(0, &mut now) != 0 {
                return false;
            }
            if BEFORE.set(now).is_ok() {
                // (Also when something ends the process without a word to anybody here.)
                libc::atexit(at_exit);
            }
            now.c_lflag &= !(libc::ICANON | libc::ECHO | libc::IEXTEN);
            now.c_iflag |= libc::ICRNL;
            now.c_cc[libc::VMIN] = 1;
            now.c_cc[libc::VTIME] = 0;
            let ok = libc::tcsetattr(0, libc::TCSANOW, &now) == 0;
            CHANGED.store(ok, Ordering::SeqCst);
            ok
        }
    }

    /// Everything as it was.
    pub fn give_back() {
        if CHANGED.swap(false, Ordering::SeqCst)
            && let Some(before) = BEFORE.get()
        {
            // SAFETY: `before` is what tcgetattr said.
            unsafe { libc::tcsetattr(0, libc::TCSANOW, before) };
        }
    }

    /// The terminal is another program's now, which has set it as it likes.
    pub fn let_go() {
        CHANGED.store(false, Ordering::SeqCst);
    }

    extern "C" fn at_exit() {
        crate::terminal::close();
    }

    pub fn width() -> Option<usize> {
        // SAFETY: the size is plain numbers that ioctl fills in.
        let size = unsafe {
            let mut size = std::mem::zeroed::<libc::winsize>();
            (libc::ioctl(2, libc::TIOCGWINSZ, &mut size) == 0).then_some(size)
        };
        size.map(|s| s.ws_col as usize).filter(|w| *w > 0)
    }

    /// Wait for `wake`, and with `keys` until there is something to `read`; for so many
    /// milliseconds (-1: for ever).
    pub fn wait(keys: bool, millis: i32) {
        let Some(pipe) = PIPE.get() else { return };
        // (A descriptor below zero is passed over.)
        let mut both = [if keys { 0 } else { -1 }, pipe[0]].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        // SAFETY: `both` are two descriptors, and the pipe's bytes are thrown away.
        unsafe {
            libc::poll(both.as_mut_ptr(), 2, millis);
            if both[1].revents != 0 {
                let mut waste = [0u8; 64];
                while libc::read(pipe[0], waste.as_mut_ptr().cast(), waste.len()) == waste.len() as isize {}
            }
        }
    }

    pub fn wake() {
        if let Some(pipe) = PIPE.get() {
            // SAFETY: one byte. (When the pipe is full, the thread is woken anyway.)
            unsafe { libc::write(pipe[1], b"!".as_ptr().cast(), 1) };
        }
    }

    /// What is there, without waiting.
    pub fn read() -> Came {
        let mut keys = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        let mut bytes = [0u8; 4096];
        // SAFETY: as in `wait`; `bytes` is as long as said.
        unsafe {
            if libc::poll(&mut keys, 1, 0) != 1 {
                return Came::Nothing;
            }
            match libc::read(0, bytes.as_mut_ptr().cast(), bytes.len()) {
                n if n > 0 => Came::Keys(bytes[..n as usize].to_vec()),
                0 => Came::Gone,
                _ if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => Came::Nothing,
                _ => Came::Gone,
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::Came;
    use parking_lot::Mutex;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    type Handle = *mut c_void;

    /// INPUT_RECORD, of which only keys are read (KEY_EVENT_RECORD).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Record {
        kind: u16,
        _pad: u16,
        down: i32,
        repeat: u16,
        key: u16,
        scan: u16,
        letter: u16,
        held: u32,
    }

    /// CONSOLE_SCREEN_BUFFER_INFO: size, cursor, attributes, window (left, top, right, bottom), most.
    type Info = [i16; 11];

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn GetConsoleMode(h: Handle, mode: *mut u32) -> i32;
        fn SetConsoleMode(h: Handle, mode: u32) -> i32;
        fn GetConsoleScreenBufferInfo(h: Handle, info: *mut Info) -> i32;
        fn GetNumberOfConsoleInputEvents(h: Handle, n: *mut u32) -> i32;
        fn ReadConsoleInputW(h: Handle, to: *mut Record, room: u32, n: *mut u32) -> i32;
        fn CreateEventW(security: *const c_void, manual: i32, set: i32, name: *const u16) -> Handle;
        fn SetEvent(h: Handle) -> i32;
        fn WaitForMultipleObjects(n: u32, h: *const Handle, all: i32, millis: u32) -> u32;
    }

    const INPUT: u32 = -10i32 as u32;
    const ERRORS: u32 = -12i32 as u32;
    /// ENABLE_LINE_INPUT, ENABLE_ECHO_INPUT: whole lines, shown by the console.
    const LINES: u32 = 2 | 4;
    /// ENABLE_WINDOW_INPUT, ENABLE_VIRTUAL_TERMINAL_INPUT: its size too, and keys as elsewhere.
    const KEYS: u32 = 8 | 0x200;
    /// ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING.
    const DRAWS: u32 = 1 | 4;

    /// How the console read before.
    static BEFORE: Mutex<Option<u32>> = Mutex::new(None);
    /// The event that wakes the thread that waits for keys.
    static WAKE: OnceLock<usize> = OnceLock::new();
    /// Half a letter of two.
    static HALF: Mutex<Option<u16>> = Mutex::new(None);

    fn mode(which: u32) -> Option<u32> {
        let mut mode = 0;
        // SAFETY: `mode` is a number to fill in; a handle that is no console's is an error.
        (unsafe { GetConsoleMode(GetStdHandle(which), &mut mode) } != 0).then_some(mode)
    }

    fn set(which: u32, mode: u32) -> bool {
        // SAFETY: no pointers but the handle.
        unsafe { SetConsoleMode(GetStdHandle(which), mode) != 0 }
    }

    pub fn usable() -> bool {
        mode(INPUT).is_some() && mode(ERRORS).is_some() && width().is_some()
    }

    pub fn in_front() -> bool {
        true
    }

    /// How the console reads.
    #[cfg(test)]
    pub fn settings() -> Option<u32> {
        mode(INPUT)
    }

    pub fn never_stopped() {}

    /// Before anything else: what `wake` and `wait` need.
    pub fn prepare() -> bool {
        // SAFETY: an event without a name; it stays for as long as the process runs.
        let wake = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) } as usize;
        wake != 0 && WAKE.set(wake).is_ok()
    }

    /// Colours and the like are orders to the console from now on. (Consoles from before
    /// Windows 10 cannot do it.) It stays so: another Flint process may write there.
    pub fn colours() -> bool {
        mode(ERRORS).is_some_and(|errors| set(ERRORS, errors | DRAWS))
    }

    /// Keys come at once and are not shown by the console. Ctrl+C still asks to stop.
    pub fn take() -> bool {
        let Some(input) = mode(INPUT).filter(|_| colours()) else { return false };
        BEFORE.lock().get_or_insert(input);
        set(INPUT, input & !LINES | KEYS)
    }

    pub fn give_back() {
        if let Some(input) = BEFORE.lock().take() {
            set(INPUT, input);
        }
    }

    pub fn let_go() {}

    pub fn width() -> Option<usize> {
        let mut info = Info::default();
        // SAFETY: `info` is what the function fills in.
        let ok = unsafe { GetConsoleScreenBufferInfo(GetStdHandle(ERRORS), &mut info) } != 0;
        (ok && info[7] >= info[5]).then(|| (info[7] - info[5]) as usize + 1)
    }

    /// Wait for `wake`, and with `keys` until there is something to `read`; for so many
    /// milliseconds (-1: for ever).
    pub fn wait(keys: bool, millis: i32) {
        let Some(wake) = WAKE.get() else { return };
        // SAFETY: two handles that stay open.
        unsafe { WaitForMultipleObjects(1 + keys as u32, [*wake as Handle, GetStdHandle(INPUT)].as_ptr(), 0, millis as u32) };
    }

    pub fn wake() {
        if let Some(wake) = WAKE.get() {
            // SAFETY: the event stays open.
            unsafe { SetEvent(*wake as Handle) };
        }
    }

    /// What is there, without waiting.
    pub fn read() -> Came {
        const WINDOW_SIZE: u16 = 4;
        const ALT: u16 = 0x12;
        let mut there = [Record::default(); 256];
        let mut n = 0;
        // SAFETY: `there` is as long as said, and `n` says how many of it are filled in.
        unsafe {
            let h = GetStdHandle(INPUT);
            if GetNumberOfConsoleInputEvents(h, &mut n) == 0 {
                return Came::Gone;
            }
            if n == 0 {
                return Came::Nothing;
            }
            if ReadConsoleInputW(h, there.as_mut_ptr(), there.len() as u32, &mut n) == 0 {
                return Came::Gone;
            }
        }
        let there = &there[..n as usize];
        // (A letter typed by its number comes when Alt is let go.)
        let typed = there.iter().filter(|r| r.kind == 1 && r.letter != 0 && (r.down != 0 || r.key == ALT));
        let mut half = HALF.lock();
        let units = half.take().into_iter().chain(typed.flat_map(|r| std::iter::repeat_n(r.letter, r.repeat.max(1) as usize)));
        let mut text = String::new();
        for c in char::decode_utf16(units) {
            match c {
                Ok(c) => text.push(c),
                Err(e) => *half = Some(e.unpaired_surrogate()),
            }
        }
        if !text.is_empty() {
            Came::Keys(text.into_bytes())
        } else if there.iter().any(|r| r.kind == WINDOW_SIZE) {
            Came::Resized
        } else {
            Came::Nothing
        }
    }
}
