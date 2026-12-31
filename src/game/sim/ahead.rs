//! Mobs thought ahead on every core.
//!
//! The turns of a level's mobs come one after another: each sees what those before it did
//! (`turns.rs`). Most of what a mob does in its turn is thinking and moving, though, and most
//! mobs look at nothing that anybody else changes in the same tick. So before their turns come,
//! the next few hundred mobs are thought ahead: every core takes some, copies each and has the
//! copy tick on the picture of all the others as it is, while the note taker (`mob::notes`)
//! writes down what the copy looks at. Then the turns go on in their order, on one thread. If
//! nothing that a mob looked at has changed by its turn, thinking again would come to the same,
//! bit for bit: the copy takes the mob's place and what it did is done. If something has, the
//! mob has its turn as ever, and only the thought was in vain.
//!
//! So the world after a tick is the same with any number of cores, and nobody has to know
//! beforehand who will meet whom. (Folia ticks regions far enough apart on their own, each with
//! its own order. Here a whole crowd around one player is shared out, and vanilla's order stays.)
//!
//! How many are thought ahead at once goes by how many of the last ones were of use: after a
//! change that everybody sees (a player is hit) the rest are worth nothing, and are thought
//! again. Mobs whose thoughts keep being in vain, in a crowd that shoves, are left out for a
//! few ticks.

use super::meanwhile::Early;
use super::mobs::{Env, Known, mob_ent};
use super::moblist::MobList;
use super::sections::turn;
use super::shoves::Shoves;
use super::*;
use crate::game::crew::{Crew, Shares, crew, fetch, fetch_at};
use crate::game::mob::notes::{self, Notes, part};
use crate::game::mob::poi::Poi;
use crate::game::mob::scene::Ent;
use crate::game::mob::view::Region;
use crate::game::mob::{self, Action, Mob, Scene};
use crate::world::border::Edges;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Fewer mobs than this are not worth waking anybody for. (Tests want to see it at work.)
const LEAST: usize = if cfg!(test) { 1 } else { 32 };
/// For so many more thoughts another helper is woken.
const THOUGHTS_EACH: usize = 16;
/// The most that are thought ahead at once.
const MOST: usize = 8192;
/// So many in vain in a row, and the others are thought again.
const VAIN: u32 = 12;
/// So many turns before it is needed, the memory of a thought is asked for.
const FORESIGHT: usize = 8;

/// A mob as it is after its turn, if nothing changes until then.
pub(super) struct Thought {
    /// When it was last lent out to be changed (`Listed::lent`).
    lent: u64,
    /// Where it was, and its place in the scene.
    from: [f64; 3],
    spot: u32,
    /// The address of what the list knows of it (`Mob::listed`), only to ask for the memory.
    listed: usize,
    mob: Box<Mob>,
    ent: Option<Ent>,
    /// To the others it is the same as before.
    same: bool,
    out: Vec<Action>,
    notes: Notes,
}

impl Thought {
    /// Whether it may be written over for this one.
    pub fn is_of(&self, m: &Mob) -> bool {
        self.mob.ty == m.ty
    }
}

/// What a round came to for a mob.
enum State {
    Thought(Box<Thought>),
    /// Nobody thought of it: only its memory is here, for the next time.
    Left(Box<Thought>),
    /// It stands where nothing ticks. (`Listed::lent` then.)
    Asleep(u64),
}

/// What a mob's turn came to, if that is known already.
pub(super) enum Taken {
    /// It has its turn as ever.
    No,
    /// It has none.
    Asleep,
    /// It is what the thought came to, and the others see it like this.
    Now(Ent),
    /// The same, and to the others nothing about it has changed.
    Same,
    /// It is gone.
    Gone,
}

/// What thoughts rest on beside the scene, the chunks and the mob itself. It changes so rarely
/// during the turns of mobs that all of them are given up then.
#[derive(Clone, PartialEq)]
pub(super) struct Ground {
    lids: u64,
    movers: u64,
    border: Edges,
    swept: u64,
    tags: u64,
}

