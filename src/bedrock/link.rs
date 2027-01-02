//! The transport under one Bedrock connection: RakNet (clients before 1.26.60) or NetherNet
//! (WebRTC). Both hand the connection whole game batches that start with RakNet's 0xFE byte
//! and take batches in the same form, so the game protocol code does not care which it is.

use super::nethernet;
use super::raknet;
use super::skin::SkinData;
use p384::PublicKey;
use crate::upgrade::relay::Mux;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

/// One received UDP datagram and who sent it.
pub struct Datagram {
    pub from: SocketAddr,
    pub data: Vec<u8>,
}

/// A stretch of a finished batch.
pub enum Piece {
    Own(Vec<u8>),
    /// A skin's deflate blocks: the same bytes in everybody's batches.
    Skin(SkinData),
}

impl Piece {
    pub fn bytes(&self) -> &[u8] {
        match self {
            Piece::Own(b) => b,
            Piece::Skin(s) => s.pressed(),
        }
    }
}

/// An entry of a player list: what stands before and after the skin, as it goes on the wire.
pub struct Listed {
    pub before: Vec<u8>,
    pub skin: SkinData,
    pub after: Vec<u8>,
}

pub enum Link {
    RakNet(raknet::Session),
    NetherNet(Box<nethernet::Session>),
    /// After a live update: the previous server process still holds the transport and
    /// passes whole batches back and forth.
    Relay(Relay),
    /// A split-screen sub-client: it has no transport of its own, its packets travel in the
    /// batches of the connection's primary player (see `conn/split.rs`).
    Sub(SubLink),
}

pub struct Relay {
    pub mux: Arc<Mux>,
    pub sid: u32,
    pub peer: SocketAddr,
    pub closed: bool,
    /// What the real transport is (it decides whether Minecraft's own encryption is on).
    pub nethernet: bool,
}

/// What a sub-client keeps in place of a transport.
pub struct SubLink {
    pub peer: SocketAddr,
    /// The player left or was removed; the primary's connection drops it.
    pub closed: bool,
    pub last_recv: Instant,
    /// The backlog of the connection this player shares, as the primary last saw it.
    pub backlog: usize,
}

impl SubLink {
    pub fn new(peer: SocketAddr) -> Self {
        Self { peer, closed: false, last_recv: Instant::now(), backlog: 0 }
    }
}

