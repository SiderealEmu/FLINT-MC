//! How doors and machines find each other: a server that lets doors in (`[link]` in its settings), and
//! `flint --door <address>`, a program that is nothing but a door.

use super::door::{Line, Sign};
use super::machines::Machines;
use super::frames::{Pipe, Side, pipe, shake};
use super::words::Home;
use super::machine;
use crate::config::Config;
use crate::world::mirror::Packs;
use sha2::{Digest, Sha256};
use std::io::{Error, ErrorKind, Result};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

/// For so long players wait for a server that is gone. (Games give up half a minute after they heard the last.)
pub const HOLDS: Duration = Duration::from_secs(20);
/// How often a door looks for it meanwhile, and later.
const SOON: Duration = Duration::from_millis(50);
const LATER: Duration = Duration::from_secs(1);
/// So long a machine has to say whether it leads.
const ANSWERS: Duration = Duration::from_secs(3);
/// So long players who were told to leave have for it.
const FAREWELL: Duration = Duration::from_millis(50);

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
/// `seat`: also other machines. `helps`: this one runs a part of a world that is somewhere else.
pub async fn listen(cfg: &Config, game: crate::game::GameHandle, seat: Option<Arc<crate::cluster::lead::Lead>>, helps: bool) -> Result<SocketAddr> {
    let secret: Arc<str> = cfg.link.secret.as_str().into();
    if secret.is_empty() {
        return Err(Error::new(ErrorKind::InvalidInput, "[link] has no secret: doors have to prove that they know it"));
    }
    let listener = crate::upgrade::tcp_listener("link", &cfg.link.bind).await?;
    let addr = listener.local_addr()?;
    let mut home = Home::of(cfg)?;
    home.leads = !helps;
    let (build, home) = (build(), Arc::new(home));
    if let Some(s) = &seat {
        // (Players who are connected to this machine may have to go to others, too.)
        Machines::begin(&game, Arc::new(cfg.clone()), (*home).clone(), None);
        s.leads(game.machines.clone());
    }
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
            let (secret, build, game, home, seat) = (secret.clone(), build.clone(), game.clone(), home.clone(), seat.clone());
            tokio::spawn(async move {
                let opened = match shake(&mut sock, Side::Machine, &secret, &build).await {
                    Ok(Side::Helper) => match &seat {
                        Some(s) => s.serve(pipe(sock), peer.to_string(), Some(peer.ip())),
                        None => Err(Error::other("this world does not let other machines join ([link] machines)")),
                    },
                    Ok(_) => machine::serve(pipe(sock), game, &home, peer.to_string()),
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

/// The world at this address, for a door to it or for a machine that helps with it.
async fn call(address: &str, secret: &str, side: Side) -> Result<Pipe> {
    let mut sock = TcpStream::connect(address).await?;
    crate::net::lively(&sock);
    shake(&mut sock, side, secret, &build()).await?;
    Ok(pipe(sock))
}

/// Whether it is worth calling again: nobody is there, or whoever is has no time yet.
fn away(e: &Error) -> bool {
    !matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::PermissionDenied | ErrorKind::ConnectionAborted)
}

/// Calls until somebody answers. An error: this door is not for that world.
pub async fn find(address: &str, secret: &str, side: Side) -> Result<Pipe> {
    let (begun, mut hung_up) = (Instant::now(), 0);
    loop {
        match call(address, secret, side).await {
            // (Once may be a server that has just gone. Again and again it is the secret.)
            Err(e) if e.kind() == ErrorKind::ConnectionAborted && hung_up < 5 => hung_up += 1,
            Err(e) if away(&e) => log::debug!("{address}: {e}"),
            r => return r,
        }
        tokio::time::sleep(if begun.elapsed() < HOLDS { SOON } else { LATER }).await;
    }
}

/// Whether whoever is at this address has the world (and does not only help with it). None: nobody says.
pub async fn leads(address: &str, secret: &str) -> Option<bool> {
    let ask = async { super::door::leads(call(address, secret, Side::Door).await?).await };
    tokio::time::timeout(ANSWERS, ask).await.ok()?.ok()
}

/// Runs a door to the world at `address` until somebody stops it.
pub async fn run(mut cfg: Config, address: &str) -> i32 {
    let started = Instant::now();
    if cfg.bedrock.enabled {
        crate::bedrock::warm(&cfg, true);
    }
    crate::looks::prepare(&cfg, true);
    log::info!("Looking for the world at {address}");
    let packs = Packs { compression_level: cfg.compression_level, java_threshold: cfg.java.compression_threshold };
    let opened = async { Line::open(find(address, &cfg.link.secret, Side::Door).await?, packs, Default::default(), Home::settle).await };
    let mut line = match tokio::select! { o = opened => o, _ = stopped() => return 0 } {
        Ok(o) => o,
        Err(e) => {
            log::error!("There is no way to the world at {address}: {e}");
            return 1;
        }
    };
    let game = line.game.clone();
    cfg.hardcore = line.home.hardcore;
    // (What land looks like from afar only the machine could say, and it does not yet.)
    cfg.far_terrain.enabled = false;
    let cfg = Arc::new(cfg);
    // (Should the world run on several machines.)
    let beside = tokio::net::lookup_host(address).await.ok().and_then(|mut all| all.next()).map(|a| a.ip());
    Machines::begin(&game, cfg.clone(), line.home.clone(), beside);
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
    let code = tokio::select! {
        by = stopped() => {
            log::info!("The door closes (told to by {by})");
            0
        }
        e = stay(&mut line, &cfg, address) => {
            log::error!("There is no way to the world at {address} any more, and the door closes: {e}");
            1
        }
    };
    line.shut();
    crate::upgrade::until_all_left().await;
    code
}

/// Has the line lead to the world again, wherever that is now: where it was, or at the one that stood in for that
/// machine.
async fn back(line: &mut Line, address: &mut String, twin: Option<String>, secret: &str) -> Result<()> {
    let machines = line.game.machines.clone();
    loop {
        let (at, pipe) = {
            let there = find(address, secret, Side::Door);
            let other = async {
                match &twin {
                    Some(t) => find(t, secret, Side::Door).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                p = there => (address.clone(), p?),
                p = other => (twin.clone().unwrap_or_default(), p?),
            }
        };
        match line.again(pipe).await {
            // (It has not taken over yet.)
            Err(e) if e.kind() == ErrorKind::WouldBlock || at != *address && away(&e) => tokio::time::sleep(SOON).await,
            Err(e) => return Err(e),
            Ok(()) => {
                if at != *address {
                    log::info!("The world goes on at {at}");
                    *address = at;
                }
                machines.leadless(false);
                return Ok(());
            }
        }
    }
}

/// Keeps the door and its players while the server behind it comes and goes, until another has come that
/// this door cannot lead to.
async fn stay(line: &mut Line, cfg: &Arc<Config>, address: &str) -> Error {
    let mut address = address.to_string();
    use crate::upgrade::{go_on, stand_still};
    let (mut parked, mut frozen) = (None, None);
    loop {
        match line.signs.recv().await {
            Some(Sign::Pause) => {
                parked = Some(stand_still().await);
                line.parked();
            }
            Some(Sign::Frozen(all)) => frozen = Some(all),
            Some(Sign::Machines(all)) => line.game.machines.know(all),
            Some(Sign::Moved(all, to)) => line.game.machines.moved(all, to),
            Some(Sign::GoOn) => go_on(parked.take().unwrap_or_default(), Some(&frozen.take().unwrap_or_default()), cfg, &line.game),
            Some(Sign::Gone(players)) => {
                let since = Instant::now();
                let mut all = match parked.take() {
                    Some(all) => all,
                    None => {
                        // (Whoever was told to leave does.)
                        tokio::time::sleep(FAREWELL).await;
                        stand_still().await
                    }
                };
                drop(players);
                let machines = line.game.machines.clone();
                let twin = machines.twin().map(|t| t.to_string());
                machines.leadless(true);
                let n = all.len();
                log::info!("The server behind the door is gone: {n} player(s) wait for it to come back");
                let (secret, game) = (cfg.link.secret.clone(), line.game.clone());
                let back = {
                    let found = back(line, &mut address, twin, &secret);
                    tokio::pin!(found);
                    match tokio::time::timeout(HOLDS, &mut found).await {
                        Ok(f) => f,
                        Err(_) => {
                            // Their games would not wait for longer.
                            log::warn!("The server behind the door has not come back: its {n} player(s) are sent home");
                            go_on(std::mem::take(&mut all), None, cfg, &game);
                            found.await
                        }
                    }
                };
                if let Err(e) = back {
                    go_on(all, None, cfg, &line.game);
                    return e;
                }
                log::info!("The server behind the door is back after {:.0} ms: {} player(s) go on", since.elapsed().as_secs_f64() * 1000.0, all.len());
                go_on(all, frozen.take().as_ref(), cfg, &line.game);
            }
            None => return ErrorKind::BrokenPipe.into(),
        }
    }
}

/// The number the first entity of a server with doors gets when it starts: players who wait behind them
/// have some from before. `machine`: which one of several it is, for players take their numbers along.
pub fn first_entity_id(cfg: &Config, machine: Option<u32>) -> i32 {
    if cfg.link.bind.is_empty() && machine.is_none() {
        return 0;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Some(m) = machine {
        return ((m & 0x1f) as i32) << 26 | ((now & 0x3ff) as i32) << 16;
    }
    // (Apart by 65536 for each second between two starts, and the same again after four and a half hours.)
    ((now & 0x3fff) as i32) << 16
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
