//! Java Edition (TCP) front end: 26.4.1, protocol 779.

pub mod auth;
mod cfb8;
mod codec;
pub(crate) mod conn;
pub(crate) mod http;
mod keys;
mod lan;
pub(crate) mod mobs;
pub(crate) mod older;
pub mod packets;
mod seal;
pub(crate) mod sections;
mod services;
pub mod signed;
pub mod stay;

use crate::config::Config;
use crate::game::GameHandle;
use crate::net::door::Door;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};

pub const PROTOCOL: i32 = 779;
pub const VERSION_NAME: &str = "26.4.1";
/// The resource pack format 26.4.1 reads (`pack_version.resource_major` in the game's
/// version.json): what the packs Flint builds for plugin items declare.
pub const RESOURCE_PACK_FORMAT: u32 = 104;

/// Connections that are not in the game (yet): from one address (a proxy brings everybody
/// from its own), and in all.
const DOOR_EACH: usize = 256;
const DOOR_ALL: usize = 4096;

pub use conn::{KEPT, Parked, resume_relayed, told_mods};

/// What all connections share, built once.
fn shared(cfg: &Config) -> Arc<conn::Shared> {
    static SHARED: OnceLock<Arc<conn::Shared>> = OnceLock::new();
    SHARED.get_or_init(|| Arc::new(conn::Shared::new(cfg))).clone()
}

pub async fn listen(cfg: Arc<Config>, game: GameHandle) -> std::io::Result<SocketAddr> {
    let listener = crate::upgrade::tcp_listener("java", &cfg.java.bind).await?;
    let addr = listener.local_addr()?;
    services::start(&cfg);
    // A Windows listener on "::" takes IPv6 alone, and the LAN list is an IPv4 one. Clients
    // that come from it bring no connection id, and behind a proxy they would be turned away.
    let v4 = addr.is_ipv4() || !socket2::SockRef::from(&listener).only_v6().unwrap_or(true);
    if cfg.java.lan_visibility && v4 && !cfg.proxy.velocity() && cfg.allowed_connection_ids.trim().is_empty() {
        lan::start(addr, game.clone());
    }
    let shared = shared(&cfg);
    // (Velocity brings a whole network's players from one address.)
    let door = Door::new(if cfg.proxy.velocity() { DOOR_ALL / 2 } else { DOOR_EACH }, DOOR_ALL);
    tokio::spawn(async move {
        let mut gate = crate::upgrade::gate();
        loop {
            // During a live update new connections wait; afterwards the listener is the
            // next process's.
            if !crate::upgrade::accepting(&mut gate).await {
                return;
            }
            let accepted = tokio::select! {
                r = listener.accept() => r,
                _ = gate.changed() => continue,
            };
            match accepted {
                Ok((sock, peer)) => {
                    // (Whoever holds that many open without playing is no player.)
                    let Some(ticket) = door.ticket(peer.ip()) else { continue };
                    crate::net::lively(&sock);
                    let (cfg, game, shared) = (cfg.clone(), game.clone(), shared.clone());
                    tokio::spawn(async move {
                        if let Err(e) = conn::handle(sock, peer, cfg, game, shared, ticket).await {
                            log::debug!("java {peer}: {e}");
                        }
                    });
                }
                Err(e) => {
                    log::warn!("accept failed: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        }
    });
    Ok(addr)
}
