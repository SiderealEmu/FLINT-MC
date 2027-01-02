//! One world on several machines (`docs/elastic-scaling.md`).
//!
//! Each machine runs a whole game that only has land of its own. The *lead* is the server that owners start and
//! set up: it has the world's disk, says who owns which land, and sets the pace. A *helper* (`flint --join`)
//! takes over what the lead gives it.

pub mod depot;
pub mod helper;
pub mod keeper;
pub mod lead;
pub mod owners;
pub mod shelf;
pub mod twin;
pub mod words;

#[cfg(test)]
mod tests;

use crate::game::{Event, FrozenPlayer, Shared, ToGame};
use crate::link::wire::End;
use crate::replay::codec::Bytes;
use crate::world::dim::Dim;
use crate::world::{World, Worlds};
use crate::world::deeds::Office;
use owners::{LEAD, Machine, Move, Tile};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, mpsc as std_mpsc};
use tokio::sync::mpsc;
use uuid::Uuid;

/// What the game is told to do by the other machines, or for them.
pub enum Order {
    /// The next tick is this one, and the world is like this when it begins (helpers only).
    Go { tick: u64, shared: Box<Shared> },
    /// A patch goes to another machine.
    Give(Move),
    /// The players of this machine heard something that is for all.
    Tell(Machine, Arc<Event>),
    /// This is for one player, wherever they are.
    To(i32, Arc<Event>),
    /// Whoever plays with this account here has logged in elsewhere.
    SendAway(Uuid),
    /// This was typed on another machine.
    Run(Box<words::Typed>),
    /// The scoreboard of another machine has changed.
    Scores(Box<crate::game::ScoresTold>),
    /// Everything is saved now (helpers only). `tell`: the lead waits until it is.
    Save { tell: bool },
    /// This machine hears who is in the game (the lead only).
    Everyone(Machine),
    /// Who sleeps on this machine.
    Sleep(Machine, Vec<Sleepers>),
    /// A machine is gone, and nobody is there any more (the lead only).
    Lost(Machine),
    /// These players are on their way to another machine (the lead only).
    Sent(Vec<i32>),
    /// A helper is about to start: what the world says in its small files has to be true now (the lead only).
    Files(std_mpsc::SyncSender<Files>),
}

/// What a helper starts with from the lead's game.
pub struct Files {
    pub tick: u64,
    pub files: Vec<(String, Vec<u8>)>,
}

/// A player whose land goes to another machine, and who goes with it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Carried {
    pub id: i32,
    /// What is in no save.
    pub was: FrozenPlayer,
    /// What their client said and nobody has done yet, as `mail` wrote it.
    pub mail: Vec<Bytes>,
}

/// What a player's client said, for another machine.
pub fn write_mail(m: &ToGame) -> Option<Bytes> {
    End::new(None).write(m).map(Bytes).map_err(|e| log::error!("something a player did cannot be told to another machine: {e}")).ok()
}

pub fn read_mail(b: &Bytes) -> Option<ToGame> {
    End::new(None).read(&b.0).map_err(|e| log::error!("something a player did cannot be read: {e}")).ok()
}

enum Side {
    Lead(Arc<lead::Lead>),
    Helper(Arc<helper::Helper>),
}

/// Who sleeps in one dimension: how many players there are, how many are in bed, and how many have been for long
/// enough.
pub type Sleepers = [u32; 3];

/// Who sleeps on all machines, and how many nights have been slept through, by the numbers of the dimensions.
#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Beds {
    on: BTreeMap<Machine, Vec<Sleepers>>,
    nights: Vec<u32>,
}

/// A game's place among the machines of its world.
pub struct Seat {
    side: Side,
    beds: Mutex<Beds>,
    orders: Mutex<Option<mpsc::UnboundedReceiver<Order>>>,
}

impl std::fmt::Debug for Seat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "machine {}", self.me())
    }
}

impl Seat {
    pub fn me(&self) -> Machine {
        match &self.side {
            Side::Lead(_) => LEAD,
            Side::Helper(h) => h.me,
        }
    }

    pub fn lead(&self) -> Option<&Arc<lead::Lead>> {
        match &self.side {
            Side::Lead(l) => Some(l),
            Side::Helper(_) => None,
        }
    }

    pub fn helper(&self) -> Option<&Arc<helper::Helper>> {
        match &self.side {
            Side::Lead(_) => None,
            Side::Helper(h) => Some(h),
        }
    }

    /// For the game, once.
    pub fn orders(&self) -> Option<mpsc::UnboundedReceiver<Order>> {
        self.orders.lock().take()
    }

    /// The world that was just opened has only the land it is given from now on. Before anything is loaded.
    pub fn take(&self, world: &World) {
        world.share(self.office());
    }

    /// All its dimensions.
    pub fn know(&self, worlds: &Arc<Worlds>) {
        let all = match &self.side {
            Side::Lead(l) => &l.worlds,
            Side::Helper(h) => &h.worlds,
        };
        let _ = all.set(worlds.clone());
        if let Side::Lead(l) = &self.side {
            depot::shelves_of(&worlds.overworld.dir, l);
        }
    }