impl Ground {
    pub fn of(world: &World, list: &MobList) -> Ground {
        Ground { lids: world.lids_version(), movers: world.movers_version(), border: world.border(), swept: list.swept, tags: crate::data::items::overlay_load() }
    }
}

/// The thoughts of a tick.
pub(super) struct Ahead {
    /// What was thought before the first turn.
    early: Option<Early>,
    crew: Option<&'static Crew>,
    /// The highest id whose turn comes in this tick.
    newest: i32,
    /// All that are worth it up to this id have been thought ahead.
    upto: i32,
    thoughts: VecDeque<(i32, State)>,
    ground: Option<Ground>,
    /// The number of the last change to a chunk before, and to the points of interest.
    edits: u64,
    poi: u64,
    /// `Forced::version` then.
    forced: u64,
    /// How many thoughts in a row were in vain.
    vain: u32,
}

/// Whether thinking ahead is worth it. All cores together do more work than one alone: with few
/// mobs that is wasted, and one core is as quick. So now and then a few ticks go each way, and
/// the clock tells. (It decides who does the work, never what comes of it.)
pub(super) struct Worth {
    /// Turns shorter than this on one core are left to it.
    least: u64,
    /// Ticks left until the next trial, or of the one that is on.
    left: u32,
    trial: bool,
    ahead: bool,
    /// How long to stay alone when all cores were no quicker.
    rest: u32,
    /// Nanoseconds a mob in the ticks of the trial, alone and ahead.
    took: [Vec<u64>; 2],
}

impl Default for Worth {
    fn default() -> Worth {
        Worth::new(Worth::LEAST_NS)
    }
}

impl Worth {
    pub fn new(least: u64) -> Worth {
        Worth { least, left: 0, trial: false, ahead: false, rest: 0, took: Default::default() }
    }

    /// Mobs' turns shorter than this on one core are left to it.
    const LEAST_NS: u64 = 4_000_000;
    /// The same where many players make a long tick of many short parts.
    const LEAST_NS_IN_COMPANY: u64 = 500_000;
    /// How many players that takes. (With fewer the tick is short anyway, and what the other cores do more
    /// is a large part of all the server does.)
    const COMPANY: usize = 10;
    /// Turns that take this long on one core are a good part of the 50 ms a tick has.
    const LONG_NS: u64 = 12_000_000;
    /// Both ways take turns, so that whatever else the computer is at slows both down.
    const TRIAL: u32 = 24;

    /// The ways of a trial: twice alone, twice ahead, and so on (goals are gone over every other
    /// tick).
    fn way(left: u32) -> bool {
        left % 4 < 2
    }

    /// A tick begins: whether to think ahead in it.
    pub fn next(&mut self, mobs: usize) -> bool {
        if self.left == 0 {
            if self.trial {
                let [alone, ahead] = &mut self.took;
                self.ahead = middle(ahead) * 20 < middle(alone) * 19;
                // (Perhaps something else kept the cores busy, players who came all at once: asked
                // again soon, and less and less often. Where the turns take long, a wrong answer
                // costs far more than asking does.)
                let most = if middle(alone) * mobs as u64 > Worth::LONG_NS { 120 } else { 1200 };
                self.rest = if self.ahead { 0 } else { (self.rest * 2).clamp(40, most) };
            }
            self.took = Default::default();
            self.trial = !self.trial;
            self.left = if self.trial { Worth::TRIAL } else if self.ahead { 1200 } else { self.rest };
        }
        // (With so few, one core is quick enough: no need to try the other way.)
        if self.trial && self.took[0].len() == 2 && self.took[0][1].min(self.took[0][0]) * (mobs as u64) < self.least {
            (self.trial, self.ahead, self.left) = (false, false, 100);
        }
        self.left -= 1;
        if self.trial { Worth::way(self.left) } else { self.ahead }
    }

    pub fn took(&mut self, ns: u64, mobs: usize) {
        if self.trial {
            self.took[Worth::way(self.left) as usize].push(ns / mobs.max(1) as u64);
        }
    }
}

fn middle(of: &mut [u64]) -> u64 {
    of.sort_unstable();
    of.get(of.len() / 2).copied().unwrap_or(0)
}

