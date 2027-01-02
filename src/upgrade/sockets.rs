//! Platform pieces of a live update: listening sockets the next process inherits, starting
//! that process, and telling systemd which process is the server now.

use std::io;
use std::path::Path;

/// A socket as the environment names it: a file descriptor (Unix) or a SOCKET handle (Windows).
pub type Raw = u64;

#[cfg(unix)]
pub fn raw(s: &socket2::Socket) -> Raw {
    use std::os::fd::AsRawFd;
    s.as_raw_fd() as Raw
}

#[cfg(windows)]
pub fn raw(s: &socket2::Socket) -> Raw {
    use std::os::windows::io::AsRawSocket;
    s.as_raw_socket() as Raw
}

/// Let child processes started from now on inherit the socket, or stop that.
#[cfg(unix)]
pub fn set_inherit(s: &socket2::Socket, on: bool) -> io::Result<()> {
    s.set_cloexec(!on)
}

#[cfg(windows)]
pub fn set_inherit(s: &socket2::Socket, on: bool) -> io::Result<()> {
    s.set_no_inherit(!on)
}

/// Take over a socket inherited from the process that started this one.
///
/// # Safety
/// `raw` must be an open socket nothing else in this process owns.
#[cfg(unix)]
pub unsafe fn from_raw(raw: Raw) -> socket2::Socket {
    use std::os::fd::FromRawFd;
    unsafe { socket2::Socket::from_raw_fd(raw as i32) }
}

/// # Safety
/// `raw` must be an open socket nothing else in this process owns.
#[cfg(windows)]
pub unsafe fn from_raw(raw: Raw) -> socket2::Socket {
    use std::os::windows::io::FromRawSocket;
    unsafe { socket2::Socket::from_raw_socket(raw as std::os::windows::io::RawSocket) }
}

/// This program once more, in place of this process where there is such a thing. Returns what it ended with.
pub fn once_more(joins: Option<&str>) -> io::Result<i32> {
    let exe = if cfg!(target_os = "linux") { std::path::PathBuf::from("/proc/self/exe") } else { std::env::current_exe()? };
    let mut c = std::process::Command::new(exe);
    c.args(std::env::args_os().skip(1)).env_remove(super::ENV).env_remove(crate::cluster::helper::JOIN);
    if let Some(at) = joins {
        c.env(crate::cluster::helper::JOIN, at);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(c.exec())
    }
    #[cfg(not(unix))]
    {
        // (Its ports are to be free.)
        std::thread::sleep(std::time::Duration::from_millis(200));
        Ok(c.status()?.code().unwrap_or(1))
    }
}

/// Start the next server process with this one's arguments, console and working folder.
pub fn spawn(exe: &Path, args: &[std::ffi::OsString], env: &str) -> io::Result<std::process::Child> {
    std::process::Command::new(exe).args(args).env(super::ENV, env).spawn()
}

/// Tell systemd (if it runs this server and takes notifications) that `pid` is the service's
/// main process from now on, so this one may exit without the service counting as stopped.
#[cfg(unix)]
pub fn notify_main_pid(pid: u32) -> bool {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::net::UnixDatagram;
    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else { return false };
    let msg = format!("MAINPID={pid}\nREADY=1\n");
    let Ok(sock) = UnixDatagram::unbound() else { return false };
    let bytes = path.as_bytes();
    if let Some(name) = bytes.strip_prefix(b"@") {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            use std::os::linux::net::SocketAddrExt;
            return std::os::unix::net::SocketAddr::from_abstract_name(name).is_ok_and(|a| sock.send_to_addr(msg.as_bytes(), &a).is_ok());
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            let _ = name;
            return false;
        }
    }
    sock.send_to(msg.as_bytes(), Path::new(&path)).is_ok()
}

#[cfg(not(unix))]
pub fn notify_main_pid(_pid: u32) -> bool {
    false
}

/// Replace this process (same process id, same child) with `flint --upgrade-wait <child>`:
/// a few hundred kilobytes that stand in for the server process until it ends. Only
/// returns if that could not be done.
///
/// A signal that arrives meanwhile is not lost and does not end this process: until the
/// switch it is passed on from here, during the switch it waits, and then `wait_for` gets it.
#[cfg(unix)]
pub async fn become_waiter(child: u32, stop: &mut tokio::sync::mpsc::UnboundedReceiver<&str>) -> io::Error {
    use std::os::unix::process::CommandExt;
    WAITED.store(child as i32, std::sync::atomic::Ordering::Relaxed);
    pass_signals_on();
    // What came just before that is on its way through the runtime.
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    if stop.try_recv().is_ok() {
        pass_signal(libc::SIGTERM);
    }
    hold_signals(true);
    crate::logger::finish();
    // The file this process runs, even if a newer one took its name since.
    let exe = if cfg!(target_os = "linux") { Ok(std::path::PathBuf::from("/proc/self/exe")) } else { std::env::current_exe() };
    let e = match exe {
        Ok(exe) => std::process::Command::new(exe).arg(super::WAIT_ARG).arg(child.to_string()).exec(),
        Err(e) => e,
    };
    hold_signals(false);
    e
}

/// The signals that ask a server for something: to stop, or to update.
#[cfg(unix)]
const ASKING: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

/// Whether those signals wait instead of reaching this thread. (A process keeps this across
/// `exec`, and the signals that wait too.)
#[cfg(unix)]
fn hold_signals(hold: bool) {
    // SAFETY: the set is initialised by sigemptyset before it is used.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for sig in ASKING {
            libc::sigaddset(&mut set, sig);
        }
        libc::pthread_sigmask(if hold { libc::SIG_BLOCK } else { libc::SIG_UNBLOCK }, &set, std::ptr::null_mut());
    }
}