    fn office(&self) -> Arc<dyn Office> {
        match &self.side {
            Side::Lead(l) => Arc::new(lead::Desk(l.clone())),
            Side::Helper(h) => h.clone(),
        }
    }

    fn new(side: Side, orders: mpsc::UnboundedReceiver<Order>) -> Seat {
        Seat { side, beds: Mutex::default(), orders: Mutex::new(Some(orders)) }
    }

    /// Who sleeps in this dimension on the other machines.
    pub fn sleep_elsewhere(&self, d: Dim) -> Sleepers {
        let me = self.me();
        let all = self.beds.lock();
        all.on.iter().filter(|(m, _)| **m != me).filter_map(|(_, v)| v.get(d.index())).fold([0; 3], |a, b| [a[0] + b[0], a[1] + b[1], a[2] + b[2]])
    }

    /// The same for this one. The others hear of it.
    pub fn sleep_here(&self, all: Vec<Sleepers>) {
        let me = self.me();
        let was = self.beds.lock().on.insert(me, all.clone());
        if was.as_ref() != Some(&all)
            && let Side::Helper(h) = &self.side
        {
            h.sleep(all);
        }
    }

    pub fn sleep_on(&self, m: Machine, all: Vec<Sleepers>) {
        self.beds.lock().on.insert(m, all);
    }

    pub fn nobody_on(&self, m: Machine) {
        self.beds.lock().on.remove(&m);
    }

    /// The night is over in this dimension, as enough have slept.
    pub fn slept(&self, d: Dim) {
        let mut all = self.beds.lock();
        if all.nights.len() <= d.index() {
            all.nights.resize(d.index() + 1, 0);
        }
        all.nights[d.index()] += 1;
    }

    pub fn beds(&self) -> Beds {
        self.beds.lock().clone()
    }

    /// As the lead has it. Returns where a night has been slept through.
    pub fn beds_are(&self, new: &Beds) -> Vec<Dim> {
        let old = std::mem::replace(&mut *self.beds.lock(), new.clone());
        (0..new.nights.len()).filter(|&i| old.nights.get(i).copied().unwrap_or(0) != new.nights[i]).filter_map(Dim::from_index).collect()
    }

    /// What was to be given away is saved, and not here any more.
    pub fn left(&self, v: Move, players: Vec<Carried>) {
        match &self.side {
            Side::Lead(l) => l.left(LEAD, &v, players),
            Side::Helper(h) => h.left(v, players),
        }
    }

    /// The players here heard this, and those of other machines are to hear it as well.
    pub fn tell(&self, e: &Arc<Event>) {
        match &self.side {
            Side::Lead(l) => l.tell(None, e),
            Side::Helper(h) => h.tell(e),
        }
    }

    /// The other machines save what they have. Returns once they have (the lead only).
    pub fn all_save(&self) {
        if let Side::Lead(l) = &self.side {
            l.all_save();
        }
    }

    /// The scoreboard here has changed.
    pub fn scores(&self, t: crate::game::ScoresTold) {
        match &self.side {
            Side::Lead(l) => l.scores(&t),
            Side::Helper(h) => h.scores(t),
        }
    }

    /// Where the players are, and what has to be with the lead.
    pub fn players(&self, at: Vec<Tile>, pinned: Vec<Tile>) {
        match &self.side {
            Side::Lead(l) => l.about(LEAD, at, pinned),
            Side::Helper(h) => h.players(at, pinned),
        }
    }
}

/// What is told to a machine about its land, in this order.
enum Note {
    Given(Vec<Tile>),
    Give(Move),
    Go { tick: u64, shared: Box<Shared> },
    /// Anything else for the game, in its turn.
    Else(Order),
}

/// Tells a machine's worlds and its game what the lead says of its land. (A thread of its own: it waits for both,
/// and both may be waiting for an answer of the lead.)
fn mailman(worlds: Arc<OnceLock<Arc<Worlds>>>, orders: mpsc::UnboundedSender<Order>) -> std_mpsc::Sender<Note> {
    let (tx, rx) = std_mpsc::channel();
    let run = move || {
        for note in rx {
            let order = match note {
                Note::Given(tiles) => {
                    let all = worlds.wait();
                    for (d, tiles) in by_dimension(tiles) {
                        all.get(d).given(&tiles);
                    }
                    continue;
                }
                Note::Give(v) => Order::Give(v),
                Note::Go { tick, shared } => Order::Go { tick, shared },
                Note::Else(o) => o,
            };
            let _ = orders.send(order);
        }
    };
    std::thread::Builder::new().name("flint-land".into()).spawn(run).expect("a thread for the land of this machine");
    tx
}

pub fn by_dimension(tiles: impl IntoIterator<Item = Tile>) -> BTreeMap<Dim, Vec<Tile>> {
    let mut all: BTreeMap<Dim, Vec<Tile>> = BTreeMap::new();
    for t in tiles {
        if let Some(d) = Dim::from_index(t.dim as usize) {
            all.entry(d).or_default().push(t);
        }
    }
    all
}
