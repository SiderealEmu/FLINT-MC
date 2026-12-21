//! The transport under one Bedrock connection: RakNet (clients before 1.26.60) or NetherNet
//! (WebRTC). Both hand the connection whole game batches that start with RakNet's 0xFE byte
//! and take batches in the same form, so the game protocol code does not care which it is.

use super::nethernet;
use super::raknet;
use p384::PublicKey;
use std::net::SocketAddr;
use std::time::Instant;

/// One received UDP datagram and who sent it.
pub struct Datagram {
    pub from: SocketAddr,
    pub data: Vec<u8>,
}

pub enum Link {
    RakNet(raknet::Session),
    NetherNet(Box<nethernet::Session>),
    /// A split-screen sub-client: it has no transport of its own, its packets travel in the
    /// batches of the connection's primary player (see `conn/split.rs`).
    Sub(SubLink),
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
    pub fn receive(&mut self, d: &Datagram, out: &mut Vec<Vec<u8>>) -> std::io::Result<()> {
        match self {
            Link::RakNet(s) => s.receive(&d.data, out).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.0)),
            Link::NetherNet(s) => {
                s.receive(d, out);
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
            // The connection never hands a sub-client's link a batch (it queues them).
            Link::Sub(_) => {}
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
            Link::Sub(_) => Vec::new(),
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        match self {
            Link::RakNet(s) => s.next_deadline(),
            Link::NetherNet(s) => s.next_deadline(),
            Link::Sub(_) => None,
        }
    }

    pub fn has_output(&self) -> bool {
        match self {
            Link::RakNet(s) => s.has_output(),
            Link::NetherNet(s) => s.has_output(),
            Link::Sub(_) => false,
        }
    }

    pub fn peer(&self) -> SocketAddr {
        match self {
            Link::RakNet(s) => s.peer,
            Link::NetherNet(s) => s.peer,
            Link::Sub(s) => s.peer,
        }
    }

    pub fn last_recv(&self) -> Instant {
        match self {
            Link::RakNet(s) => s.last_recv,
            Link::NetherNet(s) => s.last_recv,
            Link::Sub(s) => s.last_recv,
        }
    }

    pub fn closed(&self) -> bool {
        match self {
            Link::RakNet(s) => s.closed,
            Link::NetherNet(s) => s.closed,
            Link::Sub(s) => s.closed,
        }
    }

    pub fn set_closed(&mut self) {
        match self {
            Link::RakNet(s) => s.closed = true,
            Link::NetherNet(s) => s.closed = true,
            Link::Sub(s) => s.closed = true,
        }
    }

    pub fn disconnect(&mut self) {
        match self {
            Link::RakNet(s) => s.disconnect(),
            Link::NetherNet(s) => s.disconnect(),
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
        }
    }

    /// The transport's own round-trip time, where it measures one (RakNet).
    pub fn rtt(&self) -> Option<std::time::Duration> {
        match self {
            Link::RakNet(s) => s.rtt(),
            Link::NetherNet(_) | Link::Sub(_) => None,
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
        matches!(self, Link::RakNet(_))
    }

    pub fn is_nethernet(&self) -> bool {
        matches!(self, Link::NetherNet(_))
    }

    /// The key a NetherNet client proved it holds when connecting; its login must name it.
    pub fn bound_key(&self) -> Option<&PublicKey> {
        match self {
            Link::RakNet(_) | Link::Sub(_) => None,
            Link::NetherNet(s) => s.key.as_ref(),
        }
    }
}
