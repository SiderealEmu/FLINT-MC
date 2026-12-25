//! The GameSpy4 query protocol vanilla answers on UDP (`enable-query`, `query.port`):
//! server lists and monitoring tools use it to read the MOTD, the map and who is online.
//!
//! A request is `FE FD type session(4)`. Type 9 asks for a challenge token, which the server
//! sends back as decimal text. Type 0 with that token returns the basic stat, or the full
//! stat when four more bytes follow the token.

use crate::game::GameHandle;
use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// What a query reports besides the players.
pub struct Info {
    pub motd: String,
    pub world: String,
    pub max_players: usize,
    /// The Java game port and the address in the reply.
    pub port: u16,
    pub host_ip: String,
}

/// Tokens remembered at once.
const MAX_CHALLENGES: usize = 16384;

struct Challenge {
    token: i32,
    session: [u8; 4],
}

/// Vanilla keeps one full reply for 5 seconds and only swaps the session id in.
struct Cached {
    made: Instant,
    data: Vec<u8>,
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

/// The reply to a handshake: type 9, the session id, the token as decimal text.
fn challenge_reply(session: [u8; 4], token: i32) -> Vec<u8> {
    let mut out = vec![9];
    out.extend_from_slice(String::from_utf8_lossy(&session).as_bytes());
    put_str(&mut out, &token.to_string());
    out
}

fn basic_stat(info: &Info, session: [u8; 4], online: usize) -> Vec<u8> {
    let mut out = vec![0];
    out.extend_from_slice(&session);
    put_str(&mut out, &info.motd);
    put_str(&mut out, "SMP");
    put_str(&mut out, &info.world);
    put_str(&mut out, &online.to_string());
    put_str(&mut out, &info.max_players.to_string());
    out.extend_from_slice(&info.port.to_le_bytes());
    put_str(&mut out, &info.host_ip);
    out
}

fn full_stat(info: &Info, session: [u8; 4], online: usize, players: &[String]) -> Vec<u8> {
    let mut out = vec![0];
    out.extend_from_slice(&session);
    put_str(&mut out, "splitnum");
    out.extend_from_slice(&[128, 0]);
    for (key, value) in [
        ("hostname", info.motd.as_str()),
        ("gametype", "SMP"),
        ("game_id", "MINECRAFT"),
        ("version", crate::java::VERSION_NAME),
        ("plugins", ""),
        ("map", info.world.as_str()),
        ("numplayers", &online.to_string()),
        ("maxplayers", &info.max_players.to_string()),
        ("hostport", &info.port.to_string()),
        ("hostip", info.host_ip.as_str()),
    ] {
        put_str(&mut out, key);
        put_str(&mut out, value);
    }
    out.extend_from_slice(&[0, 1]);
    put_str(&mut out, "player_");
    out.push(0);
    for p in players {
        put_str(&mut out, p);
    }
    out.push(0);
    out
}

/// The token in a stat request: big-endian at offset 7, 0 when the packet is too short.
fn request_token(p: &[u8]) -> i32 {
    match p.get(7..11) {
        Some(b) => i32::from_be_bytes([b[0], b[1], b[2], b[3]]),
        None => 0,
    }
}

/// The address vanilla reports as `hostip` when no server address is set: this machine's
/// own. Nothing is sent: connecting a UDP socket only picks the outgoing interface.
fn local_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.0.2.1:9")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "0.0.0.0".into())
}

