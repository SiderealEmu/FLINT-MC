//! UUIDs of new mobs.

use rand_core::{OsRng, RngCore};
use std::cell::RefCell;
use uuid::Uuid;

/// What the system gave as random bytes, and how much of it is left.
struct Pool {
    bytes: [u8; 512],
    left: usize,
}

thread_local! {
    /// Asking the system for each UUID took longer than making the mob it is for. (Nothing of
    /// the game depends on this: a UUID is as random from here as from the system itself.)
    static POOL: RefCell<Pool> = const { RefCell::new(Pool { bytes: [0; 512], left: 0 }) };
}

/// A new random UUID (version 4).
pub fn new_uuid() -> Uuid {
    // (When the game is written down it must come out the same the next time.)
    if crate::journal::here().is_some() {
        return uuid::Builder::from_random_bytes(fastrand::u128(..).to_le_bytes()).into_uuid();
    }
    POOL.with_borrow_mut(|p| {
        if p.left == 0 {
            OsRng.fill_bytes(&mut p.bytes);
            p.left = p.bytes.len();
        }
        p.left -= 16;
        let bytes = &p.bytes[p.left..p.left + 16];
        uuid::Builder::from_random_bytes(bytes.try_into().expect("16 bytes")).into_uuid()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_uuid_comes_twice() {
        let ids: std::collections::HashSet<Uuid> = (0..1000).map(|_| new_uuid()).collect();
        assert_eq!(ids.len(), 1000);
        assert!(ids.iter().all(|u| u.get_version_num() == 4));
    }
}