impl Link {
    pub fn receive(&mut self, d: Datagram, out: &mut Vec<Vec<u8>>) -> std::io::Result<()> {
        match self {
            Link::RakNet(s) => s.receive(&d.data, out).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.0)),
            Link::NetherNet(s) => {
                s.receive(&d, out);
                Ok(())
            }
            // What arrives is a whole batch already.
            Link::Relay(_) => {
                out.push(d.data);
                Ok(())
            }
            Link::Sub(_) => Ok(()),
        }
    }

    /// Queue a finished batch (0xFE first).
    pub fn send(&mut self, batch: Vec<u8>) {
        match self {
            Link::RakNet(s) => s.send(batch),
            Link::NetherNet(s) => s.send(batch),
            Link::Relay(r) => r.mux.data(r.sid, &batch),
            // The connection never hands a sub-client's link a batch (it queues them).
            Link::Sub(_) => {}
        }
    }

    /// Whether batches in pieces are taken as they are ([`Link::send_pieces`]).
    pub fn takes_pieces(&self) -> bool {
        matches!(self, Link::NetherNet(_))
    }

    /// Queue a finished batch that is in pieces. What they share with other connections' batches
    /// is only copied when its turn on the line comes.
    pub fn send_pieces(&mut self, pieces: Vec<Piece>) {
        match self {
            Link::NetherNet(s) => s.send_pieces(pieces),
            _ => self.send(joined(&pieces)),
        }
    }

    /// Datagrams to put on the wire now, and where to.
    pub fn flush(&mut self) -> Vec<(SocketAddr, Vec<u8>)> {
        match self {
            Link::RakNet(s) => {
                let peer = s.peer;
                s.flush().into_iter().map(|d| (peer, d)).collect()
            }
            Link::NetherNet(s) => s.flush(),
            Link::Relay(_) => Vec::new(),
            Link::Sub(_) => Vec::new(),
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        match self {
            Link::RakNet(s) => s.next_deadline(),
            Link::NetherNet(s) => s.next_deadline(),
            Link::Relay(_) => None,
            Link::Sub(_) => None,
        }
    }

    pub fn has_output(&self) -> bool {
        match self {
            Link::RakNet(s) => s.has_output(),
            Link::NetherNet(s) => s.has_output(),
            Link::Relay(_) => false,
            Link::Sub(_) => false,
        }
    }

    pub fn peer(&self) -> SocketAddr {
        match self {
            Link::RakNet(s) => s.peer,
            Link::NetherNet(s) => s.peer,
            Link::Relay(r) => r.peer,
            Link::Sub(s) => s.peer,
        }
    }

    pub fn last_recv(&self) -> Instant {
        match self {
            Link::RakNet(s) => s.last_recv,
            Link::NetherNet(s) => s.last_recv,
            // The process that holds the transport watches for silence.
            Link::Relay(_) => Instant::now(),
            Link::Sub(s) => s.last_recv,
        }
    }

    pub fn closed(&self) -> bool {
        match self {
            Link::RakNet(s) => s.closed,
            Link::NetherNet(s) => s.closed,
            Link::Relay(r) => r.closed,
            Link::Sub(s) => s.closed,
        }
    }

    pub fn set_closed(&mut self) {
        match self {
            Link::RakNet(s) => s.closed = true,
            Link::NetherNet(s) => s.closed = true,
            Link::Relay(r) => r.closed = true,
            Link::Sub(s) => s.closed = true,
        }
    }

    /// The transport's own greeting is over.
    pub fn connected(&self) -> bool {
        match self {
            Link::RakNet(s) => s.connected,
            Link::NetherNet(s) => s.connected(),
            Link::Relay(_) | Link::Sub(_) => true,
        }
    }

    /// The player is in the game: more may be under way than while logging in.
    pub fn logged_in(&mut self) {
        match self {
            Link::RakNet(s) => s.logged_in(),
            Link::NetherNet(s) => s.logged_in(),
            Link::Relay(_) | Link::Sub(_) => {}
        }
    }

    /// The client takes in nothing of what it is sent, though it may still talk.
    pub fn stuck(&self) -> bool {
        match self {
            Link::RakNet(s) => s.stuck(),
            Link::NetherNet(s) => s.stuck(),
            Link::Relay(_) | Link::Sub(_) => false,
        }
    }

    pub fn disconnect(&mut self) {
        match self {
            Link::RakNet(s) => s.disconnect(),
            Link::NetherNet(s) => s.disconnect(),
            // Everything sent so far goes out first; then the holder closes the transport.
            Link::Relay(r) => {
                r.mux.close(r.sid);
                r.closed = true;
            }
            Link::Sub(s) => s.closed = true,
        }
    }

    /// Bytes handed to the transport that it is holding back (RakNet's congestion window,
    /// SCTP's send buffer): how far behind the connection is.
    pub fn backlog(&mut self) -> usize {
        match self {
            Link::RakNet(s) => s.backlog(),
            Link::NetherNet(s) => s.backlog(),
            Link::Sub(s) => s.backlog,
            // The transport stayed with the process that was running before a live update.
            Link::Relay(_) => 0,
        }
    }

    /// The transport's own round-trip time, where it measures one: without the game, whose answers
    /// wait for its next picture.
    pub fn rtt(&self) -> Option<std::time::Duration> {
        match self {
            Link::RakNet(s) => s.rtt(),
            Link::NetherNet(s) => s.rtt(),
            Link::Sub(_) | Link::Relay(_) => None,
        }
    }

    /// Let everything queued go out at once (RakNet's congestion window; SCTP has its own).
    pub fn unthrottle(&mut self) {
        if let Link::RakNet(s) = self {
            s.unthrottle();
        }
    }

    /// Minecraft's own encryption: only over RakNet (DTLS already encrypts NetherNet).
    pub fn encrypts(&self) -> bool {
        match self {
            Link::RakNet(_) => true,
            Link::NetherNet(_) | Link::Sub(_) => false,
            Link::Relay(r) => !r.nethernet,
        }
    }

    pub fn is_nethernet(&self) -> bool {
        match self {
            Link::RakNet(_) => false,
            Link::NetherNet(_) => true,
            Link::Relay(r) => r.nethernet,
            Link::Sub(_) => false,
        }
    }

    /// The key a NetherNet client proved it holds when connecting; its login must name it.
    pub fn bound_key(&self) -> Option<&PublicKey> {
        match self {
            Link::RakNet(_) | Link::Relay(_) | Link::Sub(_) => None,
            Link::NetherNet(s) => s.key.as_ref(),
        }
    }
}

/// A batch in pieces as one.
pub fn joined(pieces: &[Piece]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pieces.iter().map(|p| p.bytes().len()).sum());
    pieces.iter().for_each(|p| out.extend_from_slice(p.bytes()));
    out
}
