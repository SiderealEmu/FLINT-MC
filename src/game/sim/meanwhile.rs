//! Mobs think while blocks have their turns.
//!
//! A level's tick begins with its blocks: what is due, what grows, then new mobs come, and only
//! then do the entities have their turns. All of that goes one after another on the game's own
//! thread, and the other cores had little to do meanwhile. But what mobs look at is there from the
//! start of the tick: so they are thought ahead (`ahead.rs`) from then on.
//!
//! For that the helpers get the mobs, the picture of the scene and the points of interest on loan
//! (`Loans`). All three are only read as long as they are out, by the helpers and the game alike.
//! Whoever wants to change one of them has it back at once: `MobList` and `Lent` see to that, so
//! nobody else has to know. The rest is thought on when the game says so (`Sim::think_on`).
//!
//! What a mob looked at may change before its turn: a block, a player, another mob. That is noted as
//! it always is, from the moment the first of them thinks, and when their turns come (`Ahead::think`)
//! whoever's notes do not hold any more is thought again. So nothing comes out differently.

use super::ahead::{Ground, Look, Thought, think};
use super::mobs::{AwakeRules, Env, Known};
use super::*;
use crate::game::crew::{Crew, Later, crew};
use crate::game::mob::poi::Poi;
use crate::game::mob::view::Region;
use crate::game::mob::{Mob, Scene};
use parking_lot::{Mutex, RwLock};
use std::collections::{BTreeMap, VecDeque};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// So many mobs are thought at a time: the helpers look for other work after each lot.
const LOT: usize = 8;
/// About so many a helper gets through until the mobs have their turns.
const MOBS_EACH: usize = 48;

/// What is out on loan.
struct Out {
    mobs: Arc<BTreeMap<i32, Box<Mob>>>,
    scene: Arc<Scene>,
    poi: Arc<Poi>,
}

/// A mob to think ahead, its last thought, and whether it has been replaced by the new one.
struct Due {
    id: i32,
    thought: Option<Box<Thought>>,
    new: bool,
}

/// The thoughts of one tick.
struct Round {
    out: RwLock<Option<Out>>,
    /// The loan is wanted back.
    stop: AtomicBool,
    next: AtomicUsize,
    lots: Vec<Mutex<Vec<Due>>>,
    world: Arc<World>,
    env: Env,
    rules: AwakeRules,
    /// The full hives.
    hives: Vec<[i32; 3]>,
    fx: bool,
}

impl Round {
    /// Think the next lot.
    fn go_on(&self) {
        let out = self.out.read();
        let Some(out) = &*out else { return };
        let Some(lot) = self.lots.get(self.next.fetch_add(1, Ordering::Relaxed)) else { return };
        let (region, mut known) = (Region::new(&self.world), Known::default());
        let hive_full = |p: [i32; 3]| self.hives.binary_search(&p).is_ok();
        let look = Look { env: &self.env, world: &self.world, poi: &out.poi, hive_full: &hive_full, forced: 0 };
        for due in lot.lock().iter_mut() {
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            let Some(m) = out.mobs.get(&due.id) else { continue };
            // (Those that only tick because of a ticket are thought in time.)
            let may = m.listed.rest == 0 && !super::ahead::dull(m) && !m.removed && !super::turns::alone(m, self.fx);
            if may && self.rules.at(&mut known, &region, m.pos) {
                due.thought = Some(think(m, due.thought.take().filter(|t| t.is_of(m)), &out.scene, &region, &look));
                due.new = true;
            }
        }
    }
}

/// The loans of a level: who holds one of them and wants to change it asks for all of them back.
#[derive(Default)]
pub struct Loans {
    /// They are out.
    any: AtomicBool,
    round: Mutex<Option<(Arc<Round>, Arc<Later>)>>,
}


impl Loans {
    #[cold]
    pub fn recall(&self) {
        if !self.any.swap(false, Ordering::Relaxed) {
            return;
        }
        if let Some((round, later)) = &*self.round.lock() {
            round.stop.store(true, Ordering::Relaxed);
            later.give_up();
            // (Waits for those who are at a mob.)
            *round.out.write() = None;
        }
    }

    fn lend(&self, round: Arc<Round>, crew: &Crew, out: Out) {
        let left = round.lots.len().saturating_sub(round.next.load(Ordering::Relaxed));
        if left == 0 {
            return;
        }
        *round.out.write() = Some(out);
        round.stop.store(false, Ordering::Relaxed);
        self.any.store(true, Ordering::Relaxed);
        let later = crew.soon_by((left * LOT).div_ceil(MOBS_EACH), left, {
            let round = round.clone();
            move |_| round.go_on()
        });
        *self.round.lock() = Some((round, later));
    }
}

