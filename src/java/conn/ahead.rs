//! Joining without waiting for answers that are known.
//!
//! Vanilla's server says a few words, waits for the client to say "understood", and goes on:
//! after the login, after naming its data packs, after the configuration. Each time a player
//! far away waits for a trip there and back, five or seven in all before the first land.
//!
//! A client does not need that. It reads one packet after the other, and between two states it
//! leaves what came early in a queue (netty's `FlowControlHandler`, which Mojang put there for
//! this) until it is ready for the next state. So here everything that does not depend on an
//! answer goes out at once: the end of the login, the registries, the end of the configuration;
//! and when the client's settings are here, or known from an earlier visit, the world too. The
//! answers are heard as they come, and are the same as ever.
//!
//! What has to wait still does: a resource pack or a code of conduct until the player has
//! answered, the companion mod until it has said what it can do, and encryption, which changes how the
//! line itself is read.
//!
//! Whoever is not the game itself (a proxy in between, a bot) may not take words that come
//! early. An address whose connection ends before it has answered everything is asked
//! step by step from then on. So is everybody behind Velocity: it holds the world back until the
//! game is ready, but not the kinds of packets that the configuration has too, and those then
//! reach the game before the world does.

use super::*;
use crate::java::conn::farewell::Listens;
use std::net::IpAddr;
use std::time::Instant;

/// How long a client may take to answer everything (vanilla: two keep-alives of 15 seconds).
pub(super) const PATIENCE: Duration = Duration::from_secs(30);

/// What a player's game said about itself when they were here last.
#[derive(Clone)]
pub(super) struct Visit {
    /// The body of its `client_information`.
    pub settings: Box<[u8]>,
    pub brand: Box<str>,
}

impl Visit {
    /// None: longer than any game's settings are.
    pub fn new(settings: &[u8], brand: &str) -> Option<Self> {
        (settings.len() <= 64).then(|| Self { settings: settings.into(), brand: brand.into() })
    }
}

/// Who takes words ahead of time.
pub(super) type Ahead = crate::net::ahead::Ahead<Visit>;

/// The client has the same game data as the server (`select_known_packs`).
pub(super) fn has_core(data: &[u8]) -> io::Result<()> {
    let mut r = Reader::new(data);
    for _ in 0..r.var()?.min(64) {
        let (ns, id, ver) = (r.str(256)?, r.str(256)?, r.str(256)?);
        if ns == "minecraft" && id == "core" && ver == crate::java::VERSION_NAME {
            return Ok(());
        }
    }
    Err(farewell::with("Your client does not share the vanilla data pack".into()))
}

/// The game's name for itself, from a `custom_payload`.
pub(super) fn brand(data: &[u8]) -> io::Result<Option<String>> {
    let mut r = Reader::new(data);
    if !r.str(256).is_ok_and(|channel| channel == "minecraft:brand") {
        return Ok(None);
    }
    Ok(Some(r.str(256)?.chars().filter(|c| !c.is_control() && *c != '§').take(40).collect()))
}

impl Conn {
    /// In which state the client speaks: the one it is told things in, or one before.
    pub(super) fn heard(&self) -> Stage {
        self.hears.map_or(self.stage, Stage::Between)
    }

