//! How many may be on their way in at once: connections that have not logged in yet cost
//! memory and time, and anybody can open them. Each holds a `Ticket` until it is in the
//! game (or gone); without a free one it is turned away.
//!
//! Players in the game are not counted, and this machine itself may open as many as fit in
//! all (proxies and test programs join from there).

use parking_lot::Mutex;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

pub struct Door {
    /// Tickets for one address, and for everybody together.
    each: usize,
    all: usize,
    out: Mutex<Out>,
}

#[derive(Default)]
struct Out {
    all: usize,
    by: HashMap<IpAddr, usize>,
}

/// A place among those on their way in, free again when dropped.
pub struct Ticket {
    door: Arc<Door>,
    whose: IpAddr,
}

impl Door {
    pub fn new(each: usize, all: usize) -> Arc<Door> {
        Arc::new(Door { each, all, out: Mutex::default() })
    }

    pub fn ticket(self: &Arc<Self>, ip: IpAddr) -> Option<Ticket> {
        self.ticket_of(ip, self.each)
    }

    /// For a proxy, which brings everybody from its own address.
    pub fn ticket_of_proxy(self: &Arc<Self>, ip: IpAddr) -> Option<Ticket> {
        self.ticket_of(ip, self.all)
    }

    fn ticket_of(self: &Arc<Self>, ip: IpAddr, each: usize) -> Option<Ticket> {
        let whose = network(ip);
        let mut out = self.out.lock();
        let has = out.by.get(&whose).copied().unwrap_or(0);
        if out.all >= self.all || has >= each && !whose.is_loopback() {
            return None;
        }
        out.all += 1;
        out.by.insert(whose, has + 1);
        Some(Ticket { door: self.clone(), whose })
    }

    /// How many are on their way in.
    pub fn waiting(&self) -> usize {
        self.out.lock().all
    }
}

impl Ticket {
    /// A quarter of the places for this address are taken, or of all: nobody should stay longer
    /// than they have to.
    pub fn crowded(&self) -> bool {
        let out = self.door.out.lock();
        4 * out.all > self.door.all || 4 * out.by.get(&self.whose).copied().unwrap_or(0) > self.door.each
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut out = self.door.out.lock();
        out.all -= 1;
        if let Some(n) = out.by.get_mut(&self.whose) {
            *n -= 1;
            if *n == 0 {
                out.by.remove(&self.whose);
            }
        }
    }
}

/// Whose address this is. A household has a whole /64 of IPv6 addresses.
pub fn network(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v) if !v.is_loopback() => {
            let s = v.segments();
            IpAddr::V6([s[0], s[1], s[2], s[3], 0, 0, 0, 0].into())
        }
        ip => ip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_takes_every_place() {
        let door = Door::new(2, 5);
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let one = door.ticket(ip("203.0.113.1"));
        let two = door.ticket(ip("::ffff:203.0.113.1"));
        assert!(one.is_some() && two.is_some());
        assert!(door.ticket(ip("203.0.113.1")).is_none());
        assert!(door.ticket_of_proxy(ip("203.0.113.1")).is_some());
        let six = [door.ticket(ip("2001:db8::1")), door.ticket(ip("2001:db8::ffff"))];
        assert!(six.iter().all(|t| t.is_some()));
        assert!(door.ticket(ip("2001:db8::2")).is_none(), "one household");
        assert!(door.ticket(ip("2001:db8:0:1::2")).is_some(), "another (dropped at once)");
        drop(two);
        assert!(door.ticket(ip("203.0.113.1")).is_some());
        drop((one, six));
        assert_eq!(door.waiting(), 0);
        assert!(door.out.lock().by.is_empty());
        // This machine is only held to the limit for all.
        let own: Vec<Ticket> = std::iter::from_fn(|| door.ticket(ip("127.0.0.1"))).collect();
        assert_eq!(own.len(), 5);
        let door = Door::new(8, 40);
        let some: Vec<Ticket> = (0..3).map(|_| door.ticket(ip("203.0.113.1")).unwrap()).collect();
        assert!(some[0].crowded() && !door.ticket(ip("203.0.113.2")).unwrap().crowded());
        drop(some);
        let one = door.ticket(ip("203.0.113.1")).unwrap();
        let _two = door.ticket(ip("203.0.113.1"));
        assert!(!one.crowded());
    }
}
