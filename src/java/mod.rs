//! Java Edition (TCP) front end: 26.4.1, protocol 779.

pub mod auth;
mod cfb8;
mod codec;
mod conn;
mod http;
mod keys;
mod lan;
pub(crate) mod mobs;
pub(crate) mod older;
pub mod packets;
mod seal;
pub(crate) mod sections;
mod services;
pub mod signed;

use crate::config::Config;
use crate::game::GameHandle;
use crate::net::door::Door;
use std::net::SocketAddr;
use std::sync::Arc;

pub const PROTOCOL: i32 = 779;
pub const VERSION_NAME: &str = "26.4.1";
/// The resource pack format 26.4.1 reads (`pack_version.resource_major` in the game's
/// version.json): what the packs Flint builds for plugin items declare.
pub const RESOURCE_PACK_FORMAT: u32 = 104;

/// Connections that are not in the game (yet): from one address (a proxy brings everybody
/// from its own), and in all.
const DOOR_EACH: usize = 256;
const DOOR_ALL: usize = 4096;

pub use conn::{Parked, resume_relayed, told_mods};

pub async fn listen(cfg: Arc<Config>, game: GameHandle) -> std::io::Result<SocketAddr> {
    let listener = crate::upgrade::tcp_listener("java", &cfg.java.bind).await?;
    let addr = listener.local_addr()?;
    services::start(&cfg);
    // A Windows listener on "::" takes IPv6 alone, and the LAN list is an IPv4 one. Clients
    // that come from it bring no connection id.
    let v4 = addr.is_ipv4() || !socket2::SockRef::from(&listener).only_v6().unwrap_or(true);
    if cfg.java.lan_visibility && v4 && cfg.allowed_connection_ids.trim().is_empty() {
        lan::start(addr, game.clone());
    }
    let shared = Arc::new(conn::Shared::new(&cfg));
    let door = Door::new(DOOR_EACH, DOOR_ALL);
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
                    let logging_in = crate::upgrade::login_with(Some(ticket));
                    let _ = sock.set_nodelay(true);
                    let (cfg, game, shared) = (cfg.clone(), game.clone(), shared.clone());
                    tokio::spawn(async move {
                        if let Err(e) = conn::handle(sock, peer, cfg, game, shared, logging_in).await {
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
