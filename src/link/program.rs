//! How doors and machines find each other: a server that lets doors in (`[link]` in its settings), and
//! `flint --door <address>`, a program that is nothing but a door.

use super::frames::{Side, pipe, shake};
use super::words::Home;
use super::{door, machine};
use crate::config::Config;
use crate::world::mirror::Packs;
use sha2::{Digest, Sha256};
use std::io::{Error, ErrorKind, Result};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

/// For so long a door looks for its machine.
const LOOKS: Duration = Duration::from_secs(60);

/// What both ends have to have in common: the program, and what the game is made of.
fn build() -> String {
    let mut h = Sha256::new();
    let r = crate::data::blocks::registry();
    r.blocks.iter().for_each(|b| h.update(format!("{} {}\n", b.name, b.base)));
    crate::data::items::ITEMS.iter().for_each(|i| h.update(format!("{}\n", i.name)));
    h.update(crate::data::start_files::fingerprint().to_le_bytes());
    let all: String = h.finalize()[..6].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}, with the content {all}", crate::version())
}

/// Lets doors in, from now on.
pub async fn listen(cfg: &Config, game: crate::game::GameHandle) -> Result<SocketAddr> {
    let secret: Arc<str> = cfg.link.secret.as_str().into();
    if secret.is_empty() {
        return Err(Error::new(ErrorKind::InvalidInput, "[link] has no secret: doors have to prove that they know it"));
    }
    let listener = crate::upgrade::tcp_listener("link", &cfg.link.bind).await?;
    let addr = listener.local_addr()?;
    let (build, home) = (build(), Arc::new(Home::of(cfg)?));
    tokio::spawn(async move {
        let mut gate = crate::upgrade::gate();
        loop {
            if !crate::upgrade::accepting(&mut gate).await {
                return;
            }
            let accepted = tokio::select! {
                r = listener.accept() => r,
                _ = gate.changed() => continue,
            };
            let Ok((mut sock, peer)) = accepted else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            crate::net::lively(&sock);
            let (secret, build, game, home) = (secret.clone(), build.clone(), game.clone(), home.clone());
            tokio::spawn(async move {
                let opened = match shake(&mut sock, Side::Machine, &secret, &build).await {
                    Ok(()) => machine::serve(pipe(sock), game, &home, peer.to_string()),
                    Err(e) => Err(e),
                };
                if let Err(e) = opened {
                    log::warn!("{peer} wanted to be a door of this world: {e}");
                }
            });
        }
    });
    Ok(addr)
}

async fn find(address: &str) -> Result<TcpStream> {
    let begun = Instant::now();
    loop {
        match TcpStream::connect(address).await {
            Ok(s) => return Ok(s),
            Err(e) if begun.elapsed() >= LOOKS => return Err(e),
            Err(e) => log::debug!("{address}: {e}"),
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Runs a door to the world at `address` until somebody stops it or the world is gone.
pub async fn run(mut cfg: Config, address: &str) -> i32 {
    let started = Instant::now();
    if cfg.bedrock.enabled {
        crate::bedrock::warm(&cfg, true);
    }
    crate::looks::prepare(&cfg, true);
    log::info!("Looking for the world at {address}");
    let packs = Packs { compression_level: cfg.compression_level, java_threshold: cfg.java.compression_threshold };
    let opened = async {
        let mut sock = find(address).await?;
        crate::net::lively(&sock);
        shake(&mut sock, Side::Door, &cfg.link.secret, &build()).await?;
        door::open(pipe(sock), packs, Home::settle).await
    };
    let (game, home) = match opened.await {
        Ok(o) => o,
        Err(e) => {
            log::error!("There is no way to the world at {address}: {e}");
            return 1;
        }
    };
    cfg.hardcore = home.hardcore;
    // (What land looks like from afar only the machine could say, and it does not yet.)
    cfg.far_terrain.enabled = false;
    let cfg = Arc::new(cfg);
    let mut open = 0;
    if cfg.java.enabled {
        match crate::java::listen(cfg.clone(), game.clone()).await {
            Ok(addr) => {
                log::info!("Java Edition listening on {addr} (protocol {})", crate::java::PROTOCOL);
                open += 1;
            }
            Err(e) => log::error!("Java Edition players cannot join: {}", crate::upgrade::no_port(&cfg.java.bind, "TCP", "[java]", &e)),
        }
    }
    if cfg.bedrock.enabled {
        match crate::bedrock::listen(cfg.clone(), game.clone()).await {
            Ok(addr) => {
                log::info!("Bedrock Edition listening on {addr} (protocol {})", crate::bedrock::PROTOCOL);
                open += 1;
            }
            Err(e) => log::error!("Bedrock Edition players cannot join: {}", crate::upgrade::no_port(&cfg.bedrock.bind, "UDP", "[bedrock]", &e)),
        }
    }
    if open == 0 {
        return 1;
    }
    log::info!("The door is open ({:.1} ms)", started.elapsed().as_secs_f64() * 1000.0);
    let desk = game.desk().expect("it is a door's").clone();
    let code = tokio::select! {
        by = stopped() => {
            log::info!("The door closes (told to by {by})");
            0
        }
        _ = desk.gone.notified() => {
            log::error!("The world at {address} is gone, and the door closes");
            1
        }
    };
    desk.shut();
    crate::upgrade::until_all_left().await;
    code
}

/// Somebody wants the program to end.
async fn stopped() -> &'static str {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            return tokio::select! {
                _ = tokio::signal::ctrl_c() => "Ctrl+C",
                _ = term.recv() => "a terminate signal",
            };
        }
    }
    let _ = tokio::signal::ctrl_c().await;
    "Ctrl+C"
}