    /// The first part of what waits to be sent, until the client answers that it is logged in: how
    /// far away it is shows only in when that comes, not in when all is on its way. Returns how
    /// much is sent.
    pub(super) async fn write_until_answered(&mut self) -> io::Result<usize> {
        use tokio::io::Interest;
        let mut sent = 0;
        while sent < self.wr.out.len() && self.hears == Some(Listens::Login) && self.trip.is_none() {
            let Sock::Tcp(s) = &self.sock else { break };
            let ready = s.ready(Interest::READABLE | Interest::WRITABLE).await?;
            if ready.is_readable() {
                let start = self.rd.buf.len();
                match s.try_read_buf(&mut self.rd.buf) {
                    Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed")),
                    Ok(_) => {
                        self.rd.decrypt_from(start);
                        self.trip = Some(self.told.elapsed());
                        self.behind = true;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e),
                }
            }
            if ready.is_writable() {
                match s.try_write(&self.wr.out[sent..]) {
                    Ok(n) => sent += n,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(sent)
    }

    /// The client says that it knows it is logged in: what follows from it is compressed and
    /// may be longer, and how far away it is is known. (Answered at once and with nothing before
    /// it on the way.)
    pub(super) fn login_acknowledged(&mut self) {
        self.trip.get_or_insert(self.told.elapsed());
        // (Before 26.4 it compresses since the server spoke of it.)
        if self.wr.compression() && !self.rd.compression() {
            self.rd.enable_compression();
        }
        self.rd.logged_in();
    }
}

impl Play {
    /// The client's word from before it plays.
    pub(super) fn answers_late(&mut self, id: i32, data: &[u8]) -> io::Result<()> {
        if self.c.hears == Some(Listens::Login) {
            expect_login(id, data, sb::LOGIN_ACKNOWLEDGED)?;
            self.c.login_acknowledged();
            self.c.hears = Some(Listens::Configuration);
            self.took_trip();
            return Ok(());
        }
        match id {
            sb::CFG_FINISH => {
                self.c.hears = None;
                if let Some(mut a) = self.arriving.take() {
                    a.well = true;
                }
                self.game.send(ToGame::Arriving { id: self.id, on: false });
                Ok(())
            }
            sb::CFG_SELECT_KNOWN_PACKS => has_core(data),
            sb::CFG_CLIENT_INFORMATION => {
                if let Some((a, visit)) = self.arriving.as_ref().zip(Visit::new(data, &self.brand)) {
                    a.ahead.remember(self.uuid, visit);
                }
                self.handle(sb::CLIENT_INFORMATION, data)
            }
            sb::CFG_CUSTOM_PAYLOAD => {
                if let Some(brand) = brand(data)?.filter(|b| *b != self.brand) {
                    self.brand = brand;
                    self.game.send(ToGame::PlaysOn { uuid: self.uuid, game: played_on(&self.c, self.brand.clone()) });
                }
                Ok(())
            }
            sb::CFG_COOKIE_RESPONSE => Err(farewell::unasked()),
            _ if self.c.heard().packet(id).is_none() => Err(farewell::unknown_packet(id)),
            _ => Ok(()),
        }
    }

    /// The tuner hears how far away the player is.
    pub(super) fn took_trip(&mut self) {
        // (1.20.1 says nothing at the end of the login.)
        if let Some(trip) = self.c.trip.take().filter(|_| self.c.protocol() >= crate::java::older::V1_20_2) {
            self.tune.tuner.empty_trip(trip);
        }
    }
}

/// What holds a player's place among those who are logging in until their client has answered
/// everything.
pub(super) struct Arriving {
    pub since: Instant,
    ahead: Arc<Ahead>,
    from: IpAddr,
    well: bool,
    /// (A live update waits for them.)
    _guard: crate::upgrade::LoginGuard,
}

impl Arriving {
    pub fn new(ahead: Arc<Ahead>, from: IpAddr, guard: crate::upgrade::LoginGuard) -> Self {
        Self { since: Instant::now(), ahead, from, well: false, _guard: guard }
    }
}

impl Drop for Arriving {
    fn drop(&mut self) {
        self.ahead.went(self.from, self.well);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_game_said_is_remembered() {
        let a = Ahead::new(true);
        let who = Uuid::from_u128(5);
        assert!(a.visit(who).is_none());
        a.remember(who, Visit::new(&[1, 2, 3], "vanilla").unwrap());
        assert!(Visit::new(&[0; 65], "vanilla").is_none());
        assert_eq!(a.visit(who).map(|v| (v.settings.to_vec(), v.brand.to_string())), Some((vec![1, 2, 3], "vanilla".into())));
    }
}
