//! Bedrock Edition (RakNet/UDP) front end: 1.26.70, protocol 2259.
//!
//! One UDP socket, one receive task that answers offline pings directly and routes
//! datagrams of established sessions to their own task through a bounded channel.

pub mod auth;
mod conn;
mod item;
mod mobs;
mod packets;
mod raknet;
mod recipes;
mod skin;

pub(crate) use item::disk_nbt as item_disk_nbt;

use crate::config::Config;
use crate::game::GameHandle;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

pub const PROTOCOL: i32 = 2259;
pub const VERSION_NAME: &str = "1.26.70";

pub type Sessions = Arc<Mutex<HashMap<SocketAddr, mpsc::Sender<Vec<u8>>>>>;

pub async fn listen(cfg: Arc<Config>, game: GameHandle) -> std::io::Result<SocketAddr> {
    let sock = Arc::new(UdpSocket::bind(&cfg.bedrock.bind).await?);
    let addr = sock.local_addr()?;
    let guid: u64 = fastrand::u64(..);
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let shared = Arc::new(conn::Shared::new(&cfg));
    if let Some(keys) = shared.oidc.clone() {
        // Load Xbox Live signing keys in the background so the first login is quick.
        tokio::task::spawn_blocking(move || keys.ensure(None));
    }
    tokio::spawn(async move {
        let mut buf = vec![0u8; 2048];
        loop {
            let (n, peer) = match sock.recv_from(&mut buf).await {
                Ok(v) => v,
                Err(e) => {
                    // Windows reports ICMP "port unreachable" as a recv error (WSAECONNRESET).
                    log::trace!("udp recv: {e}");
                    continue;
                }
            };
            let data = &buf[..n];
            if n == 0 {
                continue;
            }
            // Established session?
            if data[0] & 0x80 != 0 {
                let tx = sessions.lock().get(&peer).cloned();
                if let Some(tx) = tx {
                    // Drop on overload rather than buffer without bound; RakNet resends.
                    let _ = tx.try_send(data.to_vec());
                    continue;
                }
            }
            let motd = || {
                format!(
                    "MCPE;{};{};{};{};{};{};Flint;Creative;1;{};{};0;",
                    cfg.motd.replace(';', ""),
                    PROTOCOL,
                    VERSION_NAME,
                    game.online(),
                    cfg.max_players,
                    guid,
                    addr.port(),
                    addr.port()
                )
            };
            if let Some((reply, mtu)) = raknet::offline(data, &peer, guid, motd) {
                let _ = sock.send_to(&reply, peer).await;
                if let Some(mtu) = mtu {
                    let mut map = sessions.lock();
                    if map.contains_key(&peer) {
                        continue;
                    }
                    let (tx, rx) = mpsc::channel(1024);
                    map.insert(peer, tx);
                    drop(map);
                    let (sock, cfg, game, shared, sessions) = (sock.clone(), cfg.clone(), game.clone(), shared.clone(), sessions.clone());
                    tokio::spawn(async move {
                        let session = raknet::Session::new(peer, mtu);
                        if let Err(e) = conn::run(sock, rx, session, cfg, game, shared).await {
                            log::debug!("bedrock {peer}: {e}");
                        }
                        sessions.lock().remove(&peer);
                    });
                }
            }
        }
    });
    Ok(addr)
}
