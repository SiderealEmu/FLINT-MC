//! How fast Linux sends land to a Java player.
//!
//! Its usual rule (CUBIC, or Reno) takes every lost packet for a line that is full, and slows down. On
//! Wi-Fi and phones packets are lost all the time with room to spare: at 2% the land arrives at a
//! tenth of what the line could carry. BBR, which Linux brings along, goes by the speed and the empty
//! round trip it measures, as our own sender for Bedrock does (vendor/sctp-proto/FLINT.md). A
//! program may ask for it for its own connections, so nothing about the machine has to change.
//!
//! It is not better at everything, so a connection has it only while much is under way and packets get
//! lost: it starts slower on far lines that lose nothing, sends a good deal twice where a line
//! has little room for what waits, and stands still for seconds when one of a few small messages is
//! lost twice (`net::lively`: Linux leaves connections with BBR out there).
//!
//! The machine must have it loaded, which only its owner can do (Linux does it by itself when Flint runs
//! as root).

use tokio::net::TcpStream;

/// What is known of one connection.
#[derive(Default)]
pub struct Line {
    /// How many packets had been sent again when it was last looked at.
    #[cfg(target_os = "linux")]
    again: u32,
}

impl Line {
    /// Called while much is on its way (land, a resource pack): packets that got lost since the last time
    /// make it BBR. `who` is for the log.
    pub fn busy(&mut self, sock: &TcpStream, who: &str) {
        #[cfg(target_os = "linux")]
        linux::busy(self, sock, who);
        #[cfg(not(target_os = "linux"))]
        let _ = (sock, who);
    }

    /// The time there and back as the system measures it, without the game, and how many bytes wait to be sent.
    pub fn now(sock: &TcpStream) -> Option<(std::time::Duration, usize)> {
        #[cfg(target_os = "linux")]
        return linux::info(sock).map(|i| (std::time::Duration::from_micros(i.tcpi_rtt.into()), i.tcpi_notsent_bytes as usize));
        #[cfg(not(target_os = "linux"))]
        {
            let _ = sock;
            None
        }
    }

    /// Called now and then while nothing much is on its way: back to the usual rule.
    pub fn quiet(&mut self, sock: &TcpStream) {
        #[cfg(target_os = "linux")]
        linux::quiet(self, sock);
        #[cfg(not(target_os = "linux"))]
        let _ = sock;
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::os::fd::AsRawFd;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

    pub const BBR: &[u8] = b"bbr";
    /// After a no the system is not asked again for so many seconds (as root each question starts a
    /// program that looks for the module).
    const ASK_AGAIN: u64 = 60;
    /// From how many packets on, and from how many of them sent twice (1 in so many), the log tells of a
    /// line that loses packets.
    const ENOUGH: u64 = 1000;
    const LOSSY: u64 = 100;

    /// When BBR was not to be had, in seconds since `now` was first asked, plus one (0: never).
    static MISSED: AtomicU64 = AtomicU64::new(0);
    static SAID: AtomicBool = AtomicBool::new(false);

    fn now() -> u64 {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_secs() + 1
    }

    /// The machine's own rule, where it is one of the two usual ones. Whoever chose another keeps it.
    pub fn usual() -> Option<&'static [u8]> {
        static USUAL: OnceLock<Option<&'static [u8]>> = OnceLock::new();
        *USUAL.get_or_init(|| match std::fs::read_to_string("/proc/sys/net/ipv4/tcp_congestion_control").ok()?.trim() {
            "cubic" => Some(b"cubic"),
            "reno" => Some(b"reno"),
            _ => None,
        })
    }

    /// The rule the connection has.
    pub fn has(sock: &TcpStream, rule: &[u8]) -> bool {
        socket2::SockRef::from(sock).tcp_congestion().is_ok_and(|n| n.split(|&b| b == 0).next() == Some(rule))
    }

    /// Packets sent so far, and those of them that were sent again.
    fn sent(sock: &TcpStream) -> Option<(u32, u32)> {
        info(sock).map(|i| (i.tcpi_segs_out, i.tcpi_total_retrans))
    }

    pub fn info(sock: &TcpStream) -> Option<libc::tcp_info> {
        // SAFETY: all of `tcp_info` is numbers, and an older system fills in only its beginning.
        unsafe {
            let mut i: libc::tcp_info = std::mem::zeroed();
            let mut len = size_of::<libc::tcp_info>() as libc::socklen_t;
            let r = libc::getsockopt(sock.as_raw_fd(), libc::IPPROTO_TCP, libc::TCP_INFO, (&raw mut i).cast(), &mut len);
            (r == 0).then_some(i)
        }
    }

    pub fn busy(line: &mut Line, sock: &TcpStream, who: &str) {
        let (Some(usual), Some((sent, again))) = (usual(), sent(sock)) else { return };
        if std::mem::replace(&mut line.again, again) == again || !has(sock, usual) {
            return;
        }
        let missed = MISSED.load(Relaxed);
        if missed == 0 || now() >= missed + ASK_AGAIN {
            match socket2::SockRef::from(sock).set_tcp_congestion(BBR) {
                Ok(()) => return MISSED.store(0, Relaxed),
                Err(e) => {
                    MISSED.store(now(), Relaxed);
                    log::debug!("no BBR for Java connections: {e}");
                }
            }
        }
        if loses(sent.into(), again.into()) && !SAID.swap(true, Relaxed) {
            log::info!(
                "{who}'s connection loses packets ({:.1}% were sent again). Linux's BBR would load land faster on such lines, but this machine has not \
                 loaded it: `sudo modprobe tcp_bbr` does that (docs/technical.md, \"Java Players on Bad Connections\")",
                f64::from(again) * 100.0 / f64::from(sent)
            );
        }
    }

    pub fn quiet(line: &mut Line, sock: &TcpStream) {
        let Some(usual) = usual() else { return };
        if has(sock, BBR) {
            let _ = socket2::SockRef::from(sock).set_tcp_congestion(usual);
        }
        // (What is lost of a few small messages says nothing about the next land.)
        line.again = sent(sock).map_or(line.again, |s| s.1);
    }

    pub fn loses(sent: u64, again: u64) -> bool {
        sent >= ENOUGH && again * LOSSY >= sent
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_who_loses_packets_gets_another_rule() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _c = TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        let s = l.accept().await.unwrap().0;
        // (Machines that have BBR for everybody, or none, have nothing to show here.)
        let Some(usual) = linux::usual() else { return };
        let mut line = Line::default();
        line.busy(&s, "Steve");
        assert!(linux::has(&s, usual));
        // As if one had been sent again.
        line.again = 1;
        line.busy(&s, "Steve");
        let bbr = linux::has(&s, linux::BBR);
        assert!(bbr || linux::has(&s, usual));
        line.busy(&s, "Steve");
        assert_eq!(linux::has(&s, linux::BBR), bbr);
        line.quiet(&s);
        assert!(linux::has(&s, usual));
    }

    #[test]
    fn a_few_lost_packets_are_nothing() {
        assert!(!linux::loses(500, 50));
        assert!(!linux::loses(10_000, 99));
        assert!(linux::loses(10_000, 100));
    }
}