/// What is known from the ticks before.
#[derive(Default)]
pub struct Luck {
    worth: Worth,
    /// How many to think ahead next.
    window: usize,
    /// Nobody is thought ahead (tests compare the two).
    pub never: bool,
    /// How many were thought ahead in the last round, and how many of these were of use.
    last: (usize, usize),
    pub made: u64,
    pub used: u64,
    pub rounds: u64,
    /// Thoughts that are done with, by the mobs' ids: of the tick before, and of this one. Each mob's
    /// next thought is written over its last, so that a copy of a mob with all its goals takes no new
    /// memory, and finds what it writes to in the same core's cache.
    old: VecDeque<(i32, Box<Thought>)>,
    done: VecDeque<(i32, Box<Thought>)>,
    /// Whether to think ahead in this tick, if it has been asked.
    begun: Option<Option<&'static Crew>>,
    /// How many were thought while blocks had their turns, and how many of these held.
    pub meanwhile: (u64, u64),
    /// Blocks wait for their turns until all mobs are thought.
    #[cfg(test)]
    pub patient: bool,
    /// Thoughts are taken without thinking them again to see that they hold (as in the real game).
    #[cfg(test)]
    pub trusted: bool,
}

impl Luck {
    /// How long the turns of so many mobs took.
    pub fn took(&mut self, time: std::time::Duration, mobs: usize) {
        self.worth.took(time.as_nanos() as u64, mobs);
    }

    /// How many players there are on the level.
    pub fn in_company(&mut self, players: usize) {
        self.worth.least = if players < Worth::COMPANY { Worth::LEAST_NS } else { Worth::LEAST_NS_IN_COMPANY };
    }

    /// A tick begins: who helps to think ahead in it, if that is worth it.
    pub fn begin(&mut self, mobs: usize) -> Option<&'static Crew> {
        let crew = (mobs >= LEAST && !self.never).then(crew).filter(|c| c.helpers() > 0).filter(|_| self.worth.next(mobs) || cfg!(test));
        if crew.is_none() && !self.worth.trial {
            (self.old, self.done) = Default::default();
        } else if !self.done.is_empty() {
            self.old = std::mem::take(&mut self.done);
        }
        self.begun = Some(crew);
        crew
    }

    /// The last thought of a mob, to be written over. (They are asked for by rising ids.)
    pub fn last_of(&mut self, id: i32) -> Option<Box<Thought>> {
        next_of(&mut self.old, id)
    }

    fn done_with(&mut self, id: i32, mut t: Box<Thought>) {
        // (Few mobs do something in every tick, and room for one sound takes a kilobyte.)
        t.out = Vec::new();
        self.done.push_back((id, t));
    }
}

/// A mob to think ahead.
struct Job<'a> {
    id: i32,
    mob: &'a mut Box<Mob>,
    /// Its last thought, and then the new one.
    thought: Option<Box<Thought>>,
    /// That was thought in this tick already: it may still hold.
    new: bool,
    is: Is,
}

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Left,
    Thought,
    Asleep,
}

/// The one of `id` from the front of a list by ids. Those before it are not needed any more.
fn next_of(list: &mut VecDeque<(i32, Box<Thought>)>, id: i32) -> Option<Box<Thought>> {
    while list.front()?.0 < id {
        list.pop_front();
    }
    list.pop_front_if(|t| t.0 == id).map(|t| t.1)
}

/// What of the level mobs read, for one round.
pub(super) struct Look<'a> {
    pub env: &'a Env,
    pub world: &'a World,
    pub poi: &'a Poi,
    pub hive_full: &'a (dyn Fn([i32; 3]) -> bool + Sync),
    /// `Forced::version`.
    pub forced: u64,
}

impl Ahead {
    pub fn new(newest: i32, mobs: usize, luck: &mut Luck, early: Option<Early>) -> Ahead {
        let crew = luck.begun.take().unwrap_or_else(|| {
            let crew = luck.begin(mobs);
            luck.begun = None;
            crew
        });
        Ahead { early, crew, newest, upto: i32::MIN, thoughts: VecDeque::new(), ground: None, edits: 0, poi: 0, forced: 0, vain: 0 }
    }

