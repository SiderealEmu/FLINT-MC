//! Who takes words ahead of time: while a player joins, a server need not wait for answers it
//! knows (`java/conn/ahead.rs`, `bedrock/conn/ahead.rs`). An address whose connection ends before it has
//! answered everything is asked step by step from then on, and what a player's game said about
//! itself when they were here last stands in for what it will say.

use std::collections::HashMap;
use std::net::IpAddr;
use uuid::Uuid;

/// How many addresses and players are remembered.
const REMEMBERED: usize = 4096;

/// `V`: what is remembered of a player's game.
pub struct Ahead<V> {
    on: bool,
    /// Addresses, and whether a connection from there ever answered everything.
    from: parking_lot::Mutex<HashMap<IpAddr, bool>>,
    visits: parking_lot::Mutex<HashMap<Uuid, V>>,
}

fn put<K: std::hash::Hash + Eq, V>(m: &mut HashMap<K, V>, k: K, v: V) {
    if m.len() >= REMEMBERED && !m.contains_key(&k) {
        m.clear();
    }
    m.insert(k, v);
}

impl<V: Clone> Ahead<V> {
    pub fn new(on: bool) -> Self {
        Self { on, from: Default::default(), visits: Default::default() }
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

    pub fn visit(&self, who: Uuid) -> Option<V> {
        self.visits.lock().get(&who).cloned()
    }

    pub fn remember(&self, who: Uuid, visit: V) {
        if self.on {
            put(&mut self.visits.lock(), who, visit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_breaks_off_is_asked_step_by_step() {
        let a = Ahead::<i32>::new(true);
        let (one, two): (IpAddr, IpAddr) = ([10, 0, 0, 1].into(), [10, 0, 0, 2].into());
        assert!(a.takes(one));
        a.went(one, false);
        assert!(!a.takes(one) && a.takes(two));
        // Who took it once broke off for another reason.
        a.went(two, true);
        a.went(two, false);
        assert!(a.takes(two));
        assert!(!Ahead::<i32>::new(false).takes(one));
    }
}
