//! How fast Linux sends to a Java player.
//!
//! Its usual rule (CUBIC, or Reno) takes every lost packet for a line that is full, and slows down by a
//! third or a half. On Wi-Fi and phones packets are lost all the time with room to spare: at 2%
//! the land arrives at a tenth of what the line could carry. BBR, which Linux brings along, goes by
//! the speed and the empty round trip it measures, as our own sender for Bedrock does
//! (vendor/sctp-proto/FLINT.md). A program may ask for it for its own connections, so nothing about
//! the machine has to change; but the machine must have it loaded, which only its owner can do
//! (Linux does it by itself when Flint runs as root).

use std::net::IpAddr;
use tokio::net::TcpStream;

/// Asks for BBR for a player's connection, before anything is sent on it.
///
/// Not when whoever runs the machine chose something other than the usual, and not for the same machine
/// or room: nothing is lost there, and BBR's even spacing of packets costs a little time.
pub fn steady(sock: &TcpStream, peer: IpAddr) {
    #[cfg(target_os = "linux")]
    linux::steady(sock, peer);
    #[cfg(not(target_os = "linux"))]
    let _ = (sock, peer);
}

/// Called now and then: says once in the log what would help when a player's line loses packets and
/// the machine has no BBR.
pub fn look_after(sock: &TcpStream, name: &str) {
    #[cfg(target_os = "linux")]
    linux::look_after(sock, name);
    #[cfg(not(target_os = "linux"))]
    let _ = (sock, name);
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::os::fd::AsRawFd;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    use std::time::Duration;

    const BBR: &[u8] = b"bbr";
    /// A first round trip under this is the same machine or room.
    const NEAR: Duration = Duration::from_millis(2);
    /// After a no the system is not asked again for so many seconds (as root each question starts a
    /// program that looks for the module).
    const ASK_AGAIN: u64 = 60;
    /// From how many packets on, and from how many of them sent twice (1 in so many), a line counts as
    /// one that loses packets.
    const ENOUGH: u64 = 1000;
    const LOSSY: u64 = 100;

    /// When BBR was not to be had, in seconds since `START`, plus one (0: it was never missed).
    static MISSED: AtomicU64 = AtomicU64::new(0);
    static SAID: AtomicBool = AtomicBool::new(false);

    fn now() -> u64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_secs() + 1
    }

    /// What the system says of a connection.
    fn info(sock: &TcpStream) -> Option<libc::tcp_info> {
        // SAFETY: all of `tcp_info` is numbers, and an older system fills in only its beginning.
        unsafe {
            let mut i: libc::tcp_info = std::mem::zeroed();
            let mut len = size_of::<libc::tcp_info>() as libc::socklen_t;
            let r = libc::getsockopt(sock.as_raw_fd(), libc::IPPROTO_TCP, libc::TCP_INFO, (&raw mut i).cast(), &mut len);
            (r == 0).then_some(i)
        }
    }

    /// Whether the connection has the usual rule.
    fn usual(sock: &TcpStream) -> bool {
        let Ok(name) = socket2::SockRef::from(sock).tcp_congestion() else { return false };
        let name = name.split(|&b| b == 0).next().unwrap_or_default();
        name == b"cubic" || name == b"reno"
    }

    pub fn steady(sock: &TcpStream, peer: IpAddr) {
        if peer.to_canonical().is_loopback() || !usual(sock) {
            return;
        }
        // (Nothing is known of the round trip when the first answer had to be sent twice.)
        let trip = info(sock).map_or(0, |i| i.tcpi_rtt);
        if trip == 0 && crate::net::tune::is_local(peer) || trip != 0 && Duration::from_micros(trip.into()) < NEAR {
            return;
        }
        let missed = MISSED.load(Relaxed);
        if missed != 0 && now() < missed + ASK_AGAIN {
            return;
        }
        match socket2::SockRef::from(sock).set_tcp_congestion(BBR) {
            Ok(()) => MISSED.store(0, Relaxed),
            Err(e) => {
                MISSED.store(now(), Relaxed);
                log::debug!("no BBR for Java connections: {e}");
            }
        }
    }

    pub fn look_after(sock: &TcpStream, name: &str) {
        if MISSED.load(Relaxed) == 0 || SAID.load(Relaxed) || !usual(sock) {
            return;
        }
        let Some(i) = info(sock) else { return };
        let (sent, again) = (u64::from(i.tcpi_segs_out), u64::from(i.tcpi_total_retrans));
        if loses(sent, again) && !SAID.swap(true, Relaxed) {
            log::info!(
                "{name}'s connection loses packets ({:.1}% were sent again). Linux's BBR would load land faster on such lines, but this machine has not \
                 loaded it: `sudo modprobe tcp_bbr` does that (docs/technical.md, \"Java Players on Bad Connections\")",
                again as f64 * 100.0 / sent as f64
            );
        }
    }

    pub(super) fn loses(sent: u64, again: u64) -> bool {
        sent >= ENOUGH && again * LOSSY >= sent
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    async fn pair() -> (TcpStream, TcpStream) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let c = TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        (l.accept().await.unwrap().0, c)
    }

    fn rule(s: &TcpStream) -> String {
        String::from_utf8(socket2::SockRef::from(s).tcp_congestion().unwrap()).unwrap().trim_end_matches('\0').to_string()
    }

    #[tokio::test]
    async fn who_is_near_keeps_the_usual_rule() {
        let (s, _c) = pair().await;
        let was = rule(&s);
        steady(&s, "127.0.0.1".parse().unwrap());
        assert_eq!(rule(&s), was);
        steady(&s, "::ffff:127.0.0.1".parse().unwrap());
        assert_eq!(rule(&s), was);
    }

    #[test]
    fn a_few_lost_packets_are_nothing() {
        assert!(!linux::loses(500, 50));
        assert!(!linux::loses(10_000, 99));
        assert!(linux::loses(10_000, 100));
    }
}