/// From now on every such signal goes to the process in `WAITED`.
#[cfg(unix)]
fn pass_signals_on() {
    let handler = pass_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for sig in ASKING {
        // SAFETY: the handler only calls kill.
        unsafe { libc::signal(sig, handler) };
    }
}

/// Signals that came before the server could act on them, a bit each.
#[cfg(unix)]
static EARLY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(unix)]
extern "C" fn note_signal(sig: libc::c_int) {
    EARLY.fetch_or(1 << sig, std::sync::atomic::Ordering::Relaxed);
}

/// Remember a reload signal (or, with `stop`, a stop signal) from here on, until the server
/// listens to them itself and asks `came_early`. Unhandled, each would end the process.
#[cfg(unix)]
pub fn note_early(stop: bool) {
    let handler = note_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for sig in ASKING.into_iter().filter(|&s| (s != libc::SIGHUP) == stop) {
        // SAFETY: the handler only sets a bit.
        unsafe { libc::signal(sig, handler) };
    }
}

/// Whether a reload signal (or, with `stop`, a stop signal) came since `note_early`.
#[cfg(unix)]
pub fn came_early(stop: bool) -> bool {
    let came = EARLY.load(std::sync::atomic::Ordering::Relaxed);
    ASKING.into_iter().any(|s| (s != libc::SIGHUP) == stop && came & 1 << s != 0)
}

#[cfg(unix)]
static WAITED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

#[cfg(unix)]
extern "C" fn pass_signal(sig: libc::c_int) {
    let pid = WAITED.load(std::sync::atomic::Ordering::Relaxed);
    if pid > 0 {
        // SAFETY: kill is async-signal-safe.
        unsafe { libc::kill(pid, sig) };
    }
}

/// Linux: make this process take in the processes its descendants leave behind (a "child
/// subreaper"). Every Flint process does this, so that an old process of a later update can
/// simply end once it relays nobody: the server it started becomes the child of the oldest
/// Flint process, which (by then a waiter) stands in for it. False where the system has no
/// such thing.
pub fn adopt_orphans() -> bool {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SAFETY: a plain prctl call with integer arguments.
        return unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong) } == 0;
    }
    #[allow(unreachable_code)]
    false
}

/// Whether this process takes in orphaned descendants (see `adopt_orphans`).
pub fn adopts() -> bool {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let mut on: libc::c_int = 0;
        // SAFETY: PR_GET_CHILD_SUBREAPER writes one int to the pointer.
        let r = unsafe { libc::prctl(libc::PR_GET_CHILD_SUBREAPER, &mut on as *mut libc::c_int as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong) };
        return r == 0 && on != 0;
    }
    #[allow(unreachable_code)]
    false
}

/// This process's newest child, if it has any (Linux: read from /proc).
#[cfg(any(target_os = "linux", target_os = "android"))]
fn newest_child() -> Option<i32> {
    let me = std::process::id().to_string();
    let mut best: Option<(u64, i32)> = None;
    for e in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
        // The fields after the name, which may hold spaces and brackets: state, ppid, ...
        let Some(rest) = stat.rfind(')').map(|i| &stat[i + 1..]) else { continue };
        let f: Vec<&str> = rest.split_whitespace().collect();
        if f.get(1) != Some(&me.as_str()) {
            continue;
        }
        let start = f.get(19).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        if best.is_none_or(|(s, _)| start >= s) {
            best = Some((start, pid));
        }
    }
    best.map(|(_, pid)| pid)
}

/// `flint --upgrade-wait <pid>`: wait for the server process (this process's child) to end,
/// pass stop and reload signals on to it, and return its exit code. A waiter that takes in
/// orphans (see `adopt_orphans`) follows the server from process to process: when its child
/// ends after a later update, the server that update started is its child now.
#[cfg(unix)]
pub fn wait_for(pid: i32) -> i32 {
    use std::sync::atomic::Ordering::Relaxed;
    WAITED.store(pid, Relaxed);
    pass_signals_on();
    hold_signals(false);
    let code = |status: libc::c_int| {
        if libc::WIFEXITED(status) {
            Some(libc::WEXITSTATUS(status))
        } else if libc::WIFSIGNALED(status) {
            Some(128 + libc::WTERMSIG(status))
        } else {
            None
        }
    };
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if adopts() {
        let mut last = 0;
        loop {
            let mut status: libc::c_int = 0;
            // SAFETY: plain waitpid for any child.
            let r = unsafe { libc::waitpid(-1, &mut status, 0) };
            if r > 0 {
                if let Some(c) = code(status) {
                    last = c;
                    // The server's process ended: the one it started (if any) is ours now.
                    if r == WAITED.load(Relaxed) {
                        WAITED.store(newest_child().unwrap_or(0), Relaxed);
                    }
                }
                continue;
            }
            match io::Error::last_os_error().raw_os_error() {
                Some(libc::EINTR) => continue,
                // No child left: the last one to end was the server.
                _ => return last,
            }
        }
    }
    loop {
        let mut status: libc::c_int = 0;
        // SAFETY: plain waitpid on a process id.
        let r = unsafe { libc::waitpid(pid, &mut status, 0) };
        if r == pid {
            match code(status) {
                Some(c) => return c,
                None => continue,
            }
        }
        if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        }
        // Not this process's child (it should be): wait until it is gone.
        // SAFETY: signal 0 only checks that the process exists.
        while unsafe { libc::kill(pid, 0) } == 0 {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        return 0;
    }
}

#[cfg(not(unix))]
pub fn wait_for(_pid: i32) -> i32 {
    0
}