/// Something of a level that may be out on loan.
#[derive(Default)]
pub struct Lent<T> {
    it: Arc<T>,
    loans: Option<Arc<Loans>>,
}

impl<T> Deref for Lent<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        &self.it
    }
}

impl<T> DerefMut for Lent<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        back(&mut self.it, &self.loans)
    }
}

/// To change something that may be out on loan.
#[inline]
pub fn back<'a, T>(it: &'a mut Arc<T>, loans: &Option<Arc<Loans>>) -> &'a mut T {
    if Arc::strong_count(it) > 1 && let Some(loans) = loans {
        loans.recall();
    }
    Arc::get_mut(it).expect("nobody else keeps it")
}

/// What was thought while the blocks had their turns.
pub struct Early {
    pub(super) thoughts: VecDeque<(i32, Box<Thought>, bool)>,
    /// What all of it rests on.
    pub(super) ground: Ground,
    pub(super) edits: u64,
    pub(super) poi: u64,
    pub(super) env: Env,
}

/// What it rested on when it began.
pub(super) struct Began {
    ground: Ground,
    edits: u64,
    poi: u64,
}

impl Sim {
    /// The tick of the level begins: the helpers may start with its mobs.
    pub(super) fn think_meanwhile(&mut self) {
        // (Of a tick that went no further.)
        drop(self.thought_meanwhile());
        let mobs = self.mobs.list.busy_ones();
        self.mobs.luck.in_company(self.players.len());
        let Some(crew) = self.mobs.luck.begin(mobs) else { return };
        let env = self.mob_env();
        let mut kept = self.lend_picture();
        Arc::make_mut(&mut kept.scene).think_ahead();
        let scene = kept.scene.clone();
        self.mobs.kept = Some(kept);
        let began = Began { ground: Ground::of(&self.world, &self.mobs.list), edits: self.world.edits(), poi: self.mobs.poi.version() };
        let mut lots = Vec::with_capacity(mobs / LOT + 1);
        let mut lot = Vec::with_capacity(LOT);
        for (id, _) in self.mobs.list.busy() {
            lot.push(Due { id, thought: self.mobs.luck.last_of(id), new: false });
            if lot.len() == LOT {
                lots.push(Mutex::new(std::mem::replace(&mut lot, Vec::with_capacity(LOT))));
            }
        }
        lots.push(Mutex::new(lot));
        let mut hives: Vec<[i32; 3]> = self.eng.spawners.hive.iter().filter(|h| h.1.full()).map(|h| *h.0).collect();
        hives.sort_unstable();
        let round = Round {
            out: RwLock::new(None),
            stop: AtomicBool::new(false),
            next: AtomicUsize::new(0),
            lots,
            world: self.world.clone(),
            env,
            rules: self.awake().rules.without_tickets(),
            hives,
            fx: crate::game::enchant_fx::any(),
        };
        let loans = self.mobs.loans.get_or_insert_default().clone();
        (self.mobs.list.loans, self.mobs.poi.loans) = (Some(loans.clone()), Some(loans.clone()));
        self.mobs.began = Some(began);
        let round = Arc::new(round);
        loans.lend(round.clone(), crew, Out { mobs: self.mobs.list.lend(), scene, poi: self.mobs.poi.it.clone() });
        #[cfg(test)]
        while self.mobs.luck.patient && round.next.load(Ordering::Relaxed) < round.lots.len() {
            std::thread::yield_now();
        }
    }

    /// Something that was out on loan has been changed, and will not be for a while: they go on.
    pub(super) fn think_on(&mut self) {
        let Some(loans) = self.mobs.loans.clone().filter(|l| self.mobs.began.is_some() && !l.any.load(Ordering::Relaxed)) else { return };
        let Some(round) = loans.round.lock().as_ref().map(|r| r.0.clone()) else { return };
        // (The picture may be behind by now. It is put right before the turns, and that is noted.)
        let Some(scene) = self.mobs.kept.as_ref().map(|k| k.scene.clone()) else { return };
        loans.lend(round, crew(), Out { mobs: self.mobs.list.lend(), scene, poi: self.mobs.poi.it.clone() });
    }

    /// The turns of the mobs come: what has been thought until now, if anything.
    pub(super) fn thought_meanwhile(&mut self) -> Option<Early> {
        let began = self.mobs.began.take()?;
        let loans = self.mobs.loans.as_ref()?;
        loans.recall();
        let (round, _) = loans.round.lock().take()?;
        let mut thoughts = VecDeque::with_capacity(self.mobs.list.len());
        for lot in &round.lots {
            thoughts.extend(lot.lock().drain(..).filter_map(|d| Some((d.id, d.thought?, d.new))));
        }
        Some(Early { thoughts, ground: began.ground, edits: began.edits, poi: began.poi, env: round.env.clone() })
    }
}
