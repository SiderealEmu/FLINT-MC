//! Players who are online while a live update brings other lists of items, blocks, creatures or
//! biomes (`upgrade::told`). A Bedrock game reads those only while it joins, and there is no way
//! back to that in a connection. But a server can send a game to another server, and that may be
//! the same one: the game leaves the world, shows its loading screen and logs in again by itself,
//! as it does for `/transfer`. So the new version sends these players to where they are.
//!
//! Where that is, the game says when it logs in: the address the player typed or picked
//! (`ServerAddress`). One from the same network that says nothing of use gets the address at which
//! this machine is reached from there. Whoever else says nothing is not sent anywhere: they would
//! not find back (`Who::Bedrock`, `returns`). Neither is a console with several players, whose
//! others would have to join again by hand.
//!
//! The game keeps their place meanwhile (game/sim/returning.rs).

use super::*;
use std::net::IpAddr;

/// How long it may take until they are back: leaving the world, new packs, a slow line.
const PATIENCE: Duration = Duration::from_secs(120);
/// How long the old connection stays open for a game to hear where to go. (Its new one may come
/// from the same port, and is not heard as long as the old one is there.)
const LINGER: Duration = Duration::from_secs(4);

/// The address and port that lead a player back here. `said`: what their game was told to
/// connect to, `port`: where this server listens.
pub(super) fn way_back(said: &str, peer: IpAddr, port: u16) -> Option<(String, u16)> {
    let known = || {
        let (host, port) = said.rsplit_once(':')?;
        let port: u16 = port.parse().ok().filter(|p| *p != 0)?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        // (A number alone is what games in the same network call each other.)
        let nameless = host.is_empty() || host.parse::<u128>().is_ok() || host.parse::<IpAddr>().is_ok_and(|a| a.is_unspecified());
        (!nameless && host.len() <= 255 && !host.contains(|c: char| c.is_control() || c.is_whitespace())).then(|| (host.to_string(), port))
    };
    let near = || {
        let ours = crate::bedrock::nethernet::lan::local_ip_towards(peer);
        (crate::net::tune::is_local(peer) && !ours.is_unspecified()).then(|| (ours.to_string(), port))
    };
    known().or_else(near)
}

fn own_port(cfg: &Config) -> u16 {
    cfg.bedrock.bind.rsplit_once(':').and_then(|(_, p)| p.parse().ok()).unwrap_or(19132)
}

impl Conn {
    /// (Whoever came through a proxy goes back to it: to this server itself they cannot go.)
    fn way_back(&self) -> Option<(String, u16)> {
        let near = if self.through_proxy() { IpAddr::from([0; 4]) } else { self.link.peer().ip() };
        way_back(&self.came_by, near, own_port(&self.cfg))
    }

    /// Whether the player finds back when they are sent out: a live update asks.
    pub(super) fn returns_turn(&mut self) {
        let alone = self.split.subs.iter().all(Option::is_none);
        if let Some(reg) = self.reg.as_ref().filter(|_| self.told_alone != Some(alone)) {
            self.told_alone = Some(alone);
            reg.returns(alone && self.cfg.upgrade.bedrock_rejoin && self.way_back().is_some());
        }
    }

    /// Send the player out and expect them back. (The connection is one that a live update brought
    /// here, and that the game knows nothing of.)
    pub(super) async fn send_out(mut self, mut rx: mpsc::Receiver<Datagram>) {
        self.game.send(ToGame::ExpectBack { uuid: self.uuid, name: self.name.clone(), patience: PATIENCE });
        if let Some((host, port)) = self.way_back() {
            log::info!("{}'s game joins again by itself (at {host}, port {port}): it cannot learn of what is new otherwise", self.name);
            self.transfer(&host, port);
            self.flush_batch();
            let _ = self.flush_net().await;
        }
        // The game leaves by itself.
        let left = async {
            while !self.link.closed() && rx.recv().await.is_some() {}
        };
        if tokio::time::timeout(LINGER, left).await.is_err() {
            self.disconnect_msg("The server was updated. Please join again.");
            self.flush_batch();
            let _ = self.flush_net().await;
        }
        self.link.unthrottle();
        self.link.disconnect();
        let _ = self.flush_net().await;
    }

    pub(super) fn transfer(&mut self, host: &str, port: u16) {
        self.send(TRANSFER, |b| {
            b.str(host);
            b.extend_from_slice(&port.to_le_bytes());
            // Its world is not loaded again (Mojang's server never says so), it joins no gathering,
            // and the screen on the way says what the game says by itself.
            b.extend_from_slice(&[0; 3]);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_sent_to_where_it_came_from() {
        let far: IpAddr = "203.0.113.9".parse().unwrap();
        let back = |said: &str| way_back(said, far, 19132).map(|(h, p)| format!("{h} {p}"));
        assert_eq!(back("play.example.org:19133").as_deref(), Some("play.example.org 19133"));
        assert_eq!(back("192.0.2.7:19132").as_deref(), Some("192.0.2.7 19132"));
        assert_eq!(back("[2001:db8::7]:19132").as_deref(), Some("2001:db8::7 19132"));
        // Nothing that leads back: no port, a number of the local network's, no address at all.
        for said in ["", "play.example.org", "play.example.org:0", "play.example.org:x", "12345678901234567890:19132", ":19132", "0.0.0.0:19132", "a b:19132", "a\n:19132"] {
            assert_eq!(back(said), None, "{said:?}");
        }
        // Somebody in the same network finds this machine all the same.
        let near = way_back("12345678901234567890", IpAddr::from([127, 0, 0, 1]), 19140).unwrap();
        assert_eq!(near, ("127.0.0.1".to_string(), 19140));
    }
}
