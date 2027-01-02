//! The ways to all games of a world that runs on several machines (`crate::cluster`): what a door has beside
//! its link to the lead. The lead itself has the same for the players who are connected to it.
//!
//! A player is always in one game. When their land goes to another machine their connection stands still for a
//! moment (`Event::StandStill`, `upgrade::rest`) and goes on there, like after a live update.

use super::door::{Line, Sign};
use super::frames::Side;
use super::program::find;
use super::words::{Home, Ways};
use crate::cluster::Carried;
use crate::cluster::owners::{LEAD, Machine};
use crate::config::Config;
use crate::game::{Event, EventTx, GameHandle};
use crate::world::mirror::Packs;
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// So long players wait for a machine they were sent to.
const PATIENCE: Duration = Duration::from_secs(10);
/// So long connections may take to stand still when their machine is gone.
const STILL: Duration = Duration::from_secs(5);

/// What it takes to get to the others.
struct Means {
    /// The lead's game, or the way there.
    lead: GameHandle,
    cfg: Arc<Config>,
    home: Home,
    /// The address of the lead, for helpers that run on the same machine as it does.
    beside: Option<IpAddr>,
}

#[derive(Default)]
pub struct Machines {
    means: OnceLock<Means>,
    /// Where the helpers let doors in.
    known: Mutex<Ways>,
    open: Mutex<BTreeMap<Machine, GameHandle>>,
    /// One more is open.
    opened: Notify,
    /// Somebody is not known any more.
    less: Notify,
}

impl Machines {
    /// From now on there may be others. `lead` has this.
    pub fn begin(lead: &GameHandle, cfg: Arc<Config>, home: Home, beside: Option<IpAddr>) {
        let _ = lead.machines.means.set(Means { lead: lead.clone(), cfg, home, beside });
    }

    /// Whether this is the game of the lead. (Without others it is.)
    pub fn is_lead(&self, game: &GameHandle) -> bool {
        self.means.get().is_none_or(|m| Arc::ptr_eq(&m.lead.worlds, &game.worlds))
    }

    pub fn known(&self) -> Ways {
        self.known.lock().clone()
    }

    /// Who goes on with the world if the lead dies.
    pub fn twin(&self) -> Option<SocketAddr> {
        self.known.lock().twin.map(|at| self.seen_from_here(at))
    }

    /// (What is beside the lead is not beside this door.)
    fn seen_from_here(&self, at: SocketAddr) -> SocketAddr {
        match self.means.get().and_then(|m| m.beside) {
            Some(ip) if at.ip().is_loopback() => SocketAddr::new(ip, at.port()),
            _ => at,
        }
    }

    /// The helpers hear whether the lead is gone for this door as well.
    pub fn leadless(&self, is: bool) {
        self.open.lock().values().filter_map(|g| g.desk()).for_each(|d| d.leadless(is));
    }

    /// These are all helpers there are.
    pub fn know(self: &Arc<Self>, all: Ways) {
        let before = std::mem::replace(&mut *self.known.lock(), all.clone());
        if self.means.get().is_some() {
            for (m, at) in all.helpers.into_iter().filter(|(m, at)| before.helpers.get(m) != Some(at)) {
                tokio::spawn(self.clone().keep(m, at));
            }
        }
        self.less.notify_waiters();
    }

    /// The game on this machine, as soon as there is a way there.
    pub async fn game(&self, m: Machine) -> Option<GameHandle> {
        if m == LEAD {
            return self.means.get().map(|m| m.lead.clone());
        }
        let till = tokio::time::Instant::now() + PATIENCE;
        loop {
            let opened = self.opened.notified();
            if let Some(g) = self.open.lock().get(&m) {
                return Some(g.clone());
            }
            tokio::time::timeout_at(till, opened).await.ok()?;
        }
    }

    /// The way to one of them, for as long as it is there.
    async fn keep(self: Arc<Self>, m: Machine, at: SocketAddr) {
        let Some(means) = self.means.get() else { return };
        let known = || self.known.lock().helpers.get(&m) == Some(&at);
        let seen = self.seen_from_here(at);
        let cfg = &means.cfg;
        let packs = Packs { compression_level: cfg.compression_level, java_threshold: cfg.java.compression_threshold };
        let like = |h: &Home| match h.like(&means.home) {
            // (It has taken over, and is no helper any more.)
            _ if h.leads => Err(ErrorKind::WouldBlock.into()),
            true => Ok(()),
            false => Err(Error::new(ErrorKind::InvalidData, "its world is not made like this one")),
        };
        let address = seen.to_string();
        while known() {
            let opening = async { Line::open(find(&address, &cfg.link.secret, Side::Door).await?, packs.clone(), self.clone(), like).await };
            let forgotten = async {
                loop {
                    let less = self.less.notified();
                    if !known() {
                        return;
                    }
                    less.await;
                }
            };
            let mut line = tokio::select! {
                l = opening => match l {
                    Ok(l) => l,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        continue;
                    }
                    Err(e) => return log::error!("There is no way to machine {m} at {at}: {e}"),
                },
                _ = forgotten => return,
            };
            log::info!("There is a way to machine {m} at {at}");
            self.open.lock().insert(m, line.game.clone());
            self.opened.notify_waiters();
            while let Some(s) = line.signs.recv().await {
                if let Sign::Gone(players) = s {
                    {
                        // (Another one may have its number by now.)
                        let mut open = self.open.lock();
                        if open.get(&m).is_some_and(|g| Arc::ptr_eq(&g.worlds, &line.game.worlds)) {
                            open.remove(&m);
                        }
                    }
                    self.lost(m, players, means).await;
                    break;
                }
            }
        }
    }

    /// A machine is gone without having given its players away: they go on at the lead, where and how they
    /// were saved last.
    async fn lost(&self, m: Machine, players: FxHashMap<i32, EventTx>, means: &Means) {
        if players.is_empty() {
            return;
        }
        log::warn!("Machine {m} is gone: {} player(s) go on elsewhere with what was saved last", players.len());
        let stop = Arc::new(Event::StandStill);
        for tx in players.values() {
            let _ = tx.send(stop.clone());
            tx.ring();
        }
        let till = Instant::now() + STILL;
        for id in players.keys().copied() {
            let means = (means.lead.clone(), means.cfg.clone());
            tokio::spawn(async move {
                // (Nothing says that it rests: nobody is there who would hear it.)
                while Instant::now() < till {
                    if let Some(p) = crate::upgrade::rested(id).await {
                        return crate::upgrade::go_on_one(p, None, Vec::new(), &means.1, &means.0);
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            });
        }
    }

    /// These players are on machine `to` from now on. Those who came through here go on there.
    pub fn moved(self: &Arc<Self>, all: Vec<Carried>, to: Machine) {
        for c in all {
            let this = self.clone();
            tokio::spawn(async move {
                let Some(p) = crate::upgrade::rested(c.id).await else { return };
                let (Some(game), Some(means)) = (this.game(to).await, this.means.get()) else {
                    return log::error!("There is no way to machine {to}, and a player who should go on there is lost");
                };
                crate::upgrade::go_on_one(p, Some(c.was), c.mail, &means.cfg, &game);
            });
        }
    }
}