    /// Whether mobs should be thought ahead before the turn of `id`.
    #[inline]
    pub fn due(&self, id: i32) -> bool {
        self.crew.is_some() && (id > self.upto || self.vain >= VAIN)
    }

    /// Think the next mobs after `last` ahead, of those that have a turn in the mobs' loop
    /// (`has_turn`; `None`: they have none at all in this tick).
    pub fn think(&mut self, last: i32, list: &mut MobList, scene: &mut Scene, luck: &mut Luck, look: &Look, has_turn: impl Fn(&Mob, &Region, &mut Known) -> Option<bool> + Sync) {
        let Some(crew) = self.crew else { return };
        // (Those that were given up are thought again: into the same memory.)
        let mut again: VecDeque<_> = std::mem::take(&mut self.thoughts).into_iter().filter_map(|(id, s)| if let State::Thought(t) | State::Left(t) = s { Some((id, t)) } else { None }).collect();
        self.vain = 0;
        // Twice as many as did well last time, or twice as many as were asked for if all did.
        let (made, used) = std::mem::take(&mut luck.last);
        let next = if used * 8 >= made * 7 { luck.window * 2 } else { used * 2 };
        luck.window = if luck.window == 0 { MOST } else { next.clamp(LEAST * 2, MOST) };
        // (To look whether a thought still holds takes next to no time.)
        let window = if self.early.is_some() { MOST } else { luck.window };
        self.ground = Some(Ground::of(look.world, list));
        (self.edits, self.poi, self.forced) = (look.world.edits(), look.poi.version(), look.forced);
        // (The mobs themselves are only looked at by those who think them.)
        let mut jobs: Vec<Job> = Vec::with_capacity(window.min(list.len()));
        self.upto = self.newest;
        let mut early = self.early.take();
        // (Without the same ground none of them holds.)
        let since = early.as_ref().filter(|e| Some(&e.ground) == self.ground.as_ref() && e.env == *look.env).map(|e| (e.edits, e.poi));
        let mut thought_early = |id: i32| {
            let e = &mut early.as_mut()?.thoughts;
            while e.front()?.0 < id {
                e.pop_front();
            }
            e.pop_front_if(|t| t.0 == id).map(|t| (t.1, t.2 && since.is_some()))
        };
        for (id, mob) in list.turns_at_once(last, self.newest) {
            if jobs.len() == window {
                self.upto = jobs.last().map_or(last, |j| j.id);
                break;
            }
            let (thought, new) = match thought_early(id) {
                Some((t, new)) => (Some(t), new),
                None => (next_of(&mut again, id).or_else(|| next_of(&mut luck.old, id)), false),
            };
            jobs.push(Job { id, mob, thought, new, is: Is::Left });
        }
        // (Those beyond the window are thought anew, over these.)
        if let Some(rest) = early.filter(|e| !e.thoughts.is_empty()) {
            luck.old.extend(rest.thoughts.into_iter().map(|t| (t.0, t.1)));
        }
        if jobs.len() < LEAST {
            return;
        }
        let was_new = jobs.iter().filter(|j| j.new).count();
        let jobs_left = jobs.len() - was_new;
        let held = AtomicUsize::new(0);
        {
            let scene = &*scene;
            let shares = Shares::new(crew.helpers() + 1, &mut jobs, |j| j.id);
            // (To see that a thought still holds is a small part of thinking.)
            crew.run_by(1 + (jobs_left + was_new / 16) / THOUGHTS_EACH, &|me| {
                let (region, mut known) = (Region::new(look.world), Known::default());
                shares.work(me, |_, piece| {
                    for j in piece {
                        let m = &mut *j.mob;
                        if m.listed.rest > 0 {
                            m.listed.rest -= 1;
                        } else if dull(m) {
                        } else if let Some(turn) = has_turn(m, &region, &mut known) {
                            if turn && j.new && let (Some(t), Some((edits, poi))) = (&mut j.thought, since) && t.lent == m.listed.lent && holds(&t.notes, scene, look, edits, poi) {
                                t.same &= scene.still(m.id);
                                j.is = Is::Thought;
                                held.fetch_add(1, Ordering::Relaxed);
                            } else if turn {
                                j.thought = Some(think(m, j.thought.take().filter(|t| t.is_of(m)), scene, &region, look));
                                j.is = Is::Thought;
                            }
                        } else {
                            j.is = Is::Asleep;
                        }
                    }
                });
            });
        }
        scene.think_ahead();
        luck.meanwhile.0 += was_new as u64;
        luck.meanwhile.1 += held.into_inner() as u64;
        let mut made = 0;
        self.thoughts = jobs
            .into_iter()
            .filter_map(|j| {
                let state = match (j.is, j.thought) {
                    (Is::Asleep, _) => State::Asleep(j.mob.listed.lent),
                    (Is::Thought, Some(t)) => {
                        made += 1;
                        State::Thought(t)
                    }
                    (_, t) => State::Left(t?),
                };
                Some((j.id, state))
            })
            .collect();
        luck.rounds += 1;
        luck.made += made as u64;
        luck.last = (made, 0);
    }

