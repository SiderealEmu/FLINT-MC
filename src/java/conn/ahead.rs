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
//! step by step from then on.

use super::*;
use crate::java::conn::farewell::Listens;
use std::net::IpAddr;
use std::time::Instant;

/// How many addresses and players are remembered.
const REMEMBERED: usize = 4096;
/// How long a client may take to answer everything (vanilla: two keep-alives of 15 seconds).
pub(super) const PATIENCE: Duration = Duration::from_secs(30);

/// What a player's game said about itself when they were here last.
#[derive(Clone)]
pub(super) struct Visit {
    /// The body of its `client_information`.
    pub settings: Box<[u8]>,
    pub brand: Box<str>,
}

/// Who takes words ahead of time.
pub(super) struct Ahead {
    on: bool,
    /// Addresses, and whether a connection from there ever answered everything.
    from: parking_lot::Mutex<HashMap<IpAddr, bool>>,
    visits: parking_lot::Mutex<HashMap<Uuid, Visit>>,
}

fn put<K: std::hash::Hash + Eq, V>(m: &mut HashMap<K, V>, k: K, v: V) {
    if m.len() >= REMEMBERED && !m.contains_key(&k) {
        m.clear();
    }
    m.insert(k, v);
}

impl Ahead {
    pub fn new(cfg: &Config) -> Self {
        Self { on: cfg.java.quick_join, from: Default::default(), visits: Default::default() }
    }

    pub fn takes(&self, from: IpAddr) -> bool {
        self.on && self.from.lock().get(&from) != Some(&false)
    }

    /// A connection that was told ahead of time has answered everything, or ended before it had.
    pub fn went(&self, from: IpAddr, well: bool) {
        let mut all = self.from.lock();
        if well || !all.contains_key(&from) {
            put(&mut all, from, well);
        }
    }

    pub fn visit(&self, who: Uuid) -> Option<Visit> {
        self.visits.lock().get(&who).cloned()
    }

    pub fn remember(&self, who: Uuid, settings: &[u8], brand: &str) {
        if self.on && settings.len() <= 64 {
            put(&mut self.visits.lock(), who, Visit { settings: settings.into(), brand: brand.into() });
        }
    }
}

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
                if let Some(a) = &self.arriving {
                    a.ahead.remember(self.uuid, data, &self.brand);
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

    /// An address is asked step by step once a connection from there ended early, unless others
    /// from there took it well.
    #[test]
    fn who_is_told_ahead_of_time() {
        let mut cfg = Config::default();
        let a = Ahead::new(&cfg);
        let [x, y]: [IpAddr; 2] = [[10, 0, 0, 1].into(), [10, 0, 0, 2].into()];
        assert!(a.takes(x));
        a.went(x, false);
        a.went(y, true);
        a.went(y, false);
        assert!(!a.takes(x) && a.takes(y));
        a.went(x, true);
        assert!(a.takes(x));
        let who = Uuid::from_u128(5);
        assert!(a.visit(who).is_none());
        a.remember(who, &[1, 2, 3], "vanilla");
        assert_eq!(a.visit(who).map(|v| (v.settings.to_vec(), v.brand.to_string())), Some((vec![1, 2, 3], "vanilla".into())));
        cfg.java.quick_join = false;
        assert!(!Ahead::new(&cfg).takes(y));
    }
}
