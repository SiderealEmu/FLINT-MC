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
//!
//! Some of what a player is sent can be laid aside instead (`sift`): the sounds of a tick, for a
//! plugin that says how each of them is heard. Whoever has that done takes them out before it rings.

use std::sync::atomic::{AtomicBool, Ordering::{AcqRel, Relaxed, Release}};
use std::sync::{Arc, Mutex};
use tokio::sync::{Notify, mpsc};
use tokio::sync::mpsc::error::{SendError, TryRecvError};

pub fn post<T: 'static>() -> (Tx<T>, Rx<T>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let bell = Arc::new(Notify::new());
    (Tx::new(tx, Bell(bell.clone(), None)), Rx { rx, bell, open: true })
}

/// The same for somebody who reads many boxes: each ring is heard with `house`, too.
pub fn post_to<T: 'static>(house: Arc<Notify>) -> (Tx<T>, Rx<T>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let bell = Arc::new(Notify::new());
    (Tx::new(tx, Bell(bell.clone(), Some(house))), Rx { rx, bell, open: true })
}

/// Rings when it goes away: the reader has to learn that nobody writes any more. (Declared
/// after the channel in `Tx`, so that the channel is closed by then.)
#[derive(Clone)]
struct Bell(Arc<Notify>, Option<Arc<Notify>>);

impl Bell {
    fn ring(&self) {
        self.0.notify_one();
        if let Some(house) = &self.1 {
            house.notify_one();
        }
    }
}

impl Drop for Bell {
    fn drop(&mut self) {
        self.ring();
    }
}

#[cfg(test)]
thread_local! {
    static SENT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How much this thread has sent so far.
#[cfg(test)]
pub fn sent_here() -> u64 {
    SENT.get()
}

pub struct Tx<T> {
    tx: mpsc::UnboundedSender<T>,
    /// Something was put in since the last ring.
    mail: AtomicBool,
    bell: Bell,
    /// Something is laid aside of what is sent, as `aside` says.
    sifts: AtomicBool,
    aside: Mutex<Option<Box<Aside<T>>>>,
}

/// What becomes of something that is sent while a box is sifted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sift {
    /// It goes into the box as ever.
    Through,
    /// It is laid aside.
    Aside,
    /// It goes into the box, and what was laid aside before it goes first: its reader would
    /// understand that differently afterwards.
    AfterAll,
}

struct Aside<T> {
    how: fn(&T) -> Sift,
    kept: Vec<Kept<T>>,
}

/// Something that was laid aside.
pub struct Kept<T> {
    pub what: T,
    /// It was not for the reader of this box at all (`send_note`).
    pub note: bool,
}

impl<T: 'static> Tx<T> {
    fn new(tx: mpsc::UnboundedSender<T>, bell: Bell) -> Self {
        Tx { tx, mail: AtomicBool::new(false), bell, sifts: AtomicBool::new(false), aside: Mutex::new(None) }
    }

    /// Put `t` in the box. Its reader hears of it with the next `ring`.
    #[inline]
    pub fn send(&self, t: T) -> Result<(), SendError<T>> {
        #[cfg(test)]
        {
            SENT.set(SENT.get() + 1);
            crate::link::check::goes_over(&t);
        }
        if self.sifts.load(Relaxed) { self.send_sifted(t) } else { self.send_through(t) }
    }

    #[cold]
    fn send_sifted(&self, t: T) -> Result<(), SendError<T>> {
        let mut aside = self.aside.lock().unwrap();
        let Some(a) = aside.as_mut() else { return self.send_through(t) };
        match (a.how)(&t) {
            Sift::Through => {}
            Sift::Aside => {
                a.kept.push(Kept { what: t, note: false });
                return Ok(());
            }
            Sift::AfterAll => {
                for k in a.kept.drain(..).filter(|k| !k.note) {
                    self.send_through(k.what)?;
                }
            }
        }
        self.send_through(t)
    }

    /// For whoever takes out what is laid aside, if anybody does: the reader itself is not to have it.
    pub fn send_note(&self, t: T) {
        if self.sifts.load(Relaxed)
            && let Some(a) = self.aside.lock().unwrap().as_mut()
            && (a.how)(&t) == Sift::Aside
        {
            a.kept.push(Kept { what: t, note: true });
        }
    }

    /// Lay aside what `how` picks out from now on, or nothing any more: what is there then goes on
    /// its way.
    pub fn sift(&self, how: Option<fn(&T) -> Sift>) {
        let mut aside = self.aside.lock().unwrap();
        match (how, aside.as_mut()) {
            (Some(how), Some(a)) => a.how = how,
            (Some(how), None) => *aside = Some(Box::new(Aside { how, kept: Vec::new() })),
            (None, _) => {
                for k in aside.take().into_iter().flat_map(|a| a.kept).filter(|k| !k.note) {
                    let _ = self.send_through(k.what);
                }
            }
        }
        self.sifts.store(aside.is_some(), Relaxed);
    }

    #[inline]
    pub fn is_sifted(&self) -> bool {
        self.sifts.load(Relaxed)
    }

    /// What was laid aside so far, in the order it was sent.
    pub fn take_aside(&self) -> Vec<Kept<T>> {
        if !self.is_sifted() {
            return Vec::new();
        }
        self.aside.lock().unwrap().as_mut().map(|a| std::mem::take(&mut a.kept)).unwrap_or_default()
    }

    /// `send`, whatever is laid aside.
    #[inline]
    pub fn send_through(&self, t: T) -> Result<(), SendError<T>> {
        let sent = self.tx.send(t);
        // After it, so that whoever takes the mark rings for something that is there.
        self.mail.store(true, Release);
        sent
    }

    /// Wake the reader, if there is anything new for it.
    #[inline]
    pub fn ring(&self) {
        if self.mail.load(Relaxed) && self.mail.swap(false, AcqRel) {
            self.bell.ring();
        }
    }
}

impl<T: 'static> Clone for Tx<T> {
    fn clone(&self) -> Self {
        Tx::new(self.tx.clone(), self.bell.clone())
    }
}

/// A box whose reader looks into it by itself (tests).
impl<T: 'static> From<mpsc::UnboundedSender<T>> for Tx<T> {
    fn from(tx: mpsc::UnboundedSender<T>) -> Self {
        Tx::new(tx, Bell(Arc::new(Notify::new()), None))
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

    #[test]
    fn some_is_laid_aside() {
        // Odd numbers stay, and 100 is not to come before any of them.
        fn how(n: &i32) -> Sift {
            match n {
                100 => Sift::AfterAll,
                n if n % 2 == 1 => Sift::Aside,
                _ => Sift::Through,
            }
        }
        let (tx, mut rx) = post();
        let mut read = || std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<i32>>();
        tx.send_note(1); // Nobody asked.
        tx.sift(Some(how));
        for n in [1, 2, 3, 4] {
            tx.send(n).unwrap();
        }
        tx.send_note(5);
        tx.send_note(6);
        assert_eq!(read(), [2, 4]);
        assert_eq!(tx.take_aside().iter().map(|k| (k.what, k.note)).collect::<Vec<_>>(), [(1, false), (3, false), (5, true)]);
        assert!(tx.take_aside().is_empty());
        for n in [7, 8, 100, 9] {
            tx.send(n).unwrap();
        }
        tx.send_note(11);
        tx.send_through(13).unwrap();
        assert_eq!(read(), [8, 7, 100, 13]);
        // Whoever stops gives back what there is.
        tx.sift(None);
        tx.send(15).unwrap();
        assert_eq!(read(), [9, 15]);
        assert!(!tx.is_sifted() && !tx.clone().is_sifted());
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