    /// The turn of a mob has come: if it was thought ahead and nothing it looked at has changed,
    /// it is what the thought came to now. What it did goes to `out`. Whether a place is `awake`
    /// was asked before thinking, and only matters again when other chunks are kept by now.
    #[inline]
    pub fn turn(&mut self, id: i32, m: &mut Box<Mob>, scene: &Scene, shoves: &Shoves, look: &Look, luck: &mut Luck, out: &mut Vec<Action>, awake: impl Fn([f64; 3]) -> bool) -> Taken {
        while self.thoughts.front().is_some_and(|t| t.0 < id) {
            if let Some((id, State::Thought(t) | State::Left(t))) = self.thoughts.pop_front() {
                luck.done_with(id, t);
            }
        }
        let mut t = match self.thoughts.pop_front_if(|t| t.0 == id) {
            None => return Taken::No,
            Some((_, State::Asleep(lent))) => return if lent == m.listed.lent && self.forced == look.forced { Taken::Asleep } else { Taken::No },
            Some((_, State::Left(t))) => {
                luck.done_with(id, t);
                return Taken::No;
            }
            Some((_, State::Thought(t))) => t,
        };
        self.look_forward(scene);
        if t.lent != m.listed.lent || shoves.wait_for(id) || self.forced != look.forced && !awake(t.from) || !self.holds(&t.notes, scene, look) {
            self.vain += 1;
            // The more often in vain, the longer it is left alone.
            m.listed.vain = (m.listed.vain + 1).min(4);
            m.listed.rest = if cfg!(test) { 0 } else { m.listed.vain - 1 };
            luck.done_with(id, t);
            return Taken::No;
        }
        #[cfg(test)]
        if !luck.trusted {
            tests::same_as_now(m, &t, scene, look);
        }
        m.listed.vain = 0;
        (t.mob.listed, self.vain) = (m.listed, 0);
        std::mem::swap(m, &mut t.mob);
        out.append(&mut t.out);
        luck.used += 1;
        luck.last.1 += 1;
        let taken = if t.same && scene.still(id) { Taken::Same } else { t.ent.take().map_or(Taken::Gone, Taken::Now) };
        luck.done_with(id, t);
        taken
    }

    /// What the next turns need was written by other cores: it is on its way when it is needed.
    #[inline]
    fn look_forward(&self, scene: &Scene) {
        if let Some((_, State::Thought(t))) = self.thoughts.get(FORESIGHT * 2) {
            fetch(&**t);
        }
        if let Some((_, State::Thought(t))) = self.thoughts.get(FORESIGHT) {
            t.notes.fetch();
            if !t.same {
                scene.glance(t.spot);
            }
            fetch(&t.mob.listed);
            fetch_at(t.listed as *const u8);
        }
    }

    fn holds(&self, n: &Notes, scene: &Scene, look: &Look) -> bool {
        holds(n, scene, look, self.edits, self.poi)
    }

    /// Something else happened since the last mob's turn: is it still worth going on with them?
    pub fn go_on(&mut self, world: &World, list: &MobList) {
        if !self.thoughts.is_empty() && self.ground.as_ref() != Some(&Ground::of(world, list)) {
            self.vain = VAIN;
        }
    }
}

