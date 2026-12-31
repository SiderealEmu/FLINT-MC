//! Java's LAN games list: "Scanning for games on your local network".
//!
//! Java clients do not ask for servers the way Bedrock ones do. They join a multicast group
//! and list whoever announces itself there: `[MOTD]text[/MOTD][AD]port[/AD]`, with the
//! packet's sender as the server's address. The game does this for worlds opened to LAN
//! (vanilla's `LanServerPinger`, every 1.5 seconds); its dedicated server never does.

use crate::game::GameHandle;
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::time::MissedTickBehavior;

const GROUP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 2, 60), 4445);
const INTERVAL: Duration = Duration::from_millis(1500);
/// How often the machine's networks are looked up again (Wi-Fi joined, cable unplugged).
const LOOK_AGAIN: Duration = Duration::from_secs(30);
/// Clients read 1024 bytes of an announcement and drop one whose port is cut off.
const MAX_TEXT: usize = 900;

/// The announcement: the MOTD on one line, without what would end it early.
fn announcement(motd: &str, port: u16) -> String {
    let mut text = motd.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    // Taking a tag out can put another one together from what was around it.
    while text.contains("[/MOTD]") {
        text = text.replace("[/MOTD]", "");
    }
    text.truncate(text.floor_char_boundary(MAX_TEXT));
    format!("[MOTD]{text}[/MOTD][AD]{port}[/AD]")
}

/// Whether clients on a network where this machine is `ip` reach a listener bound to `bind`.
fn reaches(bind: IpAddr, ip: Ipv4Addr) -> bool {
    match bind.to_canonical() {
        IpAddr::V4(b) => b.is_unspecified() || b == ip,
        IpAddr::V6(b) => b.is_unspecified(),
    }
}

/// This machine's address on every network the listener is reached from.
fn networks(bind: IpAddr) -> io::Result<Vec<Ipv4Addr>> {
    let mut ips: Vec<Ipv4Addr> = if_addrs::get_if_addrs()?
        .into_iter()
        .filter(|i| i.is_oper_up() && !i.is_loopback())
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) if reaches(bind, ip) => Some(ip),
            _ => None,
        })
        .collect();
    ips.sort_unstable();
    ips.dedup();
    Ok(ips)
}

/// A socket whose announcements leave through the network where this machine is `ip`, from
/// that address: it is the one clients there connect to.
fn socket(ip: Ipv4Addr) -> io::Result<UdpSocket> {
    let sock = UdpSocket::bind(SocketAddrV4::new(ip, 0))?;
    let s = socket2::SockRef::from(&sock);
    s.set_multicast_if_v4(&ip)?;
    // Players on this very machine; and nobody beyond the local network.
    s.set_multicast_loop_v4(true)?;
    s.set_multicast_ttl_v4(1)?;
    sock.set_nonblocking(true)?;
    Ok(sock)
}

/// Announce the Java listener at `addr` for as long as this process takes connections.
pub fn start(addr: SocketAddr, game: GameHandle) {
    tokio::spawn(async move {
        let mut gate = crate::upgrade::gate();
        let mut socks: HashMap<Ipv4Addr, UdpSocket> = HashMap::new();
        let mut looked: Option<Instant> = None;
        let mut told = false;
        let mut tick = tokio::time::interval(INTERVAL);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            // After a live update the next process announces itself.
            if !crate::upgrade::accepting(&mut gate).await {
                return;
            }
            // A server that does not answer the server list stays out of this one too.
            if !game.control.enable_status.load(Ordering::Relaxed) {
                continue;
            }
            if looked.is_none_or(|t| t.elapsed() >= LOOK_AGAIN) {
                looked = Some(Instant::now());
                match tokio::task::spawn_blocking(move || networks(addr.ip())).await {
                    Ok(Ok(ips)) => {
                        socks.retain(|ip, _| ips.contains(ip));
                        for ip in ips {
                            if let std::collections::hash_map::Entry::Vacant(e) = socks.entry(ip) {
                                match socket(ip) {
                                    Ok(s) => drop(e.insert(s)),
                                    Err(err) => log::debug!("no Java LAN announcements from {ip}: {err}"),
                                }
                            }
                        }
                    }
                    Ok(Err(e)) => log::debug!("Java LAN announcements: cannot list this machine's networks: {e}"),
                    Err(_) => {}
                }
            }
            if socks.is_empty() {
                continue;
            }
            let packet = announcement(&crate::text::plainly_coded(&game.list_entry().motd), addr.port());
            socks.retain(|ip, s| match s.send_to(packet.as_bytes(), GROUP) {
                Ok(_) => {
                    if !told {
                        told = true;
                        log::info!("Shown in the LAN games list of Java players on this network");
                    }
                    true
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => true,
                // The network is gone, or takes no multicast: tried again at the next look.
                Err(e) => {
                    log::debug!("Java LAN announcement from {ip}: {e}");
                    false
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a client makes of an announcement (vanilla's `LanServerPinger.parseMotd` and
    /// `parseAddress`, on the 1024 bytes it reads).
    fn read(packet: &str) -> (String, Option<String>) {
        let p = String::from_utf8_lossy(&packet.as_bytes()[..packet.len().min(1024)]).into_owned();
        let start = p.find("[MOTD]").unwrap() + 6;
        let end = p[start..].find("[/MOTD]").unwrap() + start;
        let rest = &p[p.find("[/MOTD]").unwrap() + 7..];
        let port = if rest.contains("[/MOTD]") { None } else { rest.find("[AD]").and_then(|a| rest[a + 4..].find("[/AD]").map(|b| rest[a + 4..a + 4 + b].to_string())) };
        (p[start..end].to_string(), port)
    }

    #[test]
    fn clients_can_read_every_announcement() {
        assert_eq!(announcement("A Flint server", 25565), "[MOTD]A Flint server[/MOTD][AD]25565[/AD]");
        assert_eq!(read(&announcement("One\n  two\n", 1)), ("One two".into(), Some("1".into())));
        assert_eq!(read(&announcement("a[/MO[/MOTD]TD][AD]7[/AD]", 25570)), ("a[AD]7[/AD]".into(), Some("25570".into())));
        let (text, port) = read(&announcement(&"é€".repeat(2000), 65535));
        assert_eq!(port.as_deref(), Some("65535"));
        assert!(text.len() <= MAX_TEXT && text.len() > MAX_TEXT - 4 && text.starts_with("é€é€"));
    }

    #[test]
    fn only_networks_the_listener_serves_are_told() {
        let lan = Ipv4Addr::new(192, 168, 1, 5);
        assert!(reaches("0.0.0.0".parse().unwrap(), lan));
        assert!(reaches("::".parse().unwrap(), lan));
        assert!(reaches("192.168.1.5".parse().unwrap(), lan));
        assert!(!reaches("192.168.1.6".parse().unwrap(), lan));
        assert!(!reaches("127.0.0.1".parse().unwrap(), lan));
        assert!(!reaches("::1".parse().unwrap(), lan));
        assert!(networks("127.0.0.1".parse().unwrap()).unwrap().is_empty());
    }
}
