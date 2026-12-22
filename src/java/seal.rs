//! Brings the outgoing data of signed-in players together, so that `cfb8` can encrypt several
//! connections side by side: they all have something to send when a tick ends.
//!
//! A connection leaves its data here and lets every other task that is ready run first; those
//! leave theirs. Whoever makes it a full set of lanes, or else whoever gets to run again
//! first, encrypts all there is and wakes the others. Nobody waits for more to come, and
//! nobody waits for a task that might be dropped: a load that is still here is taken by its
//! own connection at the latest.

use super::cfb8::{Cfb8, LANES, Load, encrypt_all};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;
use std::task::{Poll, Waker};

/// Below this many bytes a connection is quicker on its own.
const ALONE: usize = 128;

static WAITING: Mutex<VecDeque<(Arc<Seat>, Load)>> = Mutex::new(VecDeque::new());

/// Where a connection's load comes back to.
#[derive(Default)]
struct Seat(Mutex<(Option<Load>, Option<Waker>)>);

/// The encrypting side of a connection.
pub struct Sealer {
    /// Gone only while `seal` has it.
    cipher: Option<Box<Cfb8>>,
    seat: Arc<Seat>,
}

impl Sealer {
    pub fn new(cipher: Cfb8) -> Self {
        Self { cipher: Some(Box::new(cipher)), seat: Arc::default() }
    }

    pub fn state(&self) -> Option<([u8; 16], [u8; 16])> {
        self.cipher.as_ref().map(|c| c.state())
    }

    /// Encrypt `data` as the next part of the stream. Dropped before it is through, the stream
    /// is lost, and the connection has nothing to send any more.
    pub async fn seal(&mut self, data: &mut Vec<u8>) {
        let Some(mut cipher) = self.cipher.take() else { return data.clear() };
        if data.len() < ALONE {
            cipher.encrypt(data);
            self.cipher = Some(cipher);
            return;
        }
        let full = {
            let mut w = WAITING.lock();
            w.push_back((self.seat.clone(), Load { cipher, data: std::mem::take(data) }));
            w.len() >= LANES
        };
        if !full {
            tokio::task::yield_now().await;
        }
        // (Not inside the match, which would hold the lock all through it.)
        let done = self.seat.0.lock().0.take();
        let load = match done {
            Some(l) => l,
            None => {
                encrypt_waiting();
                std::future::poll_fn(|cx| {
                    let mut s = self.seat.0.lock();
                    match s.0.take() {
                        Some(l) => Poll::Ready(l),
                        None => {
                            // Another thread is at it.
                            s.1 = Some(cx.waker().clone());
                            Poll::Pending
                        }
                    }
                })
                .await
            }
        };
        self.cipher = Some(load.cipher);
        *data = load.data;
    }
}

fn encrypt_waiting() {
    encrypt_all(
        || WAITING.lock().pop_front(),
        |seat, load| {
            let mut s = seat.0.lock();
            s.0 = Some(load);
            if let Some(w) = s.1.take() {
                w.wake();
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many connections on several threads, some of them dropped half way: every other one
    /// gets its own stream, whole and in order.
    #[test]
    fn every_connection_gets_its_own_stream() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
        rt.block_on(async {
            let tasks: Vec<_> = (0..64u8)
                .map(|n| {
                    tokio::spawn(async move {
                        let mut r = fastrand::Rng::with_seed(n as u64);
                        let mut sealer = Sealer::new(Cfb8::new(&[n; 16], &[!n; 16]));
                        let mut back = Cfb8::new(&[n; 16], &[!n; 16]);
                        for turn in 0..200 {
                            let text: Vec<u8> = (0..r.usize(..1200)).map(|_| r.u8(..)).collect();
                            let mut data = text.clone();
                            if n % 8 == 7 && turn == 50 {
                                // Dropped while its load waits.
                                let _ = tokio::time::timeout(std::time::Duration::ZERO, sealer.seal(&mut data)).await;
                                return;
                            }
                            sealer.seal(&mut data).await;
                            back.decrypt(&mut data);
                            assert!(data == text, "connection {n}, turn {turn}");
                            assert_eq!(sealer.state(), Some(back.state()));
                        }
                    })
                })
                .collect();
            for t in tasks {
                tokio::time::timeout(std::time::Duration::from_secs(60), t).await.expect("nobody waits for ever").unwrap();
            }
        });
        assert!(WAITING.lock().is_empty());
    }
}
