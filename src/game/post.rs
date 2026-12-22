//! Mail between the game thread and the connections. Putting something in a box and ringing
//! its owner's bell are two steps, as waking a thread costs more than most of what is sent:
//!
//! - A player's events of a tick pile up unannounced. The game rings once, at the end of the
//!   tick (vanilla flushes its connections there too), and the connection writes them all
//!   in one go.
//! - What a player's client says about walking and looking only matters to the next tick, so
//!   it does not wake the game, which empties its box before each tick (as vanilla handles
//!   every packet then).
//!
//! The boxes are ordinary channels: order is kept, and nothing is lost without a ring, only
//! read later.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::{AcqRel, Relaxed, Release}};
use tokio::sync::{Notify, mpsc};
use tokio::sync::mpsc::error::{SendError, TryRecvError};

pub fn post<T>() -> (Tx<T>, Rx<T>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let bell = Arc::new(Notify::new());
    (Tx { tx, mail: AtomicBool::new(false), bell: Bell(bell.clone()) }, Rx { rx, bell, open: true })
}

/// Rings when it goes away: the reader has to learn that nobody writes any more. (Declared
/// after the channel in `Tx`, so that the channel is closed by then.)
struct Bell(Arc<Notify>);

impl Drop for Bell {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

pub struct Tx<T> {
    tx: mpsc::UnboundedSender<T>,
    /// Something was put in since the last ring.
    mail: AtomicBool,
    bell: Bell,
}

impl<T> Tx<T> {
    /// Put `t` in the box. Its reader hears of it with the next `ring`.
    #[inline]
    pub fn send(&self, t: T) -> Result<(), SendError<T>> {
        let sent = self.tx.send(t);
        // After it, so that whoever takes the mark rings for something that is there.
        self.mail.store(true, Release);
        sent
    }

    /// Wake the reader, if there is anything new for it.
    #[inline]
    pub fn ring(&self) {
        if self.mail.load(Relaxed) && self.mail.swap(false, AcqRel) {
            self.bell.0.notify_one();
        }
    }
}

impl<T> Clone for Tx<T> {
    fn clone(&self) -> Self {
        Tx { tx: self.tx.clone(), mail: AtomicBool::new(false), bell: Bell(self.bell.0.clone()) }
    }
}

/// A box whose reader looks into it by itself (tests).
impl<T> From<mpsc::UnboundedSender<T>> for Tx<T> {
    fn from(tx: mpsc::UnboundedSender<T>) -> Self {
        Tx { tx, mail: AtomicBool::new(false), bell: Bell(Arc::new(Notify::new())) }
    }
}

pub struct Rx<T> {
    rx: mpsc::UnboundedReceiver<T>,
    bell: Arc<Notify>,
    /// The bell rang and the box was not empty yet.
    open: bool,
}

impl<T> Rx<T> {
    /// The next thing in the box, once the bell rang: everything that is in it then comes
    /// out before this waits again. None: the box is empty and nobody writes any more.
    /// Nothing is lost if the future is dropped.
    pub async fn recv(&mut self) -> Option<T> {
        loop {
            if self.open {
                match self.rx.try_recv() {
                    Ok(t) => return Some(t),
                    Err(TryRecvError::Disconnected) => return None,
                    Err(TryRecvError::Empty) => self.open = false,
                }
            }
            self.bell.notified().await;
            self.open = true;
        }
    }

    /// The next thing in the box, announced or not.
    pub fn try_recv(&mut self) -> Result<T, TryRecvError> {
        self.rx.try_recv()
    }

    pub fn len(&self) -> usize {
        self.rx.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    /// Polls `recv` once.
    fn poll<T>(rx: &mut Rx<T>) -> Poll<Option<T>> {
        std::pin::pin!(rx.recv()).poll(&mut Context::from_waker(Waker::noop()))
    }
    use std::future::Future;

    #[test]
    fn mail_waits_for_the_bell() {
        let (tx, mut rx) = post();
        assert_eq!(poll(&mut rx), Poll::Pending);
        tx.send(1).unwrap();
        tx.send(2).unwrap();
        assert_eq!(poll(&mut rx), Poll::Pending, "nobody rang");
        tx.ring();
        tx.send(3).unwrap();
        // Everything that is there by then, in order.
        assert_eq!([poll(&mut rx), poll(&mut rx), poll(&mut rx)], [1, 2, 3].map(|n| Poll::Ready(Some(n))));
        assert_eq!(poll(&mut rx), Poll::Pending);
        // 3 came out already, so this ring finds an empty box.
        tx.ring();
        assert_eq!(poll(&mut rx), Poll::Pending);
        // Without mail there is no ring.
        tx.ring();
        tx.send(4).unwrap();
        assert_eq!(poll(&mut rx), Poll::Pending);
        assert_eq!(rx.try_recv(), Ok(4), "a reader may always look");
    }

    #[test]
    fn the_last_writer_rings_when_it_leaves() {
        let (tx, mut rx) = post();
        let other = tx.clone();
        tx.send(1).unwrap();
        drop(tx);
        assert_eq!(poll(&mut rx), Poll::Ready(Some(1)));
        assert_eq!(poll(&mut rx), Poll::Pending, "one writer is left");
        other.send(2).unwrap();
        drop(other);
        assert_eq!([poll(&mut rx), poll(&mut rx)], [Poll::Ready(Some(2)), Poll::Ready(None)]);
    }

    /// Many writers against a reader on another thread: every message comes, in the order
    /// of its writer, whoever rings when.
    #[test]
    fn nothing_is_lost_between_threads() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        for round in 0..40 {
            let (tx, mut rx) = post();
            let reader = rt.spawn(async move {
                let mut next = [0; 3];
                while let Some((who, n)) = rx.recv().await {
                    let w: &mut i32 = &mut next[who];
                    assert_eq!(n, *w);
                    *w += 1;
                }
                next
            });
            std::thread::scope(|s| {
                for who in 0..3 {
                    // Each its own end, or all the same one.
                    let own = (round % 2 == 0).then(|| tx.clone());
                    let shared = &tx;
                    s.spawn(move || {
                        let tx = own.as_ref().unwrap_or(shared);
                        let mut r = fastrand::Rng::with_seed(who as u64);
                        for n in 0..3000 {
                            tx.send((who, n)).unwrap();
                            if r.u8(..) < 30 {
                                tx.ring();
                            }
                        }
                    });
                }
            });
            drop(tx);
            let got = rt.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(20), reader).await.expect("the reader sleeps for good").unwrap() });
            assert_eq!(got, [3000; 3]);
        }
    }
}