pub async fn listen(java_bind: &str, query_port: i64, mut info: Info, game: GameHandle) -> io::Result<()> {
    if !(1..=65535).contains(&query_port) {
        log::warn!("Invalid query port {query_port} found in flint.toml (queries disabled)");
        return Ok(());
    }
    let ip = crate::upgrade::resolve(java_bind).await.map(|a| a.ip()).unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    info.host_ip = if ip.is_unspecified() { local_ip() } else { ip.to_string() };
    // Through the live-update helpers: the next process inherits the socket.
    let sock = match crate::upgrade::udp_socket("query", &SocketAddr::new(ip, query_port as u16).to_string()).await {
        Ok(s) => s,
        Err(e) => {
            log::warn!("Unable to initialise query system on {ip}:{query_port}: {e}");
            return Err(e);
        }
    };
    log::info!("Query running on {ip}:{query_port}");
    tokio::spawn(async move {
        let mut challenges: HashMap<SocketAddr, Challenge> = HashMap::new();
        let mut cached: Option<Cached> = None;
        let mut last_prune = Instant::now();
        let mut buf = [0u8; 1460];
        let mut gate = crate::upgrade::gate();
        loop {
            // During a live update queries wait in the socket; afterwards the next process
            // answers them.
            if !crate::upgrade::accepting(&mut gate).await {
                return;
            }
            let got = tokio::select! {
                _ = gate.changed() => continue,
                got = tokio::time::timeout(Duration::from_millis(500), sock.recv_from(&mut buf)) => got,
            };
            // Every 30 seconds the tokens handed out before then stop working.
            if last_prune.elapsed() >= Duration::from_secs(30) {
                last_prune = Instant::now();
                challenges.clear();
            }
            let Ok(Ok((len, from))) = got else { continue };
            let p = &buf[..len];
            if len < 3 || p[0] != 0xfe || p[1] != 0xfd {
                continue;
            }
            let reply = match p[2] {
                9 => {
                    // Whoever asks from ever new addresses pushes the others' tokens out, not
                    // the memory.
                    if challenges.len() >= MAX_CHALLENGES && !challenges.contains_key(&from) {
                        challenges.clear();
                    }
                    // Bytes past the end of a short packet read as whatever the buffer holds
                    // in vanilla; zeros here.
                    let mut session = [0u8; 4];
                    for (i, b) in session.iter_mut().enumerate() {
                        *b = p.get(3 + i).copied().unwrap_or(0);
                    }
                    let token = fastrand::i32(0..16777216);
                    challenges.insert(from, Challenge { token, session });
                    challenge_reply(session, token)
                }
                0 => {
                    let Some(c) = challenges.get(&from).filter(|c| c.token == request_token(p)) else { continue };
                    if len == 15 {
                        match &mut cached {
                            Some(k) if k.made.elapsed() < Duration::from_secs(5) => {
                                k.data[1..5].copy_from_slice(&c.session);
                                k.data.clone()
                            }
                            _ => {
                                let data = full_stat(&info, c.session, game.online(), &game.player_names());
                                cached = Some(Cached { made: Instant::now(), data: data.clone() });
                                data
                            }
                        }
                    } else {
                        basic_stat(&info, c.session, game.online())
                    }
                }
                _ => continue,
            };
            let _ = sock.send_to(&reply, from).await;
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> Info {
        Info { motd: "A Minecraft Server".into(), world: "world".into(), max_players: 20, port: 25565, host_ip: "127.0.0.1".into() }
    }

    #[test]
    fn replies_have_vanilla_layout() {
        assert_eq!(challenge_reply(*b"\x00\x00\x00\x01", 9513307), b"\x09\x00\x00\x00\x019513307\0");
        let basic = basic_stat(&info(), [0, 0, 0, 1], 2);
        assert_eq!(basic, b"\x00\x00\x00\x00\x01A Minecraft Server\0SMP\0world\x002\x0020\0\xdd\x63127.0.0.1\0");
        let full = full_stat(&info(), [0, 0, 0, 1], 2, &["Alex".into(), "Steve".into()]);
        assert!(full.starts_with(b"\x00\x00\x00\x00\x01splitnum\0\x80\0hostname\0A Minecraft Server\0gametype\0SMP\0game_id\0MINECRAFT\0version\0"));
        assert!(full.ends_with(b"hostport\x0025565\0hostip\x00127.0.0.1\0\0\x01player_\0\0Alex\0Steve\0\0"));
    }

    #[test]
    fn short_requests_carry_no_token() {
        assert_eq!(request_token(b"\xfe\xfd\x00\x00\x00\x00\x01\x00\x91\x29\x5b"), 9513307);
        assert_eq!(request_token(b"\xfe\xfd\x00\x00\x00\x00\x01"), 0);
    }
}
