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
#[cfg(unix)]
pub fn become_waiter(child: u32) -> io::Error {
    use std::os::unix::process::CommandExt;
    // The file this process runs, even if a newer one took its name since.
    let exe = if cfg!(target_os = "linux") { Ok(std::path::PathBuf::from("/proc/self/exe")) } else { std::env::current_exe() };
    match exe {
        Ok(exe) => std::process::Command::new(exe).arg(super::WAIT_ARG).arg(child.to_string()).exec(),
        Err(e) => e,
    }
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

/// `flint --upgrade-wait <pid>`: wait for the server process (this process's child) to end,
/// pass stop and reload signals on to it, and return its exit code.
#[cfg(unix)]
pub fn wait_for(pid: i32) -> i32 {
    WAITED.store(pid, std::sync::atomic::Ordering::Relaxed);
    let handler = pass_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only calls kill.
        unsafe { libc::signal(sig, handler) };
    }
    loop {
        let mut status: libc::c_int = 0;
        // SAFETY: plain waitpid on a process id.
        let r = unsafe { libc::waitpid(pid, &mut status, 0) };
        if r == pid {
            if libc::WIFEXITED(status) {
                return libc::WEXITSTATUS(status);
            }
            if libc::WIFSIGNALED(status) {
                return 128 + libc::WTERMSIG(status);
            }
            continue;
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