/// Whether all is as it was where a mob looked: `edits` and `poi` were the numbers of the last
/// changes when it did.
fn holds(n: &Notes, scene: &Scene, look: &Look, edits: u64, poi: u64) -> bool {
    !n.spoiled
        && scene.holds(n)
        && (look.world.edits() == edits || n.chunks.iter().all(|&(x, z, loaded)| look.world.same_since(ChunkPos { x, z }, loaded, edits)))
        && (n.parts & part::POI == 0 || look.poi.version() == poi)
        && n.hives.iter().all(|&(p, full)| (look.hive_full)(p) == full)
}

/// It has no thoughts: it only grows older, or goes where a plugin has it go.
pub(super) fn dull(m: &Mob) -> bool {
    mob::decor::display::is_inert(m.ty, m.t.base) || mob::decor::moving::of(m).is_some()
}

/// A copy of `m` has its turn. It is written over an `old` thought, if there is one.
pub(super) fn think(m: &Mob, old: Option<Box<Thought>>, scene: &Scene, region: &Region, look: &Look) -> Box<Thought> {
    region.another();
    let mut t = match old {
        Some(mut t) => {
            t.mob.as_mut().clone_from(m);
            t
        }
        None => Box::new(Thought { lent: 0, from: m.pos, spot: 0, listed: 0, mob: Box::new(m.clone()), ent: None, same: false, out: Vec::new(), notes: Notes::default() }),
    };
    (t.lent, t.from, t.spot, t.listed) = (m.listed.lent, m.pos, scene.spot(m.id), &raw const m.listed as usize);
    t.out.clear();
    let hive_full = |p: [i32; 3]| {
        let full = (look.hive_full)(p);
        notes::hive(p, full);
        full
    };
    let Thought { mob, out, notes, .. } = &mut *t;
    notes::take(notes, || {
        let mut cx = look.env.cx_at(region, scene, out, [mob.pos[0], mob.pos[2]]);
        cx.poi = look.poi;
        cx.hive_full = &hive_full;
        mob::tick::tick(mob, &mut cx);
    });
    t.ent = (!t.mob.removed).then(|| mob_ent(&t.mob));
    t.same = t.ent.as_ref().is_some_and(|e| scene.shows(t.spot, e, turn(&m.listed, m.pos), &t.mob));
    t
}

