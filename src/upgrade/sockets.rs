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
