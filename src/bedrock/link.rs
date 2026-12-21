//! The transport under one Bedrock connection: RakNet (clients before 1.26.60) or NetherNet
//! (WebRTC). Both hand the connection whole game batches that start with RakNet's 0xFE byte
//! and take batches in the same form, so the game protocol code does not care which it is.

use super::nethernet;
use super::raknet;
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

pub enum Link {
    RakNet(raknet::Session),
    NetherNet(Box<nethernet::Session>),
    /// After a live update: the previous server process still holds the transport and
    /// passes whole batches back and forth.
    Relay(Relay),
}

pub struct Relay {
    pub mux: Arc<Mux>,
    pub sid: u32,
    pub peer: SocketAddr,
    pub closed: bool,
    /// What the real transport is (it decides whether Minecraft's own encryption is on).
    pub nethernet: bool,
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
        }
    }

    /// Queue a finished batch (0xFE first).
    pub fn send(&mut self, batch: Vec<u8>) {
        match self {
            Link::RakNet(s) => s.send(batch),
            Link::NetherNet(s) => s.send(batch),
            Link::Relay(r) => r.mux.data(r.sid, &batch),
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
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        match self {
            Link::RakNet(s) => s.next_deadline(),
            Link::NetherNet(s) => s.next_deadline(),
            Link::Relay(_) => None,
        }
    }

    pub fn has_output(&self) -> bool {
        match self {
            Link::RakNet(s) => s.has_output(),
            Link::NetherNet(s) => s.has_output(),
            Link::Relay(_) => false,
        }
    }

    pub fn peer(&self) -> SocketAddr {
        match self {
            Link::RakNet(s) => s.peer,
            Link::NetherNet(s) => s.peer,
            Link::Relay(r) => r.peer,
        }
    }

    pub fn last_recv(&self) -> Instant {
        match self {
            Link::RakNet(s) => s.last_recv,
            Link::NetherNet(s) => s.last_recv,
            // The process that holds the transport watches for silence.
            Link::Relay(_) => Instant::now(),
        }
    }

    pub fn closed(&self) -> bool {
        match self {
            Link::RakNet(s) => s.closed,
            Link::NetherNet(s) => s.closed,
            Link::Relay(r) => r.closed,
        }
    }

    pub fn set_closed(&mut self) {
        match self {
            Link::RakNet(s) => s.closed = true,
            Link::NetherNet(s) => s.closed = true,
            Link::Relay(r) => r.closed = true,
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
        !self.is_nethernet()
    }

    pub fn is_nethernet(&self) -> bool {
        match self {
            Link::RakNet(_) => false,
            Link::NetherNet(_) => true,
            Link::Relay(r) => r.nethernet,
        }
    }

    /// The key a NetherNet client proved it holds when connecting; its login must name it.
    pub fn bound_key(&self) -> Option<&PublicKey> {
        match self {
            Link::RakNet(_) | Link::Relay(_) => None,
            Link::NetherNet(s) => s.key.as_ref(),
        }
    }
}