/// Tests: the others see a mob that had its turn as the scene has it.
#[cfg(test)]
pub(super) fn nothing_new(m: &Mob, scene: &mut Scene) {
    let old = scene.get(m.id).cloned();
    let mut e = mob_ent(m);
    e.turn = turn(&m.listed, m.pos);
    scene.had_turn(m, e);
    assert!(scene.get(m.id) == old.as_ref() && scene.still(m.id), "something about a {} changed after all", m.t.name);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All that is easily told of a mob, and what it did.
    fn told(m: &Mob, out: &[Action]) -> String {
        let mut e = mob_ent(m);
        e.turn = (0, 0);
        format!(
            "{e:?} age {} rng {:?} removed {} path {:?} fall {} synced {:?} running {:?} out {out:?}",
            m.age,
            m.rng,
            m.removed,
            m.ai.nav.path.as_ref().map(|p| (&p.nodes, p.next)),
            m.fall_distance,
            m.data.snapshot(),
            m.ai.goals.running_names(),
        )
    }

    /// In tests every mob whose thought is taken has its turn as ever too, and has to come to
    /// the same.
    pub(super) fn same_as_now(m: &Mob, t: &Thought, scene: &Scene, look: &Look) {
        let now = think(m, None, scene, &Region::new(look.world), look);
        let (a, b) = (told(&t.mob, &t.out), told(&now.mob, &now.out));
        assert!(a == b, "a {} thought ahead came to something else than in its turn:\nahead: {a}\nturn:  {b}\nnotes: {:?}", m.t.name, t.notes);
    }

    /// A world with a bit of everything that walks, flies, swims, fights, shoves and trades.
    fn zoo(name: &str, never: bool, patient: bool, rest: bool) -> (Vec<String>, [u64; 4]) {
        use super::super::redstone_tests::sim;
        const KINDS: [&str; 24] = [
            "pig", "cow", "sheep", "chicken", "zombie", "skeleton", "creeper", "spider", "villager", "iron_golem", "wolf", "cat", "bee", "slime", "llama",
            "wandering_trader", "trader_llama", "horse", "goat", "enderman", "witch", "oak_boat", "armor_stand", "frog",
        ];
        fastrand::seed(11);
        let mut s = sim(name);
        (s.mobs.luck.never, s.mobs.luck.patient) = (never, patient);
        s.mobs.list.rest.never = !rest;
        // (When mobs begin to spawn in a chunk depends on how fast the disk is.)
        s.rules.set("spawn_mobs", 0);
        let mut rng = mob::Rng::seeded(5);
        for x in -30..30 {
            for z in -30..30 {
                let state = match rng.int(40) {
                    0 => "stone",
                    1 => "oak_fence",
                    2 => "water",
                    3 => "short_grass",
                    _ => continue,
                };
                s.put([x, -60, z], super::super::redstone_tests::st(state, &[]));
            }
        }
        let (_, _rx) = super::super::environment_tests::join(&mut s, [0.5, -60.0, 0.5]);
        for i in 0..160 {
            let at = [rng.int(56) as f64 - 27.5, -59.0, rng.int(56) as f64 - 27.5];
            let id = s.summon_nbt(KINDS[i % KINDS.len()], at, &Default::default()).unwrap();
            s.mobs.list.get_mut(&id).unwrap().rng = mob::Rng::seeded(i as u64);
        }
        let mut seen = Vec::new();
        for tick in 0..240 {
            if tick % 4 == 0 {
                // It falls when blocks have their turns: on whoever stands there.
                let at = [rng.int(56) - 28, -56, rng.int(56) - 28];
                s.put(at, super::super::redstone_tests::st("sand", &[]));
            }
            s.run_tick();
            let mobs: Vec<String> = s.mobs.list.values().map(|m| format!("{} {} {:?} {:?} {:?} {} {:?}", m.id, m.t.name, m.pos, m.vel, m.rng, m.health, m.target)).collect();
            let mut items: Vec<String> = s.entities.iter().map(|(id, e)| format!("{id} {:?}", e.pos)).collect();
            items.sort_unstable();
            seen.push(format!("tick {tick} dice {}\n{}\n{}", fastrand::get_seed(), mobs.join("\n"), items.join("\n")));
        }
        let l = &s.mobs.luck;
        (seen, [l.made, l.used, l.meanwhile.0, l.meanwhile.1])
    }

    /// The same world, ticked by one thread and by many, is the same world.
    #[test]
    fn many_threads_come_to_the_same_world_as_one() {
        let (one, [made, _, early, _]) = zoo("ahead-one", true, false, true);
        let same = |one: &[String], other: &[String]| {
            for (a, b) in one.iter().zip(other) {
                let odd: Vec<_> = a.lines().zip(b.lines()).filter(|(a, b)| a != b).take(4).collect();
                assert!(odd.is_empty(), "{}: {odd:#?}", a.lines().next().unwrap());
            }
        };
        let (again, _) = zoo("ahead-one-again", true, false, true);
        same(&one, &again);
        assert_eq!((made, early), (0, 0));
        let (many, [made, used, ..]) = zoo("ahead-many", false, false, true);
        same(&one, &many);
        eprintln!("{used} of {made} thoughts were of use with armor stands at rest");
        // (Armor stands at rest think nothing. Their thoughts are nearly always of use, and others that are
        // less often take their places.)
        let (many, [made, used, ..]) = zoo("ahead-restless", false, false, false);
        same(&one, &many);
        // Most thoughts were of use.
        eprintln!("{used} of {made} thoughts were of use");
        assert!(made > 10_000 && used * 3 > made, "{used} of {made}");
        // Also if all are thought before the first block has its turn.
        let (many, [.., early, held]) = zoo("ahead-early", false, true, true);
        same(&one, &many);
        eprintln!("{held} of {early} still held when their turns came");
        assert!(early > 10_000 && held * 2 > early && held < early, "{held} of {early}");
    }
}
